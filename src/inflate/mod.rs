//! Safe streaming adaptation of Blood's `std/compress/deflate.blood` and
//! `deflate/inflate/{prefix,compact,tables,fast}.blood` at
//! `6d8d6b2836cb5ef799fb60b9c0fb39d9766a38a1` (Copyright (c) 2026 Anomaly,
//! MIT; see THIRD-PARTY-NOTICES.md). Unlike the stateless prefix decoder, this retains
//! partial fields, Huffman codes, pending matches and a bounded history.
//! The tables and the inner loop in `codes` follow libdeflate.

mod history;
mod huffman;

use alloc::boxed::Box;
use core::fmt;
use history::{
    copy_exactly, copy_past, copy_roomy, History, Run, DIRECT, LONGEST, ROOM, SLACK, WINDOW,
};
use huffman::{Bits, Tables, CL_ORDER, END, FIXED, LITERAL, SPECIAL};

/// A stream error. Reset the decoder before starting another stream.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    /// Invalid header, block, code or match.
    Malformed,
    /// The zlib trailer does not match the decoded bytes.
    ChecksumMismatch,
    /// A preset dictionary is required; carries its Adler-32 identifier.
    NeedDict(u32),
}

impl Error {
    /// A short description of the failure.
    pub fn message(&self) -> &'static str {
        match self {
            Self::Malformed => "invalid compressed data",
            Self::ChecksumMismatch => "checksum mismatch in compressed data",
            Self::NeedDict(_) => "zlib stream needs a preset dictionary",
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

#[cfg(feature = "std")]
impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug)]
enum State {
    Header,
    Dictionary,
    Block,
    StoredHeader,
    Stored(usize),
    DynamicHeader,
    /// How many precode lengths to read.
    Precode(usize),
    Lengths,
    Codes,
    EndBlock,
    Literal(u8),
    Distance(usize),
    Copy {
        length: usize,
        distance: usize,
    },
    Trailer,
    Done,
    Failed(Error),
}

/// Why decoding paused without an error.
enum Stop {
    /// The next field needs more input. All of it was taken.
    Input,
    Output,
    Done,
}

// Blood's read_dynamic_lengths, split at every field that may need input.
struct Dynamic {
    tables: Box<Tables>,
    lengths: [u8; 286 + 30],
    lit_count: usize,
    total: usize,
    index: usize,
}

impl Dynamic {
    fn start(&mut self, header: usize) -> Result<State, Error> {
        self.lit_count = (header & 31) + 257;
        let dist_count = ((header >> 5) & 31) + 1;
        if self.lit_count > 286 || dist_count > 30 {
            return Err(Error::Malformed);
        }
        self.total = self.lit_count + dist_count;
        self.index = 0;
        self.lengths[..19].fill(0);
        Ok(State::Precode((header >> 10) + 4))
    }

    #[inline(always)]
    fn append(&mut self, symbol: usize, extra: usize) -> Result<(), Error> {
        let (width, count) = match symbol {
            0..=15 => {
                self.lengths[self.index] = symbol as u8;
                self.index += 1;
                return Ok(());
            }
            16 if self.index == 0 => return Err(Error::Malformed),
            16 => (self.lengths[self.index - 1], 3 + extra),
            17 => (0, 3 + extra),
            _ => (0, 11 + extra),
        };
        let end = self.index + count;
        if end > self.total {
            return Err(Error::Malformed);
        }
        self.lengths[self.index..end].fill(width);
        self.index = end;
        Ok(())
    }

    fn finish(&mut self, window: usize) -> Result<State, Error> {
        if self.lengths[256] == 0 {
            return Err(Error::Malformed);
        }
        let (lit, dist) = self.lengths[..self.total].split_at(self.lit_count);
        self.tables.codes(lit, dist, window)?;
        Ok(State::Codes)
    }
}

/// A single RFC 1951 raw DEFLATE or RFC 1950 zlib stream.
pub struct Inflater {
    // Apart from the history, so that a call can borrow both at once.
    decoder: Decoder,
    history: History,
    /// How much of the history's end is still to be written out. Decoding runs
    /// a little past the caller's room rather than slow down before it.
    pending: usize,
    total_in: u64,
    total_out: u64,
}

struct Decoder {
    state: State,
    bits: Bits,
    zlib: bool,
    last: bool,
    fixed: bool,
    window: usize,
    compatible: bool,
    adler: simd_adler32::Adler32,
    dynamic: Box<Dynamic>,
}

