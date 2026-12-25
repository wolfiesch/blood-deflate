//! Token encoding, symbol lookup, match extension and the bit writer shared by every level.

use alloc::vec::Vec;

/// The standard `first_chunk` methods, which need Rust 1.77.
pub(crate) trait Leading<T> {
    fn leading<const N: usize>(&self) -> Option<&[T; N]>;
    fn leading_mut<const N: usize>(&mut self) -> Option<&mut [T; N]>;
    fn split_leading_mut<const N: usize>(&mut self) -> Option<(&mut [T; N], &mut [T])>;
}

impl<T> Leading<T> for [T] {
    #[inline(always)]
    fn leading<const N: usize>(&self) -> Option<&[T; N]> {
        self.get(..N)?.try_into().ok()
    }

    #[inline(always)]
    fn leading_mut<const N: usize>(&mut self) -> Option<&mut [T; N]> {
        self.get_mut(..N)?.try_into().ok()
    }

    #[inline(always)]
    fn split_leading_mut<const N: usize>(&mut self) -> Option<(&mut [T; N], &mut [T])> {
        if self.len() < N {
            return None;
        }
        let (head, rest) = self.split_at_mut(N);
        Some((head.try_into().ok()?, rest))
    }
}

/// RFC 1951's maximum backward distance.
pub(crate) const WINDOW: usize = 32_768;
pub(crate) const MAX_MATCH: usize = 258;
pub(crate) const MAX_STORED: usize = 65_535;
/// Positions a match search covers between token-buffer checks.
pub(crate) const ENC_STRETCH: usize = 1_024;
/// Bytes at the end of the input that the fast searches leave to the literal tail.
pub(crate) const ENC_TAIL: usize = 17;
pub(crate) const ENC_TAIL_32: usize = 33;

/// Marks a token that holds two literals. A `u32` token is one of:
/// - one literal `b`: the low 9 bits are `b`, the high 9 bits are 0;
/// - two literals: `b1 | (b2 << 23) | TOK_PAIR`, so the high 9 bits are `256 + b2`;
/// - a match: `(253 + len) | ((dist - 1) << 9) | ((dist_symbol + 1) << 24)`.
pub(crate) const TOK_PAIR: u32 = 0x8000_0000;

/// Histogram layout: 0..256 literals, 256 end of block, 257..286 lengths, 288..318 distances.
pub(crate) const SYM_DIST: usize = 288;
pub(crate) const SYM_STRIDE: usize = 320;
pub(crate) type Histogram = [u32; SYM_STRIDE];

/// The planner works on 4 KiB parts, and link tables keep each part contiguous.
pub(crate) const LINK_PART: usize = 4_096;

pub(crate) const LENGTH_BASE: [usize; 29] = bases(&LENGTH_EXTRA, 3, 258);
pub(crate) const DIST_BASE: [usize; 30] = bases(&DIST_EXTRA, 1, 24_577);
pub(crate) const LENGTH_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
pub(crate) const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

/// Length symbol (0..29) for each match length.
pub(crate) static LEN_SYM: [u8; 260] = {
    let mut table = [0; 260];
    let mut len = 3;
    while len <= MAX_MATCH {
        table[len] = length_index(len);
        len += 1;
    }
    table
};

/// Distance symbol for `back = dist - 1`: indices below 256 are `back` itself, the rest are
/// `256 + (back >> 7)`.
static DIST_SYM: [u8; 512] = {
    let mut table = [0; 512];
    let mut back = 0;
    while back < 256 {
        table[back] = distance_symbol(back);
        back += 1;
    }
    while back < WINDOW {
        table[256 + (back >> 7)] = distance_symbol(back);
        back += 128;
    }
    table
};

/// The first value of each symbol, given how many extra bits each one carries. `last` is spelled
/// out because length 258 has a symbol of its own.
const fn bases<const N: usize>(extra: &[u8; N], first: usize, last: usize) -> [usize; N] {
    let mut table = [last; N];
    let (mut symbol, mut value) = (0, first);
    while symbol < N - 1 {
        table[symbol] = value;
        value += 1 << extra[symbol];
        symbol += 1;
    }
    table
}

const fn length_index(len: usize) -> u8 {
    let n = len - 3;
    if n < 8 {
        return n as u8;
    }
    if n >= 255 {
        return 28;
    }
    let extra = n.ilog2() as usize - 2;
    ((extra << 2) + (n >> extra)) as u8
}

const fn distance_symbol(back: usize) -> u8 {
    if back < 4 {
        return back as u8;
    }
    let extra = back.ilog2() as usize - 1;
    ((extra << 1) + (back >> extra)) as u8
}

#[inline(always)]
pub(crate) fn back_dist_index(back: usize) -> usize {
    let back = back & (WINDOW - 1);
    let index = if back < 256 { back } else { 256 + (back >> 7) };
    usize::from(DIST_SYM[index & 511])
}

#[inline(always)]
pub(crate) fn distance_index(dist: usize) -> usize {
    back_dist_index(dist - 1)
}

#[inline(always)]
pub(crate) fn pack_match(len: usize, dist_symbol: usize, dist: usize) -> u32 {
    ((253 + len) | ((dist - 1) << 9) | ((dist_symbol + 1) << 24)) as u32
}

#[inline(always)]
pub(crate) fn pack_pair(first: u64, second: u64) -> u32 {
    (first | (second << 23)) as u32 | TOK_PAIR
}

