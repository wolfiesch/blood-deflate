//! Levels 1 and 2: probe two adjacent hashes, then advance by two or eight on a miss.

use alloc::vec::Vec;

use crate::common::{
    distance_index, extend_to_limit, hash_factor, load_u64, pack_match, pack_pair, BitWriter,
    Histogram, Leading, ENC_STRETCH, ENC_TAIL, ENC_TAIL_32, LEN_SYM, MAX_MATCH, SYM_DIST,
    SYM_STRIDE, WINDOW,
};
use crate::tokens::TokStream;
use crate::{sized, Scratch};

const TAGGED: usize = 65_536;

pub(crate) fn deflate(
    w: &mut BitWriter,
    out: &mut Vec<u8>,
    data: &[u8],
    level: u8,
    scratch: &mut Scratch,
) {
    let denser = level == 2;
    match data.len() {
        ..=2_048 => encode::<2_048, false>(w, out, data, denser, scratch),
        2_049..=8_192 => encode::<8_192, false>(w, out, data, denser, scratch),
        _ if !denser => encode::<32_768, false>(w, out, data, denser, scratch),
        8_193..=WINDOW => encode::<16_384, false>(w, out, data, denser, scratch),
        32_769..=65_536 => encode::<32_768, true>(w, out, data, denser, scratch),
        _ => encode::<TAGGED, true>(w, out, data, denser, scratch),
    }
}

/// The wide level-2 tables skip the previous-byte insert after a match. Level 1 also
/// uses 32,768 slots, but retains the insert and a shorter literal tail.
fn encode<const N: usize, const WIDE: bool>(
    w: &mut BitWriter,
    out: &mut Vec<u8>,
    data: &[u8],
    denser: bool,
    scratch: &mut Scratch,
) {
    let (stretches, apart, marks, sparse_limit) = if N == TAGGED {
        (60, 4_096, 24, 126)
    } else if WIDE {
        (29, usize::MAX, 1, 116)
    } else if denser {
        (20, usize::MAX, 1, 121)
    } else {
        (61, 8_192, 16, 121)
    };
    // Longer keys are a little faster on repetitive input but miss too many short matches.
    let longest = if scratch.blood { 7 } else { 5 };
    let mut klen = u32::from(scratch.learned(5));
    let cap = data.len().min(stretches * ENC_STRETCH) + 2 * ENC_STRETCH;
    let need = cap + marks * SYM_STRIDE;
    let (table, slab) = if denser && N >= 16_384 {
        let reuse = scratch.slab.len() >= N + need;
        let (table, slab) = sized(&mut scratch.slab, N + need).split_at_mut(N);
        if reuse {
            table.fill(0);
        }
        (table, slab)
    } else {
        let reuse = scratch.entries.len() >= N;
        let table = sized(&mut scratch.entries, N);
        if reuse {
            table.fill(0);
        }
        (table, sized(&mut scratch.slab, need))
    };
    let table: &mut [u32; N] = table.try_into().unwrap();
    slab[cap..cap + SYM_STRIDE].fill(0);
    let start = scratch.prefix;
    let mut ts = TokStream::new(start, 0, cap, cap, apart, marks);
    let end = data.len() - if WIDE { ENC_TAIL_32 } else { ENC_TAIL };
    let mut key = hash_factor(klen);
    for pos in 0..start {
        note(table, load_u64(data, pos), key, pos);
    }
    let (mut at, mut since, mut tokens) = (start, start, 0);
    let mut rate = 0;
    let mut sparse = false;
    while at < end {
        if at - since >= WINDOW {
            let next = key_length(N == TAGGED, klen, tokens * 256 / (at - since)).min(longest);
            if next != klen {
                klen = next;
                key = hash_factor(klen);
                rehash(table, key, data, at);
            }
            since = at;
            tokens = 0;
        }
        let room = ENC_STRETCH + 9;
        if ts.cap - ts.count < room || ts.wants_mark() {
            ts.reserve(slab, w, out, data, at, room);
        }
        // Even on incompressible input, interleave short dense probes with sparse runs.
        sparse = rate >= sparse_limit && !sparse;
        let from = at;
        let dst = slab[ts.count..].leading_mut::<ENC_STRETCH>().unwrap();
        let (next, found) = if sparse {
            let stop = end.min(at + if WIDE { 512 } else { 256 });
            pairs::<N, WIDE, 8>(data, at, stop, key, table, dst, &mut ts.seen)
        } else {
            let most = if rate >= sparse_limit {
                16
            } else {
                ENC_STRETCH
            };
            let stop = end.min(at + most);
            pairs::<N, WIDE, 2>(data, at, stop, key, table, dst, &mut ts.seen)
        };
        at = next;
        ts.count += found;
        rate = found * 256 / (at - from);
        tokens += found;
    }
    ts.reserve(slab, w, out, data, at, data.len() - at);
    ts.literals(slab, &data[at..]);
    ts.finish(slab, w, out, data);
    scratch.learned = Some(klen as u8);
}

