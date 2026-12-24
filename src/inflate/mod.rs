//! Safe streaming adaptation of Blood's `std/compress/deflate.blood` and
//! `deflate/inflate/{prefix,compact,tables,fast}.blood` at
//! `6d8d6b2836cb5ef799fb60b9c0fb39d9766a38a1` (Copyright (c) 2026 Anomaly,
//! MIT; see THIRD-PARTY-NOTICES.md). Unlike the stateless prefix decoder, this retains
//! partial fields, Huffman codes, pending matches and a bounded history.

mod history;
mod huffman;

use alloc::boxed::Box;
use core::fmt;
use history::{History, WINDOW};
use huffman::{
    Alphabet, Bits, Tables, CL_ORDER, DIST_BASE, DIST_EXTRA, FIXED, LENGTH_BASE, LENGTH_EXTRA,
};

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
    Precode { index: usize, count: usize },
    Lengths,
    Repeat(u16),
    Codes,
    Literal(u8),
    Length(usize),
    Distance(usize),
    DistanceExtra { length: usize, code: usize },
    Copy { length: usize, distance: usize },
    Trailer,
    Done,
    Failed(Error),
}

// Blood's read_dynamic_lengths, split at every field that may need input.
// The precode can reuse the literal tree and length scratch until it is
// replaced by the actual literal/length and distance tables.
struct Dynamic {
    tables: Tables,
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
        Ok(State::Precode {
            index: 0,
            count: (header >> 10) + 4,
        })
    }

    fn append(&mut self, width: u8, count: usize) -> Result<State, Error> {
        let end = self.index + count;
        if end > self.total {
            return Err(Error::Malformed);
        }
        self.lengths[self.index..end].fill(width);
        self.index = end;
        if end < self.total {
            return Ok(State::Lengths);
        }
        if self.lengths[256] == 0 {
            return Err(Error::Malformed);
        }
        let (lit, dist) = self.lengths[..end].split_at(self.lit_count);
        self.tables.lit.build(lit, Alphabet::Literals)?;
        self.tables.dist.build(dist, Alphabet::Distances)?;
        Ok(State::Codes)
    }
}

/// A single RFC 1951 raw DEFLATE or RFC 1950 zlib stream.
pub struct Inflater {
    state: State,
    bits: Bits,
    zlib: bool,
    last: bool,
    fixed: bool,
    window: usize,
    compatible: bool,
    adler: simd_adler32::Adler32,
    total_in: u64,
    total_out: u64,
    history: History,
    dynamic: Box<Dynamic>,
}

impl fmt::Debug for Inflater {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Inflater")
            .field("zlib", &self.zlib)
            .field("state", &self.state)
            .field("total_in", &self.total_in)
            .field("total_out", &self.total_out)
            .finish_non_exhaustive()
    }
}

impl Inflater {
    /// Decode a zlib stream when `zlib` is true, otherwise raw DEFLATE.
    pub fn new(zlib: bool) -> Self {
        Self {
            state: if zlib { State::Header } else { State::Block },
            bits: Bits::default(),
            zlib,
            last: false,
            fixed: false,
            window: WINDOW,
            compatible: false,
            adler: simd_adler32::Adler32::new(),
            total_in: 0,
            total_out: 0,
            history: History::default(),
            dynamic: Box::new(Dynamic {
                tables: Tables::EMPTY,
                lengths: [0; 316],
                lit_count: 0,
                total: 0,
                index: 0,
            }),
        }
    }

    /// Accept legacy zlib streams whose headers understate the required window.
    /// Still validate the header, available history, 32 KiB limit and checksum.
    /// This choice persists across [`Self::reset`].
    pub fn new_compatible(zlib: bool) -> Self {
        Self {
            compatible: true,
            ..Self::new(zlib)
        }
    }

