//! Shared by the fuzz targets and the parity check.
use blood_deflate::Deflater;

/// Expands a short program into up to `cap` bytes, so a small fuzz input reaches the block
/// splitting, long matches and window edges that only large data exercises.
pub fn expand(program: &[u8], cap: usize) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut p = program;
    while out.len() < cap && p.len() >= 4 {
        let (op, arg) = (p[0], p[3]);
        let n = (u16::from_le_bytes([p[1], p[2]]) as usize) << ((op >> 3) & 3);
        let n = n.min(cap - out.len());
        p = &p[4..];
        let mut x = u32::from_le_bytes([op, arg, n as u8, 1]).wrapping_mul(0x9e37_79b9) | 1;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x
        };
        match op & 7 {
            // Bytes taken from the program itself.
            0 | 1 => {
                let k = n.min(p.len()).min(arg as usize + 1);
                out.extend_from_slice(&p[..k]);
                p = &p[k..];
            }
            2 => out.extend(std::iter::repeat_n(arg, n)),
            3 => out.extend((0..n).map(|_| next() as u8)),
            // A skewed alphabet of `arg` symbols.
            4 => out.extend((0..n).map(|_| {
                let r = next();
                ((r & 0xff) * (r >> 8 & 0xff) * (arg as u32 + 1) >> 16) as u8
            })),
            // A copy from earlier output. 5 is exact, 6 changes a byte now and then, 7 uses
            // distances at the edge of the 32 KiB window.
            kind => {
                if out.is_empty() {
                    out.push(arg);
                }
                let far = match kind {
                    7 => 32_768 - 4 + (arg as usize & 7),
                    _ => (arg as usize + 1) * (arg as usize + 1),
                };
                let d = far.min(out.len());
                for i in 0..n {
                    let mut b = out[out.len() - d];
                    if kind == 6 && i % (arg as usize + 3) == 0 {
                        b ^= next() as u8;
                    }
                    out.push(b);
                }
            }
        }
    }
    out.truncate(cap);
    out
}

/// The stream must decode to `data` in two independent decoders and must not depend on what the
/// encoder compressed before.
pub fn check(encoder: &mut Deflater, data: &[u8], level: u8) {
    let mut stream = b"kept".to_vec();
    encoder.deflate(data, level, &mut stream);
    assert_eq!(&stream[..4], b"kept");
    let stream = &stream[4..];
    assert!(stream == blood_deflate::deflate(data, level), "reuse changed the output");
    // Incompressible data ends up in stored blocks, at five bytes each.
    assert!(
        stream.len() <= data.len() + data.len() / 512 + 64,
        "{} bytes grew to {}",
        data.len(),
        stream.len()
    );

    let mut back = vec![0; data.len()];
    let n = libdeflater::Decompressor::new()
        .deflate_decompress(stream, &mut back)
        .expect("libdeflate rejects the stream");
    assert!(back[..n] == *data);
    let back = miniz_oxide::inflate::decompress_to_vec(stream).expect("miniz rejects the stream");
    assert!(back == data);

    let zlib = blood_deflate::zlib(data, level);
    let back = miniz_oxide::inflate::decompress_to_vec_zlib(&zlib).expect("bad zlib stream");
    assert!(back == data);
}
