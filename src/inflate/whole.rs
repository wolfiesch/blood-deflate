// One lookup for up to two literals or a whole short match. The entries and the
// loop follow libdeflate's decompress_template.h, Copyright 2016 Eric Biggers,
// MIT, see THIRD-PARTY-NOTICES.md.
use super::history::{copy_roomy, Run, ROOM, SLACK};
use super::huffman::{Bits, Tables, DISTANCES, END, LITERAL, LITERALS, SPECIAL};
use super::{rarely, Error, Span, State};

const ROOT: u32 = 12;
const SIZE: usize = 1 << ROOT;

/// Totals from here on are not whole steps. It is a multiple of 64, so shifts
/// ignore it.
const SPLIT: u8 = 128;
const SPLIT_TOTAL: u32 = SPLIT as u32;

/// Matches up to this long are copied at once, from at least as far back.
const SHORT: usize = 16;

/// Literals also copy, from this far back or one more. The result is ignored.
const AWAY: u64 = 128;
/// So this much output has to come first.
pub(crate) const BEFORE: usize = AWAY as usize + 1;

/// Indexed by the next bits. The next lookup waits only for the total, so the
/// totals are kept apart, where they take less of the cache.
pub(crate) struct Steps {
    /// Below `SPLIT`, the bits of a whole step. `SPLIT` itself marks codes that
    /// `Tables` has to look up. Above it, a match length with this many bits.
    totals: [u8; SIZE],
    entries: [Step; SIZE],
}

/// Written as one little-endian word, but read field by field, which takes
/// fewer instructions than taking a word apart:
///   bytes 0 and 1  the literals, or a mask for the extra bits
///   bytes 2 and 3  base of the distance, or of the length if only that is known
///   byte 4         where the extra bits are
///   byte 5         how many literals
///   byte 6         how much output the step makes
#[derive(Clone, Copy)]
struct Step([u8; 8]);

impl Step {
    /// Without the literals.
    const fn literals(count: u64) -> u64 {
        // The top bit of the input decides between `AWAY` and one more.
        AWAY << 16 | 63 << 32 | count << 40 | count << 48
    }

    /// The number that `entry`, looked up `skipped` bits into the input, codes.
    fn number(entry: u32, skipped: u32, made: usize) -> Self {
        let width = entry >> 8 & 15;
        let mask = (1u64 << ((entry & 0xff) - width)) - 1;
        let base = u64::from(entry >> 16);
        let shift = u64::from(skipped + width);
        Self((mask | base << 16 | shift << 32 | (made as u64) << 48).to_le_bytes())
    }

    #[inline(always)]
    fn low(&self) -> u16 {
        u16::from_le_bytes([self.0[0], self.0[1]])
    }

    #[inline(always)]
    fn value(&self, word: u64) -> usize {
        let extra = word.wrapping_shr(self.0[4].into()) as u16 & self.low();
        usize::from(u16::from_le_bytes([self.0[2], self.0[3]])) + usize::from(extra)
    }

    // The masks change nothing. They show the compiler small bounds.
    #[inline(always)]
    fn count(&self) -> usize {
        usize::from(self.0[5] & 3)
    }

    #[inline(always)]
    fn made(&self) -> usize {
        usize::from(self.0[6] & 31)
    }
}

impl Steps {
    pub(crate) const EMPTY: Self = Self {
        totals: [SPLIT; SIZE],
        entries: [Step([0; 8]); SIZE],
    };

    #[inline(always)]
    fn total(&self, word: u64) -> u32 {
        self.totals[word as usize & (SIZE - 1)].into()
    }

    #[inline(always)]
    fn step(&self, word: u64) -> &Step {
        &self.entries[word as usize & (SIZE - 1)]
    }