/// Tokens per 256 input bytes over the last window. Different thresholds for
/// growing and shrinking keep the key length stable near a boundary.
fn key_length(tagged: bool, current: u32, rate: usize) -> u32 {
    if tagged {
        let t3 = if current == 3 { 94 } else { 110 };
        let t4 = if current <= 4 { 70 } else { 88 };
        let t5 = if current <= 5 { 42 } else { 56 };
        let t6 = if current <= 6 { 20 } else { 32 };
        if rate > t3 {
            3
        } else if rate > t4 {
            4
        } else if rate > t5 {
            5
        } else if rate > t6 {
            6
        } else {
            7
        }
    } else {
        let t5 = if current == 5 { 56 } else { 70 };
        let t6 = if current == 7 { 37 } else { 28 };
        if rate > t5 {
            5
        } else if rate > t6 {
            6
        } else {
            7
        }
    }
}

/// A matching tag cancels on subtraction, leaving the distance modulo 2^32.
/// The largest table takes its tag from higher bits to discriminate short keys.
#[inline(always)]
fn note<const N: usize>(table: &mut [u32; N], word: u64, key: u64, at: usize) -> u32 {
    let hash = word.wrapping_mul(key);
    let (index, value) = if N == TAGGED {
        (hash, ((hash >> 16) as u32).wrapping_add(at as u32))
    } else {
        let h = hash.wrapping_add(at as u64);
        (h, h as u32)
    };
    let slot = (index >> (64 - N.trailing_zeros())) as usize;
    value.wrapping_sub(core::mem::replace(&mut table[slot & (N - 1)], value))
}

#[cold]
fn rehash<const N: usize>(table: &mut [u32; N], key: u64, data: &[u8], at: usize) {
    let step = if N == TAGGED { 2 } else { 4 };
    let from = at - WINDOW;
    let bytes = &data[from..at + 7];
    for i in (0..WINDOW).step_by(step) {
        note(table, load_u64(bytes, i), key, from + i);
    }
}

#[inline(always)]
fn probe<const N: usize>(table: &mut [u32; N], key: u64, word: u64, at: usize) -> (u32, u32) {
    // Keys are at most seven bytes, so one word covers both positions.
    let one = note(table, word, key, at);
    let two = note(table, word >> 8, key, at + 1);
    (one, two)
}

#[inline(always)]
fn candidate(data: &[u8], bytes: &[u8; 18], at: usize, more: usize, dist: u32) -> usize {
    let place = at + more;
    if dist.wrapping_sub(1) >= WINDOW as u32 || dist as usize > place {
        return 0;
    }
    let from = place - dist as usize;
    let other = data[from..].leading::<16>().unwrap();
    let first = load_u64(bytes, more) ^ load_u64(other, 0);
    if first != 0 {
        return (first.trailing_zeros() >> 3) as usize;
    }
    let second = load_u64(bytes, more + 8) ^ load_u64(other, 8);
    if second != 0 {
        8 + (second.trailing_zeros() >> 3) as usize
    } else {
        long_match(data, place, from).min(MAX_MATCH)
    }
}

