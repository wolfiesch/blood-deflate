//! Compact `u16` hash chains for levels 4 to 10.

use crate::common::{extend_match, hash_factor, load_u64, Leading, LINK_PART};

/// Positions linked between checks for a run of one byte.
const RUN_CHECK: usize = 64;

/// The layout of one or more chain tables, each its own `u16` slice. Heads hold the low 16 bits of the
/// latest position per hash. `earlier` holds the previous position for each place, with
/// `LINK_PART` spare entries so every aligned part is contiguous.
#[derive(Clone, Copy)]
pub(crate) struct Links {
    pub(crate) head_len: usize,
    pub(crate) earlier_len: usize,
    /// Mask from a position to its place in `earlier`.
    pub(crate) mask: usize,
    /// First position not linked yet.
    pub(crate) next: usize,
}

impl Links {
    /// Lays out a table for `n` input bytes. Returns it with its total length.
    /// `blood` keeps Blood's wider heads, which cost small inputs more to clear than they save.
    /// `narrow` halves the heads of inputs up to 256 KiB, so that two tables stay in cache.
    pub(crate) fn new(n: usize, blood: bool, narrow: bool) -> (Self, usize) {
        // Do not allocate more position slots than the input can address.
        // Keep whole rows for the planner.
        let (head_len, places) = match n {
            0..=2_048 => (4_096, LINK_PART),
            2_049..=4_096 => (if blood { 16_384 } else { 4_096 }, LINK_PART),
            4_097..=16_384 => (if blood { 32_768 } else { 16_384 }, 16_384),
            16_385..=32_768 => (if blood { 65_536 } else { 32_768 }, 32_768),
            32_769..=262_144 => (if narrow && !blood { 32_768 } else { 65_536 }, 65_536),
            _ => (131_072, 65_536),
        };
        let earlier_len = places + LINK_PART;
        let links = Self {
            head_len,
            earlier_len,
            mask: places - 1,
            next: 0,
        };
        (links, head_len + earlier_len)
    }

    pub(crate) fn earlier<'s>(&self, slab: &'s [u16]) -> &'s [u16] {
        &slab[self.head_len..self.head_len + self.earlier_len]
    }

    /// Links positions `from..to` in each table by a hash of their first `keys` bytes, reading the
    /// input once. Eight bytes must follow each position; otherwise nothing changes.
    pub(crate) fn add<const CHAINS: usize>(
        &mut self,
        tables: [&mut [u16]; CHAINS],
        data: &[u8],
        from: usize,
        to: usize,
        keys: [u32; CHAINS],
    ) {
        if to <= from || to + 8 > data.len() {
            return;
        }
        let (mask, factors) = (self.mask, keys.map(hash_factor));
        match self.head_len {
            4_096 => add_rows::<4_096, CHAINS>(tables, mask, data, from, to, factors),
            16_384 => add_rows::<16_384, CHAINS>(tables, mask, data, from, to, factors),
            32_768 => add_rows::<32_768, CHAINS>(tables, mask, data, from, to, factors),
            65_536 => add_rows::<65_536, CHAINS>(tables, mask, data, from, to, factors),
            _ => add_rows::<131_072, CHAINS>(tables, mask, data, from, to, factors),
        }
        self.next = to;
    }
}

/// `HEADS` is a power of two, so masking an index with `HEADS - 1` removes its bounds check.
fn add_rows<const HEADS: usize, const CHAINS: usize>(
    tables: [&mut [u16]; CHAINS],
    mask: usize,
    data: &[u8],
    from: usize,
    to: usize,
    factors: [u64; CHAINS],
) {
    let mut tables = tables.map(|table| table.split_leading_mut::<HEADS>().unwrap());
    let shift = 64 - HEADS.trailing_zeros();
    let mut at = from;
    while at < to {
        let count = (to - at).min(LINK_PART - (at & (LINK_PART - 1)));
        let bytes = &data[at..at + count + 7];
        let mut done = 0;
        while done < count {
            let word = load_u64(bytes, done);
            if word == word.rotate_left(8) {
                // Every position in a run of one byte shares a hash, so each links to the
                // one before it. Linking them one by one would wait on the same head.
                let same = extend_match(bytes, done + 1, done, 7, bytes.len() - done - 1);
                let run = same - 6;
                let position = (at + done) as u16;
                for ((heads, earlier), factor) in tables.iter_mut().zip(factors) {
                    let hash = word.wrapping_mul(factor) >> shift;
                    let head = &mut heads[hash as usize & (HEADS - 1)];
                    let place = (at & mask) + done;
                    let (first, others) = earlier[place..place + run].split_first_mut().unwrap();
                    *first = *head;
                    for (link, back) in others.iter_mut().zip(0u16..) {
                        *link = position.wrapping_add(back);
                    }
                    *head = position.wrapping_add(run as u16 - 1);
                }
                done += run;
            }
            let stop = count.min(done + RUN_CHECK);
            let place = (at & mask) + done;
            let position = (at + done) as u16;
            let mut tables = tables.iter_mut();
            // The spare entries after the last part make every stretch whole.
            let mut chains: [_; CHAINS] = core::array::from_fn(|_| {
                let (heads, earlier) = tables.next().unwrap();
                (heads, earlier[place..].leading_mut::<RUN_CHECK>().unwrap())
            });
            for (k, word) in (0..RUN_CHECK).zip(bytes[done..stop + 7].windows(8)) {
                let word = load_u64(word, 0);
                for ((heads, links), factor) in chains.iter_mut().zip(factors) {
                    let hash = word.wrapping_mul(factor) >> shift;
                    let head = &mut heads[hash as usize & (HEADS - 1)];
                    links[k] = *head;
                    *head = position.wrapping_add(k as u16);
                }
            }
            done = stop;
        }
        at += count;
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
