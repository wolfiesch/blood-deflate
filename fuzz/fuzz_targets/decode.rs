#![no_main]
//! Decode arbitrary bytes at once and in pieces. Both must reach the same bytes and verdict as zlib.
use blood_deflate::inflate::{Error, Inflater};
use flate2::{Decompress, FlushDecompress, Status};
use libfuzzer_sys::fuzz_target;

const LIMIT: usize = 1 << 18;

/// Decode until the stream ends, fails, wants more input or fills `LIMIT`.
fn decode(
    mut decoder: Inflater,
    wire: &[u8],
    read: usize,
    room: usize,
) -> (Result<bool, Error>, Vec<u8>, usize) {
    let mut out = vec![0; LIMIT];
    loop {
        let (i, j) = (decoder.total_in() as usize, decoder.total_out() as usize);
        let input = &wire[i..wire.len().min(i.saturating_add(read))];
        let end = LIMIT.min(j.saturating_add(room));
        let result = decoder.decompress(input, &mut out[j..end]);
        let (consumed, written) = (decoder.total_in() as usize, decoder.total_out() as usize);
        assert!(consumed <= i + input.len() && written <= end);
        let stuck = consumed == i && written == j;
        if stuck && result == Ok(false) && written < LIMIT {
            assert!(!decoder.can_read_without_input());
            assert_eq!(consumed, wire.len());
        }
        if result != Ok(false) || stuck {
            out.truncate(written);
            return (result, out, consumed);
        }
    }
}

fuzz_target!(|input: &[u8]| {
    let [a, read, room, wire @ ..] = input else {
        return;
    };
    let (wrap, strict) = (a & 1 != 0, a & 16 != 0);
    let new = || match strict {
        true => Inflater::new(wrap),
        false => Inflater::new_compatible(wrap),
    };
    let (verdict, bytes, consumed) = decode(new(), wire, usize::MAX, usize::MAX);
    let read = 1 + usize::from(*read) * [1, 40][usize::from(a >> 1 & 1)];
    let room = 1 + usize::from(*room) * [1, 11, 130, 400][usize::from(a >> 2 & 3)];
    let pieces = decode(new(), wire, read, room);
    assert_eq!(verdict, pieces.0);
    assert!(bytes == pieces.1);
    if verdict == Ok(true) {
        assert_eq!(consumed, pieces.2);
    }
    // Only the strict mode keeps to the window in the zlib header.
    if bytes.len() == LIMIT || strict && wrap && verdict == Err(Error::Malformed) {
        return;
    }
    let mut zlib = Decompress::new(wrap);
    let mut back = vec![0; LIMIT];
    let mut theirs = zlib.decompress(wire, &mut back, FlushDecompress::None);
    if verdict == Err(Error::Malformed) && theirs.is_ok() {
        // zlib reports an empty code for the code lengths only after reading them.
        let written = zlib.total_out() as usize;
        theirs = zlib.decompress(&[0; 64], &mut back[written..], FlushDecompress::None);
    }
    match verdict {
        Ok(true) => {
            assert!(matches!(theirs, Ok(Status::StreamEnd)));
            assert_eq!(zlib.total_in() as usize, consumed);
        }
        Ok(false) => assert!(matches!(theirs, Ok(Status::Ok | Status::BufError))),
        Err(Error::NeedDict(id)) => assert_eq!(theirs.unwrap_err().needs_dictionary(), Some(id)),
        Err(_) => assert!(theirs.unwrap_err().needs_dictionary().is_none()),
    }
    assert_eq!(zlib.total_out() as usize, bytes.len());
    assert!(back[..bytes.len()] == bytes);
});