    /// Reuse allocated scratch. A new block always selects its own tables,
    /// and resetting total_out makes all old history unreachable.
    pub fn reset(&mut self, zlib: bool) {
        self.state = if zlib { State::Header } else { State::Block };
        self.bits = Bits::default();
        self.zlib = zlib;
        self.window = WINDOW;
        self.adler.reset();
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

    /// Whether a literal, match or completion is pending without further input.
    pub fn can_read_without_input(&self) -> bool {
        matches!(
            self.state,
            State::Literal(_) | State::Copy { .. } | State::Done
        )
    }

    /// Return true only after the final block and any zlib trailer. Advance
    /// the two caller slices by the changes in total_in and total_out, even
    /// on error. More input or output space may be needed after Ok(false).
    /// Errors and completion are sticky until reset.
    pub fn decompress(&mut self, input: &[u8], output: &mut [u8]) -> Result<bool, Error> {
        let mut rest = input;
        let mut written = 0;
        let result = self.run(&mut rest, output, &mut written);
        self.total_in += (input.len() - rest.len()) as u64;
        if let Err(error) = result {
            self.state = State::Failed(error);
        } else if !matches!(self.state, State::Done) {
            let bytes = &output[..written];
            if !matches!(self.state, State::Trailer) {
                self.history.retain(self.total_out, bytes);
            }
            if self.zlib {
                self.adler.write(bytes);
            }
        }
        self.total_out += written as u64;
        result
    }

    fn end_block(&mut self) -> State {
        if !self.last {
            return State::Block;
        }
        self.bits = Bits::default(); // Discard only the final byte's padding.
        if self.zlib {
            State::Trailer
        } else {
            State::Done
        }
    }

    fn run(&mut self, input: &mut &[u8], out: &mut [u8], pos: &mut usize) -> Result<bool, Error> {
        // On a short read the state stays at this field and Bits retains its
        // prefix. Continue through EOB and trailers even with no output room.
        macro_rules! need {
            ($value:expr) => {
                match $value {
                    Some(value) => value,
                    None => return Ok(false),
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
                            self.bits = Bits::default();
                            State::StoredHeader
                        }
                        1 => State::Codes,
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
                    State::Stored(len as usize)
                }
                State::Stored(0) => self.end_block(),
                State::Stored(left) => {
                    let n = left.min(input.len()).min(out.len() - *pos);
                    if n == 0 {
                        return Ok(false);
                    }
                    out[*pos..*pos + n].copy_from_slice(&input[..n]);
                    *input = &input[n..];
                    *pos += n;
                    State::Stored(left - n)
                }
                State::DynamicHeader => {
                    let header = need!(self.bits.read(input, 14));
                    self.dynamic.start(header as usize)?
                }
                State::Precode { index, count } => {
                    let d = &mut self.dynamic;
                    d.lengths[CL_ORDER[index]] = need!(self.bits.read(input, 3)) as u8;
                    if index + 1 < count {
                        State::Precode {
                            index: index + 1,
                            count,
                        }
                    } else {
                        d.tables.lit.build(&d.lengths[..19], Alphabet::Precode)?;
                        State::Lengths
                    }
                }
                State::Lengths => {
                    let code = need!(self.bits.symbol(input, &self.dynamic.tables.lit)?);
                    match code {
                        0..=15 => self.dynamic.append(code as u8, 1)?,
                        16 if self.dynamic.index == 0 => return Err(Error::Malformed),
                        _ => State::Repeat(code),
                    }
                }
                State::Repeat(code) => {
                    let d = &mut self.dynamic;
                    let (width, base, extra) = match code {
                        16 => (d.lengths[d.index - 1], 3, 2),
                        17 => (0, 3, 3),
                        _ => (0, 11, 7),
                    };
                    let count = base + need!(self.bits.read(input, extra)) as usize;
                    d.append(width, count)?
                }
                State::Codes => {
                    let tables = if self.fixed {
                        &FIXED
                    } else {
                        &self.dynamic.tables
                    };
                    match need!(self.bits.symbol(input, &tables.lit)?) {
                        literal @ 0..=255 if *pos < out.len() => {
                            out[*pos] = literal as u8;
                            *pos += 1;
                            State::Codes
                        }
                        literal @ 0..=255 => State::Literal(literal as u8),
                        256 => self.end_block(),
                        code @ 257..=285 => State::Length(code as usize - 257),
                        _ => return Err(Error::Malformed),
                    }
                }
                State::Literal(byte) => {
                    if *pos == out.len() {
                        return Ok(false);
                    }
                    out[*pos] = byte;
                    *pos += 1;
                    State::Codes
                }
                State::Length(code) => {
                    let extra = need!(self.bits.read(input, LENGTH_EXTRA[code]));
                    State::Distance(LENGTH_BASE[code] + extra as usize)
                }
                State::Distance(length) => {
                    let tables = if self.fixed {
                        &FIXED
                    } else {
                        &self.dynamic.tables
                    };
                    let code = need!(self.bits.symbol(input, &tables.dist)?) as usize;
                    if code >= 30 {
                        return Err(Error::Malformed);
                    }
                    State::DistanceExtra { length, code }
                }
                State::DistanceExtra { length, code } => {
                    let extra = need!(self.bits.read(input, DIST_EXTRA[code]));
                    let distance = DIST_BASE[code] + extra as usize;
                    if distance > self.window
                        || distance.saturating_sub(*pos) as u64 > self.total_out
                    {
                        return Err(Error::Malformed);
                    }
                    State::Copy { length, distance }
                }
                State::Copy { length, distance } => {
                    let n = length.min(out.len() - *pos);
                    if n == 0 {
                        return Ok(false);
                    }
                    self.history
                        .copy_match(self.total_out, out, *pos, distance, n);
                    *pos += n;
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
                    self.adler.write(&out[..*pos]);
                    if expected != self.adler.finish() {
                        return Err(Error::ChecksumMismatch);
                    }
                    State::Done
                }
                State::Done => return Ok(true),
                State::Failed(e) => return Err(e),
            };
        }
    }
}
