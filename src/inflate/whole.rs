// One lookup for up to two literals or a whole short match. The entries and the
// loop follow libdeflate's decompress_template.h, Copyright 2016 Eric Biggers,
// MIT, see THIRD-PARTY-NOTICES.md.
use super::history::{copy_roomy, Run, LONGEST, ROOM, SLACK, WINDOW};
use super::huffman::{following, Bits, Order, Tables};
use super::huffman::{DISTANCES, END, LITERAL, LITERALS, SPECIAL};
use super::{rarely, Error, Span, State};

/// The most bits looked up at once.
const ROOT: usize = 12;
const SIZE: usize = 1 << ROOT;

/// How many bits to look up at once if matches of up to `most` bytes are whole
/// steps. A larger table takes longer to build and more of the cache. It pays
/// off where it turns many more matches into whole steps, which are mostly the
/// blocks with many long ones.
const fn root(most: usize) -> usize {
    if most == LONG {
        ROOT
    } else {
        ROOT - 1
    }
}

/// Totals from here on are not whole steps. It is a multiple of 64, so shifts
/// ignore it.
const SPLIT: u8 = 128;
const SPLIT_TOTAL: u32 = SPLIT as u32;

/// Matches up to this long are copied at once, if they do not overlap. What is
/// copied after a shorter one is overwritten later.
const SHORT: usize = 16;
/// The same, for blocks with many matches that are a little longer. The larger
/// copies slow every step down.
const LONG: usize = 32;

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
    /// Whether matches of up to `LONG` bytes are whole steps, not just `SHORT`.
    long: bool,
}

/// Made from one word, but read field by field, which takes fewer instructions
/// than taking a word apart. From the low end:
///   16 bits  the literals, or a mask for the extra bits
///   16 bits  base of the distance from before any literals, or base of the
///            length if only that is known
///    8 bits  where the extra bits are
///    8 bits  how many literals
///    8 bits  how much output the step makes
#[derive(Clone, Copy)]
struct Step([u16; 4]);

impl Step {
    fn new(word: u64) -> Self {
        Self([0, 16, 32, 48].map(|low| (word >> low) as u16))
    }

    /// Without the literals.
    const fn literals(count: u64) -> u64 {
        // The top bit of the input decides between `AWAY` and one more.
        (AWAY - count) << 16 | 63 << 32 | count << 40 | count << 48
    }

    /// The number that `entry`, looked up `skipped` bits into the input, codes.
    fn number(entry: u32, skipped: u32, made: usize) -> Self {
        let width = entry >> 8 & 15;
        let mask = (1u64 << ((entry & 0xff) - width)) - 1;
        let base = u64::from(entry >> 16);
        let shift = u64::from(skipped + width);
        Self::new(mask | base << 16 | shift << 32 | (made as u64) << 48)
    }

    #[inline(always)]
    fn low(&self) -> u16 {
        self.0[0]
    }

    #[inline(always)]
    fn value(&self, word: u64) -> usize {
        let extra = word.wrapping_shr(self.0[2].into()) as u16 & self.low();
        usize::from(self.0[1]) + usize::from(extra)
    }

    #[inline(always)]
    fn count(&self) -> usize {
        (self.0[2] >> 8).into()
    }

    #[inline(always)]
    fn made(&self) -> usize {
        (self.0[3] as u8).into()
    }
}

impl Steps {
    pub(crate) const EMPTY: Self = Self {
        totals: [SPLIT; SIZE],
        entries: [Step([0; 4]); SIZE],
        long: false,
    };

    /// Where the next bits are looked up, and the total there.
    #[inline(always)]
    fn next<const MOST: usize>(&self, word: u64) -> (usize, u32) {
        let index = word as usize & ((1 << root(MOST)) - 1);
        (index, self.totals[index].into())
    }

