//! gzip headers, trailers and members, and streams compressed in independent parts.
use blood_deflate::{gzip, gzip::Decoder, inflate::Error, Deflater, Encoder, Flush};
use flate2::{read::GzDecoder, Compression, GzBuilder};
use std::io::{Read, Write};

fn sample(len: usize) -> Vec<u8> {
    let mut x = 1u32;
    (0..len)
        .map(|i| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            b"etaoin shrdlu"[(x >> 28) as usize % 13] ^ u8::from(i % 97 == 0)
        })
        .collect()
}

/// Decodes one member with input and output in pieces, and returns its bytes and what it consumed.
fn decode(
    decoder: &mut Decoder,
    file: &[u8],
    take: usize,
    room: usize,
) -> Result<(Vec<u8>, usize), Error> {
    let (mut out, mut buffer) = (Vec::new(), vec![0; room]);
    loop {
        let (read, written) = (decoder.total_in() as usize, decoder.total_out());
        let end = file.len().min(read + take);
        let done = decoder.decompress(&file[read..end], &mut buffer)?;
        out.extend_from_slice(&buffer[..(decoder.total_out() - written) as usize]);
        if done {
            return Ok((out, decoder.total_in() as usize));
        }
        let moved = decoder.total_in() as usize > read || decoder.total_out() > written;
        assert!(moved, "stuck at {read} of {}", file.len());
    }
}

/// A file with the given flags, whose optional fields are filled in.
fn file_with(flags: u8, body: &[u8]) -> Vec<u8> {
    let mut file = vec![0x1f, 0x8b, 8, flags, 1, 2, 3, 4, 0, 3];
    if flags & 4 != 0 {
        file.extend_from_slice(b"\x05\x00a\0b\0c");
    }
    if flags & 8 != 0 {
        file.extend_from_slice(b"notes.txt\0");
    }
    if flags & 16 != 0 {
        file.extend_from_slice(b"a comment\0");
    }
    if flags & 2 != 0 {
        let crc = crc32(&file) as u16;
        file.extend_from_slice(&crc.to_le_bytes());
    }
    file.extend_from_slice(&gzip(body, 6)[10..]);
    file
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = flate2::Crc::new();
    crc.update(bytes);
    crc.sum()
}

#[test]
fn other_decoders_read_every_level_whole_and_streamed() {
    for len in [0, 1, 1_000, 70_000, 700_000] {
        let data = sample(len);
        for level in 0..=10 {
            let mut encoder = Encoder::gzip(level);
            for _ in 0..2 {
                let mut streamed = Vec::new();
                let (mut at, mut buffer) = (0, [0; 5_000]);
                loop {
                    let end = data.len().min(at + 100_000);
                    let flush = match end == data.len() {
                        true => Flush::Finish,
                        false => Flush::None,
                    };
                    let p = encoder.compress(&data[at..end], &mut buffer, flush);
                    at += p.consumed;
                    streamed.extend_from_slice(&buffer[..p.written]);
                    if p.done {
                        break;
                    }
                }
                for file in [&streamed, &gzip(&data, level)] {
                    let mut back = Vec::new();
                    GzDecoder::new(&file[..]).read_to_end(&mut back).unwrap();
                    assert!(back == data, "level {level}, {len} bytes");
                }
                encoder.reset();
            }
        }
    }
}

#[test]
fn files_from_another_encoder_decode_in_pieces() {
    let data = sample(200_000);
    let mut writer = GzBuilder::new()
        .filename("data.bin")
        .comment("c")
        .extra(vec![7; 300])
        .mtime(1_700_000_000)
        .write(Vec::new(), Compression::default());
    writer.write_all(&data).unwrap();
    let file = writer.finish().unwrap();
    let mut decoder = Decoder::new();
    for (take, room) in [(file.len(), data.len()), (1, 777), (4_096, 1), (13, 70_000)] {
        decoder.reset();
        assert_eq!(decoder.name(), None);
        let (back, read) = decode(&mut decoder, &file, take, room).unwrap();
        assert!(back == data && read == file.len());
        assert_eq!(decoder.name(), Some(&b"data.bin"[..]));
        assert_eq!(decoder.modified(), 1_700_000_000);
    }
}

