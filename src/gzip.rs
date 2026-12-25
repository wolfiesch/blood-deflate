//! gzip (RFC 1952) decompression. To compress, see [`Deflater::gzip`](crate::Deflater::gzip) and
//! [`Encoder::gzip`](crate::Encoder::gzip).
//!
//! ```
//! use blood_deflate::{gzip, gzip::Decoder};
//!
//! let data = b"to be, or not to be, that is the question".repeat(100);
//! let file = gzip(&data, 6);
//!
//! let mut decoder = Decoder::new();
//! let mut back = vec![0; data.len()];
//! assert_eq!(decoder.decompress(&file, &mut back), Ok(true));
//! assert_eq!(back, data);
//! ```
use alloc::vec::Vec;

use crate::inflate::{Error, Inflater};
use crc32fast::Hasher;

const EXTRA: u8 = 4;
const NAME: u8 = 8;
const COMMENT: u8 = 16;
const HEADER_CRC: u8 = 2;
const RESERVED: u8 = 0xe0;
/// The longest file name to keep.
const NAME_LIMIT: usize = 4096;

/// The header of a stream written here: no name, no time, and an unknown system.
pub(crate) fn header(level: u8) -> [u8; 10] {
    let effort = match level {
        1 => 4,
        9.. => 2,
        _ => 0,
    };
    [0x1f, 0x8b, 8, 0, 0, 0, 0, 0, effort, 255]
}

/// The checksum, then the length modulo 2^32.
pub(crate) fn trailer(crc: u32, len: u32) -> [u8; 8] {
    (u64::from(len) << 32 | u64::from(crc)).to_le_bytes()
}

/// The next field to read. Fields that can be split between calls count the bytes they have.
#[derive(Clone, Copy, Debug)]
enum State {
    Fixed(usize),
    ExtraLen(usize),
    Extra(usize),
    Name,
    Comment,
    HeaderCrc(usize),
    Body,
    Trailer(usize),
    Done,
    Failed(Error),
}

/// Decodes one gzip member. A file can hold several, one after another: [`reset`](Self::reset) and
/// go on with the input that is left.
#[derive(Debug)]
pub struct Decoder {
    state: State,
    /// The fixed fields of the header, and later the trailer.
    field: [u8; 10],
    flags: u8,
    modified: u32,
    name: Vec<u8>,
    named: bool,
    /// Of the header, then of the output.
    crc: Hasher,
    body: Inflater,
    /// Bytes read outside the body.
    around: u64,
}

impl Default for Decoder {
    fn default() -> Self {
        Self::new()
    }
}

impl Decoder {
    /// A decoder at the start of a member.
    pub fn new() -> Self {
        Self {
            state: State::Fixed(0),
            field: [0; 10],
            flags: 0,
            modified: 0,
            name: Vec::new(),
            named: false,
            crc: Hasher::new(),
            body: Inflater::new(false),
            around: 0,
        }
    }

    /// Start another member, retaining allocations.
    pub fn reset(&mut self) {
        self.state = State::Fixed(0);
        self.flags = 0;
        self.modified = 0;
        self.name.clear();
        self.named = false;
        self.crc.reset();
        self.body.reset(false);
        self.around = 0;
    }

    /// Bytes consumed since construction or reset.
    pub fn total_in(&self) -> u64 {
        self.around + self.body.total_in()
    }

    /// Bytes written since construction or reset.
    pub fn total_out(&self) -> u64 {
        self.body.total_out()
    }

    /// Whether output or completion is pending without further input. Ask this before waiting for
    /// more input, as calls decode ahead of their output.
    pub fn can_read_without_input(&self) -> bool {
        match self.state {
            State::Body => self.body.can_read_without_input(),
            State::Done => true,
            _ => false,
        }
    }

    /// The original file name, once the header has been read. It is whatever the file says: it can
    /// hold a path, and any bytes but zero. A name over 4 KiB counts as none.
    pub fn name(&self) -> Option<&[u8]> {
        let read = matches!(self.state, State::Body | State::Trailer(_) | State::Done);
        (read && self.named).then_some(&self.name[..])
    }

    /// When the original file was modified, in seconds since 1970, or 0 if the header does not say.
    pub fn modified(&self) -> u32 {
        self.modified
    }

