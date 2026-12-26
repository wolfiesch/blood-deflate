//! Huffman code construction and block emission.

use alloc::vec::Vec;

use crate::common::{
    load_u64, BitWriter, Leading, DIST_BASE, DIST_EXTRA, LENGTH_BASE, LENGTH_EXTRA, MAX_STORED,
};

/// Clipping long codes overfills the code space. Split a shorter code into two and remove one
/// at the limit, freeing one unit of space per step. Reassign longest codes to the rarest leaves.
#[cold]
fn repair_huffman_lengths(order: &[u32], limit: usize, lens: &mut [u8]) {
    let mut counts = [0usize; 16];
    for &leaf in order {
        counts[usize::from(lens[leaf as usize & 511]).min(limit)] += 1;
    }
    let target = 1 << limit;
    let mut kraft: usize = (1..=limit).map(|n| counts[n] << (limit - n)).sum();
    while kraft > target {
        let Some(bits) = (1..limit).rev().find(|&bits| counts[bits] != 0) else {
            break;
        };
        if counts[limit] == 0 {
            break;
        }
        counts[bits] -= 1;
        counts[bits + 1] += 2;
        counts[limit] -= 1;
        kraft -= 1;
    }
    if kraft == target {
        let mut leaves = order.iter();
        for bits in (1..=limit).rev() {
            for &leaf in leaves.by_ref().take(counts[bits]) {
                lens[leaf as usize & 511] = bits as u8;
            }
        }
    } else {
        let room = order.len().next_power_of_two();
        let depth = room.ilog2() as u8;
        let long = 2 * order.len() - room;
        for (i, &leaf) in order.iter().enumerate() {
            lens[leaf as usize & 511] = depth - u8::from(i >= long);
        }
    }
}

/// Stable counting pass on one byte of the frequency in `(frequency << 9) | symbol`.
fn radix_pass<const SHIFT: u32, const SLOTS: usize>(
    src: &[u32],
    dst: &mut [u32; SLOTS],
    counts: &mut [u16; 256],
    max: u32,
) {
    // Short blocks often use only the first few frequency buckets.
    let mut start = 0;
    for count in &mut counts[..=max.min(255) as usize] {
        let n = *count;
        *count = start;
        start += n;
    }
    for &leaf in src {
        let position = &mut counts[(leaf >> SHIFT) as u8 as usize];
        dst[usize::from(*position) & (SLOTS - 1)] = leaf;
        *position += 1;
    }
}

/// Two queues, both in ascending weight order. Leaves win ties, then earlier symbols/parents.
/// A consumed weight slot becomes a parent index, then a depth in the reverse pass.
fn merge_leaves<const WIDE: bool, const SLOTS: usize>(
    leaves: &mut [u32; SLOTS],
    count: usize,
    freqs: &[u32],
    limit: usize,
    lens: &mut [u8],
) {
    let mut nodes = [u64::MAX; SLOTS];
    leaves[count] = u32::MAX;
    let (mut leaf, mut node) = (0, 0);
    for parent in 0..count - 1 {
        let mut weight = 0;
        for _ in 0..2 {
            let entry = &mut leaves[leaf & (SLOTS - 1)];
            let left = if WIDE {
                if leaf == count {
                    u64::MAX
                } else {
                    u64::from(freqs[*entry as usize & 511])
                }
            } else {
                u64::from(*entry >> 9)
            };
            let right = &mut nodes[node & (SLOTS - 1)];
            if left <= *right {
                weight += left;
                *entry = (*entry & 511) | ((parent as u32) << 9);
                leaf += 1;
            } else {
                weight += *right;
                *right = parent as u64;
                node += 1;
            }
        }
        nodes[parent] = weight;
    }
    let root = count - 2;
    nodes[root] = 0;
    for i in (0..root).rev() {
        nodes[i] = nodes[nodes[i] as usize & (SLOTS - 1)] + 1;
    }
    let mut deepest = 0;
    for &entry in &leaves[..count] {
        let depth = nodes[(entry >> 9) as usize & (SLOTS - 1)] + 1;
        lens[entry as usize & 511] = depth as u8;
        deepest = deepest.max(depth);
    }
    if deepest > limit as u64 {
        repair_huffman_lengths(&leaves[..count], limit, lens);
    }
}