impl fmt::Debug for Inflater {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Inflater")
            .field("zlib", &self.decoder.zlib)
            .field("state", &self.decoder.state)
            .field("total_in", &self.total_in)
            .field("total_out", &self.total_out)
            .finish_non_exhaustive()
    }
}

impl Inflater {
    /// Decode a zlib stream when `zlib` is true, otherwise raw DEFLATE.
    pub fn new(zlib: bool) -> Self {
        Self {
            decoder: Decoder {
                state: if zlib { State::Header } else { State::Block },
                bits: Bits::default(),
                zlib,
                last: false,
                fixed: false,
                window: WINDOW,
                compatible: false,
                adler: simd_adler32::Adler32::new(),
                dynamic: Box::new(Dynamic {
                    tables: Tables::new(),
                    lengths: [0; 316],
                    lit_count: 0,
                    total: 0,
                    index: 0,
                }),
            },
            history: History::default(),
            pending: 0,
            total_in: 0,
            total_out: 0,
        }
    }

    /// Accept legacy zlib streams whose headers understate the required window.
    /// Still validate the header, available history, 32 KiB limit and checksum.
    /// This choice persists across [`Self::reset`].
    pub fn new_compatible(zlib: bool) -> Self {
        let mut inflater = Self::new(zlib);
        inflater.decoder.compatible = true;
        inflater
    }

    /// Reuse allocated scratch. A new block always selects its own tables.
    pub fn reset(&mut self, zlib: bool) {
        let decoder = &mut self.decoder;
        decoder.state = if zlib { State::Header } else { State::Block };
        decoder.bits = Bits::default();
        decoder.zlib = zlib;
        decoder.window = WINDOW;
        decoder.adler.reset();
        self.history.clear();
        self.pending = 0;
        self.total_in = 0;
        self.total_out = 0;
    }

    /// Bytes consumed since construction or reset.
    pub fn total_in(&self) -> u64 {
        self.total_in
    }

    /// Bytes written since construction or reset.
    pub fn total_out(&self) -> u64 {
        self.total_out
    }

    /// Whether output or completion is pending without further input. Ask this
    /// before waiting for more input, as calls decode ahead of their output.
    pub fn can_read_without_input(&self) -> bool {
        self.pending > 0
            || matches!(
                self.decoder.state,
                State::Literal(_) | State::Copy { .. } | State::Done
            )
    }

    /// Return true only after the final block and any zlib trailer. Advance
    /// the two caller slices by the changes in total_in and total_out, even
    /// on error. More input or output space may be needed after Ok(false).
    /// Errors and completion are sticky until reset.
    ///
    /// With a small `output`, a call may take input for up to 64 KiB more than
    /// fits and keep that for the next calls. It never takes input past the end
    /// of the stream.
    ///
    /// Output beyond the bytes counted by total_out is unspecified: a match
    /// copy may overwrite up to 39 bytes past its end, within `output`.
    pub fn decompress(&mut self, input: &[u8], output: &mut [u8]) -> Result<bool, Error> {
        let Self {
            decoder,
            history,
            pending,
            ..
        } = self;
        let ready = output.len().min(*pending);
        let (first, output) = output.split_at_mut(ready);
        first.copy_from_slice(&history.past()[history.end - *pending..][..ready]);
        *pending -= ready;
        self.total_out += ready as u64;
        if *pending > 0 {
            return Ok(false);
        }
        let mut rest = input;
        // With no history yet, nothing is gained by going through the buffer.
        let direct = output.len() >= DIRECT || history.past().is_empty();
        let stop;
        let written;
        let bytes;
        if direct {
            let mut out = Output {
                past: history.past(),
                limit: output.len(),
                buffer: output,
                start: 0,
                at: 0,
            };
            stop = decoder.run(input, &mut rest, &mut out);
            written = out.at;
            bytes = &output[..written];
        } else {
            history.reserve(output.len());
            let start = history.end;
            let mut out = Output {
                past: &[],
                // Decode ahead as far as the buffer goes, as each call costs
                // time to leave the main loop and enter it again.
                limit: history.buffer.len() - ROOM,
                buffer: &mut history.buffer,
                start,
                at: start,
            };
            stop = decoder.run(input, &mut rest, &mut out);
            history.end = out.at;
            let decoded = out.at - start;
            written = decoded.min(output.len());
            *pending = decoded - written;
            bytes = &history.buffer[start..history.end];
            output[..written].copy_from_slice(&bytes[..written]);
        }
        if !matches!(stop, Ok(Stop::Input)) {
            decoder.unread(input, &mut rest);
        }
        self.total_in += (input.len() - rest.len()) as u64;
        if let Err(error) = stop {
            decoder.state = State::Failed(error);
        } else if !matches!(decoder.state, State::Done) {
            if decoder.zlib {
                decoder.adler.write(bytes);
            }
            if direct && !matches!(decoder.state, State::Trailer) {
                history.retain(&output[..written]);
            }
        }
        self.total_out += written as u64;
        if *pending > 0 {
            // Completion or an error is reported once this has been written.
            return Ok(false);
        }
        stop.map(|stop| matches!(stop, Stop::Done))
    }
}

