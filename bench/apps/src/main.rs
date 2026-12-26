//! Time the png, zip and tar+gzip paths on real files with one flate2 engine.
//!
//! engine-compare CORPUS OUTPUT_DIR [--write | --decode]
//! --decode skips every encode.
//! Prints one tab-separated row per case:
//! engine scenario level file input_bytes output_bytes output_hash warmup_ns measured_ns

use std::error::Error;
use std::fs;
use std::hash::{DefaultHasher, Hasher};
use std::io::{self, Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use flate2::{
    read::{GzDecoder, ZlibDecoder},
    Compression, GzBuilder,
};
use zip::{write::SimpleFileOptions, CompressionMethod, DateTime, ZipArchive, ZipWriter};

type Result<T, E = Box<dyn Error>> = std::result::Result<T, E>;

const ENGINES: &[&str] = &[
    #[cfg(feature = "miniz")]
    "miniz",
    #[cfg(feature = "ferroflate")]
    "ferroflate",
    #[cfg(feature = "sirocco")]
    "sirocco",
    #[cfg(feature = "zlib-rs")]
    "zlib-rs",
    #[cfg(feature = "zlib-ng")]
    "zlib-ng",
];
const ENGINE: &str = {
    assert!(ENGINES.len() == 1, "enable exactly one engine");
    ENGINES[0]
};
const LEVELS: [u32; 3] = [1, 6, 9];

struct Pixels {
    width: u32,
    height: u32,
    color: png::ColorType,
    data: Vec<u8>,
}

fn load_png(bytes: &[u8]) -> Result<Pixels> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info()?;
    let mut data = vec![0; reader.output_buffer_size().ok_or("image too large")?];
    let frame = reader.next_frame(&mut data)?;
    assert_eq!(frame.bit_depth, png::BitDepth::Eight);
    data.truncate(frame.buffer_size());
    Ok(Pixels {
        width: frame.width,
        height: frame.height,
        color: frame.color_type,
        data,
    })
}

fn write_png(image: &Pixels, level: u32) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, image.width, image.height);
    encoder.set_color(image.color);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_filter(png::Filter::Adaptive);
    // An explicit Level selects flate2's ZlibEncoder, not the fdeflate path.
    encoder.set_deflate_compression(png::DeflateCompression::Level(level as u8));
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&image.data)?;
    writer.finish()?;
    Ok(bytes)
}

/// Members the original archive deflated. Members it stored are left out.
fn load_zip(bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>> {
    let mut archive = ZipArchive::new(Cursor::new(bytes))?;
    let mut members = Vec::new();
    for i in 0..archive.len() {
        let mut file = archive.by_index(i)?;
        if file.is_dir() || file.compression() != CompressionMethod::Deflated {
            continue;
        }
        let mut data = Vec::new();
        file.read_to_end(&mut data)?;
        members.push((file.name()?.into_owned(), data));
    }
    Ok(members)
}

fn write_zip(members: &[(String, Vec<u8>)], level: u32) -> Result<Vec<u8>> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(level.into()))
        .last_modified_time(DateTime::default())
        .unix_permissions(0o644);
    for (name, data) in members {
        writer.start_file(name.as_str(), options)?;
        writer.write_all(data)?;
    }
    Ok(writer.finish()?.into_inner())
}

fn read_zip(bytes: &[u8], capacity: usize) -> Result<Vec<u8>> {
    let mut archive = ZipArchive::new(Cursor::new(bytes))?;
    let mut data = Vec::with_capacity(capacity);
    for i in 0..archive.len() {
        let mut file = archive.by_index(i)?;
        if !file.is_dir() && file.compression() == CompressionMethod::Deflated {
            file.read_to_end(&mut data)?;
        }
    }
    Ok(data)
}

struct Entry<'a> {
    header: &'a tar::Header,
    data: &'a [u8],
}

fn load_tar(input: &[u8]) -> io::Result<Vec<Entry<'_>>> {
    let mut archive = tar::Archive::new(Cursor::new(input));
    let mut entries = Vec::new();
    for entry in archive.entries_with_seek()? {
        let entry = entry?;
        assert!(entry.header().entry_type().is_file());
        let h = entry.raw_header_position() as usize;
        let d = entry.raw_file_position() as usize;
        entries.push(Entry {
            header: tar::Header::from_byte_slice(&input[h..h + 512]),
            data: &input[d..d + entry.size() as usize],
        });
    }
    Ok(entries)
}