/// The usual path packs nine-bit symbol IDs below their weights. Above the sentinel threshold
/// the same merge reads weights from the original histogram and uses a wide sentinel instead.
/// `SLOTS` is a power of two above the alphabet size.
fn huffman_lengths_into<const SLOTS: usize>(freqs: &[u32], limit: usize, lens: &mut [u8]) {
    lens.fill(0);
    let mut packed = [0u32; SLOTS];
    let (mut max, mut total, mut count) = (0, 0u64, 0);
    // Compact in symbol order without branching on each absent symbol.
    for (s, &f) in freqs.iter().enumerate() {
        max = max.max(f);
        total += u64::from(f);
        packed[count & (SLOTS - 1)] = (f << 9) | s as u32;
        count += usize::from(f != 0);
    }
    if count <= 2 {
        // Even an unused distance alphabet gets two one-bit codes, in symbol order.
        for &entry in &packed[..count] {
            lens[entry as usize & 511] = 1;
        }
        for len in lens.iter_mut().filter(|len| **len == 0).take(2 - count) {
            *len = 1;
        }
        return;
    }
    if max >= 0x0040_0000 || total >= 0x007f_fff0 {
        packed[..count].sort_unstable_by_key(|&p| (freqs[p as usize & 511], p & 511));
        merge_leaves::<true, SLOTS>(&mut packed, count, freqs, limit, lens);
        return;
    }
    if max >= 65_536 {
        packed[..count].sort_unstable();
    } else {
        let mut sorted = [0u32; SLOTS];
        let mut low = [0u16; 256];
        for &entry in &packed[..count] {
            low[(entry >> 9) as u8 as usize] += 1;
        }
        radix_pass::<9, SLOTS>(&packed[..count], &mut sorted, &mut low, max);
        if max < 256 {
            merge_leaves::<false, SLOTS>(&mut sorted, count, freqs, limit, lens);
            return;
        }
        let mut high = [0u16; 256];
        for &entry in &sorted[..count] {
            high[(entry >> 17) as u8 as usize] += 1;
        }
        radix_pass::<17, SLOTS>(&sorted[..count], &mut packed, &mut high, max >> 8);
    }
    merge_leaves::<false, SLOTS>(&mut packed, count, freqs, limit, lens);
}

/// Canonical codes, reversed for DEFLATE's least-significant-bit-first writer.
fn canonical_codes<const N: usize>(lens: &[u8; N]) -> [u32; N] {
    // Most symbols are unused, and repeated adds to one counter wait for each other.
    let (mut counts, mut odd) = ([0u32; 16], [0u32; 16]);
    for pair in lens.chunks(2) {
        counts[usize::from(pair[0]) & 15] += 1;
        if let Some(&width) = pair.get(1) {
            odd[usize::from(width) & 15] += 1;
        }
    }
    for (count, odd) in counts.iter_mut().zip(odd) {
        *count += odd;
    }
    let mut next = [0u32; 16];
    for i in 2..16 {
        next[i] = (next[i - 1] + counts[i - 1]) << 1;
    }
    let mut codes = [0; N];
    for (code, &len) in codes.iter_mut().zip(lens) {
        if len != 0 {
            let value = &mut next[usize::from(len) & 15];
            *code = value.reverse_bits() >> (32 - len);
            *value += 1;
        }
    }
    codes
}

const CL_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];
const CL_EXTRA: [u8; 19] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 3, 7];

pub(crate) struct BlockPlan {
    lit_lens: [u8; 286],
    dist_lens: [u8; 30],
    cl_lens: [u8; 19],
    runs: [(u8, u8); 316],
    run_len: usize,
    hlit: usize,
    hdist: usize,
    hclen: usize,
}

impl BlockPlan {
    pub(crate) fn new() -> Self {
        Self {
            lit_lens: [0; 286],
            dist_lens: [0; 30],
            cl_lens: [0; 19],
            runs: [(0, 0); 316],
            run_len: 0,
            hlit: 0,
            hdist: 0,
            hclen: 0,
        }
    }