    /// Combine the codes with these widths, which must be valid. Distances
    /// beyond `window` stay with `Tables`, which rejects them.
    pub(crate) fn build(&mut self, lit: &[u8], dist: &[u8], window: usize) {
        let (literals, others) = lit.split_at(256);
        let mut codes = Codes::new(lit);
        let literals = Group::<256>::new(literals, 0, &mut codes);
        // The end of the block stays with `Tables`.
        codes.next(others[0]);
        let mut lengths = [(0, Step([0; 8]), 0); 29];
        let mut shorts = [(0, 0, 0); 14];
        let mut used = 0;
        for (i, (&width, length)) in others[1..].iter().zip(&mut lengths).enumerate() {
            let code = codes.next(width);
            if width == 0 || u32::from(width) > ROOT {
                continue;
            }
            let entry = LITERALS[257 + i] + u32::from(width) * 0x101;
            *length = (width, Step::number(entry, 0, 0), code);
            let base = (entry >> 16) as usize;
            for extra in 0..1 << ((entry & 0xff) - u32::from(width)) {
                if base + extra <= SHORT {
                    shorts[used] = (entry & 0xff, code | extra << width, base + extra);
                    used += 1;
                }
            }
        }
        let known = dist.len().min(2 * window.ilog2() as usize);
        let mut codes = Codes::new(dist);
        for &width in &dist[..known.min(FAR)] {
            codes.next(width);
        }
        let distances = Group::<32>::new(&dist[known.min(FAR)..known], FAR, &mut codes);

        // Double the table for each width, then write what has that width. So
        // every distinct entry is written once and then replicated in bulk.
        self.totals[0] = SPLIT;
        self.entries[0] = Step([0; 8]);
        for width in 1..=ROOT as usize {
            let half = 1 << (width - 1);
            self.totals.copy_within(..half, half);
            self.entries.copy_within(..half, half);
            for &(code, byte) in literals.of(width) {
                let step = Step::literals(1) | u64::from(byte);
                self.set(code.into(), width as u8, Step(step.to_le_bytes()));
            }
            for &(own, step, code) in &lengths {
                if usize::from(own) == width {
                    let extra = step.low().count_ones() as u8;
                    self.set(code, SPLIT + own + extra, step);
                }
            }
            for first in 1..width {
                let (firsts, seconds) = (literals.of(first), literals.of(width - first));
                // Long inner loops, as leaving each is hard to predict.
                if firsts.len() < seconds.len() {
                    for &(low, byte) in firsts {
                        let step = Step::literals(2) | u64::from(byte);
                        for &(high, next) in seconds {
                            let code = usize::from(low) | usize::from(high) << first;
                            let step = step | u64::from(next) << 8;
                            self.set(code, width as u8, Step(step.to_le_bytes()));
                        }
                    }
                } else {
                    for &(high, next) in seconds {
                        let step = Step::literals(2) | u64::from(next) << 8;
                        for &(low, byte) in firsts {
                            let code = usize::from(low) | usize::from(high) << first;
                            let step = step | u64::from(byte);
                            self.set(code, width as u8, Step(step.to_le_bytes()));
                        }
                    }
                }
            }
            for &(bits, low, length) in &shorts[..used] {
                let Some(rest @ 1..) = width.checked_sub(bits as usize) else {
                    continue;
                };
                for &(high, symbol) in distances.of(rest) {
                    let entry = DISTANCES[usize::from(symbol)] + rest as u32 * 0x101;
                    let code = low | usize::from(high) << bits;
                    let total = bits + (entry & 0xff);
                    self.set(code, total as u8, Step::number(entry, bits, length));
                }
            }
        }
    }

    #[inline(always)]
    fn set(&mut self, code: usize, total: u8, step: Step) {
        self.totals[code & (SIZE - 1)] = total;
        self.entries[code & (SIZE - 1)] = step;
    }
}

/// The first distance symbol whose base is at least `SHORT`.
const FAR: usize = 8;

/// Hands out the codes of one alphabet, in the order of its symbols.
struct Codes([u16; 16]);

impl Codes {
    fn new(widths: &[u8]) -> Self {
        let mut counts = [0u16; 16];
        for &width in widths {
            counts[usize::from(width & 15)] += 1;
        }
        counts[0] = 0;
        let mut code = 0u16;
        for count in &mut counts {
            let first = code;
            code = first.wrapping_add(*count).wrapping_mul(2);
            *count = first;
        }
        Self(counts)
    }

    /// Bit-reversed, as it appears in the stream.
    #[inline(always)]
    fn next(&mut self, width: u8) -> usize {
        let next = &mut self.0[usize::from(width & 15)];
        let code = *next;
        *next = code.wrapping_add(1);
        usize::from(code.reverse_bits().wrapping_shr(16 - u32::from(width)))
    }
}

/// Codes and their symbols, sorted by width. Leaves out widths above `ROOT`.
struct Group<const N: usize> {
    codes: [(u16, u8); N],
    ends: [u16; 16],
}