    /// Combine the codes that `tables` were last built from, `lit` being the
    /// widths of the literals and lengths. Distances beyond `window` stay with
    /// `tables`, which rejects them.
    pub(crate) fn build(&mut self, tables: &Tables, lit: &[u8], window: usize) {
        // How much of all codes the lengths from `SHORT` to `LONG` take is about
        // how often they occur. From one in 32 on, larger copies pay off.
        let widths = lit.iter().skip(268).take(5).filter(|&&width| width != 0);
        let often: u32 = widths.map(|&width| 1 << (15 - width)).sum();
        self.long = often >= 1 << (15 - 5);
        let longest = if self.long { LONG } else { SHORT };
        let root = root(longest);
        let mut distances = Group::<32>::EMPTY;
        let near = ..2 * window.ilog2() as usize;
        let mut codes = Codes::new(&tables.dist_order);
        for width in 1..=root {
            for (code, symbol) in codes.next(width) {
                if near.contains(&symbol) {
                    distances.add(code, symbol);
                }
            }
            distances.ends[width] = distances.used;
        }

        let mut literals = Group::<256>::EMPTY;
        let mut codes = Codes::new(&tables.lit_order);
        // Lengths of up to `longest`, with their extra bits as part of the code.
        let mut shorts = [(0, 0, 0); LONG - 2];
        let mut used = 0;
        // Double the table for each width, then write what has that width. So
        // every distinct entry is written once and then replicated in bulk.
        self.totals[0] = SPLIT;
        self.entries[0] = Step([0; 4]);
        for width in 1..=root {
            let half = 1 << (width - 1);
            self.totals.copy_within(..half, half);
            self.entries.copy_within(..half, half);
            for (code, symbol) in codes.next(width) {
                if symbol < 256 {
                    literals.add(code, symbol);
                    let step = Step::literals(1) | symbol as u64;
                    self.set(code, width as u8, Step::new(step));
                    continue;
                }
                // The end of the block stays with `tables`, as do the invalid
                // lengths. All that is not written is `SPLIT`.
                if !(257..286).contains(&symbol) {
                    continue;
                }
                let entry = LITERALS[symbol] + width as u32 * 0x101;
                self.set(code, SPLIT + entry as u8, Step::number(entry, 0, 0));
                let base = (entry >> 16) as usize;
                if base <= longest {
                    for extra in 0..1 << ((entry & 0xff) - width as u32) {
                        if base + extra <= longest {
                            shorts[used] = (entry & 0xff, code | extra << width, base + extra);
                            used += 1;
                        }
                    }
                }
            }
            literals.ends[width] = literals.used;
            for first in 1..width {
                let (firsts, seconds) = (literals.of(first), literals.of(width - first));
                // Long inner loops, as leaving each is hard to predict.
                if firsts.len() < seconds.len() {
                    for &(low, byte) in firsts {
                        let step = Step::literals(2) | u64::from(byte);
                        for &(high, next) in seconds {
                            let code = usize::from(low) | usize::from(high) << first;
                            let step = step | u64::from(next) << 8;
                            self.set(code, width as u8, Step::new(step));
                        }
                    }
                } else {
                    for &(high, next) in seconds {
                        let step = Step::literals(2) | u64::from(next) << 8;
                        for &(low, byte) in firsts {
                            let code = usize::from(low) | usize::from(high) << first;
                            let step = step | u64::from(byte);
                            self.set(code, width as u8, Step::new(step));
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
                    if ((entry >> 16) as usize) < length {
                        continue;
                    }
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

/// Hands out the codes of one alphabet, width by width.
struct Codes<'a> {
    counts: &'a [usize; 16],
    symbols: &'a [u16],
    /// The next one, bit-reversed as it appears in the stream.
    code: usize,
}

impl<'a> Codes<'a> {
    fn new(order: &'a Order) -> Self {
        Self {
            counts: &order.counts,
            symbols: &order.symbols,
            code: 0,
        }
    }

    /// The codes of the next width and their symbols.
    #[inline(always)]
    fn next(&mut self, width: usize) -> impl Iterator<Item = (usize, usize)> + '_ {
        let (now, later) = self.symbols.split_at(self.counts[width]);
        self.symbols = later;
        let next = &mut self.code;
        now.iter().map(move |&symbol| {
            let code = *next;
            *next = following(code, 1 << width);
            (code, symbol.into())
        })
    }
}

/// Codes and their symbols, sorted by width.
struct Group<const N: usize> {
    codes: [(u16, u8); N],
    used: usize,
    /// Where the codes of each width end.
    ends: [usize; ROOT + 1],
}

impl<const N: usize> Group<N> {
    const EMPTY: Self = Self {
        codes: [(0, 0); N],
        used: 0,
        ends: [0; ROOT + 1],
    };

    #[inline(always)]
    fn add(&mut self, code: usize, symbol: usize) {
        self.codes[self.used] = (code as u16, symbol as u8);
        self.used += 1;
    }

    fn of(&self, width: usize) -> &[(u16, u8)] {
        &self.codes[self.ends[width - 1]..self.ends[width]]
    }
}

/// Like `codes`, for `steps` built from `tables`. Needs `BEFORE` bytes of output
/// before `span.at`, and returns at once without them.
pub(super) fn codes(span: &mut Span<'_, '_>, tables: &Tables, steps: &Steps) {
    let copying = if steps.long {
        [codes_copying::<LONG, false>, codes_copying::<LONG, true>]
    } else {
        [codes_copying::<SHORT, false>, codes_copying::<SHORT, true>]
    };
    if span.at < WINDOW {
        let limit = span.limit;
        span.limit = limit.min(WINDOW);
        copying[0](span, tables, steps);
        span.limit = limit;
    }
    if span.at >= WINDOW && matches!(span.next, Ok(State::Codes)) {
        copying[1](span, tables, steps);
    }
}

/// `FAR` needs `WINDOW` bytes of output before `span.at`. No distance is
/// greater, so whole steps don't have to check theirs.
#[inline(never)]
fn codes_copying<const MOST: usize, const FAR: bool>(
    span: &mut Span<'_, '_>,
    tables: &Tables,
    steps: &Steps,
) {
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
    // Where the copy of a second whole step may start, if the first began at
    // `end`. What it made fits a byte.
    let last = end + usize::from(u8::MAX);
    bits.fill(&mut rest);
    let (mut index, mut total) = steps.next::<MOST>(bits.word);
    let mut run = Run::default();
    // At the top, `total` is for the unread bits and at least 56 are held.
    span.next = loop {
        if rest.len() < 16 || at > end {
            break Ok(State::Codes);
        }
        // Whole steps take at most 25 bits, so two leave enough for a lookup.
        if total < SPLIT_TOTAL {
            // One check of `at` covers both steps: `made` and `count` are bytes,
            // so whatever they are, `ROOM` holds what the steps write.
            let mut made = 0;
            macro_rules! whole {
                () => {
                    let word = bits.word;
                    let step = &steps.entries[index];
                    bits.consume(total);
                    (index, total) = steps.next::<MOST>(bits.word);
                    // Copy over the literals or after them, every time, to avoid
                    // a branch that is hard to predict.
                    let (count, distance) = (step.count(), step.value(word));
                    let copied = if FAR {
                        // `WINDOW - distance`, in a form that shows the compiler
                        // that the copy starts in the window.
                        let from = made + (distance.wrapping_neg() & (WINDOW - 1));
                        &out[at - WINDOW..at + ROOM][..WINDOW + ROOM][from..from + MOST]
                    } else {
                        // Only too great a distance, which wraps around, is
                        // past `last`.
                        let from = (at + made).wrapping_sub(distance);
                        if from > last {
                            // Keep what the step before this one made.
                            at += made;
                            break Err(Error::Malformed);
                        }
                        &out[from..from + MOST]
                    };
                    // The compiler would pass 16 bytes at once through memory.
                    let first = u64::from_le_bytes(array(&copied[..8]));
                    let second = u64::from_le_bytes(array(&copied[8..16]));
                    // Read before the writes below, which may overlap it.
                    let more = (MOST == LONG).then(|| {
                        let third = u64::from_le_bytes(array(&copied[16..24]));
                        (third, u64::from_le_bytes(array(&copied[24..32])))
                    });
                    let to = &mut out[at..at + ROOM][made..];
                    to[..2].copy_from_slice(&step.low().to_le_bytes());
                    to[count..count + 8].copy_from_slice(&first.to_le_bytes());
                    to[count + 8..count + 16].copy_from_slice(&second.to_le_bytes());
                    if let Some((third, fourth)) = more {
                        to[count + 16..count + 24].copy_from_slice(&third.to_le_bytes());
                        to[count + 24..count + 32].copy_from_slice(&fourth.to_le_bytes());
                    }
                    made += step.made();
                };
            }
            whole!();
            if total < SPLIT_TOTAL {
                whole!();
            }
            at += made;
            bits.fill(&mut rest);
            continue;
        }
        let word = bits.word;
        let length = if total == SPLIT_TOTAL {
            rarely();
            let entry = tables.lit.resolve(tables.lit.root::<true>(word), word);
            bits.consume(entry);
            if entry & LITERAL != 0 {
                out[at] = (entry >> 16) as u8;
                at += 1;
                (index, total) = steps.next::<MOST>(bits.word);
                bits.fill(&mut rest);
                continue;
            }
            if entry & SPECIAL != 0 {
                if entry & END == 0 {
                    break Err(Error::Malformed);
                }
                break Ok(State::EndBlock);
            }
            Bits::value_in(word, entry)
        } else {
            bits.consume(total - SPLIT_TOTAL);
            steps.entries[index].value(word)
        };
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
        (index, total) = steps.next::<MOST>(bits.word);
        let distance = Bits::value_in(word, entry);
        let from = at.wrapping_sub(distance);
        if from > end {
            break Err(Error::Malformed);
        }
        bits.fill(&mut rest);
        if distance >= FAST {
            let copied: [u8; FAST] = array(&out[from..from + FAST]);
            out[at..at + FAST].copy_from_slice(&copied);
            // As both start by `end`, these ranges need no other limit, which
            // would take a register from the rest of the loop.
            let mut i = FAST;
            while i < length.min(LONGEST) {
                let copied: [u8; FAST] = array(&out[from..from + ROOM][i..i + FAST]);
                out[at..at + ROOM][i..i + FAST].copy_from_slice(&copied);
                i += FAST;
            }
        } else {
            copy_roomy(&mut out[..at + ROOM], &mut run, at, distance, length);
        }
        at += length;
    };
    (span.bits, span.input, span.at) = (bits, rest, at);
}

#[inline(always)]
fn array<const N: usize>(bytes: &[u8]) -> [u8; N] {
    bytes.try_into().expect("length is N")
}

/// One copy of this size covers most matches, from at least as far back.
const FAST: usize = SLACK;
