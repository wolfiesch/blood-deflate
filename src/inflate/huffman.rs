// Code validation adapted from Blood std/compress/deflate/inflate/{compact,tables}.blood,
// Copyright (c) 2026 Anomaly. Table layout and construction follow libdeflate's
// deflate_decompress.c, Copyright 2016 Eric Biggers. Both MIT, see THIRD-PARTY-NOTICES.md.
use super::Error;
use alloc::boxed::Box;

pub(crate) const CL_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

// An entry packs everything needed once its code is known:
//   bits 0..8    bits to consume: code plus extra bits
//   bits 8..12   code width, or index width for a subtable pointer
//   bits 16..31  literal byte, base value or subtable start
// Subtable entries hold the whole code width, so nothing is consumed at a pointer.
pub(crate) const LITERAL: u32 = 1 << 31;
/// End of block, a subtable pointer or, with neither flag below, an invalid code.
pub(crate) const SPECIAL: u32 = 1 << 15;
const SUBTABLE: u32 = 1 << 14;
pub(crate) const END: u32 = 1 << 13;

const fn entry(base: u32, extra: u32) -> u32 {
    base << 16 | extra
}

pub(crate) const LITERALS: [u32; 288] = {
    let base = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227,
    ];
    let mut all = [SPECIAL; 288];
    let mut i = 0;
    while i < 256 {
        all[i] = LITERAL | entry(i as u32, 0);
        i += 1;
    }
    all[256] = SPECIAL | END;
    i = 0;
    while i < base.len() {
        let extra = if i < 8 { 0 } else { i as u32 / 4 - 1 };
        all[257 + i] = entry(base[i], extra);
        i += 1;
    }
    all[285] = entry(258, 0);
    all
};

pub(crate) const DISTANCES: [u32; 32] = {
    let mut all = [SPECIAL; 32];
    let mut base = 1;
    let mut i = 0;
    while i < 30 {
        let extra = if i < 4 { 0 } else { i as u32 / 2 - 1 };
        all[i] = entry(base, extra);
        base += 1 << extra;
        i += 1;
    }
    all
};

// Symbols 0 to 15 are widths; 16 to 18 repeat 3 or 11 times plus extra bits.
const PRECODE: [u32; 19] = {
    let mut all = [0; 19];
    let mut i = 0;
    while i < 16 {
        all[i] = entry(i as u32, 0);
        i += 1;
    }
    all[16] = entry(16, 2);
    all[17] = entry(17, 3);
    all[18] = entry(18, 7);
    all
};

/// `SIZE` is a power of two no smaller than the most entries any valid code
/// needs with this `ROOT`, so masking an index is enough to stay in bounds.
/// zlib's `enough` gives 2342 for 288 symbols at 11 bits, 402 for 32 at 8.
pub(crate) struct Table<const ROOT: u32, const SIZE: usize> {
    entries: [u32; SIZE],
    /// Selects the root bits in use. That is fewer than `ROOT` after building
    /// a code without any that long, until `widen`.
    mask: usize,
}

pub(crate) type LitTable = Table<11, 4096>;
pub(crate) type DistTable = Table<8, 512>;

impl<const ROOT: u32, const SIZE: usize> Table<ROOT, SIZE> {
    /// The entry for the next bits, which may be a subtable pointer. `WIDE`
    /// saves loading the mask, but needs `widen` first.
    #[inline(always)]
    pub(crate) fn root<const WIDE: bool>(&self, word: u64) -> u32 {
        let mask = if WIDE { (1 << ROOT) - 1 } else { self.mask };
        self.entries[word as usize & mask & (SIZE - 1)]
    }

    /// Repeat the entries to use all `ROOT` bits. This only pays off with
    /// enough to decode.
    pub(crate) fn widen(&mut self) {
        while self.mask < (1 << ROOT) - 1 {
            let filled = self.mask + 1;
            self.entries.copy_within(..filled, filled);
            self.mask += filled;
        }
    }

    /// Follow a subtable pointer. Other entries are returned unchanged.
    #[inline(always)]
    pub(crate) fn resolve(&self, entry: u32, word: u64) -> u32 {
        if entry & SUBTABLE == 0 {
            return entry;
        }
        let low = (word >> ROOT) as usize & ((1 << (entry >> 8 & 15)) - 1);
        self.entries[((entry >> 16) as usize + low) & (SIZE - 1)]
    }

