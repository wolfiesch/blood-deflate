//! Token buffer, block splitter and the decaying symbol price model.
//!
//! The token buffer and its histogram snapshots live in a caller-owned `u32` slab beside the hash
//! tables, so [`TokStream`] holds offsets and every method takes the slab.

use alloc::vec::Vec;

use crate::common::{
    approx_log2, distance_index, pack_match, BitWriter, Histogram, DIST_EXTRA, LENGTH_EXTRA,
    LEN_SYM, LINK_PART, SYM_DIST, SYM_STRIDE,
};
use crate::huff::{emit_block_choice, BlockPlan};
use crate::plan::{PLAN_CLASSES, PLAN_DOWN, PLAN_LENGTHS, PLAN_NEVER, PLAN_TABLE};

/// Estimated header cost of one more block, in 256ths of a bit: a base plus each distinct symbol.
const CUT_HEADER: u32 = 150 * 256;
const CUT_SYMBOL: u32 = 870;

pub(crate) struct TokStream {
    /// First input byte the buffered tokens cover.
    pub(crate) from: usize,
    pub(crate) count: usize,
    pub(crate) cap: usize,
    pub(crate) tok_off: usize,
    pub(crate) rows_off: usize,
    /// Tokens between candidate block boundaries.
    pub(crate) apart: usize,
    pub(crate) mark_count: usize,
    pub(crate) max_marks: usize,
    /// Running histogram of every token since the start of the stream.
    pub(crate) seen: Histogram,
    pub(crate) mark_tok: [usize; 256],
    pub(crate) mark_byte: [usize; 256],
    plan: BlockPlan,
}

impl TokStream {
    pub(crate) fn new(
        from: usize,
        tok_off: usize,
        cap: usize,
        rows_off: usize,
        apart: usize,
        max_marks: usize,
    ) -> Self {
        let mut mark_byte = [0; 256];
        mark_byte[0] = from;
        Self {
            from,
            count: 0,
            cap,
            tok_off,
            rows_off,
            apart,
            mark_count: 1,
            max_marks,
            seen: [0; SYM_STRIDE],
            mark_tok: [0; 256],
            mark_byte,
            plan: BlockPlan::new(),
        }
    }

    #[inline(always)]
    pub(crate) fn literal(&mut self, slab: &mut [u32], byte: u8) {
        slab[self.tok_off + self.count] = u32::from(byte);
        self.count += 1;
        let seen = &mut self.seen[usize::from(byte)];
        *seen = seen.wrapping_add(1);
    }

    pub(crate) fn literals(&mut self, slab: &mut [u32], bytes: &[u8]) {
        let at = self.tok_off + self.count;
        for (token, &byte) in slab[at..at + bytes.len()].iter_mut().zip(bytes) {
            *token = u32::from(byte);
            let seen = &mut self.seen[usize::from(byte)];
            *seen = seen.wrapping_add(1);
        }
        self.count += bytes.len();
    }

    #[inline(always)]
    pub(crate) fn push_match(&mut self, slab: &mut [u32], dist: usize, len: usize) {
        let dist_symbol = distance_index(dist);
        slab[self.tok_off + self.count] = pack_match(len, dist_symbol, dist);
        self.count += 1;
        for symbol in [257 + usize::from(LEN_SYM[len]), SYM_DIST + dist_symbol] {
            self.seen[symbol] = self.seen[symbol].wrapping_add(1);
        }
    }

    fn row(&self, mark: usize) -> usize {
        self.rows_off + mark * SYM_STRIDE
    }

    fn add_mark(&mut self, slab: &mut [u32], at: usize) {
        let mark = self.mark_count;
        self.mark_tok[mark] = self.count;
        self.mark_byte[mark] = at;
        let row = self.row(mark);
        slab[row..row + SYM_STRIDE].copy_from_slice(&self.seen);
        self.mark_count = mark + 1;
    }

    /// Enough tokens have passed since the last mark, and another one fits.
    pub(crate) fn wants_mark(&self) -> bool {
        self.mark_count + 1 < self.max_marks
            && self.count - self.mark_tok[self.mark_count - 1] >= self.apart
    }

