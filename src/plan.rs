//! Levels 6 to 9: a backward price-based planner over 4 KiB parts.
//!
//! The parser follows Zstandard, as modified in Blood's `encode/dp.blood`.

use alloc::vec::Vec;
use core::ops::Range;

use crate::common::{
    back_dist_index, extend_match, is_all_byte, load_u64, match8, BitWriter, Leading, ENC_STRETCH,
    LEN_SYM, LINK_PART, MAX_MATCH, MAX_STORED, SYM_DIST, SYM_STRIDE, WINDOW,
};
use crate::huff::emit_stored_multi;
use crate::links::{links_depth, Links};
use crate::tokens::{Counts, TokStream};
use crate::{sized, Scratch};

/// Place of the current part in the planner's window: history, then 16 sentinel bytes.
pub(crate) const PLAN_HERE: usize = WINDOW + 16;
pub(crate) const PLAN_WINDOW: usize = LINK_PART + 65_536 + 24;
/// Offsets into the planner table. Entries pack `(cost << 32) | step`.
pub(crate) const PLAN_LENGTHS: usize = 258;
pub(crate) const PLAN_DOWN: usize = PLAN_LENGTHS + 520;
pub(crate) const PLAN_CLASSES: usize = PLAN_DOWN + 264;
pub(crate) const PLAN_PRICES: usize = PLAN_CLASSES + 256;
pub(crate) const PLAN_COSTS: usize = PLAN_PRICES + 2;
pub(crate) const PLAN_TABLE: usize = PLAN_COSTS + LINK_PART + 520;
pub(crate) const PLAN_NEVER: u64 = 1 << 60;
const HIGH: u64 = 0xffff_ffff_0000_0000;
const SENTINEL: u8 = 0xf7;
/// Positions laid out at a time, a power of two.
const LAY_OUT: usize = 64;

type Window = [u8; PLAN_WINDOW];
type Table = [u64; PLAN_TABLE];
type Row = [u32; LINK_PART];
type Leads<'a> = (&'a mut Row, &'a mut Row);
/// The table up to `PLAN_PRICES`, then two padding entries and the costs.
type Prices = [u64; PLAN_PRICES];
type Costs = [u64; PLAN_TABLE - PLAN_PRICES];
type Steps = [u32; LINK_PART];

struct Effort {
    // Long and short hash widths in bytes, selected by the current literal price.
    dear: [u32; 2],
    cheap: [u32; 2],
    depth: usize,
    cover: usize,
    apart: usize,
    max_marks: usize,
}

impl Effort {
    fn new(level: u8) -> Self {
        let (dear, cheap, depth, cover) = match level {
            7 => ([3, 0], [5, 0], 0, 8),
            8 => ([3, 0], [5, 0], 4, 16),
            9 => ([5, 3], [6, 4], 4, 16),
            _ => ([4, 3], [6, 4], 8, 32),
        };
        let (apart, max_marks) = if level == 10 { (512, 132) } else { (1_024, 68) };
        Self {
            dear,
            cheap,
            depth,
            cover,
            apart,
            max_marks,
        }
    }
}

