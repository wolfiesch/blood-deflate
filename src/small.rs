//! Inputs of at most 1,024 bytes, the same at every level from 1 to 10.

use alloc::vec::Vec;

use crate::common::{
    distance_index, extend_match, hash_factor, load_u64, pack_match, BitWriter, Leading, LEN_SYM,
    MAX_MATCH, WINDOW,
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
        encode::<1_024>(w, out, input, scratch.prefix, Chains { head, prev });
    } else if input.len() <= 256 {
        encode::<256>(
            w,
            out,
            input,
            0,
            Chains {
                head: &mut [0; 256],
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
                head: &mut [0; 1024],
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

    /// The longest and then nearest match among the first `limit` links. Every chain ends at
    /// position 0, which links to itself. Extra visits there are harmless: if its first three
    /// bytes match, it really is on the chain. So several links can go by between branches.
    fn find(&self, input: &[u8], at: usize, limit: usize) -> (usize, usize) {
        const STEPS: usize = 2;
        let Some(&word) = input[at..].leading::<8>() else {
            return self.search(input, at, limit);
        };
        let word = u64::from_le_bytes(word);
        let (mut best, mut dist) = (2, 0);
        let mut from = usize::from(self.prev[at]);
        for _ in 0..limit / STEPS {
            let mut last = 0;
            for _ in 0..STEPS {
                let len = ((word ^ load_u64(input, from)).trailing_zeros() >> 3) as usize;
                let back = at - from;
                let better = (len > best) & (back <= WINDOW);
                best = if better { len } else { best };
                dist = if better { back } else { dist };
                last = from;
                from = usize::from(self.prev[from]);
            }
            if last == 0 {
                break;
            }
        }
        if best < 8 {
            (best, dist)
        } else {
            self.search(input, at, limit)
        }
    }

    /// `find` for matches of eight bytes or more, and near the end of the input.
    fn search(&self, input: &[u8], at: usize, limit: usize) -> (usize, usize) {
        let max = (input.len() - at).min(MAX_MATCH);
        let (mut best, mut dist) = (2, 0);
        let mut from = usize::from(self.prev[at]);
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
            from = usize::from(self.prev[from]);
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