#[cold]
fn long_match(data: &[u8], place: usize, from: usize) -> usize {
    extend_to_limit(data, place, from, 16)
}

#[inline(always)]
fn literal_pair(seen: &mut Histogram, a: u8, b: u8) -> u32 {
    seen[a as usize] = seen[a as usize].wrapping_add(1);
    seen[b as usize] = seen[b as usize].wrapping_add(1);
    pack_pair(u64::from(a), u64::from(b))
}

/// Each call covers at most one stretch. Even a final sparse miss can only
/// append four pairs, so the token cursor always fits in a stretch.
#[inline(never)]
fn pairs<const N: usize, const WIDE: bool, const STEP: usize>(
    data: &[u8],
    mut at: usize,
    stop: usize,
    key: u64,
    table: &mut [u32; N],
    dst: &mut [u32; ENC_STRETCH],
    seen: &mut Histogram,
) -> (usize, usize) {
    let lazy = N == TAGGED && STEP == 2;
    let min_len = if lazy { 3 } else { 4 };
    let mask = ENC_STRETCH - 1;
    let mut count = 0;
    let prev = at.saturating_sub(1);
    note(table, load_u64(data, prev), key, prev);
    let (mut one, mut two) = probe(table, key, load_u64(data, at), at);
    // The last probe can look two bytes ahead and compare sixteen bytes there.
    let mut remaining = &data[at..stop + ENC_TAIL];
    while let Some(bytes) = remaining.leading::<18>() {
        let first = one.wrapping_sub(1) < WINDOW as u32;
        let mut dist = if first { one } else { two };
        let mut more = usize::from(!first);
        let mut len = candidate(data, bytes, at, more, dist);
        // Even a winning match must insert both lookahead positions: the next
        // match can observe them, including after a sparse jump backwards.
        let next = probe(table, key, load_u64(bytes, STEP), at + STEP);
        if len < min_len {
            for i in 0..STEP / 2 {
                dst[(count + i) & mask] = literal_pair(seen, bytes[2 * i], bytes[2 * i + 1]);
            }
            count += STEP / 2;
            at += STEP;
            remaining = &remaining[STEP..];
            (one, two) = next;
            continue;
        }
        if lazy && len < 24 {
            let other = if first { two } else { next.0 };
            let longer = candidate(data, bytes, at, more + 1, other);
            if longer > len {
                len = longer;
                dist = other;
                more += 1;
            }
        }
        if more == 2 {
            dst[count & mask] = literal_pair(seen, bytes[0], bytes[1]);
            count += 1;
        } else if more == 1 {
            let byte = bytes[0];
            seen[byte as usize] = seen[byte as usize].wrapping_add(1);
            dst[count & mask] = u32::from(byte);
            count += 1;
        }
        let di = distance_index(dist as usize);
        let li = usize::from(LEN_SYM[len]);
        dst[count & mask] = pack_match(len, di, dist as usize);
        count += 1;
        seen[257 + li] = seen[257 + li].wrapping_add(1);
        seen[SYM_DIST + di] = seen[SYM_DIST + di].wrapping_add(1);
        let advance = more + len;
        at += advance;
        if advance >= remaining.len() - ENC_TAIL {
            break;
        }
        if lazy {
            probe(table, key, load_u64(remaining, advance - 2), at - 2);
        } else if !WIDE {
            note(table, load_u64(remaining, advance - 1), key, at - 1);
        }
        remaining = &remaining[advance..];
        (one, two) = probe(table, key, load_u64(remaining, 0), at);
        if len == MAX_MATCH {
            one = dist;
        }
    }
    (at, count)
}
