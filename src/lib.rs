//! Raw DEFLATE (RFC 1951), zlib (RFC 1950) and gzip (RFC 1952) compression and decompression in
//! safe Rust.
//!
//! This started as a port of the [Blood](https://github.com/anomalyco/blood) standard library.
//! Levels go from 0, which stores without compression, to 10, the smallest output. Start with 6.
//!
//! ```
//! let data = b"to be, or not to be, that is the question".repeat(100);
//!
//! // One call:
//! let stream = blood_deflate::deflate(&data, 6);
//! assert!(stream.len() < data.len() / 20);
//!
//! // Many inputs: reuse the tables and append to your own buffer.
//! let mut encoder = blood_deflate::Deflater::new();
//! let mut out = Vec::new();
//! for part in data.chunks(1000) {
//!     out.clear();
//!     encoder.zlib(part, 6, &mut out);
//! }
//! ```
//!
//! For streaming, see [`Encoder`], [`inflate::Inflater`] and [`gzip::Decoder`]. Each call can use
//! new buffers. To compress one input on several threads, see [`Deflater::deflate_part`].
//!
//! The lazy search follows libdeflate and the planner follows Zstandard. `THIRD-PARTY-NOTICES.md`
//! holds all three licences.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

mod common;
mod fast;
pub mod gzip;
mod huff;
pub mod inflate;
mod lazy;
mod links;
mod plan;
mod small;
mod stream;
mod tokens;
mod two;

use alloc::{vec, vec::Vec};
use common::BitWriter;
use core::ops::Range;
pub use stream::{Encoder, Flush, Progress};

/// Reusable compression tables. Output never depends on what an earlier call left behind, so one
/// `Deflater` per thread saves allocations and changes nothing else.
#[derive(Default)]
pub struct Deflater {
    scratch: Scratch,
}

impl Deflater {
    /// An encoder with no tables yet. Each level allocates what it needs on first use.
    pub fn new() -> Self {
        Self::default()
    }

    /// An encoder whose [`deflate`](Self::deflate) output matches Blood v0.0.22 byte for byte.
    /// Blood's levels 0 to 9 are levels 0, 2, 1, 3, 4, 6, 7, 8, 9 and 10 here. Prefer
    /// [`new`](Self::new) otherwise: it is usually faster or smaller.
    pub fn matching_blood() -> Self {
        let mut deflater = Self::default();
        deflater.scratch.blood = true;
        deflater
    }

    /// Appends a raw DEFLATE stream. Level 0 stores, 1 and 2 favor speed, 10 favors size.
    /// Levels above 10 act as 10.
    pub fn deflate(&mut self, input: &[u8], level: u8, out: &mut Vec<u8>) {
        let mut w = BitWriter::default();
        self.blocks(&mut w, input, level, out);
        w.flush(out);
    }

    fn blocks(&mut self, w: &mut BitWriter, input: &[u8], level: u8, out: &mut Vec<u8>) {
        let start = self.scratch.prefix;
        let n = input.len() - start;
        if level == 0 {
            out.reserve(n + (n / common::MAX_STORED + 1) * 5);
            huff::emit_stored_multi(w, out, input, start, input.len(), true);
        } else if n < 3 || (n == 3 && start == 0) {
            small::tiny(w, out, &input[start..]);
        } else {
            out.reserve(n / 2 + 64);
            match (n, level) {
                (..=1_024, _) => small::small(w, out, input, &mut self.scratch),
                // Blood's level 2 is its fastest, so it comes first here.
                (_, 1 | 2) => fast::deflate(w, out, input, level, &mut self.scratch),
                (_, 3) => two::deflate(w, out, input, &mut self.scratch),
                (_, 4..=6) => lazy::deflate(w, out, input, level, &mut self.scratch),
                _ => plan::deflate(w, out, input, level.min(10), &mut self.scratch),
            }
        }
    }

    /// Appends `input` to `out` as a zlib stream: a two-byte header, the DEFLATE stream and an
    /// Adler-32 checksum.
    pub fn zlib(&mut self, input: &[u8], level: u8, out: &mut Vec<u8>) {
        out.extend_from_slice(&Self::header(level));
        self.deflate(input, level, out);
        out.extend_from_slice(&simd_adler32::adler32(&input).to_be_bytes());
    }

    /// Appends `input` to `out` as a gzip file: a header without a name or time, the DEFLATE
    /// stream, a CRC-32 checksum and the length.
    pub fn gzip(&mut self, input: &[u8], level: u8, out: &mut Vec<u8>) {
        out.extend_from_slice(&gzip::header(level));
        self.deflate(input, level, out);
        out.extend_from_slice(&gzip::trailer(crc32fast::hash(input), input.len() as u32));
    }

