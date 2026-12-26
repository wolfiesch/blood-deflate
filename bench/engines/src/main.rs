//! Time one DEFLATE engine on whole buffers in the zlib format.
//!
//! engines CORPUS_DIR OUTPUT_DIR [--write]
//! Prints one tab-separated row per case:
//! engine scenario level file input_bytes output_bytes output_hash warmup_ns measured_ns
//!
//! decode   each file whole, best of 3 calls, from a stream made by miniz_oxide
//!          at level 6, so every engine decodes the same bytes
//! encode   each file whole, one call per level
//! pieces   sample every max(1, full pieces / 400)th piece, each with a fresh decoder
//!          (`decode-pieces`) or encoder at level 6 (`encode-pieces`)

use std::hash::{DefaultHasher, Hasher};
use std::hint::black_box;
use std::path::Path;
use std::time::Instant;

#[cfg(any(
    feature = "miniz",
    feature = "zlib-rs",
    feature = "sirocco",
    feature = "ferroflate",
    feature = "zlib-ng"
))]
mod engine {
    use flate2::{Compress, Compression, Decompress, FlushCompress, FlushDecompress, Status};
    pub const LEVELS: &[u32] = &[1, 6, 9];
    pub fn decode(z: &[u8], out: &mut [u8]) -> usize {
        let mut d = Decompress::new(true);
        let status = d.decompress(z, out, FlushDecompress::Finish).unwrap();
        assert_eq!(status, Status::StreamEnd);
        d.total_out() as usize
    }
    pub fn encode(data: &[u8], level: u32, out: &mut Vec<u8>) {
        let mut c = Compress::new(Compression::new(level), true);
        // Room for data that does not compress, as other engines get.
        out.reserve(data.len() + data.len() / 1000 + 64);
        let status = c.compress_vec(data, out, FlushCompress::Finish).unwrap();
        assert_eq!(status, Status::StreamEnd);
    }
}

#[cfg(feature = "fdeflate")]
mod engine {
    /// fdeflate 0.3 has one fast compression mode, run here as level 1.
    pub const LEVELS: &[u32] = &[1];
    pub fn decode(z: &[u8], out: &mut [u8]) -> usize {
        let mut d = fdeflate::Decompressor::new();
        let (mut read, mut written) = (0, 0);
        while !d.is_done() {
            let (r, w) = d.read(&z[read..], out, written, true).unwrap();
            assert!(r + w > 0 || d.is_done(), "no progress");
            read += r;
            written += w;
        }
        written
    }
    pub fn encode(data: &[u8], _: u32, out: &mut Vec<u8>) {
        let mut c = fdeflate::Compressor::new(out).unwrap();
        c.write_data(data).unwrap();
        c.finish().unwrap();
    }
}

#[cfg(feature = "libdeflate")]
mod engine {
    use libdeflater::{CompressionLvl, Compressor, Decompressor};
    pub const LEVELS: &[u32] = &[1, 6, 9];
    pub fn decode(z: &[u8], out: &mut [u8]) -> usize {
        Decompressor::new().zlib_decompress(z, out).unwrap()
    }
    pub fn encode(data: &[u8], level: u32, out: &mut Vec<u8>) {
        let mut c = Compressor::new(CompressionLvl::new(level as i32).unwrap());
        out.resize(c.zlib_compress_bound(data.len()), 0);
        let n = c.zlib_compress(data, out).unwrap();
        out.truncate(n);
    }
}

#[cfg(feature = "deflate-turbo")]
mod engine {
    use deflate_turbo::{compress_bound, Compressor, Decompressor, Format, Level};
    pub const LEVELS: &[u32] = &[1, 6, 9];
    pub fn decode(z: &[u8], out: &mut [u8]) -> usize {
        Decompressor::new()
            .decompress_into(z, out, Format::Zlib)
            .unwrap()
    }
    pub fn encode(data: &[u8], level: u32, out: &mut Vec<u8>) {
        let mut c = Compressor::new(Level::new(level as u8).unwrap());
        out.resize(compress_bound(data.len(), Format::Zlib), 0);
        let n = c.compress_into(data, out, Format::Zlib).unwrap();
        out.truncate(n);
    }
}

