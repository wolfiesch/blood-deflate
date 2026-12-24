//! Compact `u16` hash chains for levels 4 to 10.

use crate::common::{extend_match, hash_factor, load_u64, Leading, LINK_PART};

/// Positions linked between checks for a run of one byte.
const RUN_CHECK: usize = 64;

/// Where one chain table lives inside the shared `u16` slab. Heads hold the low 16 bits of the
/// latest position per hash. `earlier` holds the previous position for each place, with
/// `LINK_PART` spare entries so every aligned part is contiguous.
#[derive(Clone, Copy)]
pub(crate) struct Links {
    pub(crate) head_off: usize,
    pub(crate) head_len: usize,
    pub(crate) earlier_off: usize,
    pub(crate) earlier_len: usize,
    /// Mask from a position to its place in `earlier`.
    pub(crate) mask: usize,
    /// First position not linked yet.
    pub(crate) next: usize,
}

impl Links {
    /// Lays out a table for `n` input bytes at `base`. Returns it with its total length.
    /// `blood` keeps Blood's wider heads, which cost small inputs more to clear than they save.
    pub(crate) fn new(n: usize, base: usize, blood: bool) -> (Self, usize) {
        // Do not allocate more position slots than the input can address.
        // Keep whole rows for the planner.
        let (head_len, places) = match n {
            0..=2_048 => (4_096, LINK_PART),
            2_049..=4_096 => (if blood { 16_384 } else { 4_096 }, LINK_PART),
            4_097..=16_384 => (if blood { 32_768 } else { 16_384 }, 16_384),
            16_385..=32_768 => (if blood { 65_536 } else { 32_768 }, 32_768),
            32_769..=262_144 => (65_536, 65_536),
            _ => (131_072, 65_536),
        };
        let earlier_len = places + LINK_PART;
        let links = Self {
            head_off: base,
            head_len,
            earlier_off: base + head_len,
            earlier_len,
            mask: places - 1,
            next: 0,
        };
        (links, head_len + earlier_len)
    }

    pub(crate) fn earlier<'s>(&self, slab: &'s [u16]) -> &'s [u16] {
        &slab[self.earlier_off..self.earlier_off + self.earlier_len]
    }

    /// Links positions `from..to` by a hash of their first `key` bytes. Eight bytes must follow
    /// each position; otherwise nothing changes.
    pub(crate) fn add(&mut self, slab: &mut [u16], data: &[u8], from: usize, to: usize, key: u32) {
        if to <= from || to + 8 > data.len() {
            return;
        }
        let table = &mut slab[self.head_off..self.earlier_off + self.earlier_len];
        let factor = hash_factor(key);
        match self.head_len {
            4_096 => add_rows::<4_096>(table, self.mask, data, from, to, factor),
            16_384 => add_rows::<16_384>(table, self.mask, data, from, to, factor),
            32_768 => add_rows::<32_768>(table, self.mask, data, from, to, factor),
            65_536 => add_rows::<65_536>(table, self.mask, data, from, to, factor),
            _ => add_rows::<131_072>(table, self.mask, data, from, to, factor),
        }
        self.next = to;
    }
}

/// `HEADS` is a power of two, so masking an index with `HEADS - 1` removes its bounds check.
fn add_rows<const HEADS: usize>(
    table: &mut [u16],
    mask: usize,
    data: &[u8],
    mut from: usize,
    to: usize,
    factor: u64,
) {
    let (heads, earlier) = table.split_leading_mut::<HEADS>().unwrap();
    let shift = 64 - HEADS.trailing_zeros();
    while from < to {
        let count = (to - from).min(LINK_PART - (from & (LINK_PART - 1)));
        let place = from & mask;
        let row = &mut earlier[place..place + count];
        let bytes = &data[from..from + count + 7];
        let mut done = 0;
        while done < count {
            let mut position = (from + done) as u16;
            let word = load_u64(bytes, done);
            if word == word.rotate_left(8) {
                // Every position in a run of one byte shares a hash, so each links to the
                // one before it. Linking them one by one would wait on the same head.
                let same = extend_match(bytes, done + 1, done, 7, bytes.len() - done - 1);
                let run = same - 6;
                let hash = word.wrapping_mul(factor) >> shift;
                let head = &mut heads[hash as usize & (HEADS - 1)];
                let (first, others) = row[done..done + run].split_first_mut().unwrap();
                *first = *head;
                for (link, back) in others.iter_mut().zip(0u16..) {
                    *link = position.wrapping_add(back);
                }
                position = position.wrapping_add(run as u16);
                *head = position.wrapping_sub(1);
                done += run;
            }
            let stop = count.min(done + RUN_CHECK);
            for (link, word) in row[done..stop].iter_mut().zip(bytes[done..].windows(8)) {
                let hash = load_u64(word, 0).wrapping_mul(factor) >> shift;
                let head = &mut heads[hash as usize & (HEADS - 1)];
                *link = *head;
                *head = position;
                position = position.wrapping_add(1);
            }
            done = stop;
        }
        from += count;
    }
}

/// Samples every 61st position in `from..to`. When every sampled link is within 128 bytes the
/// input is highly repetitive, and walking 64 links finds much longer matches.
pub(crate) fn links_depth(
    earlier: &[u16],
    mask: usize,
    from: usize,
    to: usize,
    usual: usize,
) -> usize {
    let mut at = to;
    while at > from + 61 {
        at -= 61;
        if (at as u16).wrapping_sub(earlier[at & mask]) > 128 {
            return usual;
        }
    }
    64
}
