//! bench ROUNDS CHUNK FILE... : one thread, one reused encoder per setting, output kept in memory.
//! CHUNK splits the files into inputs of that many bytes; 0 keeps them whole. Every setting runs
//! once per round, so a slow spell on the machine hits them all. The first round is a warm-up that
//! also decodes every stream. Prints the best time of the remaining rounds, tab separated.
use std::time::Instant;

type Codec = Box<dyn FnMut(&[u8], &mut Output)>;

// Keep initialized space for slice-based APIs without zeroing it for every input.
struct Output {
    bytes: Vec<u8>,
    used: usize,
}

fn fill(out: &mut Output, bound: usize, f: impl FnOnce(&mut [u8]) -> usize) {
    let end = out.used + bound;
    if end > out.bytes.len() {
        out.bytes.resize(end, 0);
    }
    out.used += f(&mut out.bytes[out.used..end]);
}

fn zlib_rs(level: i32) -> Codec {
    use libz_rs_sys::*;
    let size = std::mem::size_of::<z_stream>() as i32;
    let mut s: Box<z_stream> = Box::new(unsafe { std::mem::zeroed() });
    let made = unsafe { deflateInit2_(&mut *s, level, 8, -15, 8, 0, zlibVersion(), size) };
    assert_eq!(made, Z_OK);
    Box::new(move |data, out| unsafe {
        assert_eq!(deflateReset(&mut *s), Z_OK);
        let bound = deflateBound(&mut *s, data.len() as _) as usize;
        fill(out, bound, |buf| {
            s.next_in = data.as_ptr() as *mut _;
            s.avail_in = data.len() as _;
            s.next_out = buf.as_mut_ptr();
            s.avail_out = buf.len() as _;
            assert_eq!(deflate(&mut *s, Z_FINISH), Z_STREAM_END);
            s.total_out as usize
        });
    })
}

fn miniz(level: i32) -> Codec {
    use miniz_oxide::deflate::core::*;
    let mut e = Box::new(CompressorOxide::new(create_comp_flags_from_zip_params(
        level, 0, 0,
    )));
    Box::new(move |data, out| {
        e.reset();
        fill(out, data.len() + data.len() / 8 + 1024, |buf| {
            let (status, _, n) = compress(&mut e, data, buf, TDEFLFlush::Finish);
            assert_eq!(status, TDEFLStatus::Done);
            n
        });
    })
}