fn write_tar<W: Write>(sink: W, entries: &[Entry<'_>]) -> io::Result<W> {
    let mut builder = tar::Builder::new(sink);
    for entry in entries {
        builder.append(entry.header, entry.data)?;
    }
    builder.into_inner()
}

/// The archive step of `cargo package`: tar entries streamed into a named gzip.
fn write_package(name: &str, entries: &[Entry<'_>], level: u32) -> Result<Vec<u8>> {
    let gz = GzBuilder::new()
        .filename(name)
        .mtime(0)
        .operating_system(255)
        .write(Vec::new(), Compression::new(level));
    Ok(write_tar(gz, entries)?.finish()?)
}

fn read_package(bytes: &[u8], capacity: usize) -> Result<Vec<u8>> {
    let mut data = Vec::with_capacity(capacity);
    GzDecoder::new(bytes).read_to_end(&mut data)?;
    Ok(data)
}

/// Unpack through a small reused buffer, as archive extractors do.
fn stream_package(bytes: &[u8], capacity: usize) -> Result<Vec<u8>> {
    let mut data = Vec::with_capacity(capacity);
    let mut reader = GzDecoder::new(bytes);
    let mut buffer = [0; 8192];
    loop {
        match reader.read(&mut buffer)? {
            0 => return Ok(data),
            n => data.extend_from_slice(&buffer[..n]),
        }
    }
}

/// The zlib stream inside a PNG: its IDAT chunks joined.
fn load_idat(bytes: &[u8]) -> Vec<u8> {
    let (mut at, mut data) = (8, Vec::new());
    while at + 12 <= bytes.len() {
        let size = u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        if &bytes[at + 4..at + 8] == b"IDAT" {
            data.extend_from_slice(&bytes[at + 8..at + 8 + size]);
        }
        at += size + 12;
    }
    data
}

fn read_zlib(bytes: &[u8], capacity: usize) -> Result<Vec<u8>> {
    let mut data = Vec::with_capacity(capacity);
    ZlibDecoder::new(bytes).read_to_end(&mut data)?;
    Ok(data)
}

struct Trial<'a> {
    out: &'a Path,
    write: bool,
}

impl Trial<'_> {
    /// One warm-up and one measured call. Level 0 marks a decode.
    fn run(
        &self,
        scenario: &str,
        level: u32,
        file: &str,
        input_bytes: usize,
        work: impl Fn() -> Result<Vec<u8>>,
    ) -> Result<Vec<u8>> {
        let start = Instant::now();
        let first = work()?;
        let warmup = start.elapsed().as_nanos();
        let start = Instant::now();
        let bytes = work()?;
        let measured = start.elapsed().as_nanos();
        if bytes != first {
            return Err(format!("{scenario} {file}: output changed between calls").into());
        }
        let mut hash = DefaultHasher::new();
        hash.write(&bytes);
        println!(
            "{ENGINE}\t{scenario}\t{level}\t{file}\t{input_bytes}\t{}\t{:016x}\t{warmup}\t{measured}",
            bytes.len(),
            hash.finish()
        );
        if self.write && level != 0 {
            let dir = self.out.join(scenario).join(level.to_string());
            fs::create_dir_all(&dir)?;
            fs::write(dir.join(file), &bytes)?;
        }
        Ok(bytes)
    }
}

fn files(dir: PathBuf) -> Result<Vec<(String, Vec<u8>)>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        let name = entry.file_name().into_string().map_err(|_| "file name")?;
        found.push((name, fs::read(entry.path())?));
    }
    found.sort();
    Ok(found)
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let (corpus, out, write, levels) = match args.as_slice() {
        [c, o] => (Path::new(c), Path::new(o), false, &LEVELS[..]),
        [c, o, w] if w == "--write" => (Path::new(c), Path::new(o), true, &LEVELS[..]),
        [c, o, d] if d == "--decode" => (Path::new(c), Path::new(o), false, &[][..]),
        _ => return Err("usage: engine-compare CORPUS OUTPUT_DIR [--write | --decode]".into()),
    };
    let trial = Trial { out, write };

    for (name, bytes) in files(corpus.join("png"))? {
        let idat = load_idat(&bytes);
        let raw = read_zlib(&idat, 0)?.len();
        trial.run("idat", 0, &name, raw, || read_zlib(&idat, raw))?;
        if levels.is_empty() {
            continue;
        }
        let image = load_png(&bytes)?;
        for &level in levels {
            trial.run("png", level, &name, image.data.len(), || {
                write_png(&image, level)
            })?;
        }
    }
    for (name, bytes) in files(corpus.join("zip"))? {
        let members = load_zip(&bytes)?;
        let raw: usize = members.iter().map(|m| m.1.len()).sum();
        for &level in levels {
            trial.run("zip", level, &name, raw, || write_zip(&members, level))?;
        }
        trial.run("unzip", 0, &name, raw, || read_zip(&bytes, raw))?;
    }
    for (name, tar) in files(corpus.join("package"))? {
        let Some(stem) = name.strip_suffix(".tar") else {
            continue;
        };
        let name = format!("{stem}.crate");
        let entries = load_tar(&tar)?;
        if write_tar(Vec::new(), &entries)? != tar {
            return Err(format!("{name}: rebuilt tar differs from the published one").into());
        }
        for &level in levels {
            trial.run("package", level, &name, tar.len(), || {
                write_package(&name, &entries, level)
            })?;
        }
        let published = fs::read(corpus.join("package").join(&name))?;
        if trial.run("unpack", 0, &name, tar.len(), || {
            read_package(&published, tar.len())
        })? != tar
        {
            return Err(format!("{name}: wrong decoded bytes").into());
        }
        trial.run("stream", 0, &name, tar.len(), || {
            stream_package(&published, tar.len())
        })?;
    }
    Ok(())
}