    /// Fill the dynamic block plan and return its total cost in bits.
    fn plan_block_into(&mut self, lit_freq: &[u32; 286], dist_freq: &[u32; 30]) -> u64 {
        huffman_lengths_into::<512>(lit_freq, 15, &mut self.lit_lens);
        huffman_lengths_into::<32>(dist_freq, 15, &mut self.dist_lens);
        self.hlit = self
            .lit_lens
            .iter()
            .rposition(|&l| l != 0)
            .unwrap()
            .max(256)
            + 1;
        self.hdist = self.dist_lens.iter().rposition(|&l| l != 0).unwrap() + 1;

        // Runs may cross the literal/distance boundary. Pad for a word load
        // starting at the sentinel, which stops even a run of zeroes.
        let total = self.hlit + self.hdist;
        let mut all = [0u8; 316 + 8];
        all[..self.hlit].copy_from_slice(&self.lit_lens[..self.hlit]);
        all[self.hlit..total].copy_from_slice(&self.dist_lens[..self.hdist]);
        all[total] = 255;
        let mut cl_freq = [0; 19];
        self.run_len = 0;
        let mut i = 0;
        while i < total {
            let word = load_u64(&all, i);
            let len = word as u8;
            let diff = word ^ u64::from_le_bytes([len; 8]);
            let mut run = (diff.trailing_zeros() >> 3) as usize;
            if word == 0 {
                while run < 138 {
                    let next = load_u64(&all, i + run);
                    run += (next.trailing_zeros() >> 3) as usize;
                    if next != 0 {
                        break;
                    }
                }
                run = run.min(138);
            } else {
                run = run.min(7);
            }
            let (symbol, extra) = match (len, run) {
                (0, 11..) => (18, run - 11),
                (0, 3..) => (17, run - 3),
                (_, 4..) => {
                    self.runs[self.run_len] = (len, 0);
                    self.run_len += 1;
                    cl_freq[usize::from(len)] += 1;
                    (16, run - 4)
                }
                _ => {
                    run = 1;
                    (len, 0)
                }
            };
            self.runs[self.run_len] = (symbol, extra as u8);
            self.run_len += 1;
            cl_freq[usize::from(symbol)] += 1;
            i += run;
        }
        huffman_lengths_into::<32>(&cl_freq, 7, &mut self.cl_lens);
        self.hclen = CL_ORDER
            .iter()
            .rposition(|&s| self.cl_lens[s] != 0)
            .unwrap()
            .max(3)
            + 1;

        // Price the header from the histogram rather than walking the runs again.
        let mut bits = 17 + self.hclen as u64 * 3;
        for s in 0..19 {
            bits += u64::from(cl_freq[s]) * u64::from(self.cl_lens[s] + CL_EXTRA[s]);
        }
        bits + payload_bits(lit_freq, dist_freq, &self.lit_lens, &self.dist_lens)
    }
}

fn payload_bits(
    lit_freq: &[u32; 286],
    dist_freq: &[u32; 30],
    lit_lens: &[u8; 286],
    dist_lens: &[u8; 30],
) -> u64 {
    let mut bits = 0;
    for s in 0..257 {
        bits += u64::from(lit_freq[s]) * u64::from(lit_lens[s]);
    }
    for s in 257..286 {
        bits += u64::from(lit_freq[s]) * u64::from(lit_lens[s] + LENGTH_EXTRA[s - 257]);
    }
    for d in 0..30 {
        bits += u64::from(dist_freq[d]) * u64::from(dist_lens[d] + DIST_EXTRA[d]);
    }
    bits
}

const fn fixed_code(s: u32) -> (u32, u8) {
    let (code, len) = match s {
        0..=143 => (0x30 + s, 8),
        144..=255 => (0x190 + s - 144, 9),
        256..=279 => (s - 256, 7),
        _ => (0xc0 + s - 280, 8),
    };
    (code.reverse_bits() >> (32 - len), len)
}

/// Fixed-Huffman literal codes, `(reversed code << 4) | length`.
pub(crate) static FIXED_LITERALS: [u32; 256] = {
    let mut table = [0; 256];
    let mut s = 0;
    while s < 256 {
        let (code, len) = fixed_code(s as u32);
        table[s] = (code << 4) | len as u32;
        s += 1;
    }
    table
};

const FIXED_LENS: [u8; 286] = {
    let mut lens = [0; 286];
    let mut s = 0;
    while s < 286 {
        lens[s] = fixed_code(s as u32).1;
        s += 1;
    }
    lens
};

fn fixed_bits(lit_freq: &[u32; 286], dist_freq: &[u32; 30]) -> u64 {
    3 + payload_bits(lit_freq, dist_freq, &FIXED_LENS, &[5; 30])
}

/// Low nine token bits select a literal or a length including its extra bits. The high nine
/// select a second literal or the operation that combines a distance code and its extra bits.
struct Spelling {
    first_val: [u64; 512],
    first_len: [u8; 512],
    mul: [u32; 512],
    less: [u32; 512],
    sec_len: [u64; 512],
}