pub(crate) fn deflate(
    w: &mut BitWriter,
    out: &mut Vec<u8>,
    data: &[u8],
    level: u8,
    scratch: &mut Scratch,
) {
    let n = data.len();
    let effort = Effort::new(level);
    let (long, size) = Links::new(n, 0, scratch.blood);
    let mut chains = [long, Links::new(n, size, scratch.blood).0];
    let chains = &mut chains[..if level < 9 { 1 } else { 2 }];
    let need = size * chains.len();
    let reuse = scratch.links.len() >= need;
    let links = sized(&mut scratch.links, need);
    if reuse {
        for chain in chains.iter() {
            links[chain.head_off..chain.earlier_off].fill(0);
        }
    }
    let cap = if n <= LINK_PART {
        n + 16
    } else {
        n.min(61 * ENC_STRETCH) + 2 * ENC_STRETCH
    };
    let marks = (n / effort.apart + 4).min(effort.max_marks);
    let rows = cap + chains.len() * 2 * LINK_PART;
    let slab = sized(&mut scratch.slab, rows + marks * SYM_STRIDE);
    slab[rows..rows + SYM_STRIDE].fill(0);
    let mut output = Output {
        data,
        w,
        out,
        slab,
        stream: TokStream::new(scratch.prefix, 0, cap, rows, effort.apart, marks),
    };
    let mut counts = Counts::new(data);
    // price() sets the impossible lengths. The backward pass writes each
    // reachable cost before use, so the rest needs no sentinel fill.
    let table = sized(&mut scratch.table, PLAN_TABLE)
        .leading_mut::<PLAN_TABLE>()
        .unwrap();
    let steps = sized(&mut scratch.steps, LINK_PART)
        .leading_mut::<LINK_PART>()
        .unwrap();
    scratch.window.resize(PLAN_WINDOW, SENTINEL);
    let copy = scratch.window.leading_mut::<PLAN_WINDOW>().unwrap();
    // A panic can leave any part of the copy overwritten. Narrow this only on normal exit.
    let mut dirty = core::mem::replace(&mut scratch.window_dirty, 0..PLAN_WINDOW);
    if dirty.is_empty() {
        dirty = PLAN_HERE..PLAN_HERE;
    }

    let (mut from, mut at, mut incompressible) = (scratch.prefix, scratch.prefix, 0usize);
    let mut dear = true;
    while from < n {
        let left = n - from;
        if left <= 8 {
            if at < n {
                output.reserve(at, n - at);
                output.stream.literals(output.slab, &data[at..]);
            }
            break;
        }
        // A dictionary can end partway through a link row. Finish that row
        // before using paths that advance in whole rows.
        let row_left = LINK_PART - (from & (LINK_PART - 1));
        let run = if row_left == LINK_PART {
            uniform_run(data, from)
        } else {
            None
        };
        if run.is_none()
            && incompressible >= 8
            && from >= PLAN_HERE
            && at == from
            && left >= LINK_PART
            && high_entropy(&data[from..], 1_660)
        {
            let end = stored_end(data, from);
            if end > from {
                output.store(from, end);
                if end == n {
                    scratch.window_dirty = dirty;
                    return; // The stored run already wrote the final block.
                }
                for chain in chains.iter_mut() {
                    chain.next = end - WINDOW;
                }
            }
            from = end;
            at = end;
            incompressible = 0;
            continue;
        }

        let was_dear = dear;
        if from % (4 * LINK_PART) == 2 * LINK_PART {
            let reset = from % (64 * LINK_PART) == 2 * LINK_PART && counts.doubt();
            dear = reset || counts.are_dear(was_dear);
        }
        let keys = if dear { effort.dear } else { effort.cheap };
        if let Some(end) = run {
            let to = end.min(n - 8);
            for (chain, key) in chains.iter_mut().zip(keys) {
                if from == 0 {
                    links[chain.earlier_off] = 0;
                }
                chain.add(links, data, to - 16, to, key);
            }
            output.repeat(at, end, data[from]);
            from = end;
            at = end;
            incompressible = 0;
        } else {
            let len = left.min(row_left);
            let end = from + len;
            let to = end.min(n - 8);
            for (chain, key) in chains.iter_mut().zip(keys) {
                let start = if dear == was_dear {
                    chain.next
                } else {
                    from.saturating_sub(WINDOW)
                };
                chain.add(links, data, start, to, key);
                if to < end {
                    let base = chain.earlier_off + (from & chain.mask);
                    links[base + (to - from)..base + len].fill(0);
                }
            }
            let (win, direct) = window(data, from, copy, &mut dirty);
            let row = |chain: &Links| {
                chain.earlier(links)[from & chain.mask..]
                    .leading::<LINK_PART>()
                    .unwrap()
            };
            let planned = len < LINK_PART || has_matches(win, from, row(chains.last().unwrap()));
            if planned {
                let leads = &mut output.slab[cap..rows];
                let long_row = row(&chains[0]);
                let short_row = row(chains.last().unwrap());
                counts.price(table);
                let earlier = &long.earlier(links)[..=long.mask];
                let search = Search {
                    win,
                    from,
                    earlier,
                    depth: links_depth(earlier, long.mask, from, end, effort.depth),
                    cover: effort.cover,
                };
                match level {
                    7 | 8 => search.run::<8, 1>(len, [long_row], leads, table, steps),
                    9 => search.run::<8, 2>(len, [long_row, short_row], leads, table, steps),
                    _ => search.run::<4, 2>(len, [long_row, short_row], leads, table, steps),
                }
            }
            at = output.part(from, at, end, planned.then_some(&*steps), direct);
            incompressible = if planned { 0 } else { incompressible + 1 };
            from = end;
        }
        if from < n {
            counts.learn(&output.stream.seen);
        }
    }
    output
        .stream
        .finish(output.slab, output.w, output.out, data);
    scratch.window_dirty = dirty;
}