impl<const N: usize> Group<N> {
    fn new(widths: &[u8], from: usize, codes: &mut Codes) -> Self {
        let mut ends = [0u16; 16];
        for &width in widths {
            ends[usize::from(width & 15)] += 1;
        }
        ends[0] = 0;
        let mut sum = 0;
        for end in &mut ends {
            let start = sum;
            sum += *end;
            *end = start;
        }
        let mut group = Self {
            codes: [(0, 0); N],
            ends,
        };
        for (i, &width) in widths.iter().enumerate() {
            if width != 0 {
                let at = &mut group.ends[usize::from(width & 15)];
                group.codes[usize::from(*at)] = (codes.next(width) as u16, (from + i) as u8);
                *at += 1;
            }
        }
        group
    }

    fn of(&self, width: usize) -> &[(u16, u8)] {
        &self.codes[self.ends[width - 1].into()..self.ends[width].into()]
    }
}

/// Like `codes`, for `steps` built from `tables`. Needs `BEFORE` bytes of output
/// before `span.at`, and returns at once without them.
#[inline(never)]
pub(super) fn codes(span: &mut Span<'_, '_>, tables: &Tables, steps: &Steps) {
    // Locals stay in registers.
    let (mut bits, mut rest, mut at) = (span.bits, span.input, span.at);
    // As in the other loop, start a step only before the limit.
    let most = span.buffer.len().min(span.limit + ROOM - 1);
    let out = &mut span.buffer[..most];
    let Some(end) = out.len().checked_sub(ROOM) else {
        return;
    };
    if rest.len() < 16 || at > end || at < BEFORE {
        return;
    }
    bits.fill(&mut rest);
    let mut total = steps.total(bits.word);
    let mut run = Run::default();
    // At the top, `total` is for the unread bits and at least 56 are held.
    span.next = loop {
        if rest.len() < 16 || at > end {
            break Ok(State::Codes);
        }
        // Whole steps take at most 25 bits, so two leave enough for a lookup.
        if total < SPLIT_TOTAL {
            macro_rules! whole {
                () => {
                    let word = bits.word;
                    bits.consume(total);
                    total = steps.total(bits.word);
                    let step = steps.step(word);
                    // Copy over the literals or after them, every time, to avoid
                    // a branch that is hard to predict. Too great a distance
                    // wraps around, so one check covers it and the end.
                    let (count, distance) = (step.count(), step.value(word));
                    let from = (at + count).wrapping_sub(distance);
                    if from > out.len() - SHORT {
                        break Err(Error::Malformed);
                    }
                    out[at..at + 2].copy_from_slice(&step.low().to_le_bytes());
                    out.copy_within(from..from + SHORT, at + count);
                    at += step.made();
                };
            }
            whole!();
            if total < SPLIT_TOTAL {
                whole!();
            }
            bits.fill(&mut rest);
            continue;
        }
        let word = bits.word;
        let length;
        if total == SPLIT_TOTAL {
            rarely();
            let entry = tables.lit.resolve(tables.lit.root::<true>(word), word);
            bits.consume(entry);
            if entry & LITERAL != 0 {
                out[at] = (entry >> 16) as u8;
                at += 1;
                total = steps.total(bits.word);
                bits.fill(&mut rest);
                continue;
            }
            if entry & SPECIAL != 0 {
                if entry & END == 0 {
                    break Err(Error::Malformed);
                }
                break Ok(State::EndBlock);
            }
            length = Bits::value_in(word, entry);
        } else {
            bits.consume(total - SPLIT_TOTAL);
            length = steps.step(word).value(word);
        }
        // Of 64 bits, a length takes at most 20 and a distance 28. That leaves
        // enough for the next lookup.
        let mut entry = tables.dist.root::<true>(bits.word);
        if entry & SPECIAL != 0 {
            rarely();
            entry = tables.dist.resolve(entry, bits.word);
            if entry & SPECIAL != 0 {
                break Err(Error::Malformed);
            }
        }
        let word = bits.word;
        bits.consume(entry);
        total = steps.total(bits.word);
        let distance = Bits::value_in(word, entry);
        if distance > at {
            break Err(Error::Malformed);
        }
        bits.fill(&mut rest);
        if distance >= FAST {
            copy_far(out, at, distance, length);
        } else {
            copy_roomy(out, &mut run, at, distance, length);
        }
        at += length;
    };
    (span.bits, span.input, span.at) = (bits, rest, at);
}

/// Like `copy_roomy`, for a distance of at least `FAST`.
#[inline(always)]
fn copy_far(out: &mut [u8], at: usize, distance: usize, length: usize) {
    let from = at - distance;
    out.copy_within(from..from + FAST, at);
    let mut i = FAST;
    while i < length {
        out.copy_within(from + i..from + i + FAST, at + i);
        i += FAST;
    }
}

/// One copy of this size covers most matches.
const FAST: usize = SLACK;
