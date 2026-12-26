//! Compression on several threads. The input is cut into blocks of a fixed size, each compressed
//! with the 32 KiB before it as history, so the output does not depend on the number of threads.

use crate::Fail;
use blood_deflate::Deflater;
use crc32fast::Hasher;
use std::fs::File;
use std::io::{self, Read, Write};
use std::sync::{mpsc, Mutex};
use std::thread;

/// How far back a match can reach.
const WINDOW: usize = 32 << 10;

pub struct Compressor {
    level: u8,
    threads: usize,
    block: usize,
    /// For inputs that are not worth a thread. Kept from file to file.
    deflater: Deflater,
}

/// One block of the input on its way from the reader, over a worker, to the writer. The buffers
/// then go back to the reader.
#[derive(Default)]
struct Part {
    /// The history, then the block.
    input: Vec<u8>,
    start: usize,
    last: bool,
    output: Vec<u8>,
    crc: Hasher,
}

impl Part {
    fn block(&self) -> &[u8] {
        &self.input[self.start..]
    }

    fn compress(&mut self, deflater: &mut Deflater, level: u8) {
        self.crc.reset();
        self.crc.update(&self.input[self.start..]);
        self.output.clear();
        deflater.deflate_part(&self.input, self.start, level, self.last, &mut self.output);
    }
}

/// Reads blocks, one ahead, to know which is the last.
struct Blocks<'a> {
    file: &'a File,
    size: usize,
    ahead: Option<Part>,
}

impl<'a> Blocks<'a> {
    fn new(file: &'a File, size: usize) -> io::Result<Self> {
        let mut blocks = Self {
            file,
            size,
            ahead: None,
        };
        blocks.ahead = Some(blocks.read(Part::default(), &[])?);
        Ok(blocks)
    }

    fn read(&self, mut part: Part, before: &[u8]) -> io::Result<Part> {
        part.input.clear();
        part.input.reserve(WINDOW + self.size);
        part.input
            .extend_from_slice(&before[before.len().saturating_sub(WINDOW)..]);
        part.start = part.input.len();
        self.file
            .take(self.size as u64)
            .read_to_end(&mut part.input)?;
        Ok(part)
    }

    /// The next block, given a part to reuse for the one after it.
    fn next(&mut self, spare: Part) -> Result<Option<Part>, Fail> {
        let Some(mut part) = self.ahead.take() else {
            return Ok(None);
        };
        if part.block().len() == self.size {
            let next = self.read(spare, &part.input).map_err(Fail::Read)?;
            if !next.block().is_empty() {
                self.ahead = Some(next);
            }
        }
        part.last = self.ahead.is_none();
        Ok(Some(part))
    }
}

struct Sink<'a> {
    file: &'a File,
    crc: Hasher,
    read: u64,
    written: u64,
}

impl Sink<'_> {
    fn write(&mut self, bytes: &[u8]) -> Result<(), Fail> {
        self.file.write_all(bytes).map_err(Fail::Write)?;
        self.written += bytes.len() as u64;
        Ok(())
    }

    fn part(&mut self, part: &Part) -> Result<(), Fail> {
        self.write(&part.output)?;
        self.crc.combine(&part.crc);
        self.read += part.block().len() as u64;
        Ok(())
    }
}

impl Compressor {
    pub fn new(level: u8, threads: usize, block: usize) -> Self {
        Self {
            level,
            threads,
            block,
            deflater: Deflater::new(),
        }
    }

    /// Writes `input` as one gzip member, with the file name and time given for its header. Returns
    /// the bytes read and written.
    pub fn run(
        &mut self,
        input: &File,
        output: &File,
        name: Option<&[u8]>,
        modified: u32,
    ) -> Result<(u64, u64), Fail> {
        let mut blocks = Blocks::new(input, self.block).map_err(Fail::Read)?;
        let mut sink = Sink {
            file: output,
            crc: Hasher::new(),
            read: 0,
            written: 0,
        };
        sink.write(&header(self.level, name, modified))?;

        let first = blocks.next(Part::default())?;
        let one_block = first.as_ref().is_none_or(|part| part.last);
        if self.threads == 1 || one_block {
            let mut next = first;
            while let Some(mut part) = next {
                part.compress(&mut self.deflater, self.level);
                sink.part(&part)?;
                next = blocks.next(part)?;
            }
        } else {
            sink = self.parallel(first, blocks, sink)?;
        }

        let mut trailer = [0; 8];
        trailer[..4].copy_from_slice(&sink.crc.clone().finalize().to_le_bytes());
        trailer[4..].copy_from_slice(&(sink.read as u32).to_le_bytes());
        sink.write(&trailer)?;
        Ok((sink.read, sink.written))
    }

    /// This thread reads, one writes, and the others compress.
    fn parallel<'a>(
        &self,
        first: Option<Part>,
        mut blocks: Blocks,
        mut sink: Sink<'a>,
    ) -> Result<Sink<'a>, Fail> {
        type Job = (Part, mpsc::SyncSender<Part>);
        fn next_job(jobs: &Mutex<mpsc::Receiver<Job>>) -> Option<Job> {
            jobs.lock().ok()?.recv().ok()
        }

        let (jobs, queue) = mpsc::channel::<Job>();
        let queue = Mutex::new(queue);
        // Where each result will arrive, in input order. The bound keeps the reader from running
        // ahead of the writer.
        let (order, results) = mpsc::sync_channel::<mpsc::Receiver<Part>>(2 * self.threads);
        let (used, spares) = mpsc::channel::<Part>();
        thread::scope(|scope| {
            for _ in 0..self.threads {
                scope.spawn(|| {
                    let mut deflater = Deflater::new();
                    while let Some((mut part, result)) = next_job(&queue) {
                        part.compress(&mut deflater, self.level);
                        // Nobody waits for it after a write error.
                        let _ = result.send(part);
                    }
                });
            }
            let writer = scope.spawn(move || {
                for result in results {
                    // Only a panicking worker sends nothing, and the scope passes that on.
                    let Ok(part) = result.recv() else { break };
                    sink.part(&part)?;
                    let _ = used.send(part);
                }
                Ok(sink)
            });

            let read = || {
                let mut next = first;
                while let Some(part) = next {
                    let (result, arrives) = mpsc::sync_channel(1);
                    if order.send(arrives).is_err() || jobs.send((part, result)).is_err() {
                        break;
                    }
                    next = blocks.next(spares.try_recv().unwrap_or_default())?;
                }
                Ok(())
            };
            let read = read();
            drop((order, jobs));
            let sink = writer.join().expect("the writer does not panic")?;
            read.map(|()| sink)
        })
    }
}

fn header(level: u8, name: Option<&[u8]>, modified: u32) -> Vec<u8> {
    const DEFLATE: u8 = 8;
    const HAS_NAME: u8 = 8;
    let system = if cfg!(unix) { 3 } else { 255 };
    let effort = match level {
        0 | 1 => 4,
        9.. => 2,
        _ => 0,
    };
    let flags = if name.is_some() { HAS_NAME } else { 0 };
    let mut header = vec![0x1f, 0x8b, DEFLATE, flags];
    header.extend_from_slice(&modified.to_le_bytes());
    header.extend_from_slice(&[effort, system]);
    if let Some(name) = name {
        header.extend_from_slice(name);
        header.push(0);
    }
    header
}