    /// Appends one part of a raw DEFLATE stream that is compressed in parts, such as on several
    /// threads. The part is `input[start..]`. What comes before it in the whole input is
    /// `input[..start]`, of which the last 32 KiB are used to find matches: give at least those, or
    /// all there is, for the best ratio.
    ///
    /// Each part ends on a byte boundary, so the parts' outputs in order are the whole stream. Only
    /// the final part can and must have `last` set. A part's output depends on nothing but the
    /// arguments, so it does not matter which `Deflater` makes it or when.
    ///
    /// ```
    /// use blood_deflate::{inflate::Inflater, Deflater};
    ///
    /// let data = b"to be, or not to be, that is the question".repeat(100);
    /// let mut deflater = Deflater::new();
    /// let (mut first, mut second) = (Vec::new(), Vec::new());
    /// deflater.deflate_part(&data, 2000, 6, true, &mut second);
    /// deflater.deflate_part(&data[..2000], 0, 6, false, &mut first);
    ///
    /// let mut back = vec![0; data.len()];
    /// let whole = [first, second].concat();
    /// assert_eq!(Inflater::new(false).decompress(&whole, &mut back), Ok(true));
    /// assert_eq!(back, data);
    /// ```
    ///
    /// # Panics
    ///
    /// If `start` is past the end of `input`.
    pub fn deflate_part(
        &mut self,
        input: &[u8],
        start: usize,
        level: u8,
        last: bool,
        out: &mut Vec<u8>,
    ) {
        assert!(start <= input.len(), "the part starts past the input");
        let input = &input[start.saturating_sub(common::WINDOW)..];
        let start = start.min(common::WINDOW);
        self.scratch.prefix = start;
        self.scratch.learned = None;
        let mut w = BitWriter {
            more: !last,
            ..Default::default()
        };
        if last || input.len() > start {
            self.blocks(&mut w, input, level, out);
        }
        if last {
            w.flush(out);
        } else {
            huff::emit_stored_multi(&mut w, out, &[], 0, 0, false);
        }
        self.scratch.prefix = 0;
    }

    fn header(level: u8) -> [u8; 2] {
        // A 32 KiB window, then the level class with its check bits.
        let class = match level {
            0 | 1 => 0x01,
            2..=5 => 0x5e,
            6 => 0x9c,
            _ => 0xda,
        };
        [0x78, class]
    }
}

/// Compresses `input` to a raw DEFLATE stream. See [`Deflater::deflate`].
pub fn deflate(input: &[u8], level: u8) -> Vec<u8> {
    let mut out = Vec::new();
    Deflater::new().deflate(input, level, &mut out);
    out
}

/// Compresses `input` to a zlib stream. See [`Deflater::zlib`].
pub fn zlib(input: &[u8], level: u8) -> Vec<u8> {
    let mut out = Vec::new();
    Deflater::new().zlib(input, level, &mut out);
    out
}

/// Compresses `input` to a gzip file. See [`Deflater::gzip`].
pub fn gzip(input: &[u8], level: u8) -> Vec<u8> {
    let mut out = Vec::new();
    Deflater::new().gzip(input, level, &mut out);
    out
}

/// Buffers shared by the levels. Contents are stale between calls: each driver clears the parts it
/// reads before writing them.
#[derive(Default)]
pub(crate) struct Scratch {
    /// Keep Blood's table sizes and hash key lengths, and so its exact output.
    pub(crate) blood: bool,
    /// Bytes before the current chunk available for matches, never for emission.
    pub(crate) prefix: usize,
    /// The hash key setting levels 1 to 3 had adapted to when the previous chunk ended.
    pub(crate) learned: Option<u8>,
    /// Hash chains, levels 4 to 10.
    pub(crate) links: Vec<u16>,
    /// The second hash chain of levels 4 to 6, for small inputs.
    pub(crate) short_links: Vec<u16>,
    /// Tokens, histogram snapshots and the fast levels' hash tables.
    pub(crate) slab: Vec<u32>,
    /// The hash table of levels 1 and 2 where it lives apart from the slab.
    pub(crate) entries: Vec<u32>,
    /// Planner prices and costs.
    pub(crate) table: Vec<u64>,
    /// The token the planner chose at each position of a part.
    pub(crate) steps: Vec<u32>,
    /// Planner copy of the input near its ends. Bytes outside `window_dirty` hold the sentinel.
    pub(crate) window: Vec<u8>,
    pub(crate) window_dirty: Range<usize>,
}

impl Scratch {
    /// Where adapting starts: `first`, or in a later chunk of a stream, where the last one ended.
    pub(crate) fn learned(&self, first: u8) -> u8 {
        self.learned.filter(|_| self.prefix > 0).unwrap_or(first)
    }
}

/// The first `need` entries of `buffer`, all zero.
pub(crate) fn zeroed(buffer: &mut Vec<u16>, need: usize) -> &mut [u16] {
    let reused = buffer.len() >= need;
    let buffer = sized(buffer, need);
    if reused {
        buffer.fill(0);
    }
    buffer
}

/// The first `need` entries of `buffer`, replaced by a zeroed buffer if it is too short.
pub(crate) fn sized<T: Copy + Default>(buffer: &mut Vec<T>, need: usize) -> &mut [T] {
    if buffer.len() < need {
        *buffer = vec![T::default(); need];
    }
    &mut buffer[..need]
}