/// Borrow the input directly in the interior; near the edges copy only actual input bytes.
fn window<'a>(
    data: &'a [u8],
    from: usize,
    copy: &'a mut Window,
    dirty: &mut Range<usize>,
) -> (&'a Window, bool) {
    if from >= PLAN_HERE {
        if let Some(win) = data[from - PLAN_HERE..].leading() {
            return (win, true);
        }
    }
    let before = from.min(PLAN_HERE);
    let after = (data.len() - from).min(LINK_PART + 512);
    let new = PLAN_HERE - before..PLAN_HERE + after;
    if dirty.start < new.start {
        copy[dirty.start..new.start].fill(SENTINEL);
    }
    if new.end < dirty.end {
        copy[new.end..dirty.end].fill(SENTINEL);
    }
    copy[new.clone()].copy_from_slice(&data[from - before..from + after]);
    *dirty = new;
    (copy, false)
}

#[inline(always)]
fn load_u32(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(data[at..at + 4].try_into().unwrap())
}

#[inline(always)]
fn previous_back(pos: u16, prev: u16) -> usize {
    // Distances beyond the 32 KiB window have the sign bit set.
    let back = pos.wrapping_sub(1).wrapping_sub(prev) as i16;
    back.max(0) as usize
}

/// Skip layout and planning unless at least four sampled links match three bytes.
fn has_matches(win: &Window, from: usize, row: &[u16; LINK_PART]) -> bool {
    let mut count = 0;
    for i in (0..LINK_PART).step_by(15) {
        let at = PLAN_HERE + i;
        let prev = at - 1 - previous_back((from + i) as u16, row[i]);
        if (load_u32(win, at) ^ load_u32(win, prev)) & 0xff_ffff == 0 {
            count += 1;
            if count > 3 {
                return true;
            }
        }
    }
    false
}

/// Keep the two addresses needed for backward and forward comparison eight bytes apart.
/// The exponent and top mantissa bit give the distance symbol without a table gather.
fn lay_out(from: usize, first: usize, row: &[u16; LINK_PART], (places, tags): &mut Leads) {
    // All three rows span the whole part. Lay out a full group even at a partial
    // boundary so the loop vectorizes without a scalar tail.
    let places = &mut places[first..first + LAY_OUT];
    let tags = &mut tags[first..first + LAY_OUT];
    let row = &row[first..first + LAY_OUT];
    let here = (from + first) as u16;
    let start = (PLAN_HERE - 9 + first) as u32;
    for i in 0..LAY_OUT {
        let back = previous_back(here.wrapping_add(i as u16), row[i]) as u32;
        let bits = ((back * 2 + 1) as f32).to_bits();
        let class = (bits >> 22).max(256) - 255;
        places[i] = start + i as u32 - back;
        tags[i] = (back << 9) | (class << 24);
    }
}