#[test]
fn every_mix_of_optional_fields() {
    let mut decoder = Decoder::new();
    for flags in 0..32 {
        let file = file_with(flags, b"hello");
        for take in [1, file.len()] {
            decoder.reset();
            let (back, read) = decode(&mut decoder, &file, take, 100).unwrap();
            assert_eq!((&back[..], read), (&b"hello"[..], file.len()));
            assert_eq!(decoder.name().is_some(), flags & 8 != 0);
            assert_eq!(decoder.modified(), 0x0403_0201);
        }
    }
}

#[test]
fn damage_is_an_error_and_a_cut_is_not_the_end() {
    let file = file_with(31, b"hello, hello, hello");
    for cut in 0..file.len() {
        let mut decoder = Decoder::new();
        let mut out = [0; 100];
        assert_eq!(decoder.decompress(&file[..cut], &mut out), Ok(false));
        assert_eq!(decoder.total_in(), cut as u64);
        assert_eq!(decoder.decompress(&file[cut..], &mut out), Ok(true));
    }
    let check = |at: usize, bit: u8, error: Error| {
        let mut bad = file.clone();
        bad[at] ^= bit;
        let mut decoder = Decoder::new();
        let mut out = [0; 100];
        assert_eq!(decoder.decompress(&bad, &mut out), Err(error), "byte {at}");
        assert_eq!(decoder.decompress(&bad, &mut out), Err(error), "sticky");
    };
    for at in 0..3 {
        check(at, 1, Error::Malformed);
    }
    for bit in [32, 64, 128] {
        check(3, bit, Error::Malformed);
    }
    // The time is covered by the header's checksum, and the rest by the trailer's.
    check(4, 1, Error::ChecksumMismatch);
    for at in file.len() - 8..file.len() {
        check(at, 128, Error::ChecksumMismatch);
    }
}

#[test]
fn members_follow_each_other() {
    let parts = [sample(100_000), Vec::new(), sample(5)];
    let mut file: Vec<u8> = parts.iter().flat_map(|part| gzip(part, 6)).collect();
    file.extend_from_slice(b"rest");
    let (mut at, mut decoder) = (0, Decoder::new());
    for part in &parts {
        decoder.reset();
        let (back, read) = decode(&mut decoder, &file[at..], 50_000, 30_000).unwrap();
        assert!(back == *part);
        at += read;
    }
    assert_eq!(&file[at..], b"rest");
}

#[test]
fn an_endless_name_is_not_kept() {
    let mut decoder = Decoder::new();
    let mut file = file_with(0, b"hello");
    file[3] = 8;
    file.splice(10..10, [vec![b'x'; 5_000], vec![0]].concat());
    assert_eq!(decoder.decompress(&file, &mut [0; 5]), Ok(true));
    assert_eq!(decoder.name(), None);
}

#[test]
fn parts_join_to_one_stream_whatever_made_them() {
    let data = sample(300_000);
    let mut used = Deflater::new();
    used.deflate(&sample(50_000), 9, &mut Vec::new());
    for level in 0..=10 {
        // Empty parts, tiny ones, and one with more history than the window.
        let ends = [
            0, 1, 1, 3, 1_000, 20_000, 100_000, 299_999, 300_000, 300_000,
        ];
        let part = |deflater: &mut Deflater, i: usize| {
            let (start, end) = (if i == 0 { 0 } else { ends[i - 1] }, ends[i]);
            let mut out = Vec::new();
            deflater.deflate_part(&data[..end], start, level, i == ends.len() - 1, &mut out);
            // Older history than the window changes nothing.
            let from = start.saturating_sub(32_768);
            let mut trimmed = Vec::new();
            let last = i == ends.len() - 1;
            deflater.deflate_part(&data[from..end], start - from, level, last, &mut trimmed);
            assert!(out == trimmed, "level {level}, part {i}");
            out
        };
        let fresh: Vec<_> = (0..ends.len())
            .map(|i| part(&mut Deflater::new(), i))
            .collect();
        for i in (0..ends.len()).rev() {
            assert!(part(&mut used, i) == fresh[i], "level {level}, part {i}");
        }
        let mut back = Vec::new();
        flate2::read::DeflateDecoder::new(&fresh.concat()[..])
            .read_to_end(&mut back)
            .unwrap();
        assert!(back == data, "level {level}");
        // A one-shot call afterwards sees no history.
        let mut after = Vec::new();
        used.deflate(&data[..50_000], level, &mut after);
        assert!(after == blood_deflate::deflate(&data[..50_000], level));
    }
}
