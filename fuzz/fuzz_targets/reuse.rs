#![no_main]
//! Decode three streams through one decoder, some with a small zlib window. After `reset`, each
//! must decode as in a new decoder. Inputs of the `decode` target are useful seeds.
use blood_deflate::inflate::{Error, Inflater};
use blood_deflate_fuzz::expand;
use flate2::{Compress, Compression, FlushCompress, Status};
use libfuzzer_sys::fuzz_target;

const LIMIT: usize = 1 << 17;

/// Decode until the stream ends, fails, wants more input or fills `LIMIT`.
fn decode(
    decoder: &mut Inflater,
    wire: &[u8],
    read: usize,
    room: usize,
) -> (Result<bool, Error>, Vec<u8>, usize) {
    let mut out = vec![0; LIMIT];
    loop {
        let (i, j) = (decoder.total_in() as usize, decoder.total_out() as usize);
        let end = wire.len().min(i + read);
        let result = decoder.decompress(&wire[i..end], &mut out[j..LIMIT.min(j + room)]);
        let (consumed, written) = (decoder.total_in() as usize, decoder.total_out() as usize);
        if result != Ok(false) || consumed == i && written == j {
            out.truncate(written);
            return (result, out, consumed);
        }
    }
}

/// Compress with zlib, the only encoder here that can limit the window.
fn compress(data: &[u8], level: u8, zlib: bool, window: u8) -> Vec<u8> {
    let level = Compression::new(u32::from(level));
    let mut encoder = Compress::new_with_window_bits(level, zlib, window);
    let mut wire = Vec::with_capacity(2 * data.len() + 1024);
    let status = encoder.compress_vec(data, &mut wire, FlushCompress::Finish);
    assert!(matches!(status, Ok(Status::StreamEnd)));
    wire
}

fuzz_target!(|input: &[u8]| {
    let [a, read, room, body @ .., b, windows, split] = input else {
        return;
    };
    let read = 1 + usize::from(*read) * [1, 40][usize::from(a >> 1 & 1)];
    let room = 1 + usize::from(*room) * [1, 11, 130, 400][usize::from(a >> 2 & 3)];
    let new = |zlib| match a & 16 != 0 {
        true => Inflater::new(zlib),
        false => Inflater::new_compatible(zlib),
    };
    let (first, second) = body.split_at(body.len() * usize::from(*split) / 256);
    // Each stream is arbitrary bytes, or valid: short data gets fixed codes, longer data dynamic.
    let stream = |bytes: &[u8], valid: bool, zlib: bool, window: u8| match valid {
        true => {
            let data = expand(bytes, LIMIT - 1);
            let wire = compress(&data, (b >> 4) % 10, zlib, 9 + window % 7);
            (zlib, wire, Some(data))
        }
        false => (zlib, bytes.to_vec(), None),
    };
    let one = stream(first, b & 2 != 0, a & 1 != 0, windows & 15);
    let two = stream(second, b & 4 != 0, b & 1 != 0, windows >> 4);
    // Optionally leave the first stream unfinished, in any state.
    let half = (one.0, one.1[..one.1.len() / 2].to_vec(), None);
    let start = if b & 8 != 0 { &half } else { &one };

    let mut reused = new(start.0);
    for (turn, (zlib, wire, data)) in [start, &two, &one].into_iter().enumerate() {
        if turn > 0 {
            reused.reset(*zlib);
        }
        let (verdict, bytes, consumed) = decode(&mut reused, wire, read, room);
        let fresh = decode(&mut new(*zlib), wire, read, room);
        assert_eq!(verdict, fresh.0);
        assert!(bytes == fresh.1);
        if let Some(data) = data {
            assert_eq!((verdict, consumed), (Ok(true), wire.len()));
            assert!(bytes == *data);
        } else if verdict == Ok(true) {
            assert_eq!(consumed, fresh.2);
        }
    }
});