    /// Makes room for `room` more tokens before input byte `at`, writing blocks if needed.
    pub(crate) fn reserve(
        &mut self,
        slab: &mut [u32],
        w: &mut BitWriter,
        out: &mut Vec<u8>,
        input: &[u8],
        at: usize,
        room: usize,
    ) {
        if self.cap - self.count < room {
            if self.apart < self.cap {
                self.write_front(slab, w, out, input, at);
            }
            let free = self.cap - self.count;
            if free < room || free < self.count {
                self.write_all(slab, w, out, input, at, false);
            }
        } else if self.apart < self.cap && self.wants_mark() {
            self.add_mark(slab, at);
        }
    }

    pub(crate) fn finish(
        &mut self,
        slab: &mut [u32],
        w: &mut BitWriter,
        out: &mut Vec<u8>,
        input: &[u8],
    ) {
        if self.apart < self.cap && self.mark_count > 1 {
            self.write_front(slab, w, out, input, input.len());
        }
        self.write_all(slab, w, out, input, input.len(), true);
    }

    /// Writes every block the splitter closes and keeps the tokens of the last one.
    pub(crate) fn write_front(
        &mut self,
        slab: &mut [u32],
        w: &mut BitWriter,
        out: &mut Vec<u8>,
        input: &[u8],
        at: usize,
    ) {
        if self.count > self.mark_tok[self.mark_count - 1] {
            self.mark_count = self.mark_count.min(self.max_marks - 1);
            self.add_mark(slab, at);
        }
        if self.mark_count <= 2 {
            return;
        }
        let next = cuts_plan(&slab[self.rows_off..], self.mark_count);
        let base = self.tok_off;
        let (mut mark, mut done) = (0, 0);
        loop {
            let end = usize::from(next[mark]);
            if end <= mark || end + 1 >= self.mark_count {
                break;
            }
            let tok_end = self.mark_tok[end];
            let (byte_from, byte_to) = (self.mark_byte[mark], self.mark_byte[end]);
            if tok_end > done || byte_to > byte_from {
                let (lit, dist) = block_counts(&slab[self.row(mark)..], &slab[self.row(end)..]);
                let tokens = &slab[base + done..base + tok_end];
                emit_block_choice(
                    w,
                    out,
                    input,
                    byte_from,
                    byte_to,
                    false,
                    tokens,
                    &lit,
                    &dist,
                    &mut self.plan,
                );
            }
            done = tok_end;
            mark = end;
        }
        slab.copy_within(base + done..base + self.count, base);
        self.count -= done;
        if mark > 0 {
            let keep = self.mark_count - mark;
            for k in 0..keep {
                self.mark_tok[k] = self.mark_tok[mark + k] - done;
                self.mark_byte[k] = self.mark_byte[mark + k];
            }
            slab.copy_within(self.row(mark)..self.row(mark + keep), self.rows_off);
            self.mark_count = keep;
            self.from = self.mark_byte[0];
        }
    }

    /// Writes all buffered tokens as one block.
    pub(crate) fn write_all(
        &mut self,
        slab: &mut [u32],
        w: &mut BitWriter,
        out: &mut Vec<u8>,
        input: &[u8],
        at: usize,
        last: bool,
    ) {
        if self.count > 0 || last {
            let (lit, dist) = block_counts(&slab[self.rows_off..], &self.seen);
            let tokens = &slab[self.tok_off..self.tok_off + self.count];
            emit_block_choice(
                w,
                out,
                input,
                self.from,
                at,
                last,
                tokens,
                &lit,
                &dist,
                &mut self.plan,
            );
        }
        self.from = at;
        self.count = 0;
        self.mark_count = 1;
        self.mark_tok[0] = 0;
        self.mark_byte[0] = at;
        slab[self.rows_off..self.rows_off + SYM_STRIDE].copy_from_slice(&self.seen);
    }
}