/// Each array the inner loop reads, at its own address, so the loop needs no offsets.
struct Views<'a> {
    here: &'a [u8; LINK_PART + 8],
    before: &'a [u8; LINK_PART + 8],
    /// The window from its start, and from eight bytes in.
    behind: &'a [u8; 65_536 + 8],
    ahead: &'a [u8; 65_536 + 8],
    prices: &'a Prices,
    literals: &'a [u64; 256],
    /// From two entries before length zero.
    lengths: &'a [u64; 522],
    classes: &'a [u64; 256],
}

struct Search<'a> {
    win: &'a Window,
    from: usize,
    earlier: &'a [u16],
    depth: usize,
    cover: usize,
}

impl Search<'_> {
    /// One chain for levels 7/8; two for 9/10. Level 10 extends after four bytes, not eight.
    fn run<const LONG: usize, const CHAINS: usize>(
        &self,
        len: usize,
        rows: [&[u16; LINK_PART]; CHAINS],
        leads: &mut [u32],
        table: &mut Table,
        steps: &mut Steps,
    ) {
        let mut parts = leads.chunks_exact_mut(LINK_PART);
        let mut part = || parts.next().unwrap().try_into().unwrap();
        let leads: [Leads; CHAINS] = core::array::from_fn(|_| (part(), part()));
        table[PLAN_COSTS + len..=PLAN_COSTS + len + MAX_MATCH].fill(0);
        let (prices, costs) = table.split_leading_mut::<PLAN_PRICES>().unwrap();
        let views = Views {
            here: self.win[PLAN_HERE..].leading().unwrap(),
            before: self.win[PLAN_HERE - 8..].leading().unwrap(),
            behind: self.win.leading().unwrap(),
            ahead: self.win[8..].leading().unwrap(),
            prices,
            literals: prices.leading().unwrap(),
            lengths: prices[PLAN_LENGTHS - 2..].leading().unwrap(),
            classes: prices[PLAN_CLASSES..].leading().unwrap(),
        };
        self.plan::<LONG, CHAINS>(len, rows, leads, &views, costs.try_into().unwrap(), steps);
    }

    /// Kept out of line so that its many pointers stay in registers.
    #[inline(never)]
    fn plan<const LONG: usize, const CHAINS: usize>(
        &self,
        len: usize,
        rows: [&[u16; LINK_PART]; CHAINS],
        mut leads: [Leads; CHAINS],
        views: &Views,
        costs: &mut Costs,
        steps: &mut Steps,
    ) {
        let &Views {
            here,
            before,
            behind: win,
            ahead: win_ahead,
            prices,
            literals,
            lengths,
            classes,
        } = views;
        let mut held = 0u32;
        let (mut price, mut rest) = (0, 0);
        let mut cursor = len;
        // Long matches skip most of a repetitive part, so lay out only what the search reaches.
        let mut laid = len;
        while cursor > 0 {
            if cursor <= laid {
                laid = (cursor - 1) & !(LAY_OUT - 1);
                for (row, lead) in rows.iter().zip(&mut leads) {
                    lay_out(self.from, laid, row, lead);
                }
            }
            while cursor > laid {
                let i = (cursor - 1) & (LINK_PART - 1);
                let at = PLAN_HERE + i;
                let bytes = load_u64(here, i);
                let place = leads[0].0[i] as u16 as usize;
                let ahead = if LONG == 4 {
                    (load_u32(win_ahead, place) ^ bytes as u32).trailing_zeros()
                } else {
                    (load_u64(win_ahead, place) ^ bytes).trailing_zeros()
                };
                let behind = (load_u64(win, place) ^ load_u64(before, i)).leading_zeros();
                // Compare in bits, including partial bytes for tie-breaking. Moving back one
                // byte shifts eight bits from the backward span to the forward span.
                let found = (ahead << 20) | behind;
                let own = priced(leads[0].1[i], classes);
                held = if held & 0xffff8 != 0 {
                    held + ((8 << 20) - 8)
                } else {
                    0
                };
                if held < found {
                    price = own;
                    held = found;
                }
                let mut ml = (held >> 23) as usize;
                if ml == LONG {
                    let (back, ahead, behind) =
                        self.longest(i, (price >> 9) as usize & 0x7fff, LONG);
                    let ahead = ahead & 511;
                    let behind = behind.min(i);
                    let tag = (back << 9) | ((back_dist_index(back) + 1) << 24);
                    price = priced(tag as u32, classes);
                    if behind > self.cover || ahead + behind > MAX_MATCH {
                        cursor = (i - behind) & (LINK_PART - 1);
                        cover(cursor, i, i + ahead, price, prices, &mut costs[2..], steps);
                        held = 0;
                        rest = costs[2 + cursor];
                        continue;
                    }
                    held = ((ahead as u32) << 23) | ((behind as u32) << 3);
                    ml = ahead;
                }
                let mut best = match_cost::<CHAINS>(costs, lengths, i, ml) + price;
                if CHAINS == 2 {
                    let place = leads[1].0[i] as u16 as usize + 8;
                    let short = match8(self.win, at, place);
                    let cost =
                        match_cost::<1>(costs, lengths, i, short) + priced(leads[1].1[i], classes);
                    best = best.min(cost);
                }
                best = best.min(rest + literals[usize::from(bytes as u8)]);
                rest = best & HIGH;
                costs[2 + i] = rest;
                steps[i] = best as u32;
                cursor = i;
            }
        }
    }

    /// Extend the incumbent, then walk older links only while their distances increase.
    /// The four-byte tail filter includes the byte that would improve the current length.
    ///
    /// Inlined because a call here would take registers from the inner loop.
    #[inline(always)]
    fn longest(&self, i: usize, mut best: usize, start: usize) -> (usize, usize, usize) {
        let at = PLAN_HERE + i;
        let mut len = extend_match(self.win, at, at - 1 - best, start, MAX_MATCH);
        if self.depth != 0 && len < MAX_MATCH {
            (best, len) = match self.earlier.len() {
                4_096 => self.walk::<4_096>(i, best, len),
                16_384 => self.walk::<16_384>(i, best, len),
                32_768 => self.walk::<32_768>(i, best, len),
                _ => self.walk::<65_536>(i, best, len),
            };
        }
        let mut behind = matching_before(self.win, at, best + 1, i);
        if behind >= 260 && best >= 32 {
            behind = trim_periodic(self.win, i, best, behind);
        }
        (best, len, behind)
    }

    fn walk<const N: usize>(&self, i: usize, mut best: usize, mut len: usize) -> (usize, usize) {
        let earlier = self.earlier.leading::<N>().unwrap();
        let at = PLAN_HERE + i;
        let here = (self.from + i) as u16;
        let mut place = here;
        let mut nearest = 0;
        let mut tail = load_u32(self.win, (at + len - 3) & 0xffff);
        for _ in 0..self.depth {
            place = earlier[usize::from(place) & (N - 1)];
            let back = usize::from(here.wrapping_sub(1).wrapping_sub(place));
            if back < nearest || back >= WINDOW {
                break;
            }
            nearest = back + 1;
            if tail == load_u32(self.win, (at + len - 4 - back) & 0xffff) {
                let found = extend_match(self.win, at, at - 1 - back, 0, MAX_MATCH);
                if found > len {
                    best = back;
                    len = found;
                    if len == MAX_MATCH {
                        break;
                    }
                    tail = load_u32(self.win, (at + len - 3) & 0xffff);
                }
            }
        }
        (best, len)
    }
}