#[cfg(feature = "zune-inflate")]
mod engine {
    use zune_inflate::{DeflateDecoder, DeflateEncoder, DeflateEncodingOptions, DeflateOptions};
    pub const LEVELS: &[u32] = &[1, 6, 9];
    /// It always returns a new buffer, so its times include allocating one.
    pub fn decode(z: &[u8], out: &mut Vec<u8>) -> usize {
        let options = DeflateOptions::default().set_size_hint(out.len());
        *out = DeflateDecoder::new_with_options(z, options)
            .decode_zlib()
            .unwrap();
        out.len()
    }
    pub fn encode(data: &[u8], level: u32, out: &mut Vec<u8>) {
        let options = DeflateEncodingOptions::default().set_level(level as u8);
        *out = DeflateEncoder::new_with_options(data, options).encode_zlib();
    }
}

#[cfg(feature = "zenflate")]
mod engine {
    use zenflate::{CompressionLevel, Compressor, Decompressor, Unstoppable};
    /// libdeflate's levels. Its own scale runs from 0 to 200.
    pub const LEVELS: &[u32] = &[1, 6, 9];
    pub fn decode(z: &[u8], out: &mut [u8]) -> usize {
        let done = Decompressor::new().zlib_decompress(z, out, Unstoppable);
        done.unwrap().output_written
    }
    pub fn encode(data: &[u8], level: u32, out: &mut Vec<u8>) {
        let mut c = Compressor::new(CompressionLevel::libdeflate(level));
        out.resize(Compressor::zlib_compress_bound(data.len()), 0);
        let n = c.zlib_compress(data, out, Unstoppable).unwrap();
        out.truncate(n);
    }
}

#[cfg(feature = "zflate")]
mod engine {
    use zflate::{zlib_compress_bound, CompressionLevel, Compressor, Decompressor};
    pub const LEVELS: &[u32] = &[1, 6, 9];
    pub fn decode(z: &[u8], out: &mut [u8]) -> usize {
        Decompressor::new().zlib_decompress(z, out).unwrap()
    }
    pub fn encode(data: &[u8], level: u32, out: &mut Vec<u8>) {
        let mut c = Compressor::new(CompressionLevel::new(level as u8).unwrap());
        out.resize(zlib_compress_bound(data.len()), 0);
        let n = c.zlib_compress(data, out).unwrap();
        out.truncate(n);
    }
}

#[cfg(feature = "giong-flate")]
mod engine {
    use giong_flate::zlib::{Decoder, Encoder};
    pub const LEVELS: &[u32] = &[1, 6, 9];
    pub fn decode(z: &[u8], out: &mut [u8]) -> usize {
        let mut d = Decoder::new();
        let (mut read, mut written) = (0, 0);
        while !d.is_done() {
            let step = d.decompress(&z[read..], &mut out[written..]).unwrap();
            assert!(step.read + step.written > 0 || d.is_done(), "no progress");
            read += step.read;
            written += step.written;
        }
        written
    }
    pub fn encode(data: &[u8], level: u32, out: &mut Vec<u8>) {
        Encoder::new(level as u8).compress(data, true, out);
    }
}

const ENGINE: &str = {
    let all: &[&str] = &[
        #[cfg(feature = "miniz")]
        "miniz",
        #[cfg(feature = "zlib-rs")]
        "zlib-rs",
        #[cfg(feature = "sirocco")]
        "sirocco",
        #[cfg(feature = "ferroflate")]
        "ferroflate",
        #[cfg(feature = "zlib-ng")]
        "zlib-ng",
        #[cfg(feature = "fdeflate")]
        "fdeflate",
        #[cfg(feature = "libdeflate")]
        "libdeflate",
        #[cfg(feature = "deflate-turbo")]
        "deflate-turbo",
        #[cfg(feature = "zune-inflate")]
        "zune-inflate",
        #[cfg(feature = "zenflate")]
        "zenflate",
        #[cfg(feature = "zflate")]
        "zflate",
        #[cfg(feature = "giong-flate")]
        "giong-flate",
    ];
    assert!(all.len() == 1, "enable exactly one engine");
    all[0]
};