    /// Return true only after the member's trailer, which holds a checksum and the length. Advance
    /// the two caller slices by the changes in total_in and total_out, even on error. More input or
    /// output space may be needed after Ok(false). Errors and completion are sticky until reset.
    ///
    /// As with [`Inflater::decompress`], a call may read ahead of a small `output`, never takes
    /// input past the end of the member, and leaves the output beyond total_out unspecified.
    pub fn decompress(&mut self, input: &[u8], output: &mut [u8]) -> Result<bool, Error> {
        let mut rest = input;
        let result = self.run(&mut rest, output);
        if let Err(error) = result {
            self.state = State::Failed(error);
        }
        result
    }

    fn run(&mut self, input: &mut &[u8], output: &mut [u8]) -> Result<bool, Error> {
        loop {
            match self.state {
                State::Body => {
                    let (read, written) = (self.body.total_in(), self.body.total_out());
                    let ended = self.body.decompress(input, output);
                    *input = &input[(self.body.total_in() - read) as usize..];
                    self.crc
                        .update(&output[..(self.body.total_out() - written) as usize]);
                    if !ended? {
                        return Ok(false);
                    }
                    self.state = State::Trailer(0);
                }
                State::Done => return Ok(true),
                State::Failed(error) => return Err(error),
                _ => {
                    let Some((&byte, rest)) = input.split_first() else {
                        return Ok(false);
                    };
                    *input = rest;
                    self.around += 1;
                    self.state = self.field(byte)?;
                }
            }
        }
    }

    /// Take one byte of the header or trailer.
    fn field(&mut self, byte: u8) -> Result<State, Error> {
        if !matches!(self.state, State::HeaderCrc(_) | State::Trailer(_)) {
            self.crc.update(&[byte]);
        }
        Ok(match self.state {
            State::Fixed(at) => {
                self.field[at] = byte;
                let valid = match at {
                    0 => byte == 0x1f,
                    1 => byte == 0x8b,
                    2 => byte == 8,
                    3 => byte & RESERVED == 0,
                    _ => true,
                };
                if !valid {
                    return Err(Error::Malformed);
                }
                if at < 9 {
                    return Ok(State::Fixed(at + 1));
                }
                self.flags = self.field[3];
                let [.., a, b, c, d, _, _] = self.field;
                self.modified = u32::from_le_bytes([a, b, c, d]);
                self.after(0)
            }
            State::ExtraLen(0) => {
                self.field[0] = byte;
                State::ExtraLen(1)
            }
            State::ExtraLen(_) => match u16::from_le_bytes([self.field[0], byte]) {
                0 => self.after(EXTRA),
                len => State::Extra(len.into()),
            },
            State::Extra(1) => self.after(EXTRA),
            State::Extra(left) => State::Extra(left - 1),
            State::Name if byte == 0 => {
                self.named = self.name.len() <= NAME_LIMIT;
                self.after(NAME)
            }
            State::Name => {
                // One byte too many marks a name as too long.
                if self.name.len() <= NAME_LIMIT {
                    self.name.push(byte);
                }
                State::Name
            }
            State::Comment if byte == 0 => self.after(COMMENT),
            State::Comment => State::Comment,
            State::HeaderCrc(0) => {
                self.field[0] = byte;
                State::HeaderCrc(1)
            }
            State::HeaderCrc(_) => {
                let expected = u16::from_le_bytes([self.field[0], byte]);
                if expected != self.crc.clone().finalize() as u16 {
                    return Err(Error::ChecksumMismatch);
                }
                self.after(HEADER_CRC)
            }
            State::Trailer(at) => {
                self.field[at] = byte;
                if at < 7 {
                    return Ok(State::Trailer(at + 1));
                }
                let crc = self.crc.clone().finalize();
                if self.field[..8] != trailer(crc, self.body.total_out() as u32) {
                    return Err(Error::ChecksumMismatch);
                }
                State::Done
            }
            State::Body | State::Done | State::Failed(_) => unreachable!("not a field"),
        })
    }

    /// The field that follows the one with flag `done`, or the fixed fields for 0.
    fn after(&mut self, done: u8) -> State {
        let fields = [
            (EXTRA, State::ExtraLen(0)),
            (NAME, State::Name),
            (COMMENT, State::Comment),
            (HEADER_CRC, State::HeaderCrc(0)),
        ];
        let next = fields.iter().position(|&(flag, _)| flag == done);
        let left = &fields[next.map_or(0, |at| at + 1)..];
        match left.iter().find(|&&(flag, _)| self.flags & flag != 0) {
            Some(&(_, state)) => state,
            None => {
                self.crc.reset();
                State::Body
            }
        }
    }
}