#[inline(always)]
fn matching_before(win: &Window, at: usize, dist: usize, max: usize) -> usize {
    let mut back = 0;
    while back < max {
        // Most spans end within a few words. Compare longer ones four words at a time.
        while back >= 32 && back + 32 <= max {
            let pos = at - back - 32;
            let here: &[u8; 32] = win[pos & 0xffff..].leading().unwrap();
            let there: &[u8; 32] = win[(pos - dist) & 0xffff..].leading().unwrap();
            if here != there {
                break;
            }
            back += 32;
        }
        if back == max {
            break;
        }
        let pos = at - back - 8;
        let diff = load_u64(win, pos & 0xffff) ^ load_u64(win, (pos - dist) & 0xffff);
        if diff != 0 {
            back += (diff.leading_zeros() >> 3) as usize;
            break;
        }
        back += 8;
    }
    back.min(max)
}

/// Prefer the nearby repeat, leaving 257 bytes so the distant match can still reach
/// length 258 (which costs no extra length bits) across the end of the repeat.
#[cold]
fn trim_periodic(win: &Window, i: usize, best: usize, behind: usize) -> usize {
    let first = i - behind;
    let need: usize = if best >= 512 { 256 } else { 384 };
    for k in (first + 16..=i - 8).rev().step_by(64) {
        let at = PLAN_HERE + k;
        let word = load_u64(win, at);
        let Some(dist) = [1, 2, 4, 3, 6, 8, 5, 7]
            .into_iter()
            .find(|&d| load_u64(win, at - d) == word)
        else {
            continue;
        };
        if load_u64(win, at - 8) != load_u64(win, at - 8 - dist) {
            continue;
        }
        let ahead = extend_match(win, at, at - dist, 8, i - k);
        let max = (k - first - dist).min(need.saturating_sub(ahead));
        let back = matching_before(win, at, dist, max);
        if back + ahead >= need && k + ahead > first + MAX_MATCH - 1 {
            return i - (k + ahead - (MAX_MATCH - 1));
        }
    }
    behind
}

