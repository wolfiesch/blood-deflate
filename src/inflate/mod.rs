//! Safe streaming adaptation of Blood's `std/compress/deflate.blood` and
//! `deflate/inflate/{prefix,compact,tables,fast}.blood` at
//! `6d8d6b2836cb5ef799fb60b9c0fb39d9766a38a1` (Copyright (c) 2026 Anomaly,
//! MIT; see THIRD-PARTY-NOTICES.md). Unlike the stateless prefix decoder, this retains
//! partial fields, Huffman codes, pending matches and a bounded history.
//! The tables and the inner loop in `codes` follow libdeflate.

mod history;
mod huffman;
mod whole;

use alloc::boxed::Box;
use core::fmt;
use history::{
    copy_exactly, copy_roomy, History, Run, DIRECT, LONGEST, REACH, ROOM, SLACK, WINDOW,
};
use huffman::{Bits, Tables, CL_ORDER, END, FIXED, LITERAL, SPECIAL};
use whole::Steps;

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
    /// Allocated when first built, as short streams never need them.
    steps: Option<Box<Steps>>,
    /// Whether `steps` still have to be built from `tables`.
    separate: bool,
    /// Input seen since these tables were read, and between the last ones and
    /// these. Fixed blocks count toward the dynamic block before them.
    seen: usize,
    before: usize,
    lengths: [u8; 288 + 32],
    lit_count: usize,
    total: usize,
    index: usize,
}

impl Dynamic {
    // Apart from the main function, which only calls it once per decoder.
    #[cold]
    #[inline(never)]
    fn new() -> Box<Self> {
        Box::new(Self {
            tables: Tables::new(),
            steps: None,
            separate: false,
            seen: 0,
            before: 0,
            lengths: [0; 320],
            lit_count: 0,
            total: 0,
            index: 0,
        })
    }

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

    /// The fixed codes for a window smaller than `FIXED` allows.
    fn fixed(&mut self, window: usize) -> Result<State, Error> {
        self.lengths[..144].fill(8);
        self.lengths[144..256].fill(9);
        self.lengths[256..280].fill(7);
        self.lengths[280..288].fill(8);
        self.lengths[288..].fill(5);
        (self.lit_count, self.total) = (288, 320);
        self.finish(window)
    }

    fn finish(&mut self, window: usize) -> Result<State, Error> {
        if self.lengths[256] == 0 {
            return Err(Error::Malformed);
        }
        let (lit, dist) = self.lengths[..self.total].split_at(self.lit_count);
        self.tables.codes(lit, dist, window)?;
        self.separate = true;
        self.before = core::mem::take(&mut self.seen);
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
    /// Allocated for the first block that needs it, as many short streams only
    /// use the fixed codes.
    dynamic: Option<Box<Dynamic>>,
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
                dynamic: None,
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
        if let Some(d) = &mut decoder.dynamic {
            (d.seen, d.before) = (0, 0);
        }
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
        let ready = output.len().min(self.pending);
        let (first, output) = output.split_at_mut(ready);
        first.copy_from_slice(&self.history.past()[self.history.end - self.pending..][..ready]);
        self.pending -= ready;
        self.total_out += ready as u64;
        if self.pending > 0 {
            return Ok(false);
        }
        let mut rest = input;
        let stop = if self.history.past().is_empty() {
            self.direct(&mut rest, output, 0)
        } else if output.len() < DIRECT {
            self.buffered(&mut rest, output, None)
        } else {
            // Once the output holds a window, matches need nothing else.
            match self.buffered(&mut rest, output, Some(WINDOW)) {
                (Ok(Stop::Output), written) => self.direct(&mut rest, output, written),
                stopped => stopped,
            }
        };
        let (stop, written) = stop;
        self.total_in += (input.len() - rest.len()) as u64;
        self.total_out += written as u64;
        if self.pending > 0 {
            // Completion or an error is reported once this has been written.
            return Ok(false);
        }
        stop.map(|stop| matches!(stop, Stop::Done))
    }

    /// Decode after the history, then copy to `output`. Go on for about `most`
    /// bytes, or as far as the buffer goes: each call costs time to leave the
    /// main loop and enter it again. Return how much of `output` is written.
    fn buffered(
        &mut self,
        input: &mut &[u8],
        output: &mut [u8],
        most: Option<usize>,
    ) -> (Result<Stop, Error>, usize) {
        let history = &mut self.history;
        history.reserve(most.unwrap_or(output.len()));
        let start = history.end;
        let mut out = Output {
            limit: most.map_or(history.buffer.len() - ROOM, |most| start + most),
            buffer: &mut history.buffer,
            start,
            at: start,
        };
        let stop = self.decoder.step(input, &mut out);
        history.end = out.at;
        let bytes = &history.buffer[start..history.end];
        let written = bytes.len().min(output.len());
        output[..written].copy_from_slice(&bytes[..written]);
        self.pending = bytes.len() - written;
        (stop, written)
    }

