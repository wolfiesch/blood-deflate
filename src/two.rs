//! Level 3: a short-key and a long-key hash table, greedy matches.

use alloc::vec::Vec;

use crate::common::{
    hash_factor, load_u64, match_len_fast, BitWriter, Leading, ENC_STRETCH, ENC_TAIL, ENC_TAIL_32,
    SYM_STRIDE, WINDOW,
};
use crate::tokens::TokStream;
use crate::{sized, Scratch};

pub(crate) fn deflate(w: &mut BitWriter, out: &mut Vec<u8>, data: &[u8], scratch: &mut Scratch) {
    match data.len() {
        ..=2_048 => encode::<2_048>(w, out, data, scratch),
        2_049..=4_096 => encode::<4_096>(w, out, data, scratch),
        4_097..=8_192 => encode::<8_192>(w, out, data, scratch),
        8_193..=16_384 => encode::<16_384>(w, out, data, scratch),
        _ => encode::<WINDOW>(w, out, data, scratch),
    }
}

struct Table<'a, const N: usize> {
    slots: &'a mut [u32; N],
    factor: u64,
}

impl<const N: usize> Table<'_, N> {
    /// A position biased by the hash lets one subtraction reject most collisions and
    /// recover distance minus one. Even small tables take their slot from the same 15 bits.
    #[inline(always)]
    fn note(&mut self, word: u64, at: usize) -> usize {
        let hash = word.wrapping_mul(self.factor);
        let slot = &mut self.slots[(hash >> 49) as usize & (N - 1)];
        let value = ((hash >> 16) as u32).wrapping_add(at as u32);
        let back = value.wrapping_sub(*slot);
        *slot = value.wrapping_add(1);
        back as usize
    }
}

/// Change key lengths only when the recent token rate clears the threshold by an eighth.
fn next_class(class: usize, rate: usize, last: usize) -> usize {
    let thresholds = [110, 70, 33];
    if class > 0 {
        let high = thresholds[class - 1];
        if rate > high + (high >> 3) {
            return class - 1;
        }
    }
    if class < last {
        let low = thresholds[class];
        if rate < low - (low >> 3) {
            return class + 1;
        }
    }
    class
}

fn encode<const N: usize>(
    w: &mut BitWriter,
    out: &mut Vec<u8>,
    data: &[u8],
    scratch: &mut Scratch,
) {
    const MARKS: usize = 36;
    let n = data.len();
    // Keys of five bytes and up miss too many short matches on repetitive input.
    let last_class = if scratch.blood { 3 } else { 1 };
    let mut class = usize::from(scratch.learned(1));
    let cap = n.min(61 * ENC_STRETCH) + 2 * ENC_STRETCH;
    let slab = sized(&mut scratch.slab, N * 2 + cap + MARKS * SYM_STRIDE);
    let (short, slab) = slab.split_leading_mut::<N>().unwrap();
    let (long, slab) = slab.split_leading_mut::<N>().unwrap();
    short.fill(0);
    long.fill(0);
    slab[cap..cap + SYM_STRIDE].fill(0);
    let start = scratch.prefix;
    let mut ts = TokStream::new(start, 0, cap, cap, 2_048, MARKS);
    let factors = |class: usize| {
        let key = 3 + class as u32;
        (hash_factor(key), hash_factor((2 * key - 1).min(8)))
    };
    let (short_factor, long_factor) = factors(class);
    let mut short = Table {
        slots: short,
        factor: short_factor,
    };
    let mut long = Table {
        slots: long,
        factor: long_factor,
    };
    for pos in 0..start {
        let word = load_u64(data, pos);
        short.note(word, pos);
        long.note(word, pos);
    }
    let (mut at, mut since, mut tokens) = (start, start, 0);
    while n - at > ENC_TAIL {
        if at - since >= WINDOW {
            let new_class = next_class(class, tokens * 256 / (at - since), last_class);
            if new_class != class {
                class = new_class;
                (short.factor, long.factor) = factors(class);
                for pos in at - WINDOW..at {
                    let word = load_u64(data, pos);
                    short.note(word, pos);
                    long.note(word, pos);
                }
            }
            since = at;
            tokens = 0;
        }
        // Preserve Blood's stretch boundaries even for the final short probe.
        let guard = if N == WINDOW && n - at > ENC_TAIL_32 {
            ENC_TAIL_32
        } else {
            ENC_TAIL
        };
        let stop = (at + ENC_STRETCH).min(n - guard);
        ts.reserve(slab, w, out, data, at, ENC_STRETCH + 2);
        let before = ts.count;
        at = stretch(data, at, stop, &mut short, &mut long, slab, &mut ts);
        tokens += ts.count - before;
    }
    ts.reserve(slab, w, out, data, at, n - at);
    ts.literals(slab, &data[at..]);
    ts.finish(slab, w, out, data);
    scratch.learned = Some(class as u8);
}

fn stretch<const N: usize>(
    data: &[u8],
    mut at: usize,
    stop: usize,
    short: &mut Table<'_, N>,
    long: &mut Table<'_, N>,
    slab: &mut [u32],
    ts: &mut TokStream,
) -> usize {
    // Keep the hash loads on a separate cursor from the 32-byte comparisons.
    // Otherwise LLVM can rebuild a vector a byte at a time from the hash word.
    let mut remaining = &data[at..stop + ENC_TAIL];
    while let Some(bytes) = remaining.leading::<18>() {
        let word = load_u64(bytes, 0);
        let near = short.note(word, at);
        let far = long.note(word, at);
        let mut back = if far < WINDOW { far } else { near };
        if back < WINDOW && back < at {
            let mut len = match_len_fast(data, at, back + 1);
            let next = load_u64(bytes, 1);
            let other = long.note(next, at + 1);
            if other < WINDOW && other != back && len < 32 && other <= at {
                let more = match_len_fast(data, at + 1, other + 1);
                if more > len {
                    ts.literal(slab, bytes[0]);
                    at += 1;
                    remaining = &remaining[1..];
                    back = other;
                    len = more;
                    short.note(next, at);
                }
            }
            if len >= 3 {
                ts.push_match(slab, back + 1, len);
                let end = at + len;
                if end <= data.len() - 8 {
                    short.note(load_u64(data, at + 1), at + 1);
                    let second = load_u64(data, at + 2);
                    short.note(second, at + 2);
                    long.note(second, at + 2);
                    // A three-byte match must leave the next probe's slot untouched.
                    if len >= 4 {
                        let penultimate = load_u64(data, end - 2);
                        let last = load_u64(data, end - 1);
                        short.note(penultimate, end - 2);
                        short.note(last, end - 1);
                        long.note(load_u64(data, at + 3), at + 3);
                        long.note(load_u64(data, end - 3), end - 3);
                        long.note(penultimate, end - 2);
                        long.note(last, end - 1);
                    }
                }
                at = end;
                if at >= stop {
                    break;
                }
                remaining = &remaining[len..];
                continue;
            }
        }
        ts.literal(slab, remaining[0]);
        at += 1;
        remaining = &remaining[1..];
    }
    at
}