#[inline(always)]
fn priced(tag: u32, classes: &[u64; 256]) -> u64 {
    classes[(tag >> 24) as usize] + u64::from(tag)
}

/// Try shortening by one, or by two on the long link in the dual-link parser. Impossible
/// lengths have PLAN_NEVER prices, including two padding entries before length zero.
#[inline(always)]
fn match_cost<const CHAINS: usize>(
    costs: &Costs,
    lengths: &[u64; 522],
    i: usize,
    len: usize,
) -> u64 {
    // Both arrays start two entries early.
    let cost = i + len;
    let best = (costs[cost + 2] + lengths[len + 2]).min(costs[cost + 1] + lengths[len + 1]);
    if CHAINS == 2 {
        best.min(costs[cost] + lengths[len])
    } else {
        best
    }
}

/// Fill the suffix with matches ending at `end`, then extend backward in full-length steps.
/// No match from before `first` reaches past `first + MAX_MATCH`, so later costs stay unset.
///
/// Rare next to the inner loop, so its call should not cost the loop registers.
#[cold]
#[inline(never)]
fn cover(
    first: usize,
    last: usize,
    end: usize,
    price: u64,
    prices: &Prices,
    costs: &mut [u64],
    steps: &mut Steps,
) {
    let whole = first.max(end.saturating_sub(MAX_MATCH));
    let rest = costs[end] + price;
    let step = prices[PLAN_DOWN] + price;
    let down = &prices[PLAN_DOWN + (MAX_MATCH + whole - end)..];
    let near = costs[whole..=last].iter_mut().zip(&mut steps[whole..=last]);
    for ((cost, step), &length) in near.zip(down) {
        let best = length + rest;
        *cost = best & HIGH;
        *step = best as u32;
    }
    if first == whole {
        return;
    }
    steps[first..whole].fill(step as u32);
    let mut repeat = |to: Range<usize>, from: usize, times: usize| {
        let (costs, rest) = costs.split_at_mut(from);
        for (cost, &rest) in costs[to].iter_mut().zip(&*rest) {
            *cost = rest + (step & HIGH) * times as u64;
        }
    };
    let (times, odd) = ((whole - first) / MAX_MATCH, (whole - first) % MAX_MATCH);
    repeat(first..first + odd, whole - odd + MAX_MATCH, times + 1);
    if times > 0 {
        repeat(first + odd..first + MAX_MATCH, whole, times);
    }
}

