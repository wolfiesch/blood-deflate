//! Decompression. One thread decodes while another writes.

use crate::Fail;
use blood_deflate::{gzip::Decoder, inflate::Error};
use std::fs::File;
use std::io::{self, Read, Write};
use std::sync::mpsc;
use std::thread;

const BUFFER: usize = 256 << 10;

pub struct Decompressor<'a> {
    file: &'a File,
    buffer: Vec<u8>,
    /// The part of the buffer not decoded yet.
    from: usize,
    to: usize,
    decoder: Decoder,
    /// How the input ended, once it has.
    end: Option<Result<(), Fail>>,
    is_gzip: bool,
    garbage: bool,
    read: u64,
    written: u64,
}

impl<'a> Decompressor<'a> {
    /// Reads the start of the input.
    pub fn new(file: &'a File) -> Result<Self, Fail> {
        let mut new = Self {
            file,
            buffer: vec![0; BUFFER],
            from: 0,
            to: 0,
            decoder: Decoder::new(),
            end: None,
            is_gzip: false,
            garbage: false,
            read: 0,
            written: 0,
        };
        new.is_gzip = new.at_member()?;
        if new.is_gzip {
            // Without room for output, this only gets the header and what the decoder reads ahead.
            new.decode(&mut []);
        } else {
            new.end = Some(Err(Fail::Data(if new.to == 0 {
                "unexpected end of file"
            } else {
                "not in gzip format"
            })));
        }
        Ok(new)
    }

    pub fn is_gzip(&self) -> bool {
        self.is_gzip
    }

    /// The file name in the first header.
    pub fn name(&self) -> Option<&[u8]> {
        self.decoder.name()
    }

    /// The time in the first header, or 0.
    pub fn modified(&self) -> u32 {
        self.decoder.modified()
    }

    /// Whether something other than gzip data and padding followed the last member.
    pub fn garbage(&self) -> bool {
        self.garbage
    }

    /// Bytes read and written.
    pub fn totals(&self) -> (u64, u64) {
        (self.read, self.written)
    }

    /// Copies an input that is not gzip data.
    pub fn copy(&mut self, mut output: &File) -> Result<(), Fail> {
        loop {
            output
                .write_all(&self.buffer[self.from..self.to])
                .map_err(Fail::Write)?;
            self.from = self.to;
            if !self.more()? {
                return Ok(());
            }
        }
    }

    /// Decodes everything, to nowhere if there is no `output`. What comes before an error is
    /// written.
    pub fn run(&mut self, output: Option<&File>, threads: usize) -> Result<(), Fail> {
        let write = |bytes: &[u8]| match output {
            Some(mut file) => file.write_all(bytes).map_err(Fail::Write),
            None => Ok(()),
        };
        let mut buffer = vec![0; BUFFER];
        let mut filled = self.fill(&mut buffer);
        if threads == 1 || output.is_none() || self.end.is_some() {
            write(&buffer[..filled])?;
            while self.end.is_none() {
                filled = self.fill(&mut buffer);
                write(&buffer[..filled])?;
            }
        } else {
            let (full, arrives) = mpsc::sync_channel::<(Vec<u8>, usize)>(2);
            let (used, spares) = mpsc::channel();
            thread::scope(|scope| {
                let writer = scope.spawn(move || {
                    for (buffer, filled) in arrives {
                        write(&buffer[..filled])?;
                        let _ = used.send(buffer);
                    }
                    Ok(())
                });
                while full.send((buffer, filled)).is_ok() && self.end.is_none() {
                    buffer = spares.try_recv().unwrap_or_else(|_| vec![0; BUFFER]);
                    filled = self.fill(&mut buffer);
                }
                drop(full);
                writer.join().expect("the writer does not panic")
            })?;
        }
        self.end.take().unwrap_or(Ok(()))
    }

    /// Fills `output` unless the input ends first. Returns the length filled.
    fn fill(&mut self, output: &mut [u8]) -> usize {
        let mut filled = 0;
        while self.end.is_none() && filled < output.len() {
            filled += self.decode(&mut output[filled..]);
        }
        self.written += filled as u64;
        filled
    }

    /// Decodes what is in the buffer, and gets more if that was not enough.
    fn decode(&mut self, output: &mut [u8]) -> usize {
        let (read, written) = (self.decoder.total_in(), self.decoder.total_out());
        let result = self
            .decoder
            .decompress(&self.buffer[self.from..self.to], output);
        self.from += (self.decoder.total_in() - read) as usize;
        let written = (self.decoder.total_out() - written) as usize;
        let next = match result {
            // Without room for output, the caller still wants this member's name.
            Ok(true) if output.is_empty() => Ok(true),
            Ok(true) => self.at_member().inspect(|&another| {
                if another {
                    self.decoder.reset();
                }
            }),
            Ok(false)
                if self.from == self.to
                    && written < output.len()
                    && !self.decoder.can_read_without_input() =>
            {
                match self.more() {
                    Ok(false) => Err(Fail::Data("unexpected end of file")),
                    more => more,
                }
            }
            Ok(false) => Ok(true),
            Err(Error::ChecksumMismatch) => {
                Err(Fail::Data("invalid compressed data -- checksum error"))
            }
            Err(_) => Err(Fail::Data("invalid compressed data -- format violated")),
        };
        match next {
            Ok(true) => {}
            Ok(false) => self.end = Some(Ok(())),
            Err(fail) => self.end = Some(Err(fail)),
        }
        written
    }

    /// Whether another member starts here. Tapes and block devices pad the last one with zeros.
    fn at_member(&mut self) -> Result<bool, Fail> {
        let first = self.read == 0;
        let mut padded = false;
        loop {
            let undecided = matches!(self.buffer[self.from..self.to], [] | [0x1f]);
            if undecided && self.more()? {
                continue;
            }
            match self.buffer[self.from..self.to] {
                [0, ..] if !first => {
                    self.from += 1;
                    padded = true;
                }
                [0x1f, 0x8b, ..] if !padded => return Ok(true),
                [] => return Ok(false),
                _ => {
                    self.garbage = !first;
                    return Ok(false);
                }
            }
        }
    }

    /// Reads more behind what is left in the buffer. Returns false at the end of the input.
    fn more(&mut self) -> Result<bool, Fail> {
        self.buffer.copy_within(self.from..self.to, 0);
        self.to -= self.from;
        self.from = 0;
        loop {
            match self.file.read(&mut self.buffer[self.to..]) {
                Ok(read) => {
                    self.to += read;
                    self.read += read as u64;
                    return Ok(read > 0);
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(Fail::Read(error)),
            }
        }
    }
}