/// Literal/length and distance counts between two histogram snapshots, plus the end-of-block code.
fn block_counts(before: &[u32], after: &[u32]) -> ([u32; 286], [u32; 30]) {
    let mut lit: [u32; 286] = core::array::from_fn(|s| after[s].wrapping_sub(before[s]));
    lit[256] = 1;
    let dist = core::array::from_fn(|d| after[SYM_DIST + d].wrapping_sub(before[SYM_DIST + d]));
    (lit, dist)
}

/// Estimated bits, in 256ths, to code one alphabet's counts between two snapshots. Arithmetic
/// wraps on purpose: `saved` dips below zero before the symbol costs balance out.
fn cut_weigh(before: &[u32], after: &[u32]) -> u32 {
    let (mut all, mut top, mut saved) = (0u32, 0u32, 0u32);
    for (&a, &b) in before.iter().zip(after) {
        let count = b.wrapping_sub(a);
        all = all.wrapping_add(count);
        top = top.max(count);
        saved = saved
            .wrapping_add(count.wrapping_mul(approx_log2(count)))
            .wrapping_sub(u32::from(count > 0) * CUT_SYMBOL);
    }
    let weigh = |count: u32| count.wrapping_mul(approx_log2(count));
    if top > (all >> 1) {
        // One symbol dominates, and it still costs at least a bit.
        let rest = all - top;
        return weigh(rest)
            .wrapping_add(weigh(top))
            .wrapping_add(all << 8)
            .wrapping_sub(saved);
    }
    weigh(all).wrapping_sub(saved)
}

fn cut_price(rows: &[u32], from: usize, to: usize) -> u32 {
    let before = &rows[from * SYM_STRIDE..][..SYM_STRIDE];
    let after = &rows[to * SYM_STRIDE..][..SYM_STRIDE];
    cut_weigh(&before[..SYM_DIST], &after[..SYM_DIST])
        .wrapping_add(cut_weigh(
            &before[SYM_DIST..SYM_DIST + 30],
            &after[SYM_DIST..SYM_DIST + 30],
        ))
        .wrapping_add(CUT_HEADER)
}

/// Merges neighbouring candidate segments, best saving first, while that saves estimated bits.
/// Returns the mark that ends the segment starting at each mark.
fn cuts_plan(rows: &[u32], mark_count: usize) -> [u8; 256] {
    let last = mark_count - 1;
    let mut next = [0u8; 256];
    let mut alone = [0u32; 256];
    let mut joint = [0u32; 256];
    for m in 0..last {
        next[m] = (m + 1) as u8;
        if last > 1 {
            alone[m] = cut_price(rows, m, m + 1);
            if m + 2 <= last {
                joint[m] = cut_price(rows, m, m + 2);
            }
        }
    }
    for left in (2..=last).rev() {
        let (mut best, mut before_best, mut best_gain) = (last, last, 0i64);
        let (mut before, mut at) = (last, 0);
        for _ in 1..left {
            let after = usize::from(next[at]);
            let gain = i64::from(alone[at]) + i64::from(alone[after]) - i64::from(joint[at]);
            if gain >= best_gain {
                (best, before_best, best_gain) = (at, before, gain);
            }
            before = at;
            at = after;
        }
        if best == last {
            break;
        }
        let end = usize::from(next[usize::from(next[best])]);
        next[best] = end as u8;
        alone[best] = joint[best];
        if end < last {
            joint[best] = cut_price(rows, best, usize::from(next[end]));
        }
        if before_best < last {
            joint[before_best] = cut_price(rows, before_best, end);
        }
    }
    next
}

/// Symbol counts that favour recent input, used to price matches before a block is coded.
pub(crate) struct Counts {
    lately: Histogram,
    seen: Histogram,
}

impl Counts {
    pub(crate) fn new(data: &[u8]) -> Self {
        let head = &data[..data.len().min(LINK_PART)];
        let mut lately = [8; SYM_STRIDE];
        // Equal bytes close together would wait on one counter, so neighbours use different ones.
        let mut lanes = [[0u16; 256]; 4];
        for bytes in head.chunks(4) {
            for (lane, &byte) in lanes.iter_mut().zip(bytes) {
                lane[usize::from(byte)] += 2;
            }
        }
        for lane in &lanes {
            for (count, &more) in lately.iter_mut().zip(lane) {
                *count += u32::from(more);
            }
        }
        seed_matches(&mut lately, head.len() + 1_024);
        Self {
            lately,
            seen: [0; SYM_STRIDE],
        }
    }

