use alloc::vec::Vec;

use crate::{common::BitWriter, gzip, huff, Deflater};
use crc32fast::Hasher;
use simd_adler32::Adler32;

/// Most new input to buffer.
const CHUNK: usize = 512 * 1024;
/// Most input to encode at once from the caller's slice. Its output is buffered.
const DIRECT: usize = 2 * 1024 * 1024;

/// What to do after the last byte of the supplied input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flush {
    /// Buffer input until the next chunk is ready.
    None,
    /// Make the input decodable with an empty fixed block, without byte alignment.
    Partial,
    /// Make the input decodable and end on a byte boundary.
    Sync,
    /// Like Sync, and allow a fresh raw decoder to start at the following byte.
    Full,
    /// End the stream and write the zlib or gzip trailer when applicable.
    Finish,
}

/// Advance the caller's slices by these counts before calling again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[must_use]
pub struct Progress {
    /// Input bytes accepted, including bytes buffered for a later block.
    pub consumed: usize,
    /// Output bytes delivered to this call's buffer.
    pub written: usize,
    /// The complete stream, including any trailer, has been delivered.
    pub done: bool,
}

/// What goes around the DEFLATE stream, with the state of its trailer.
enum Wrapper {
    None,
    Zlib(Adler32),
    /// The checksum, and the length modulo 2^32.
    Gzip(Hasher, u32),
}

/// A streaming encoder. It buffers up to 512 KiB of new input, and encodes longer
/// slices in place, up to 2 MiB at a time. Each chunk and non-final flush retains
/// the most recent 32 KiB for matches, except for [`Flush::Full`]. Chunk sizes, and
/// so the exact output, depend on how the input and output are split into calls.
/// Supplying everything in the first `Finish` call uses the one-shot parser
/// on the entire slice, so pending output in that case can scale with the input.
pub struct Encoder {
    deflater: Deflater,
    wrapper: Wrapper,
    level: u8,
    started: bool,
    last: Flush,
    bits: BitWriter,
    staged: Vec<u8>,
    pending: Vec<u8>,
    sent: usize,
}

impl Encoder {
    /// Select raw DEFLATE (`false`) or zlib (`true`) and a level from 0 to 10.
    pub fn new(zlib: bool, level: u8) -> Self {
        Self::wrapped(
            match zlib {
                true => Wrapper::Zlib(Adler32::new()),
                false => Wrapper::None,
            },
            level,
        )
    }

    /// Select gzip, with a header without a name or time, and a level from 0 to 10.
    pub fn gzip(level: u8) -> Self {
        Self::wrapped(Wrapper::Gzip(Hasher::new(), 0), level)
    }

    fn wrapped(wrapper: Wrapper, level: u8) -> Self {
        Self {
            deflater: Deflater::new(),
            wrapper,
            level: level.min(10),
            started: false,
            last: Flush::None,
            bits: BitWriter::default(),
            staged: Vec::new(),
            pending: Vec::new(),
            sent: 0,
        }
    }

    /// Start another stream with the same format and level, retaining allocations.
    pub fn reset(&mut self) {
        self.started = false;
        self.last = Flush::None;
        match &mut self.wrapper {
            Wrapper::None => {}
            Wrapper::Zlib(adler) => adler.reset(),
            Wrapper::Gzip(crc, len) => {
                crc.reset();
                *len = 0;
            }
        }
        self.bits = BitWriter::default();
        self.staged.clear();
        self.deflater.scratch.prefix = 0;
        self.pending.clear();
        self.sent = 0;
    }

    /// Change the level for input not yet encoded, including buffered input.
    pub fn set_level(&mut self, level: u8) {
        self.level = level.min(10);
        self.deflater.scratch.learned = None;
    }

    /// Whether encoded bytes can be drained without any more input.
    pub fn has_pending_output(&self) -> bool {
        self.sent < self.pending.len()
    }