    // All widths come from 3- or 4-bit codes, or the RFC fixed tables.
    // `partial` admits a single one-bit code and `empty` no code at all.
    fn build(
        &mut self,
        widths: &[u8],
        symbols: &[u32],
        order: &mut Order,
        partial: bool,
        empty: bool,
    ) -> Result<(), Error> {
        // Which symbols are used is hard to predict, so collect them without a
        // branch: the symbol, and its width in the top bits.
        let mut used = 0;
        for (i, widths) in widths.chunks(8).enumerate() {
            // Small blocks leave most symbols unused, in long stretches.
            if widths == [0; 8] {
                continue;
            }
            for (j, &width) in widths.iter().enumerate() {
                order.used[used] = u16::from(width) << 12 | (i * 8 + j) as u16;
                used += usize::from(width != 0);
            }
        }
        order.counts = [0; 16];
        for &symbol in &order.used[..used] {
            order.counts[usize::from(symbol >> 12)] += 1;
        }
        let (counts, sorted) = (&order.counts, &mut order.symbols);
        let mut offset = [0usize; 16];
        let mut space = 0;
        let mut next = 0;
        for width in 1..16 {
            offset[width] = next;
            next += counts[width];
            space += counts[width] << (15 - width);
        }
        for &symbol in &order.used[..used] {
            let at = &mut offset[usize::from(symbol >> 12)];
            sorted[*at] = symbol & 0xfff;
            *at += 1;
        }
        let table = &mut self.entries[..];
        let root = 1 << ROOT;
        let packed = |symbol: u16, width: usize| symbols[symbol as usize] + (width as u32 * 0x101);
        if space != 1 << 15 {
            if !(used == 1 && counts[1] == 1 && partial || used == 0 && empty) {
                return Err(Error::Malformed);
            }
            table[..2].fill(SPECIAL);
            if used == 1 {
                table[0] = packed(sorted[0], 1);
            }
            self.mask = 1;
            return Ok(());
        }

        // Visit codes in order, held bit-reversed as they appear in the stream.
        // The filled part doubles whenever the width grows, so each root entry
        // is written once per symbol and then replicated in bulk.
        let mut sorted = &sorted[..used];
        let mut code = 0usize;
        let mut width = 0;
        let mut filled = 1;
        while width < ROOT as usize && !sorted.is_empty() {
            // Nothing to copy before the first code.
            if sorted.len() < used {
                table.copy_within(..filled, filled);
            }
            width += 1;
            filled *= 2;
            let (now, later) = sorted.split_at(counts[width]);
            sorted = later;
            for &symbol in now {
                table[code] = packed(symbol, width);
                code = following(code, filled);
            }
        }
        self.mask = filled - 1;
        // Wider codes share a subtable per root prefix, sized to hold them all.
        let mut end = root;
        let mut start = 0;
        let mut prefix = usize::MAX;
        while !sorted.is_empty() {
            width += 1;
            let (now, later) = sorted.split_at(counts[width]);
            sorted = later;
            for (i, &symbol) in now.iter().enumerate() {
                if code & (root - 1) != prefix {
                    prefix = code & (root - 1);
                    start = end;
                    let mut index = width - ROOT as usize;
                    let mut left = now.len() - i;
                    while left < 1 << index {
                        index += 1;
                        left = left * 2 + counts[ROOT as usize + index];
                    }
                    end = start + (1 << index);
                    table[prefix] = SPECIAL | SUBTABLE | (start as u32) << 16 | (index as u32) << 8;
                }
                let step = 1 << (width - ROOT as usize);
                let packed = packed(symbol, width);
                table[start + (code >> ROOT)..end]
                    .iter_mut()
                    .step_by(step)
                    .for_each(|e| *e = packed);
                code = following(code, 1 << width);
            }
        }
        Ok(())
    }
}

/// The symbols of one alphabet in the order of their codes: by width, then by
/// value.
pub(crate) struct Order {
    /// How many symbols have each width, except for width 0.
    pub(crate) counts: [usize; 16],
    pub(crate) symbols: [u16; 288],
    /// Scratch for sorting. After the last symbol, one more may be written.
    used: [u16; 289],
}

impl Order {
    const EMPTY: Self = Self {
        counts: [0; 16],
        symbols: [0; 288],
        used: [0; 289],
    };
}