impl Spelling {
    const fn new(
        lit_codes: &[u32; 286],
        lit_lens: &[u8; 286],
        dist_codes: &[u32; 30],
        dist_lens: &[u8; 30],
    ) -> Self {
        let mut sp = Self {
            first_val: [0; 512],
            first_len: [0; 512],
            mul: [0; 512],
            less: [0; 512],
            sec_len: [0; 512],
        };
        let mut s = 0;
        while s < 256 {
            sp.first_val[s] = lit_codes[s] as u64;
            sp.first_len[s] = lit_lens[s];
            sp.less[256 + s] = lit_codes[s].wrapping_neg();
            sp.sec_len[256 + s] = lit_lens[s] as u64;
            s += 1;
        }
        let (mut li, mut len) = (0, 3);
        while li < 29 {
            let width = lit_lens[257 + li];
            let end = if li < 28 { LENGTH_BASE[li + 1] } else { 259 };
            while len < end {
                if width != 0 {
                    let extra = (len - LENGTH_BASE[li]) as u32;
                    sp.first_val[253 + len] = (lit_codes[257 + li] | (extra << width)) as u64;
                    sp.first_len[253 + len] = width + LENGTH_EXTRA[li];
                }
                len += 1;
            }
            li += 1;
        }
        let mut d = 0;
        while d < 30 {
            let width = dist_lens[d];
            if width != 0 {
                // Subtract the symbol field as well as the distance base, modulo 2^32. The
                // resulting code plus extra bits fits in 28 bits. Bit 23 may be either 0 or 1.
                let mul = 1u32 << width;
                let base = (DIST_BASE[d] - 1) as u32 + ((d as u32 + 1) << 15);
                let less = base.wrapping_mul(mul).wrapping_sub(dist_codes[d]);
                let i = (d + 1) * 2;
                sp.mul[i] = mul;
                sp.mul[i + 1] = mul;
                sp.less[i] = less;
                sp.less[i + 1] = less;
                sp.sec_len[i] = (width + DIST_EXTRA[d]) as u64;
                sp.sec_len[i + 1] = sp.sec_len[i];
            }
            d += 1;
        }
        sp
    }

    #[inline(always)]
    fn spell(&self, token: u32) -> (u64, u64) {
        let lo = token as usize & 511;
        let hi = (token >> 23) as usize;
        let second = (token >> 9)
            .wrapping_mul(self.mul[hi])
            .wrapping_sub(self.less[hi]);
        let bits = u64::from(self.first_len[lo]);
        (
            self.first_val[lo] | (u64::from(second) << bits),
            bits + self.sec_len[hi],
        )
    }
}

static FIXED_SPELLING: Spelling = {
    let mut lit = [0; 286];
    let mut s = 0;
    while s < 286 {
        lit[s] = fixed_code(s as u32).0;
        s += 1;
    }
    let mut dist = [0; 30];
    let mut d = 0;
    while d < 30 {
        dist[d] = (d as u32).reverse_bits() >> 27;
        d += 1;
    }
    Spelling::new(&lit, &FIXED_LENS, &dist, &[5; 30])
};

/// Every store overlaps the next one: only whole bytes advance the cursor. The final eight
/// bytes of the destination give the last store room even when there are no whole bytes left.
struct PackedWriter<'a> {
    dst: &'a mut [u8],
    at: usize,
    acc: u64,
    nb: u64,
}