impl Decoder {
    // Bits kept from an earlier call never fill the field that call stopped
    // at, so finishing it takes new input and all whole bytes left are new.
    fn unread<'a>(&mut self, input: &'a [u8], rest: &mut &'a [u8]) {
        let at = input.len() - rest.len();
        *rest = &input[at - self.bits.unread(at)..];
    }

    fn end_block(&mut self) -> State {
        if !self.last {
            return State::Block;
        }
        self.bits.align();
        if self.zlib {
            State::Trailer
        } else {
            State::Done
        }
    }

    fn run<'a>(
        &mut self,
        whole: &'a [u8],
        input: &mut &'a [u8],
        out: &mut Output<'_>,
    ) -> Result<Stop, Error> {
        // On a short read the state stays at this field and Bits retains its
        // prefix. Continue through EOB and trailers even with no output room.
        macro_rules! need {
            ($value:expr) => {
                match $value {
                    Some(value) => value,
                    None => return Ok(Stop::Input),
                }
            };
        }
        loop {
            self.state = match self.state {
                State::Header => {
                    let header = (need!(self.bits.read(input, 16)) as u16).swap_bytes();
                    let cmf = header >> 8;
                    if cmf & 15 != 8 || cmf >> 4 > 7 || header % 31 != 0 {
                        return Err(Error::Malformed);
                    }
                    if !self.compatible {
                        self.window = 1 << (8 + (cmf >> 4));
                    }
                    if header & 0x20 != 0 {
                        State::Dictionary
                    } else {
                        State::Block
                    }
                }
                State::Dictionary => {
                    let id = need!(self.bits.read(input, 32)).swap_bytes();
                    return Err(Error::NeedDict(id));
                }
                State::Block => {
                    let header = need!(self.bits.read(input, 3));
                    self.last = header & 1 != 0;
                    self.fixed = header >> 1 == 1;
                    match header >> 1 {
                        0 => {
                            self.bits.align();
                            State::StoredHeader
                        }
                        1 => {
                            if self.window < WINDOW {
                                self.dynamic.tables.fixed(self.window)?;
                                self.fixed = false;
                            }
                            State::Codes
                        }
                        2 => State::DynamicHeader,
                        _ => return Err(Error::Malformed),
                    }
                }
                State::StoredHeader => {
                    let header = need!(self.bits.read(input, 32));
                    let len = header & 0xffff;
                    if len ^ 0xffff != header >> 16 {
                        return Err(Error::Malformed);
                    }
                    self.unread(whole, input);
                    State::Stored(len as usize)
                }
                State::Stored(0) | State::EndBlock => self.end_block(),
                State::Stored(left) => {
                    let n = left.min(input.len()).min(out.room());
                    if n == 0 {
                        return Ok(Stop::Output);
                    }
                    out.buffer[out.at..out.at + n].copy_from_slice(&input[..n]);
                    *input = &input[n..];
                    out.at += n;
                    State::Stored(left - n)
                }
                State::DynamicHeader => {
                    let header = need!(self.bits.read(input, 14));
                    self.dynamic.start(header as usize)?
                }
                State::Precode(count) => {
                    let d = &mut *self.dynamic;
                    while d.index < count {
                        d.lengths[CL_ORDER[d.index]] = need!(self.bits.read(input, 3)) as u8;
                        d.index += 1;
                    }
                    d.tables.precode(&d.lengths[..19])?;
                    d.index = 0;
                    State::Lengths
                }
                State::Lengths => {
                    let d = &mut *self.dynamic;
                    let (mut bits, mut rest) = (self.bits, *input);
                    // Four symbols of at most 7 bits, plus 7 extra, fit one refill.
                    while rest.len() >= 8 && d.index < d.total {
                        bits.fill(&mut rest);
                        for _ in 0..4 {
                            if d.index == d.total {
                                break;
                            }
                            let entry = d.tables.dist.root(bits.word);
                            let symbol = (entry >> 16) as usize;
                            let extra = bits.value(entry) - symbol;
                            d.append(symbol, extra)?;
                        }
                    }
                    (self.bits, *input) = (bits, rest);
                    while d.index < d.total {
                        let entry = need!(self.bits.entry(input, &d.tables.dist));
                        let symbol = (entry >> 16) as usize;
                        let extra = self.bits.value(entry) - symbol;
                        d.append(symbol, extra)?;
                    }
                    d.finish(self.window)?
                }
                State::Codes => {
                    let tables = if self.fixed {
                        &FIXED
                    } else {
                        &self.dynamic.tables
                    };
                    // Most of the buffer first, then up to its last few bytes.
                    let mut span = Span {
                        bits: self.bits,
                        input,
                        past: out.past,
                        buffer: out.buffer,
                        at: out.at,
                        limit: out.limit,
                        next: Ok(State::Codes),
                    };
                    codes::<false>(&mut span, tables);
                    if matches!(span.next, Ok(State::Codes)) {
                        codes::<true>(&mut span, tables);
                    }
                    (self.bits, *input, out.at) = (span.bits, span.input, span.at);
                    let next = span.next?;
                    if !matches!(next, State::Codes) {
                        self.state = next;
                        continue;
                    }
                    // Near the end of a buffer: one symbol, or a pending field.
                    let entry = need!(self.bits.entry(input, &tables.lit));
                    if entry & LITERAL != 0 {
                        self.bits.consume(entry);
                        State::Literal((entry >> 16) as u8)
                    } else if entry & SPECIAL == 0 {
                        State::Distance(self.bits.value(entry))
                    } else if entry & END != 0 {
                        self.bits.consume(entry);
                        State::EndBlock
                    } else {
                        return Err(Error::Malformed);
                    }
                }
                State::Literal(byte) => {
                    if out.room() == 0 {
                        return Ok(Stop::Output);
                    }
                    out.buffer[out.at] = byte;
                    out.at += 1;
                    State::Codes
                }
                State::Distance(length) => {
                    let tables = if self.fixed {
                        &FIXED
                    } else {
                        &self.dynamic.tables
                    };
                    let entry = need!(self.bits.entry(input, &tables.dist));
                    if entry & SPECIAL != 0 {
                        return Err(Error::Malformed);
                    }
                    let distance = self.bits.value(entry);
                    if distance > out.past.len() + out.at {
                        return Err(Error::Malformed);
                    }
                    State::Copy { length, distance }
                }
                State::Copy { length, distance } => {
                    let n = length.min(out.room());
                    if n == 0 {
                        return Ok(Stop::Output);
                    }
                    if distance > out.at {
                        copy_past(out.past, out.buffer, out.at, distance, n);
                    } else {
                        copy_exactly(out.buffer, out.at, distance, n);
                    }
                    out.at += n;
                    if n == length {
                        State::Codes
                    } else {
                        State::Copy {
                            length: length - n,
                            distance,
                        }
                    }
                }
                State::Trailer => {
                    let expected = need!(self.bits.read(input, 32)).swap_bytes();
                    self.adler.write(out.written());
                    if expected != self.adler.finish() {
                        return Err(Error::ChecksumMismatch);
                    }
                    State::Done
                }
                State::Done => return Ok(Stop::Done),
                State::Failed(e) => return Err(e),
            };
        }
    }
}