fn codecs(quick: bool) -> Vec<(String, Codec)> {
    let mut all: Vec<(String, Codec)> = Vec::new();
    let pick = |full: &[u32], few: &[u32]| if quick { few.to_vec() } else { full.to_vec() };
    for l in pick(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10], &[1, 3, 6, 9]) {
        let mut e = blood_deflate::Deflater::new();
        all.push((
            format!("blood-deflate\t{l}"),
            Box::new(move |d, o| {
                o.bytes.truncate(o.used);
                e.deflate(d, l as u8, &mut o.bytes);
                o.used = o.bytes.len();
            }),
        ));
    }
    for l in pick(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 12], &[1, 3, 6, 9]) {
        let level = libdeflater::CompressionLvl::new(l as i32).unwrap();
        let mut e = libdeflater::Compressor::new(level);
        all.push((
            format!("libdeflate (C)\t{l}"),
            Box::new(move |d, o| {
                let bound = e.deflate_compress_bound(d.len());
                fill(o, bound, |buf| e.deflate_compress(d, buf).unwrap())
            }),
        ));
    }
    for l in pick(&[1, 5, 10, 15, 20, 30], &[1, 10, 15, 20]) {
        let mut e = zenflate::Compressor::new(zenflate::CompressionLevel::from_effort(l));
        all.push((
            format!("zenflate\t{l}"),
            Box::new(move |d, o| {
                let bound = zenflate::Compressor::deflate_compress_bound(d.len());
                fill(o, bound, |buf| {
                    e.deflate_compress(d, buf, zenflate::Unstoppable).unwrap()
                })
            }),
        ));
    }
    for l in [1, 3, 6, 9] {
        let mut e = zflate::Compressor::new(zflate::CompressionLevel::new(l).unwrap());
        all.push((
            format!("zflate\t{l}"),
            Box::new(move |d, o| {
                fill(o, zflate::deflate_compress_bound(d.len()), |buf| {
                    e.deflate_compress(d, buf).unwrap()
                })
            }),
        ));
    }
    for l in [1, 3, 6, 9] {
        let mut e = libdeflate_nrp::Compressor::new(libdeflate_nrp::Level::new(l).unwrap());
        all.push((
            format!("libdeflate_nrp\t{l}"),
            Box::new(move |d, o| {
                let bound = libdeflate_nrp::deflate_compress_bound(d.len());
                fill(o, bound, |buf| e.deflate_compress_into(d, buf).unwrap())
            }),
        ));
    }
    for l in pick(&[1, 2, 3, 4, 5, 6, 7, 8, 9], &[1, 3, 6, 9]) {
        use sirocco::deflate::{compress_bound, Encoder, Flush, Level};
        use sirocco::Format::Deflate;
        let mut e = Encoder::new(Deflate, Level::new(l as u8));
        all.push((
            format!("sirocco\t{l}"),
            Box::new(move |d, o| {
                e.reset();
                fill(o, compress_bound(Deflate, d.len()), |buf| {
                    let progress = e.compress(d, buf, Flush::Finish);
                    assert!(progress.done);
                    progress.output.len()
                })
            }),
        ));
    }
    for l in pick(&[1, 2, 3, 6, 9], &[1, 3, 6, 9]) {
        all.push((format!("zlib-rs\t{l}"), zlib_rs(l as i32)));
    }
    for l in [1, 6, 9] {
        all.push((format!("miniz_oxide\t{l}"), miniz(l)));
    }
    all
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (rounds, chunk): (usize, usize) = (args[1].parse().unwrap(), args[2].parse().unwrap());
    let files: Vec<Vec<u8>> = args[3..]
        .iter()
        .map(|f| std::fs::read(f).unwrap())
        .collect();
    let inputs: Vec<&[u8]> = files
        .iter()
        .flat_map(|f| f.chunks(if chunk == 0 { f.len() } else { chunk }))
        .collect();
    let total: usize = inputs.iter().map(|d| d.len()).sum();
    assert!(rounds > 0);
    let mut codecs = codecs(chunk != 0);
    if let Ok(names) = std::env::var("BENCH_ONLY") {
        codecs.retain(|(key, _)| {
            names
                .split(',')
                .any(|s| key.split_once('\t').unwrap().0 == s)
        });
        assert!(!codecs.is_empty(), "no matching encoders");
    }
    let mut results = vec![(f64::MAX, 0f64, 0usize); codecs.len()];
    let mut out = Output {
        bytes: vec![1; total * 5 / 4 + (1 << 20)],
        used: 0,
    };
    let mut ends = Vec::with_capacity(inputs.len());
    for round in 0..=rounds {
        for ((name, codec), result) in codecs.iter_mut().zip(&mut results) {
            out.used = 0;
            out.bytes.resize(out.bytes.capacity(), 0);
            ends.clear();
            let start = Instant::now();
            for data in &inputs {
                codec(data, &mut out);
                ends.push(out.used);
            }
            let ms = start.elapsed().as_secs_f64() * 1e3;
            if round > 0 {
                *result = (result.0.min(ms), result.1.max(ms), out.used);
                continue;
            }
            let (mut at, mut decoder) = (0, libdeflater::Decompressor::new());
            for (data, &end) in inputs.iter().zip(&ends) {
                let mut back = vec![0; data.len()];
                let n = decoder.deflate_decompress(&out.bytes[at..end], &mut back);
                assert!(
                    n == Ok(data.len()) && back == *data,
                    "{name} did not round-trip"
                );
                at = end;
            }
        }
        eprintln!("round {round}/{rounds}");
    }
    println!("encoder\tlevel\tbest ms\tworst ms\tbytes\tMB/s\tratio");
    for ((name, _), (best, worst, bytes)) in codecs.iter().zip(&results) {
        let ratio = 100. * *bytes as f64 / total as f64;
        println!(
            "{name}\t{best:.1}\t{worst:.1}\t{bytes}\t{:.0}\t{ratio:.2}%",
            total as f64 / best / 1e3
        );
    }
}
