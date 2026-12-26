#![no_main]
//! Build a gzip file with random header fields and body parts, damage it at times, and decode it whole
//! and in pieces. Both must reach the same bytes and verdict as zlib.
use blood_deflate::{gzip::Decoder, inflate::Error, Deflater};
use blood_deflate_fuzz::expand;
use flate2::{Crc, Decompress, FlushDecompress, Status};
use libfuzzer_sys::fuzz_target;

const LIMIT: usize = 1 << 18;

fn crc(bytes: &[u8]) -> u32 {
    let mut crc = Crc::new();
    crc.update(bytes);
    crc.sum()
}

fn build(data: &[u8], flags: u8, level: u8, cuts: &[u8]) -> Vec<u8> {
    let mut file = vec![0x1f, 0x8b, 8, flags, 1, 2, 3, 4, 0, 3];
    if flags & 4 != 0 {
        let len = cuts.len().min(300);
        file.extend_from_slice(&(len as u16).to_le_bytes());
        file.extend_from_slice(&cuts[..len]);
    }
    for flag in [8, 16] {
        if flags & flag != 0 {
            file.extend(cuts.iter().map(|&b| b.max(1)).take(20));
            file.push(0);
        }
    }
    if flags & 2 != 0 {
        let sum = crc(&file) as u16;
        file.extend_from_slice(&sum.to_le_bytes());
    }
    let mut deflater = Deflater::new();
    let mut start = 0;
    for &cut in cuts.iter().take(8) {
        let end = data.len().min(start + usize::from(cut) * 300);
        deflater.deflate_part(&data[..end], start, level, false, &mut file);
        start = end;
    }
    deflater.deflate_part(data, start, level, true, &mut file);
    file.extend_from_slice(&crc(data).to_le_bytes());
    file.extend_from_slice(&(data.len() as u32).to_le_bytes());
    file
}

fn decode(file: &[u8], take: usize, room: usize) -> (Result<bool, Error>, Vec<u8>, u64) {
    let mut decoder = Decoder::new();
    let (mut out, mut buffer) = (Vec::new(), vec![0; room.min(LIMIT)]);
    loop {
        let (read, written) = (decoder.total_in() as usize, decoder.total_out());
        let end = file.len().min(read.saturating_add(take));
        let verdict = decoder.decompress(&file[read..end], &mut buffer);
        out.extend_from_slice(&buffer[..(decoder.total_out() - written) as usize]);
        let moved = decoder.total_in() as usize > read || decoder.total_out() > written;
        if verdict != Ok(false) || !moved || out.len() >= LIMIT {
            return (verdict, out, decoder.total_in());
        }
    }
}

fuzz_target!(|input: &[u8]| {
    let [mode, flags, level, at_low, at_high, bits, take, room, rest @ ..] = input else {
        return;
    };
    let file = if mode & 3 == 0 {
        rest.to_vec()
    } else {
        let (cuts, program) = rest.split_at(rest.len().min(usize::from(mode >> 2)));
        let data = expand(program, LIMIT / 2);
        let mut file = build(&data, flags & 31, level % 11, cuts);
        if mode & 3 == 1 {
            let at = usize::from(u16::from_le_bytes([*at_low, *at_high]));
            // Count from the end for odd bits, to reach the trailer.
            let at = match bits & 1 {
                0 => at % file.len(),
                _ => file.len() - 1 - at % file.len(),
            };
            file[at] ^= bits;
        } else {
            let (verdict, back, read) = decode(&file, usize::MAX, LIMIT);
            assert!(verdict == Ok(true) && back == data && read == file.len() as u64);
        }
        file
    };
    let (verdict, bytes, read) = decode(&file, usize::MAX, LIMIT);
    let pieces = decode(&file, usize::from(*take) + 1, usize::from(*room) * 64 + 1);
    if bytes.len() >= LIMIT || pieces.1.len() >= LIMIT {
        return;
    }
    assert_eq!(verdict, pieces.0);
    // An error can come before or after the bytes decoded ahead of it.
    if verdict.is_ok() {
        assert!(bytes == pieces.1);
        assert_eq!(read, pieces.2);
    }

    let mut zlib = Decompress::new_gzip(15);
    let mut back = vec![0; LIMIT + 1];
    let theirs = zlib.decompress(&file, &mut back, FlushDecompress::None);
    match verdict {
        Ok(true) => {
            assert!(matches!(theirs, Ok(Status::StreamEnd)), "{theirs:?}");
            assert_eq!(zlib.total_in(), read);
            assert!(back[..zlib.total_out() as usize] == bytes);
        }
        Ok(false) => assert!(matches!(theirs, Ok(Status::Ok | Status::BufError)), "{theirs:?}"),
        Err(_) => {
            // zlib checks a field once it has all of it, so a file cut off in a wrong one needs
            // more bytes. No bytes can make it right.
            let theirs = theirs.and_then(|_| {
                let end = zlib.total_out() as usize;
                zlib.decompress(&[0; 512], &mut back[end..], FlushDecompress::None)
            });
            assert!(theirs.is_err(), "{verdict:?} {theirs:?}");
        }
    }
});