    /// Decode into `output` from `start`. Before that it holds a window of
    /// history, or all there is.
    fn direct(
        &mut self,
        input: &mut &[u8],
        output: &mut [u8],
        start: usize,
    ) -> (Result<Stop, Error>, usize) {
        let mut out = Output {
            limit: output.len(),
            buffer: output,
            start,
            at: start,
        };
        let stop = self.decoder.step(input, &mut out);
        let written = out.at;
        if stop.is_ok() && !matches!(self.decoder.state, State::Done | State::Trailer) {
            self.history.retain(&output[..written], start);
        }
        (stop, written)
    }
}

impl Decoder {
    // Bits kept from an earlier call never fill the field that call stopped
    // at, so finishing it takes new input and all whole bytes left are new.
    fn unread<'a>(&mut self, input: &'a [u8], rest: &mut &'a [u8]) {
        let at = input.len() - rest.len();
        *rest = &input[at - self.bits.unread(at)..];
    }

    /// Run until something is missing. Then give back unread input, and count
    /// the output in the checksum unless the trailer already has.
    fn step(&mut self, input: &mut &[u8], out: &mut Output<'_>) -> Result<Stop, Error> {
        let whole = *input;
        let stop = self.run(whole, input, out);
        if !matches!(stop, Ok(Stop::Input)) {
            self.unread(whole, input);
        }
        if let Err(error) = stop {
            self.state = State::Failed(error);
        } else if self.zlib && !matches!(self.state, State::Done) {
            self.adler.write(out.written());
        }
        stop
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
                                self.dynamic
                                    .get_or_insert_with(Dynamic::new)
                                    .fixed(self.window)?;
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
                    self.dynamic
                        .get_or_insert_with(Dynamic::new)
                        .start(header as usize)?
                }
                State::Precode(count) => {
                    let d = &mut **self.dynamic.get_or_insert_with(Dynamic::new);
                    while d.index < count {
                        d.lengths[CL_ORDER[d.index]] = need!(self.bits.read(input, 3)) as u8;
                        d.index += 1;
                    }
                    d.tables.precode(&d.lengths[..19])?;
                    d.index = 0;
                    State::Lengths
                }
                State::Lengths => {
                    let d = &mut **self.dynamic.get_or_insert_with(Dynamic::new);
                    let (mut bits, mut rest) = (self.bits, *input);
                    // Four symbols of at most 7 bits, plus 7 extra, fit one refill.
                    while rest.len() >= 8 && d.index < d.total {
                        bits.fill(&mut rest);
                        for _ in 0..4 {
                            if d.index == d.total {
                                break;
                            }
                            let entry = d.tables.dist.root::<false>(bits.word);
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
                    let much = input.len() >= MUCH;
                    let mut whole = false;
                    let mut dynamic = self.dynamic.as_deref_mut();
                    if let Some(d) = dynamic.as_mut().filter(|_| !self.fixed) {
                        // Input may come in small pieces. Then go by what this
                        // block had so far, or by the last, as most are alike.
                        whole = !d.separate || (d.seen + input.len()).max(d.before) >= PLENTY;
                        if much || whole {
                            d.tables.widen();
                        }
                        if whole && d.separate {
                            d.steps.get_or_insert_with(|| Box::new(Steps::EMPTY)).build(
                                &d.tables,
                                &d.lengths[..d.lit_count],
                                self.window,
                            );
                            d.separate = false;
                        }
                    }
                    let available = input.len();
                    let (tables, steps, seen) = match dynamic {
                        Some(d) if !self.fixed => {
                            (&*d.tables, d.steps.as_deref(), Some(&mut d.seen))
                        }
                        fixed => (&FIXED, None, fixed.map(|d| &mut d.seen)),
                    };
                    // Most of the buffer first, then up to its last few bytes.
                    let mut span = Span {
                        bits: self.bits,
                        input,
                        buffer: out.buffer,
                        at: out.at,
                        limit: out.limit,
                        next: Ok(State::Codes),
                    };
                    if let (true, Some(steps)) = (whole, steps) {
                        if span.at < whole::BEFORE {
                            span.limit = span.limit.min(whole::BEFORE);
                            codes::<false>(&mut span, tables);
                            span.limit = out.limit;
                        }
                        if matches!(span.next, Ok(State::Codes)) {
                            whole::codes(&mut span, tables, steps);
                        }
                    }
                    if much && matches!(span.next, Ok(State::Codes)) {
                        codes::<false>(&mut span, tables);
                    }
                    // This refills first, and then needs 16 bytes.
                    if span.input.len() >= 24 && matches!(span.next, Ok(State::Codes)) {
                        codes::<true>(&mut span, tables);
                    }
                    if let Some(seen) = seen {
                        *seen += available - span.input.len();
                    }
                    if matches!(span.next, Ok(State::Codes)) {
                        last_codes(&mut span, tables);
                    }
                    (self.bits, *input, out.at) = (span.bits, span.input, span.at);
                    match span.next? {
                        State::Codes => return Ok(Stop::Input),
                        next => next,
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
                    let tables = match &self.dynamic {
                        Some(d) if !self.fixed => &d.tables,
                        _ => &FIXED,
                    };
                    let distance = need!(self.bits.distance(input, tables, out.at)?);
                    State::Copy { length, distance }
                }
                State::Copy { length, distance } => {
                    if out.room() == 0 {
                        return Ok(Stop::Output);
                    }
                    out.copy(length, distance)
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
    /// Copy as much of a match as there is room for.
    fn copy(&mut self, length: usize, distance: usize) -> State {
        let n = length.min(self.room());
        copy_exactly(self.buffer, self.at, distance, n);
        self.at += n;
        if n == length {
            State::Codes
        } else {
            State::Copy {
                length: length - n,
                distance,
            }
        }
    }
}

/// What `codes` works on. One struct, because each pointer it had to keep for
/// storing results would take a register from the loop.
struct Span<'i, 'o> {
    bits: Bits,
    input: &'i [u8],
    buffer: &'o mut [u8],
    at: usize,
    limit: usize,
    next: Result<State, Error>,
}

/// Input that makes up for the time to widen the tables.
const MUCH: usize = 1 << 10;

/// Input that makes up for the time to combine them.
const PLENTY: usize = 1 << 13;

/// Decode symbols while both buffers have slack. Leave `next` at `Codes`, with
/// that symbol unread, near the end of either; the caller goes field by field.
/// With `REACH` bytes after the limit, one step may run past it. `TAIL` needs
/// less output room and checks every match against the limit instead. It also
/// works with tables that are not widened.
#[inline(never)]
fn codes<const TAIL: bool>(span: &mut Span<'_, '_>, tables: &Tables) {
    let room = if TAIL { 8 } else { REACH };
    // Locals stay in registers.
    let (mut bits, mut rest, mut at, limit) = (span.bits, span.input, span.at, span.limit);
    if rest.len() < 16 || TAIL && at + room > limit {
        return;
    }
    // Ending `out` here lets the main variant start a step only before the
    // limit, and shows the compiler that `room` bytes from `end` are in bounds.
    let slack = if TAIL { LONGEST + SLACK } else { REACH - 1 };
    let most = span.buffer.len().min(limit + slack);
    let out = &mut span.buffer[..most];
    let Some(end) = out.len().checked_sub(room) else {
        return;
    };
    if at > end {
        return;
    }
    bits.fill(&mut rest);
    let lit = |word| {
        if TAIL {
            tables.lit.root::<false>(word)
        } else {
            tables.lit.root::<true>(word)
        }
    };
    let dist = |word| {
        if TAIL {
            tables.dist.root::<false>(word)
        } else {
            tables.dist.root::<true>(word)
        }
    };
    let mut entry = lit(bits.word);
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
            entry = lit(bits.word);
            at += 1;
            if entry & LITERAL != 0 {
                bits.consume(entry);
                three[1] = (entry >> 16) as u8;
                entry = lit(bits.word);
                at += 1;
                if entry & LITERAL != 0 {
                    bits.consume(entry);
                    three[2] = (entry >> 16) as u8;
                    entry = lit(bits.word);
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
                entry = lit(bits.word);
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
        entry = dist(bits.word);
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
        entry = lit(bits.word);
        let distance = Bits::value_in(word, coded);
        if distance > at {
            break Err(Error::Malformed);
        }
        if TAIL && length > limit - at {
            break Ok(State::Copy { length, distance });
        }
        if TAIL && out.len() - at < LONGEST + SLACK {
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

/// Decode symbol by symbol up to the end of either buffer. For a short stream
/// that is much of it. Leave `next` at `Codes` when input is missing.
#[inline(always)]
fn last_codes(span: &mut Span<'_, '_>, tables: &Tables) {
    // Locals stay in registers.
    let (mut bits, mut rest, mut at, limit) = (span.bits, span.input, span.at, span.limit);
    let out = &mut *span.buffer;
    span.next = loop {
        let Some(entry) = bits.entry(&mut rest, &tables.lit) else {
            break Ok(State::Codes);
        };
        if entry & LITERAL != 0 {
            bits.consume(entry);
            let byte = (entry >> 16) as u8;
            if at >= limit {
                break Ok(State::Literal(byte));
            }
            out[at] = byte;
            at += 1;
            continue;
        }
        if entry & SPECIAL != 0 {
            if entry & END == 0 {
                break Err(Error::Malformed);
            }
            bits.consume(entry);
            break Ok(State::EndBlock);
        }
        let length = bits.value(entry);
        let distance = match bits.distance(&mut rest, tables, at) {
            Ok(Some(distance)) => distance,
            Ok(None) => break Ok(State::Distance(length)),
            Err(error) => break Err(error),
        };
        let n = length.min(limit.saturating_sub(at));
        copy_exactly(out, at, distance, n);
        at += n;
        if n < length {
            let length = length - n;
            break Ok(State::Copy { length, distance });
        }
    };
    (span.bits, span.input, span.at) = (bits, rest, at);
}

/// Calling this marks a branch as unlikely, which moves it out of the way.
#[cold]
#[inline(always)]
fn rarely() {}