/// Multiplier that places a hash of the first `key` little-endian bytes (1..=8) in the highest
/// bits of the wrapping product.
#[inline(always)]
pub(crate) const fn hash_factor(key: u32) -> u64 {
    0x9e37_79b1_85eb_ca87 << (64 - key * 8)
}

/// Approximate `log2(x)` in 256ths of a bit, clamped to 24-bit counts.
#[inline(always)]
pub(crate) fn approx_log2(x: u32) -> u32 {
    // Exact: every integer up to 2^24 has an f32. Signed conversion vectorizes everywhere.
    let line = ((x.clamp(1, 0x00ff_ffff) as i32 as f32).to_bits() >> 15) - (127 << 8);
    let part = line & 255;
    line + ((part * (256 - part) * 88) >> 16)
}

#[inline(always)]
pub(crate) fn load_u64(data: &[u8], at: usize) -> u64 {
    let bytes: &[u8; 8] = data[at..at + 8].try_into().unwrap();
    u64::from_le_bytes(*bytes)
}

/// Bytes that match at `a` and `b`, from `start` (already known to match) up to `max`.
#[inline(always)]
pub(crate) fn extend_match(data: &[u8], a: usize, b: usize, start: usize, max: usize) -> usize {
    if start >= max {
        return start;
    }
    let (Some(left), Some(right)) = (data.get(a..a + max), data.get(b..b + max)) else {
        return start;
    };
    let mut len = start;
    while len + 8 <= max {
        let diff = load_u64(left, len) ^ load_u64(right, len);
        if diff != 0 {
            return len + (diff.trailing_zeros() >> 3) as usize;
        }
        len += 8;
    }
    while len < max && left[len] == right[len] {
        len += 1;
    }
    len
}

/// Longest match at `a` and `b` that the format and the input allow, given that the first
/// `start` bytes match.
#[inline(always)]
pub(crate) fn extend_to_limit(data: &[u8], a: usize, b: usize, start: usize) -> usize {
    let room = data.len().saturating_sub(a.max(b));
    extend_match(data, a, b, start, room.min(MAX_MATCH))
}

/// Match length (0..=8) of the eight bytes at `a` and `b`.
#[inline(always)]
pub(crate) fn match8(data: &[u8], a: usize, b: usize) -> usize {
    ((load_u64(data, a) ^ load_u64(data, b)).trailing_zeros() >> 3) as usize
}

/// Match length at `at` against `dist` bytes back. At least 16 bytes must follow `at`.
#[inline(always)]
pub(crate) fn match_len_fast(data: &[u8], at: usize, dist: usize) -> usize {
    let from = at - dist;
    if cfg!(target_arch = "x86_64") {
        // LLVM can lower this to byte compares and a movemask (one vector with
        // AVX2, two with SSE2). There is no branch at intermediate word boundaries.
        let Some(left) = data[at..].leading::<32>() else {
            return long_match(data, at, from, 0);
        };
        let right = data[from..].leading::<32>().unwrap();
        let mut mask = 0u32;
        for i in 0..32 {
            mask |= u32::from(left[i] != right[i]) << i;
        }
        if mask == 0 {
            long_match(data, at, from, 32)
        } else {
            mask.trailing_zeros() as usize
        }
    } else {
        // NEON has no direct equivalent of movemask. Compare two words together.
        let left = u128::from_le_bytes(data[at..at + 16].try_into().unwrap());
        let right = u128::from_le_bytes(data[from..from + 16].try_into().unwrap());
        let diff = left ^ right;
        if diff == 0 {
            long_match(data, at, from, 16)
        } else {
            (diff.trailing_zeros() >> 3) as usize
        }
    }
}

#[cold]
fn long_match(data: &[u8], at: usize, from: usize, start: usize) -> usize {
    extend_to_limit(data, at, from, start).min(MAX_MATCH)
}

#[cold]
pub(crate) fn is_all_byte(data: &[u8], byte: u8) -> bool {
    let mut chunks = data.chunks_exact(32);
    chunks.all(|c| c.iter().fold(0, |acc, &b| acc | (b ^ byte)) == 0)
        && chunks.remainder().iter().all(|&b| b == byte)
}

/// Least-significant-bit-first writer. `acc` holds fewer than eight pending bits between calls.
#[derive(Clone, Copy, Default)]
pub(crate) struct BitWriter {
    pub(crate) acc: u64,
    pub(crate) nb: u64,
    /// A streaming chunk ends a parser pass, but not the DEFLATE stream.
    pub(crate) more: bool,
}

impl BitWriter {
    /// Appends the low `n` bits of `value`, which must have no higher bits set.
    #[inline]
    pub(crate) fn put(&mut self, out: &mut Vec<u8>, value: u64, n: u64) {
        debug_assert!(n <= 56 && value >> n == 0);
        self.acc |= value << self.nb;
        self.nb += n;
        // At most 7 pending bits plus 56 new ones, so `whole` is at most 7.
        let whole = (self.nb >> 3) as usize;
        out.extend_from_slice(&self.acc.to_le_bytes()[..whole]);
        self.acc >>= whole * 8;
        self.nb &= 7;
    }

    pub(crate) fn flush(&mut self, out: &mut Vec<u8>) {
        if self.nb > 0 {
            out.push(self.acc as u8);
            self.acc = 0;
            self.nb = 0;
        }
    }
}