/// Where to write, and what matches may refer to.
struct Output<'a> {
    /// History before `buffer`.
    past: &'a [u8],
    /// Holds history up to `start`.
    buffer: &'a mut [u8],
    start: usize,
    at: usize,
    /// Where the caller's room ends. Up to `ROOM` bytes after it, as far as
    /// `buffer` goes, the main loop may still decode and copies may scribble.
    limit: usize,
}

impl Output<'_> {
    fn room(&self) -> usize {
        self.limit.saturating_sub(self.at)
    }
    fn written(&self) -> &[u8] {
        &self.buffer[self.start..self.at]
    }
}

/// What `codes` works on. One struct, because each pointer it had to keep for
/// storing results would take a register from the loop.
struct Span<'i, 'o> {
    bits: Bits,
    input: &'i [u8],
    past: &'o [u8],
    buffer: &'o mut [u8],
    at: usize,
    limit: usize,
    next: Result<State, Error>,
}

/// Decode symbols while both buffers have slack. Leave `next` at `Codes`, with
/// that symbol unread, near the end of either; the caller goes field by field.
/// With `ROOM` bytes after the limit, one step may run past it. `TAIL` needs
/// less output room and checks every match against the limit instead.
#[inline(never)]
fn codes<const TAIL: bool>(span: &mut Span<'_, '_>, tables: &Tables) {
    let room = if TAIL { 8 } else { ROOM };
    // Locals stay in registers.
    let (mut bits, mut rest, mut at, limit) = (span.bits, span.input, span.at, span.limit);
    let past = span.past;
    if rest.len() < 16 || TAIL && at + room > limit {
        return;
    }
    // Ending `out` here lets the main variant start a step only before the
    // limit, and shows the compiler that `room` bytes from `end` are in bounds.
    let slack = if TAIL { LONGEST + SLACK } else { ROOM - 1 };
    let most = span.buffer.len().min(limit + slack);
    let out = &mut span.buffer[..most];
    let Some(end) = out.len().checked_sub(room) else {
        return;
    };
    if at > end {
        return;
    }
    bits.fill(&mut rest);
    let mut entry = tables.lit.root(bits.word);
    // At the top, `entry` is the root entry for the unread bits, and at least
    // 56 are held. Refilling keeps it valid: it only adds bits above them. So
    // look up first and refill after, which keeps the refill off the critical
    // path wherever enough bits are sure to be left.
    let mut run = Run::default();
    span.next = loop {
        if rest.len() < 16 || at > end || TAIL && limit - at < room {
            break Ok(State::Codes);
        }
        if entry & LITERAL != 0 {
            // Root codes take at most 11 bits. Two literals leave the 20 a
            // length needs, and a third the 11 for the next lookup.
            let three = &mut out[at..at + 3];
            bits.consume(entry);
            three[0] = (entry >> 16) as u8;
            entry = tables.lit.root(bits.word);
            at += 1;
            if entry & LITERAL != 0 {
                bits.consume(entry);
                three[1] = (entry >> 16) as u8;
                entry = tables.lit.root(bits.word);
                at += 1;
                if entry & LITERAL != 0 {
                    bits.consume(entry);
                    three[2] = (entry >> 16) as u8;
                    entry = tables.lit.root(bits.word);
                    at += 1;
                    bits.fill(&mut rest);
                    continue;
                }
            }
        }
        if entry & SPECIAL != 0 {
            rarely();
            entry = tables.lit.resolve(entry, bits.word);
            if entry & LITERAL != 0 {
                bits.consume(entry);
                out[at] = (entry >> 16) as u8;
                at += 1;
                // At most 11 + 11 + 15 bits are gone, so this needs no refill.
                entry = tables.lit.root(bits.word);
                bits.fill(&mut rest);
                continue;
            }
            if entry & SPECIAL != 0 {
                if entry & END == 0 {
                    break Err(Error::Malformed);
                }
                bits.consume(entry);
                break Ok(State::EndBlock);
            }
        }
        // The next lookup waits for this one, so start it before anything else.
        let (word, coded) = (bits.word, entry);
        bits.consume(entry);
        // At least 14 bits are left, enough to look up before the refill.
        entry = tables.dist.root(bits.word);
        let length = Bits::value_in(word, coded);
        if entry & SPECIAL != 0 {
            rarely();
            // A long distance takes at most 28 bits, and the next lookup 11.
            if bits.held() < 28 + 11 {
                bits.fill(&mut rest);
            }
            entry = tables.dist.resolve(entry, bits.word);
            if entry & SPECIAL != 0 {
                break Err(Error::Malformed);
            }
        } else if bits.held() < 8 + 13 + 11 {
            // Root codes have at most 8 bits, so this is rarely needed.
            bits.fill(&mut rest);
        }
        let (word, coded) = (bits.word, entry);
        bits.consume(entry);
        entry = tables.lit.root(bits.word);
        let distance = Bits::value_in(word, coded);
        let inside = distance <= at;
        if !inside {
            rarely();
            if distance > past.len() + at {
                break Err(Error::Malformed);
            }
        }
        if TAIL && length > limit - at {
            break Ok(State::Copy { length, distance });
        }
        if !inside {
            copy_past(past, out, at, distance, length);
        } else if TAIL && out.len() - at < LONGEST + SLACK {
            copy_exactly(out, at, distance, length);
        } else {
            copy_roomy(out, &mut run, at, distance, length);
        }
        // After the copy, so that fewer values need a register across it.
        bits.fill(&mut rest);
        at += length;
    };
    (span.bits, span.input, span.at) = (bits, rest, at);
}

/// Calling this marks a branch as unlikely, which moves it out of the way.
#[cold]
#[inline(always)]
fn rarely() {}
