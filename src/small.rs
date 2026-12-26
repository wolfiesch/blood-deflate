//! Inputs of at most 1,024 bytes, the same at every level from 1 to 10.

use alloc::vec::Vec;

use crate::common::{
    distance_index, extend_match, hash_factor, load_u64, pack_match, pack_pair, BitWriter, Leading,
    LEN_SYM, MAX_MATCH, WINDOW,
};
use crate::huff::{emit_block_choice, BlockPlan, FIXED_LITERALS};

/// Fewer than four bytes: one fixed-Huffman block of literals.
pub(crate) fn tiny(w: &mut BitWriter, out: &mut Vec<u8>, input: &[u8]) {
    w.put(out, 2 | u64::from(!w.more), 3);
    for &b in input {
        let code = u64::from(FIXED_LITERALS[usize::from(b)]);
        w.put(out, code >> 4, code & 15);
    }
    w.put(out, 0, 7);
}

pub(crate) fn small(
    w: &mut BitWriter,
    out: &mut Vec<u8>,
    input: &[u8],
    scratch: &mut crate::Scratch,
) {
    if scratch.prefix > 0 {
        // Prefix plus payload fits u16, even with a full 32 KiB dictionary.
        let slots = input.len().next_power_of_two();
        let links = crate::sized(&mut scratch.links, slots + input.len());
        let (head, prev) = links.split_at_mut(slots);
        head.fill(0);
        let shift = 64 - slots.trailing_zeros();
        for (at, (prev, bytes)) in prev.iter_mut().zip(input.windows(3)).enumerate() {
            let word = u64::from(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], 0]));
            let hash = word.wrapping_mul(hash_factor(3)) >> shift;
            let slot = &mut head[hash as usize & (slots - 1)];
            *prev = *slot;
            *slot = at as u16;
        }
        encode::<1024, false>(w, out, input, scratch.prefix, Chains { prev });
    } else if input.len() <= 256 {
        direct::<256>(w, out, input);
    } else {
        direct::<1024>(w, out, input);
    }
}

// Without a prefix the links need only ten bits. Mark a possible match if we have
// seen the same hash including three more bits, even at position zero. Keep every
// link in the original bucket: collisions still count against both search limits.
const POSSIBLE: u16 = 1 << 15;

fn direct<const N: usize>(w: &mut BitWriter, out: &mut Vec<u8>, input: &[u8]) {
    let mut head = [0u16; N];
    let mut seen = [[0u8; 8]; N];
    let mut prev = [0u16; N];
    let shift = 64 - N.trailing_zeros() - 3;
    for (at, (link, bytes)) in prev.iter_mut().zip(input.windows(3)).enumerate() {
        let word = u64::from(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], 0]));
        let hash = (word.wrapping_mul(hash_factor(3)) >> shift) as usize;
        let bucket = (hash >> 3) & (N - 1);
        let flag = &mut seen[bucket][hash & 7];
        *link = head[bucket] | (u16::from(*flag) * POSSIBLE);
        *flag = 1;
        head[bucket] = at as u16;
    }
    encode::<N, true>(w, out, input, 0, Chains { prev: &prev });
}

struct Chains<'a, const TAGGED: bool> {
    prev: &'a [u16],
}

impl<const TAGGED: bool> Chains<'_, TAGGED> {
    #[inline(always)]
    fn previous(&self, i: usize) -> usize {
        let link = self.prev[i];
        usize::from(if TAGGED { link & !POSSIBLE } else { link })
    }

    #[inline(always)]
    fn miss(&self, at: usize) -> bool {
        TAGGED && self.prev[at] & POSSIBLE == 0
    }

    /// Longest then nearest among the first `limit` links. Position zero links
    /// to itself, so a second comparison there cannot change the winner.
    #[inline(always)]
    fn find(&self, input: &[u8], at: usize, limit: usize) -> (usize, usize) {
        if self.miss(at) {
            return (2, 0);
        }
        let Some(&word) = input[at..].leading::<8>() else {
            return self.search(input, at, limit);
        };
        let word = u64::from_le_bytes(word);
        let (mut best, mut dist) = (2, 0);
        let mut from = self.previous(at);
        if !TAGGED && from == 0 && (word ^ load_u64(input, 0)) & 0x00ff_ffff != 0 {
            return (2, 0);
        }
        for _ in 0..limit / 2 {
            let mut last = 0;
            for _ in 0..2 {
                let len = ((word ^ load_u64(input, from)).trailing_zeros() >> 3) as usize;
                if len > best {
                    best = len;
                    dist = at - from;
                }
                last = from;
                from = self.previous(from);
            }
            if last == 0 || best == 8 {
                break;
            }
        }
        // Longer matches need extending. A prefix can also put the winner
        // outside the window; search again with the distance limit in force.
        if best < 8 && dist <= WINDOW {
            (best, dist)
        } else {
            self.search(input, at, limit)
        }
    }

    /// Full search, also used where fewer than eight bytes remain.
    fn search(&self, input: &[u8], at: usize, limit: usize) -> (usize, usize) {
        let max = (input.len() - at).min(MAX_MATCH);
        let (mut best, mut dist) = (2, 0);
        let mut from = self.previous(at);
        for _ in 0..limit {
            let back = at - from;
            if back == 0 || back > WINDOW {
                break;
            }
            if input[from + best] == input[at + best] {
                let len = extend_match(input, at, from, 0, max);
                if len > best {
                    best = len;
                    dist = back;
                    if best == max {
                        break;
                    }
                }
            }
            if from == 0 {
                break;
            }
            from = self.previous(from);
        }
        (best, dist)
    }
}

fn encode<const N: usize, const TAGGED: bool>(
    w: &mut BitWriter,
    out: &mut Vec<u8>,
    input: &[u8],
    start: usize,
    chains: Chains<'_, TAGGED>,
) {
    let mut tokens = [0; N];
    let mut lit = [0; 286];
    let mut dist = [0; 30];
    lit[256] = 1;
    let mut count = 0;
    let mut at = start;
    let end = input.len() - 2;
    while at < end {
        let (mut len, mut distance) = chains.find(input, at, 24);
        if len < 3 {
            let a = input[at];
            lit[usize::from(a)] += 1;
            at += 1;
            // The unlinked tail is zero, so the first tail byte can pair too.
            tokens[count] = if chains.miss(at) {
                let b = input[at];
                lit[usize::from(b)] += 1;
                at += 1;
                pack_pair(u64::from(a), u64::from(b))
            } else {
                u32::from(a)
            };
            count += 1;
            continue;
        }

        if at + 1 < end && len < 64 {
            let (more, nearer) = chains.find(input, at + 1, 8);
            if more > len + 1 || (more == len + 1 && nearer < distance) {
                let b = input[at];
                lit[usize::from(b)] += 1;
                tokens[count] = u32::from(b);
                count += 1;
                at += 1;
                len = more;
                distance = nearer;
            }
        }
        at += len;
        let symbol = distance_index(distance);
        lit[257 + usize::from(LEN_SYM[len])] += 1;
        dist[symbol] += 1;
        tokens[count] = pack_match(len, symbol, distance);
        count += 1;
    }
    for &b in &input[at..] {
        lit[usize::from(b)] += 1;
        tokens[count] = u32::from(b);
        count += 1;
    }
    emit_block_choice(
        w,
        out,
        input,
        start,
        input.len(),
        true,
        &tokens[..count],
        &lit,
        &dist,
        &mut BlockPlan::new(),
    );
}