    /// Consume input and deliver output. On a full output buffer, pass the
    /// unconsumed suffix and the same flush again. Repeating a completed flush
    /// with empty input does not append a second marker. A zero-length output
    /// buffer leaves the stream unchanged. After `Finish`, call until `done`.
    pub fn compress(&mut self, input: &[u8], output: &mut [u8], flush: Flush) -> Progress {
        let mut p = Progress::default();
        while p.written < output.len() {
            if self.has_pending_output() {
                let n = (self.pending.len() - self.sent).min(output.len() - p.written);
                output[p.written..p.written + n]
                    .copy_from_slice(&self.pending[self.sent..self.sent + n]);
                self.sent += n;
                p.written += n;
                if self.has_pending_output() {
                    break;
                }
                self.pending.clear();
                self.sent = 0;
                continue;
            }
            let rest = &input[p.consumed..];
            if self.last == Flush::Finish
                || (rest.is_empty() && (flush == Flush::None || self.last == flush))
            {
                break;
            }
            let direct_finish = !self.started && flush == Flush::Finish;
            if !self.started {
                match self.wrapper {
                    Wrapper::None => {}
                    Wrapper::Zlib(_) => self
                        .pending
                        .extend_from_slice(&Deflater::header(self.level)),
                    Wrapper::Gzip(..) => self.pending.extend_from_slice(&gzip::header(self.level)),
                }
                self.started = true;
            }
            let prefix = self.deflater.scratch.prefix;
            // The history is the last `prefix` bytes consumed. Once this call has consumed that
            // many, a long input can be encoded where it is, without copying it.
            let from = p.consumed;
            let direct = self.staged.len() == prefix
                && from >= prefix
                && (rest.len() >= CHUNK || flush != Flush::None);
            let take = if direct_finish {
                rest.len()
            } else if direct {
                rest.len().min(DIRECT)
            } else {
                rest.len().min(CHUNK - (self.staged.len() - prefix))
            };
            p.consumed += take;
            self.last = if take == rest.len() {
                flush
            } else {
                Flush::None
            };
            if direct {
                let bytes = &input[from - prefix..p.consumed];
                self.encode(bytes);
                let keep = self.keep(bytes.len());
                self.staged.clear();
                self.staged.extend_from_slice(&bytes[bytes.len() - keep..]);
                self.deflater.scratch.prefix = keep;
            } else {
                self.staged.extend_from_slice(&rest[..take]);
                if self.staged.len() == prefix + CHUNK || self.last != Flush::None {
                    let mut staged = core::mem::take(&mut self.staged);
                    self.encode(&staged);
                    let keep = self.keep(staged.len());
                    let start = staged.len() - keep;
                    staged.copy_within(start.., 0);
                    staged.truncate(keep);
                    self.staged = staged;
                    self.deflater.scratch.prefix = keep;
                }
            }
        }
        p.done = self.last == Flush::Finish && !self.has_pending_output();
        p
    }

    fn keep(&self, len: usize) -> usize {
        match self.last {
            Flush::Finish | Flush::Full => 0,
            _ => len.min(crate::common::WINDOW),
        }
    }

    fn encode(&mut self, bytes: &[u8]) {
        let w = &mut self.bits;
        let out = &mut self.pending;
        w.more = self.last != Flush::Finish;
        let start = self.deflater.scratch.prefix;
        match &mut self.wrapper {
            Wrapper::None => {}
            Wrapper::Zlib(adler) => adler.write(&bytes[start..]),
            Wrapper::Gzip(crc, len) => {
                crc.update(&bytes[start..]);
                *len = len.wrapping_add((bytes.len() - start) as u32);
            }
        }
        if bytes.len() > start || !w.more {
            self.deflater.blocks(w, bytes, self.level, out);
        }
        match self.last {
            Flush::None => {}
            // BFINAL=0, BTYPE=01, then the seven-bit fixed end-of-block code.
            Flush::Partial => w.put(out, 2, 10),
            Flush::Sync | Flush::Full => huff::emit_stored_multi(w, out, &[], 0, 0, false),
            Flush::Finish => {
                w.flush(out);
                match &self.wrapper {
                    Wrapper::None => {}
                    Wrapper::Zlib(adler) => out.extend_from_slice(&adler.finish().to_be_bytes()),
                    Wrapper::Gzip(crc, len) => {
                        out.extend_from_slice(&gzip::trailer(crc.clone().finalize(), *len));
                    }
                }
            }
        }
    }
}