fn time<T>(f: impl FnOnce() -> T) -> (u128, T) {
    let start = Instant::now();
    let value = black_box(f());
    (start.elapsed().as_nanos(), value)
}

fn row(what: (&str, u32, &str), input: usize, output: &[u8], times: (u128, u128)) {
    let mut hash = DefaultHasher::new();
    hash.write(output);
    let (scenario, level, file) = what;
    println!(
        "{ENGINE}\t{scenario}\t{level}\t{file}\t{input}\t{}\t{:016x}\t{}\t{}",
        output.len(),
        hash.finish(),
        times.0,
        times.1
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (corpus, out_dir) = (Path::new(&args[0]), Path::new(&args[1]));
    let write = args.get(2).is_some_and(|a| a == "--write");
    let mut paths: Vec<_> = std::fs::read_dir(corpus)
        .expect("corpus")
        .map(|e| e.unwrap().path())
        .collect();
    paths.sort();
    let prepare = |data: &[u8]| miniz_oxide::deflate::compress_to_vec_zlib(data, 6);

    for path in paths {
        let name = path.file_name().unwrap().to_str().unwrap();
        let data = std::fs::read(&path).unwrap();

        let z = prepare(&data);
        let mut out = vec![0; data.len()];
        let mut times = [0; 3];
        for t in &mut times {
            let (ns, n) = time(|| engine::decode(&z, &mut out));
            assert!(n == data.len() && out == data, "{name}: wrong bytes");
            *t = ns;
        }
        row(
            ("decode", 0, name),
            data.len(),
            &out,
            (times[0], *times.iter().min().unwrap()),
        );

        for &level in engine::LEVELS {
            // Reserved and touched first, so that page faults are not timed.
            let mut out = vec![1; data.len() + data.len() / 8 + 1024];
            out.clear();
            let (ns, ()) = time(|| engine::encode(&data, level, &mut out));
            row(("encode", level, name), data.len(), &out, (ns, ns));
            if write {
                let dir = out_dir.join("encode").join(level.to_string());
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(dir.join(name), &out).unwrap();
            }
        }

        for size in [256, 1024, 4096, 65536] {
            let step = (data.len() / size / 400).max(1);
            let pieces: Vec<&[u8]> = data.chunks_exact(size).step_by(step).collect();
            let packed: Vec<Vec<u8>> = pieces.iter().map(|p| prepare(p)).collect();
            let label = format!("{name}@{size}");
            let total = pieces.len() * size;
            let mut out = vec![0; size];
            let mut decode = || {
                for z in &packed {
                    assert_eq!(engine::decode(z, &mut out), size);
                    black_box(&mut out);
                }
            };
            let times = (time(&mut decode).0, time(&mut decode).0);
            for (z, p) in packed.iter().zip(&pieces) {
                assert!(engine::decode(z, &mut out) == size && out == *p, "{label}");
            }
            row(("decode-pieces", 0, &label), total, &[], times);

            if !engine::LEVELS.contains(&6) {
                continue;
            }
            let mut made = vec![Vec::with_capacity(size * 2 + 1024); pieces.len()];
            let mut encode = || {
                for (p, out) in pieces.iter().zip(&mut made) {
                    out.clear();
                    engine::encode(p, 6, out);
                }
            };
            let times = (time(&mut encode).0, time(&mut encode).0);
            for (z, p) in made.iter().zip(&pieces) {
                let back = miniz_oxide::inflate::decompress_to_vec_zlib(z).unwrap();
                assert!(back == *p, "{label}: wrong bytes");
            }
            row(("encode-pieces", 6, &label), total, &made.concat(), times);
        }
    }
}