struct Output<'a> {
    data: &'a [u8],
    w: &'a mut BitWriter,
    out: &'a mut Vec<u8>,
    slab: &'a mut [u32],
    stream: TokStream,
}

impl Output<'_> {
    fn reserve(&mut self, at: usize, room: usize) {
        self.stream
            .reserve(self.slab, self.w, self.out, self.data, at, room);
    }

    fn part(
        &mut self,
        from: usize,
        mut at: usize,
        end: usize,
        steps: Option<&Steps>,
        direct: bool,
    ) -> usize {
        while at < end {
            let stop = end.min(at + ENC_STRETCH);
            self.reserve(at, stop - at);
            if let Some(steps) = steps {
                at = if direct {
                    self.hurry::<false>(from, at, stop, steps)
                } else {
                    self.hurry::<true>(from, at, stop, steps)
                };
                if at < stop {
                    at = self.follow(from, at, stop, steps);
                }
            } else {
                self.stream.literals(self.slab, &self.data[at..stop]);
                at = stop;
            }
        }
        at
    }

    /// Steps already contain complete tokens. Route literal distance counts to padding slot
    /// 319 so updating the two histograms doesn't branch on the token kind.
    #[inline(always)]
    fn hurry<const EDGE: bool>(
        &mut self,
        from: usize,
        at: usize,
        stop: usize,
        steps: &Steps,
    ) -> usize {
        let mut cur = at - from;
        let end = stop - from;
        let seen = &mut self.stream.seen;
        let pad = seen[319];
        // Even for a partial last stretch, the layout scratch follows the token area.
        let tokens = self.slab[self.stream.count..]
            .leading_mut::<ENC_STRETCH>()
            .unwrap();
        let mut count = 0;
        // The next load waits for this step's length, so one check both ends the loop and
        // bounds the index instead of masking it.
        let steps = &steps[..end];
        while let Some(&step) = steps.get(cur) {
            let byte = step as u8 as usize;
            let len = byte + 3;
            let is_match = step & 256 != 0;
            if EDGE && is_match {
                let dist = ((step >> 9) as usize & 0x7fff) + 1;
                if dist > from + cur || len > self.data.len() - (from + cur) {
                    break;
                }
            }
            tokens[count & (ENC_STRETCH - 1)] = step;
            // The low byte always gives an in-range length, even for a literal.
            // Load unconditionally so both the symbol and advance can use selects.
            let length_sym = 257 + (usize::from(LEN_SYM[len]) & 31);
            let sym = if is_match { length_sym } else { byte };
            let dsym = SYM_DIST + ((step >> 24).wrapping_sub(1) as usize & 31);
            seen[sym] = seen[sym].wrapping_add(1);
            seen[dsym] = seen[dsym].wrapping_add(1);
            count += 1;
            cur += if is_match { len } else { 1 };
        }
        self.stream.count += count;
        seen[319] = pad;
        from + cur
    }

    /// A sentinel participated in a match. Recheck the remaining steps against actual bytes.
    #[cold]
    fn follow(&mut self, from: usize, mut at: usize, stop: usize, steps: &Steps) -> usize {
        while at < stop {
            let step = steps[at - from];
            if step & 256 != 0 {
                let dist = ((step >> 9) as usize & 0x7fff) + 1;
                if dist <= at {
                    let max = (step as u8 as usize + 3).min(self.data.len() - at);
                    let len = extend_match(self.data, at, at - dist, 0, max);
                    if len >= 3 {
                        self.stream.push_match(self.slab, dist, len);
                        at += len;
                        continue;
                    }
                }
            }
            self.stream.literal(self.slab, self.data[at]);
            at += 1;
        }
        at
    }

    #[cold]
    fn repeat(&mut self, mut at: usize, end: usize, byte: u8) {
        if at == 0 || self.data[at - 1] != byte {
            self.reserve(at, 2);
            self.stream.literal(self.slab, byte);
            at += 1;
        }
        while at + 3 <= end {
            let batch = (end - at).min(16 * LINK_PART);
            self.reserve(at, batch / MAX_MATCH + 4);
            let stop = at + batch;
            while at + 3 <= stop {
                let len = (end - at).min(MAX_MATCH);
                self.stream.push_match(self.slab, 1, len);
                at += len;
            }
        }
        if at < end {
            self.reserve(at, end - at);
            self.stream.literals(self.slab, &self.data[at..end]);
        }
    }

    #[cold]
    fn store(&mut self, from: usize, end: usize) {
        let stream = &mut self.stream;
        if stream.apart < stream.cap && stream.mark_count > 1 {
            stream.write_front(self.slab, self.w, self.out, self.data, from);
        }
        stream.write_all(self.slab, self.w, self.out, self.data, from, false);
        let span = end - from;
        self.out.reserve(span + (span / MAX_STORED + 1) * 5 + 1);
        emit_stored_multi(
            self.w,
            self.out,
            self.data,
            from,
            end,
            end == self.data.len(),
        );
        stream.from = end;
        stream.mark_byte[0] = end;
    }
}