    pub(crate) fn learn(&mut self, seen: &Histogram) {
        for ((lately, before), &now) in self.lately.iter_mut().zip(&mut self.seen).zip(seen) {
            let delta = now.wrapping_sub(*before);
            *lately = (((*lately * 3) >> 2) + (delta << 3)) | 1;
            *before = now;
        }
    }

    fn sum(&self, symbols: core::ops::Range<usize>) -> u32 {
        self.lately[symbols].iter().sum()
    }

    /// Resets the model when matches have become too rare for it to price them.
    #[cold]
    pub(crate) fn doubt(&mut self) -> bool {
        let few = self.sum(257..286) * 32 < self.sum(0..256);
        if few {
            self.lately[..256].fill(8);
            seed_matches(&mut self.lately, 1_024);
        }
        few
    }

    /// Literals are expensive enough that short matches pay. `were` adds hysteresis.
    #[cold]
    pub(crate) fn are_dear(&self, were: bool) -> bool {
        let all = self.sum(0..256);
        if all <= 8_192 {
            return false;
        }
        let saved = self.lately[..256].iter().fold(0u32, |saved, &v| {
            saved.wrapping_add(v.wrapping_mul(approx_log2(v)))
        });
        let threshold = if were { 1_600 } else { 1_664 };
        all.wrapping_mul(approx_log2(all)).wrapping_sub(saved) > all.wrapping_mul(threshold)
    }

    /// Fills the planner's literal, length and distance prices. Each entry is `(cost << 32) |
    /// token bits`.
    pub(crate) fn price(&self, table: &mut [u64; PLAN_TABLE]) {
        let near = approx_log2(self.sum(0..286));
        let far = approx_log2(self.sum(SYM_DIST..SYM_DIST + 30));
        // Two passes: the first works on `u32`s alone, so it vectorizes.
        let mut bits = [0u32; 256];
        for (bits, &count) in bits.iter_mut().zip(&self.lately) {
            *bits = symbol_bits(near, count);
        }
        for ((entry, bits), byte) in table[..256].iter_mut().zip(bits).zip(0u64..) {
            *entry = u64::from(bits) << 32 | byte;
        }
        table[PLAN_LENGTHS - 2..=PLAN_LENGTHS + 2].fill(PLAN_NEVER);
        let lengths: [u64; 29] =
            core::array::from_fn(|i| symbol_price(near, self.lately[257 + i], LENGTH_EXTRA[i]));
        for len in 3..=258 {
            let entry = lengths[usize::from(LEN_SYM[len])] | (253 + len) as u64;
            table[PLAN_LENGTHS + len] = entry;
            table[PLAN_DOWN + 258 - len] = entry;
        }
        // Indexed by the distance symbol plus one, straight from a token's top byte.
        table[PLAN_CLASSES] = PLAN_NEVER;
        for i in 0..30 {
            table[PLAN_CLASSES + i + 1] =
                symbol_price(far, self.lately[SYM_DIST + i], DIST_EXTRA[i]);
        }
        table[PLAN_CLASSES + 31] = table[PLAN_CLASSES + 30];
    }
}

fn seed_matches(lately: &mut Histogram, weight: usize) {
    for i in 0..30 {
        lately[257 + i] = (weight / (3 * i + 3)) as u32;
        lately[SYM_DIST + i] = (i + 10) as u32;
    }
}

/// Cost of one symbol and its extra bits in the high half of a planner entry. The code length is
/// clamped to 1..=13 bits; a count above the total's estimate wraps to the high clamp.
fn symbol_price(all_log: u32, count: u32, extra: u8) -> u64 {
    (u64::from(symbol_bits(all_log, count)) + (u64::from(extra) << 8)) << 32
}

#[inline(always)]
fn symbol_bits(all_log: u32, count: u32) -> u32 {
    all_log.wrapping_sub(approx_log2(count)).clamp(256, 3_328)
}