impl PackedWriter<'_> {
    #[inline(always)]
    fn spill(&mut self) {
        self.dst[self.at..self.at + 8].copy_from_slice(&self.acc.to_le_bytes());
        self.at += (self.nb >> 3) as usize;
        self.acc >>= self.nb & 56;
        self.nb &= 7;
    }

    fn emit_tokens_packed(&mut self, mut tokens: &[u32], sp: &Spelling, eob: u32, eob_len: u8) {
        while let Some(&[a, b]) = tokens.leading::<2>() {
            let (first, n) = sp.spell(a);
            self.acc |= first << self.nb;
            self.nb += n;
            let (second, m) = sp.spell(b);
            // A single match takes at most 48 bits. If the pair won't fit, retry the second
            // one with the next token after flushing the first.
            if self.nb + m <= 63 {
                self.acc |= second << self.nb;
                self.nb += m;
                tokens = &tokens[2..];
            } else {
                tokens = &tokens[1..];
            }
            self.spill();
        }
        if let Some(&last) = tokens.first() {
            let (value, n) = sp.spell(last);
            self.acc |= value << self.nb;
            self.nb += n;
            self.spill();
        }
        self.acc |= u64::from(eob) << self.nb;
        self.nb += u64::from(eob_len);
        self.spill();
    }

    fn emit_fixed_packed(&mut self, last: bool, tokens: &[u32]) {
        self.acc |= (u64::from(last) | 2) << self.nb;
        self.nb += 3;
        self.spill();
        self.emit_tokens_packed(tokens, &FIXED_SPELLING, 0, 7);
    }

    fn emit_dynamic_packed(&mut self, last: bool, tokens: &[u32], plan: &BlockPlan) {
        let cl_codes = canonical_codes(&plan.cl_lens);
        let header = u64::from(last)
            | 4
            | ((plan.hlit - 257) as u64) << 3
            | ((plan.hdist - 1) as u64) << 8
            | ((plan.hclen - 4) as u64) << 13;
        self.acc |= header << self.nb;
        self.nb += 17;
        for &s in &CL_ORDER[..plan.hclen] {
            self.acc |= u64::from(plan.cl_lens[s]) << self.nb;
            self.nb += 3;
            if self.nb >= 48 {
                self.spill();
            }
        }
        for &(symbol, extra) in &plan.runs[..plan.run_len] {
            let s = usize::from(symbol);
            let width = plan.cl_lens[s];
            let value = cl_codes[s] | (u32::from(extra) << width);
            self.acc |= u64::from(value) << self.nb;
            self.nb += u64::from(width + CL_EXTRA[s]);
            if self.nb >= 48 {
                self.spill();
            }
        }
        self.spill();
        let lit_codes = canonical_codes(&plan.lit_lens);
        let dist_codes = canonical_codes(&plan.dist_lens);
        let sp = Spelling::new(&lit_codes, &plan.lit_lens, &dist_codes, &plan.dist_lens);
        self.emit_tokens_packed(tokens, &sp, lit_codes[256], plan.lit_lens[256]);
    }
}

fn stored_bits_multi(w: &BitWriter, len: usize) -> u64 {
    let padding = (8 - ((w.nb + 3) & 7)) & 7;
    let subsequent = len.saturating_sub(1) / MAX_STORED;
    3 + padding + 32 + len as u64 * 8 + subsequent as u64 * 40
}

/// Emits `input[start..end]` as stored blocks of at most 65,535 bytes, or one empty block.
pub(crate) fn emit_stored_multi(
    w: &mut BitWriter,
    out: &mut Vec<u8>,
    input: &[u8],
    start: usize,
    end: usize,
    last: bool,
) {
    let mut at = start;
    loop {
        let next = end.min(at + MAX_STORED);
        w.put(out, u64::from(last && !w.more && next == end), 3);
        w.flush(out);
        let len = (next - at) as u16;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(&input[at..next]);
        at = next;
        if at == end {
            return;
        }
    }
}

/// Emits whichever of dynamic, fixed or stored encoding takes the fewest bits, in that tie order.
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_block_choice(
    w: &mut BitWriter,
    out: &mut Vec<u8>,
    input: &[u8],
    start: usize,
    end: usize,
    last: bool,
    tokens: &[u32],
    lit_freq: &[u32; 286],
    dist_freq: &[u32; 30],
    plan: &mut BlockPlan,
) {
    let fixed = fixed_bits(lit_freq, dist_freq);
    let stored = stored_bits_multi(w, end - start);
    // With at most seven tokens the distance tree has at most seven leaves,
    // so a width of 1 or 2 forces at least 16 CL_ORDER entries. The length
    // runs cover at least 258 symbols at best 138 per 8 bits (15 bits rounded
    // up). Each token and the end marker cost at least one more bit.
    let dynamic = if tokens.len() <= 7 && fixed < 17 + 16 * 3 + 15 + tokens.len() as u64 + 1 {
        u64::MAX
    } else {
        plan.plan_block_into(lit_freq, dist_freq)
    };
    let bits = dynamic.min(fixed);
    if stored < bits {
        emit_stored_multi(w, out, input, start, end, last);
        return;
    }
    let base = out.len();
    let whole = ((w.nb + bits) >> 3) as usize;
    out.resize(base + whole + 8, 0);
    let mut packed = PackedWriter {
        dst: &mut out[base..],
        at: 0,
        acc: w.acc,
        nb: w.nb,
    };
    let last = last && !w.more;
    if dynamic <= fixed {
        packed.emit_dynamic_packed(last, tokens, plan);
    } else {
        packed.emit_fixed_packed(last, tokens);
    }
    debug_assert_eq!(packed.at, whole);
    debug_assert_eq!(packed.nb, (w.nb + bits) & 7);
    w.acc = packed.acc;
    w.nb = packed.nb;
    out.truncate(base + whole);
}
