//! Inputs of at most 1,024 bytes, the same at every level from 1 to 10.

use alloc::vec::Vec;

use crate::common::{
    distance_index, extend_match, hash_factor, pack_match, BitWriter, Leading, LEN_SYM, MAX_MATCH,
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
        head.fill(u16::MAX);
        encode::<1_024>(w, out, input, scratch.prefix, Chains { head, prev });
    } else if input.len() <= 256 {
        encode::<256>(
            w,
            out,
            input,
            0,
            Chains {
                head: &mut [u16::MAX; 256],
                prev: &mut [0; 256],
            },
        );
    } else {
        encode::<1_024>(
            w,
            out,
            input,
            0,
            Chains {
                head: &mut [u16::MAX; 1024],
                prev: &mut [0; 1024],
            },
        );
    }
}

struct Chains<'a> {
    head: &'a mut [u16],
    prev: &'a mut [u16],
}

impl Chains<'_> {
    #[inline]
    fn insert(&mut self, input: &[u8], at: usize) {
        let &[a, b, c] = input[at..].leading().unwrap();
        let word = u64::from(u32::from_le_bytes([a, b, c, 0]));
        let slots = self.head.len();
        let hash = word.wrapping_mul(hash_factor(3)) >> (64 - slots.trailing_zeros());
        let slot = &mut self.head[hash as usize & (slots - 1)];
        self.prev[at] = *slot;
        *slot = at as u16;
    }

    fn find(&self, input: &[u8], at: usize, limit: usize) -> (usize, usize) {
        let max = (input.len() - at).min(MAX_MATCH);
        let mut best = 2;
        let mut dist = 0;
        let mut link = self.prev[at];
        for _ in 0..limit {
            if link == u16::MAX {
                break;
            }
            let from = usize::from(link);
            if at - from > crate::common::WINDOW {
                break;
            }
            if input[from + best] == input[at + best] && input[from..from + 3] == input[at..at + 3]
            {
                let len = extend_match(input, at, from, 3, max);
                if len > best {
                    best = len;
                    dist = at - from;
                    if best == max {
                        break;
                    }
                }
            }
            link = self.prev[from];
        }
        (best, dist)
    }
}

fn encode<const N: usize>(
    w: &mut BitWriter,
    out: &mut Vec<u8>,
    input: &[u8],
    start: usize,
    mut chains: Chains<'_>,
) {
    for pos in 0..start {
        chains.insert(input, pos);
    }
    let mut tokens = [0; N];
    let mut lit = [0; 286];
    let mut dist = [0; 30];
    lit[256] = 1;
    let mut count = 0;
    let mut at = start;
    let end = input.len() - 2;
    while at < end {
        chains.insert(input, at);
        let (mut len, mut distance) = chains.find(input, at, 24);
        if len < 3 {
            let b = input[at];
            lit[usize::from(b)] += 1;
            tokens[count] = u32::from(b);
            count += 1;
            at += 1;
            continue;
        }

        // The lookahead position stays linked even when we keep the first match.
        let mut next = at + 1;
        if next < end && len < 64 {
            chains.insert(input, next);
            let (more, nearer) = chains.find(input, next, 8);
            next += 1;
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
        for pos in next..end.min(at) {
            chains.insert(input, pos);
        }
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