/// Add one to a bit-reversed code of width log2(`size`), wrapping to zero.
#[inline(always)]
pub(crate) fn following(code: usize, size: usize) -> usize {
    if cfg!(target_arch = "aarch64") {
        // One instruction reverses bits here, and the carry out drops off.
        let one = (size / 2).reverse_bits();
        return code.reverse_bits().wrapping_add(one).reverse_bits();
    }
    let clear = code ^ (size - 1);
    if clear == 0 {
        return 0;
    }
    let bit = 1 << clear.ilog2();
    code & (bit - 1) | bit
}

pub(crate) struct Tables {
    pub(crate) lit: LitTable,
    /// Holds the precode while a dynamic header is read.
    pub(crate) dist: DistTable,
    pub(crate) lit_order: Order,
    pub(crate) dist_order: Order,
}

impl Tables {
    pub(crate) fn new() -> Box<Self> {
        Box::new(Self {
            lit: Table {
                entries: [0; 4096],
                mask: 0,
            },
            dist: Table {
                entries: [0; 512],
                mask: 0,
            },
            lit_order: Order::EMPTY,
            dist_order: Order::EMPTY,
        })
    }

    pub(crate) fn widen(&mut self) {
        self.lit.widen();
        self.dist.widen();
    }

    pub(crate) fn precode(&mut self, widths: &[u8]) -> Result<(), Error> {
        self.dist
            .build(widths, &PRECODE, &mut self.dist_order, false, false)
    }

    /// Distances beyond `window`, a power of two from 256 to 32768, decode as
    /// invalid. Two distance codes span each power of two, so the window falls
    /// between two codes and matches need no check of their own.
    pub(crate) fn codes(&mut self, lit: &[u8], dist: &[u8], window: usize) -> Result<(), Error> {
        self.lit
            .build(lit, &LITERALS, &mut self.lit_order, true, false)?;
        let mut distances = DISTANCES;
        distances[2 * window.ilog2() as usize..].fill(SPECIAL);
        self.dist
            .build(dist, &distances, &mut self.dist_order, true, true)
    }
}

/// Tables for the fixed codes and the largest window. Each fits the index, so
/// there are no subtables.
pub(crate) static FIXED: Tables = {
    let mut lit = [0; 4096];
    let mut i = 0;
    while i < 1 << 11 {
        // Codes are sent from the top bit down. Compare the first nine bits.
        let code = (i as u32).reverse_bits() >> 23;
        let (symbol, width) = if code < 24 << 2 {
            (256 + (code >> 2), 7)
        } else if code < 192 << 1 {
            ((code >> 1) - 48, 8)
        } else if code < 200 << 1 {
            (280 + (code >> 1) - 192, 8)
        } else {
            (144 + code - 400, 9)
        };
        lit[i] = LITERALS[symbol as usize] + width * 0x101;
        i += 1;
    }
    let mut dist = [0; 512];
    let mut i = 0;
    while i < 1 << 8 {
        dist[i] = DISTANCES[((i as u32).reverse_bits() >> 27) as usize] + 5 * 0x101;
        i += 1;
    }
    Tables {
        lit: Table {
            entries: lit,
            mask: (1 << 11) - 1,
        },
        dist: Table {
            entries: dist,
            mask: (1 << 8) - 1,
        },
        lit_order: Order::EMPTY,
        dist_order: Order::EMPTY,
    }
};

/// Bits fetched but not yet decoded. `word` may also hold bits above `count`;
/// they always equal the bytes still at the front of the input, so refilling
/// over them changes nothing.
#[derive(Clone, Copy, Default)]
pub(crate) struct Bits {
    pub(crate) word: u64,
    /// Only the low byte counts. The rest is garbage left by subtracting whole
    /// table entries, which avoids arithmetic on part of a register.
    count: u32,
}

impl Bits {
    /// How many bits are held.
    #[inline(always)]
    pub(crate) fn held(&self) -> u32 {
        u32::from(self.count as u8)
    }

    /// Hold at least 56 bits, or everything left in the input.
    #[inline(always)]
    pub(crate) fn fill(&mut self, input: &mut &[u8]) {
        if input.len() >= 8 {
            let next = input[..8].try_into().expect("length is 8");
            self.word |= u64::from_le_bytes(next).wrapping_shl(self.count);
            // At most 63 are held, so this skips 0 to 7 bytes.
            *input = &input[(!self.count >> 3 & 7) as usize..];
            self.count |= 56;
        } else {
            (*self, *input) = self.filled_from_last(input);
        }
    }

