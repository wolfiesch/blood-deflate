// Adapted from Blood std/compress/deflate/inflate/{compact,tables}.blood.
// Copyright (c) 2026 Anomaly. MIT, see THIRD-PARTY-NOTICES.md.
use super::Error;

pub(crate) const CL_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];
pub(crate) const LENGTH_BASE: [usize; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
pub(crate) const LENGTH_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
pub(crate) const DIST_BASE: [usize; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
pub(crate) const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

pub(crate) enum Alphabet {
    Precode,
    Literals,
    Distances,
}

// The root holds (symbol << 4) | width. Longer codes are ranked by their
// position in the left-aligned canonical 15-bit space, as in compact_find.
pub(crate) struct Tree<const ROOT: usize, const SYMBOLS: usize> {
    root: [u16; ROOT],
    mask: usize,
    used: [u16; 16],
    first: [u16; 16],
    sorted: [u16; SYMBOLS],
}

impl<const ROOT: usize, const SYMBOLS: usize> Tree<ROOT, SYMBOLS> {
    const EMPTY: Self = Self {
        root: [0; ROOT],
        mask: 0,
        used: [0; 16],
        first: [0; 16],
        sorted: [0; SYMBOLS],
    };

    // All widths come from 3- or 4-bit codes, or the RFC fixed tables.
    pub(crate) const fn build(&mut self, lengths: &[u8], alphabet: Alphabet) -> Result<(), Error> {
        let mut counts = [0u16; 16];
        let mut i = 0;
        while i < lengths.len() {
            counts[lengths[i] as usize] += 1;
            i += 1;
        }
        let mut next = [0u16; 16];
        let mut offset = [0u16; 16];
        let mut space = 0u32;
        let mut symbols = 0;
        let mut width = 1;
        let mut size = 1;
        while width <= 15 {
            next[width] = (space >> (15 - width)) as u16;
            offset[width] = symbols;
            self.first[width] = symbols;
            symbols += counts[width];
            space += (counts[width] as u32) << (15 - width);
            if space > 32768 {
                return Err(Error::Malformed);
            }
            self.used[width] = space as u16;
            if counts[width] != 0 {
                size = 1 << width;
            }
            width += 1;
        }
        // Only the distance alphabet may be empty. The precode must be
        // complete; the other alphabets may also be a single one-bit code.
        if !(space == 32768
            || (symbols == 1 && counts[1] == 1 && !matches!(alphabet, Alphabet::Precode))
            || (symbols == 0 && matches!(alphabet, Alphabet::Distances)))
        {
            return Err(Error::Malformed);
        }
        if size > ROOT {
            size = ROOT;
        }
        self.mask = size - 1;
        i = 0;
        while i < size {
            self.root[i] = 0;
            i += 1;
        }
        let mut sym = 0;
        while sym < lengths.len() {
            let w = lengths[sym] as usize;
            if w != 0 {
                if (1 << w) <= size {
                    let mut at = (next[w].reverse_bits() >> (16 - w)) as usize;
                    next[w] += 1;
                    while at < size {
                        self.root[at] = ((sym << 4) | w) as u16;
                        at += 1 << w;
                    }
                } else {
                    self.sorted[offset[w] as usize] = sym as u16;
                    offset[w] += 1;
                }
            }
            sym += 1;
        }
        Ok(())
    }

    #[inline]
    fn lookup(&self, bits: u16) -> Result<u16, Error> {
        let entry = self.root[bits as usize & self.mask];
        if entry != 0 {
            return Ok(entry);
        }
        let code = bits.reverse_bits() >> 1;
        if code >= self.used[15] {
            return Err(Error::Malformed);
        }
        let mut w = ROOT.ilog2() as usize + 1;
        while code >= self.used[w] {
            w += 1;
        }
        let rank = (code - self.used[w - 1]) >> (15 - w);
        let sym = self.sorted[(self.first[w] + rank) as usize];
        Ok((sym << 4) | w as u16)
    }
}

pub(crate) struct Tables {
    pub(crate) lit: Tree<512, 288>,
    pub(crate) dist: Tree<64, 32>,
}

impl Tables {
    pub(crate) const EMPTY: Self = Self {
        lit: Tree::EMPTY,
        dist: Tree::EMPTY,
    };
}

pub(crate) static FIXED: Tables = {
    let mut tables = Tables::EMPTY;
    let mut lengths = [0; 288];
    let mut i = 0;
    while i < lengths.len() {
        lengths[i] = match i {
            0..=143 => 8,
            144..=255 => 9,
            256..=279 => 7,
            _ => 8,
        };
        i += 1;
    }
    assert!(tables.lit.build(&lengths, Alphabet::Literals).is_ok());
    assert!(tables.dist.build(&[5; 32], Alphabet::Distances).is_ok());
    tables
};

#[derive(Default)]
pub(crate) struct Bits {
    word: u64,
    count: u8,
}

impl Bits {
    fn push(&mut self, input: &mut &[u8]) -> Option<()> {
        let (&byte, rest) = input.split_first()?;
        *input = rest;
        self.word |= (byte as u64) << self.count;
        self.count += 8;
        Some(())
    }

    fn consume(&mut self, width: u8) {
        self.word >>= width;
        self.count -= width;
    }

    pub(crate) fn read(&mut self, input: &mut &[u8], width: u8) -> Option<u32> {
        while self.count < width {
            self.push(input)?;
        }
        let value = self.word & ((1u64 << width) - 1);
        self.consume(width);
        Some(value as u32)
    }

    // Zero-pad for lookup, but never fetch beyond the byte containing the
    // symbol. In particular EOB may be shorter than the root table width.
    pub(crate) fn symbol<const R: usize, const S: usize>(
        &mut self,
        input: &mut &[u8],
        tree: &Tree<R, S>,
    ) -> Result<Option<u16>, Error> {
        loop {
            let entry = tree.lookup(self.word as u16)?;
            let width = (entry & 15) as u8;
            if width <= self.count {
                self.consume(width);
                return Ok(Some(entry >> 4));
            }
            if self.push(input).is_none() {
                return Ok(None);
            }
        }
    }
}
