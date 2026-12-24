#![no_main]
//! Vary buffer sizes, flush boundaries and levels, then decode through unrelated implementations.
use blood_deflate::{inflate::Inflater, Encoder, Flush};
use blood_deflate_fuzz::expand;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|input: &[u8]| {
    let [a, b, split, read, room, program @ ..] = input else {
        return;
    };
    let wrap = a & 128 != 0;
    let mut decoder = Inflater::new(wrap);
    let mut buf = [0; 4096];
    // Arbitrary, potentially malformed streams. Cap expansion and reset even after errors.
    let _ = decoder.decompress(program, &mut buf);
    decoder.reset(wrap);
    let data = expand(program, 1 << 19);
    let mid = data.len() * usize::from(*split) / 256;
    let flush = [Flush::None, Flush::Partial, Flush::Sync, Flush::Full][usize::from(*b >> 6)];
    let mut encoder = Encoder::new(wrap, a % 11);
    let mut wire = Vec::new();
    for (mut part, mode, level) in [
        (&data[..mid], flush, a % 11),
        (&data[mid..], Flush::Finish, b % 11),
    ] {
        encoder.set_level(level);
        loop {
            let p = encoder.compress(part, &mut buf[..1 + usize::from(*room) * 13], mode);
            part = &part[p.consumed..];
            wire.extend_from_slice(&buf[..p.written]);
            if part.is_empty() && !encoder.has_pending_output() {
                assert_eq!(p.done, mode == Flush::Finish);
                break;
            }
            assert!(p.consumed + p.written > 0);
        }
    }
    let mut independent = libdeflater::Decompressor::new();
    let mut back = vec![0; data.len()];
    let n = if wrap {
        independent.zlib_decompress(&wire, &mut back)
    } else {
        independent.deflate_decompress(&wire, &mut back)
    };
    assert!(n == Ok(data.len()) && back == data);
    loop {
        let (i, j) = (decoder.total_in() as usize, decoder.total_out() as usize);
        let end = wire.len().min(i + 1 + usize::from(*read));
        let done = decoder
            .decompress(&wire[i..end], &mut buf[..1 + usize::from(*room) * 11])
            .unwrap();
        let (consumed, written) = (decoder.total_in() as usize, decoder.total_out() as usize);
        assert!(buf[..written - j] == data[j..written]);
        if done {
            assert_eq!((consumed, written), (wire.len(), data.len()));
            break;
        }
        assert!(consumed > i || written > j);
    }
});