    /// `fill` from fewer than 8 bytes. Takes and returns values, so that callers
    /// can keep theirs in registers.
    #[inline]
    fn filled_from_last(self, input: &[u8]) -> (Self, &[u8]) {
        let (count, len) = (self.held(), input.len());
        // The loads may overlap, where they agree.
        let next = if len >= 4 {
            let load = |at| u32::from_le_bytes(input[at..at + 4].try_into().expect("length is 4"));
            u64::from(load(0)) | u64::from(load(len - 4)) << ((len - 4) * 8)
        } else if len > 0 {
            let load = |at: usize| u64::from(input[at]) << (at * 8);
            load(0) | load(len / 2) | load(len - 1)
        } else {
            0
        };
        let taken = len.min((63 - count as usize) / 8);
        let bits = Self {
            word: self.word | next << count,
            count: count + taken as u32 * 8,
        };
        (bits, &input[taken..])
    }

    /// `filled_from_last` for `read`, which rarely needs it and stays small
    /// enough this way to be part of its many callers.
    #[cold]
    #[inline(never)]
    fn filled_apart(self, input: &[u8]) -> (Self, &[u8]) {
        self.filled_from_last(input)
    }

    /// Drop the bits an entry covers.
    #[inline(always)]
    pub(crate) fn consume(&mut self, entry: u32) {
        // The low byte is below 64, so the shift ignores the rest of the entry.
        self.word = self.word.wrapping_shr(entry);
        self.count = self.count.wrapping_sub(entry);
    }

    /// Base plus extra bits of a length, distance or precode entry, then drop them.
    #[inline(always)]
    pub(crate) fn value(&mut self, entry: u32) -> usize {
        let word = self.word;
        self.consume(entry);
        Self::value_in(word, entry)
    }

    /// The value of an entry looked up in `word`.
    #[inline(always)]
    pub(crate) fn value_in(word: u64, entry: u32) -> usize {
        let field = word & ((1 << (entry & 0x3f)) - 1);
        // The flags above the width are clear here, and the shift ignores the rest.
        (entry >> 16) as usize + field.wrapping_shr(entry >> 8) as usize
    }

    /// The next `width` bits, once all are held.
    #[inline(always)]
    pub(crate) fn read(&mut self, input: &mut &[u8], width: u32) -> Option<u32> {
        if self.held() < width {
            if input.len() >= 8 {
                self.fill(input);
            } else {
                (*self, *input) = self.filled_apart(input);
            }
            if self.held() < width {
                return None;
            }
        }
        let value = self.word & ((1 << width) - 1);
        self.consume(width);
        Some(value as u32)
    }

    /// The next entry, not consumed, once its code and extra bits are all held.
    /// Missing bits read as zero. That finds the right entry or one too wide,
    /// because no code is a prefix of another.
    #[inline]
    pub(crate) fn entry<const ROOT: u32, const SIZE: usize>(
        &mut self,
        input: &mut &[u8],
        table: &Table<ROOT, SIZE>,
    ) -> Option<u32> {
        let mut entry = table.resolve(table.root::<false>(self.word), self.word);
        if self.held() < entry & 0xff {
            self.fill(input);
            entry = table.resolve(table.root::<false>(self.word), self.word);
            if self.held() < entry & 0xff {
                return None;
            }
        }
        Some(entry)
    }

    /// The next distance, once its code and extra bits are all held. `most` is
    /// how far back the output goes.
    #[inline]
    pub(crate) fn distance(
        &mut self,
        input: &mut &[u8],
        tables: &Tables,
        most: usize,
    ) -> Result<Option<usize>, Error> {
        let Some(entry) = self.entry(input, &tables.dist) else {
            return Ok(None);
        };
        if entry & SPECIAL != 0 {
            return Err(Error::Malformed);
        }
        let distance = self.value(entry);
        if distance > most {
            return Err(Error::Malformed);
        }
        Ok(Some(distance))
    }

    /// Discard the padding before a byte boundary.
    pub(crate) fn align(&mut self) {
        self.consume(self.count % 8);
    }

    /// Release whole unread bytes, at most `fetched`, and return how many.
    pub(crate) fn unread(&mut self, fetched: usize) -> usize {
        let bytes = (self.held() as usize / 8).min(fetched);
        self.count = self.held() - bytes as u32 * 8;
        self.word &= (1 << self.count) - 1;
        bytes
    }
}