fn uniform_run(data: &[u8], from: usize) -> Option<usize> {
    let mut end = from + 4 * LINK_PART;
    if end > data.len() {
        return None;
    }
    let byte = data[from];
    let word = u64::from_le_bytes([byte; 8]);
    if load_u64(data, from) != word
        || load_u64(data, end - 8) != word
        || !is_all_byte(&data[from..end], byte)
    {
        return None;
    }
    while end + LINK_PART <= data.len() {
        if load_u64(data, end) != word || !is_all_byte(&data[end..end + LINK_PART], byte) {
            return Some(end);
        }
        end += LINK_PART;
    }
    if end < data.len() && is_all_byte(&data[end..], byte) {
        end = data.len();
    }
    Some(end)
}

/// Collision entropy from 512 samples, using an odd stride to visit both lanes of 16-bit data.
fn high_entropy(part: &[u8], limit: u32) -> bool {
    let mut hist = [0u16; 256];
    for &byte in part[..512 * 7].iter().step_by(7) {
        hist[usize::from(byte)] += 1;
    }
    hist.iter()
        .map(|&c| u32::from(c) * u32::from(c))
        .sum::<u32>()
        < limit
}

/// Insert a four-byte word and its position; return the previous entry in the same hash slot.
#[inline(always)]
fn probe(table: &mut [u32; 2_048], word: u32, pos: usize) -> (u32, u32) {
    let slot = (word.wrapping_mul(0x9e37_79b1) >> 21) as usize;
    let tag = (word ^ (word >> 16)) << 16;
    let prev = core::mem::replace(&mut table[slot], tag | (pos as u32 & 0xffff));
    (prev, tag)
}

/// Seed from history at stride 16, then rotate coprime probe strides so repeated parts
/// collide even when their copies aren't aligned. A single confirmed match ends the skip.
#[cold]
fn stored_end(data: &[u8], from: usize) -> usize {
    const STRIDES: [usize; 8] = [13, 17, 19, 23, 11, 15, 29, 31];
    let mut table = [0; 2_048];
    for pos in (from - WINDOW..from).step_by(16) {
        probe(&mut table, load_u32(data, pos), pos);
    }
    let mut end = from;
    'parts: while end + LINK_PART <= data.len() && high_entropy(&data[end..], 1_720) {
        let stride = STRIDES[(end / LINK_PART) & 7];
        for pos in (end..=end + LINK_PART - 4).step_by(stride) {
            let word = load_u32(data, pos);
            let (prev, tag) = probe(&mut table, word, pos);
            if prev ^ tag < 65_536 {
                let dist = usize::from((pos as u16).wrapping_sub(prev as u16));
                if (1..=WINDOW).contains(&dist) && load_u32(data, pos - dist) == word {
                    break 'parts;
                }
            }
        }
        end += LINK_PART;
    }
    if data.len() - end <= 8 {
        data.len()
    } else {
        end
    }
}
