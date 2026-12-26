//! Decoder state, format errors, history bounds and zlib compatibility.
use blood_deflate::inflate::{Error, Inflater};
use miniz_oxide::deflate::{compress_to_vec, compress_to_vec_zlib};
use miniz_oxide::inflate::decompress_to_vec;

fn encode(bytes: &[u8], zlib: bool, level: u8) -> Vec<u8> {
    if zlib {
        compress_to_vec_zlib(bytes, level)
    } else {
        compress_to_vec(bytes, level)
    }
}

fn stream(encoded: &[u8], expected: &[u8], zlib: bool, widths: &[(usize, usize)]) {
    let mut data = encoded.to_vec();
    data.extend_from_slice(b"untouched");
    let mut decoder = Inflater::new(zlib);
    let mut result = Vec::new();
    let mut scratch = [0u8; 1024];
    for &(read, room) in widths.iter().cycle() {
        let start = decoder.total_in() as usize;
        let end = if decoder.can_read_without_input() {
            start
        } else {
            (start + read).min(data.len())
        };
        let done = decoder
            .decompress(&data[start..end], &mut scratch[..room])
            .unwrap();
        let consumed = decoder.total_in() as usize;
        let written = decoder.total_out() as usize - result.len();
        assert!((start..=end).contains(&consumed));
        assert!(written <= room);
        result.extend_from_slice(&scratch[..written]);
        assert!(result.len() <= expected.len());
        if done {
            assert_eq!(consumed, encoded.len());
            assert_eq!(result, expected);
            assert!(decoder.can_read_without_input());
            assert_eq!(decoder.decompress(&data[consumed..], &mut []), Ok(true));
            assert_eq!(decoder.total_in() as usize, consumed);
            return;
        }
        assert!(consumed > start || written > 0, "stalled: {decoder:?}");
    }
}

#[test]
fn miniz_arbitrary_splits_and_single_byte_buffers() {
    let text = b"Bounded output history: abcabcabc. Partial codes and matches.\n".repeat(350);
    let mut random = 0x37a2b947u32;
    let widths: Vec<_> = (0..127)
        .map(|_| {
            random ^= random << 13;
            random ^= random >> 17;
            random ^= random << 5;
            (
                1 + (random as usize % 97),
                1 + ((random >> 8) as usize % 1024),
            )
        })
        .collect();
    for zlib in [false, true] {
        for level in [0, 1, 6, 10] {
            for bytes in [&b""[..], b"a", b"short string", &text] {
                let encoded = encode(bytes, zlib, level);
                stream(&encoded, bytes, zlib, &[(1, 1)]);
                stream(&encoded, bytes, zlib, &widths);
                stream(&encoded, bytes, zlib, &[(encoded.len() + 9, 7)]);
            }
        }
    }
}

#[test]
fn far_matches_decode_in_pieces_of_any_size() {
    let mut random = 0x37a2b947u32;
    let mut next = || {
        random ^= random << 13;
        random ^= random >> 17;
        random ^= random << 5;
        random as usize >> 8
    };
    // Codes over 8 bits, and distances with 13 more. A piece then often ends
    // with a few bytes unread while part of such a code is held.
    let mut bytes: Vec<u8> = (0..32_768).map(|_| next() as u8).collect();
    while bytes.len() < 40_000 {
        let from = bytes.len() - 25_000 - next() % 7_000;
        bytes.extend_from_within(from..from + 4 + next() % 8);
        bytes.push(next() as u8);
    }
    let encoded = encode(&bytes, false, 9);
    for piece in 1..=40 {
        stream(&encoded, &bytes, false, &[(piece, 1024)]);
    }
}

#[test]
fn every_truncation_can_resume_and_reset() {
    let bytes = b"the quick brown fox jumps over the lazy dog\n".repeat(50);
    let mut decoder = Inflater::new(false);
    let mut output = vec![0; bytes.len()];
    for zlib in [true, false] {
        let encoded = encode(&bytes, zlib, 6);
        for cut in 0..encoded.len() {
            decoder.reset(zlib);
            assert_eq!(decoder.decompress(&encoded[..cut], &mut output), Ok(false));
            let pos = decoder.total_out() as usize;
            assert_eq!(&output[..pos], &bytes[..pos]);
            assert_eq!(decoder.total_in() as usize, cut);
            assert!(!decoder.can_read_without_input());
            assert_eq!(decoder.decompress(&[], &mut output[pos..]), Ok(false));
            assert_eq!(
                decoder.decompress(&encoded[cut..], &mut output[pos..]),
                Ok(true)
            );
            assert_eq!(output, bytes);
            assert_eq!(decoder.total_out() as usize, bytes.len());
            assert_eq!(decoder.total_in() as usize, encoded.len());
        }
    }
}

#[test]
fn no_output_room_can_finish_or_leave_pending_output() {
    let mut decoder = Inflater::new(false);
    for zlib in [false, true] {
        decoder.reset(zlib);
        assert_eq!(decoder.decompress(&encode(b"", zlib, 6), &mut []), Ok(true));
    }
    decoder.reset(false);
    // Fixed literal 'a', length 258, distance 1, end of block.
    let mut bits = Stream::default();
    bits.put(3, 3);
    bits.code(0x30 + b'a' as u32, 8);
    bits.code(0xc5, 8);
    bits.code(0, 5);
    bits.code(0, 7);
    assert_eq!(decoder.decompress(&bits.data, &mut []), Ok(false));
    assert!(decoder.can_read_without_input());
    let mut output = [0; 259];
    assert_eq!(decoder.decompress(&[], &mut output[..1]), Ok(false));
    let start = decoder.total_in() as usize;
    assert_eq!(
        decoder.decompress(&bits.data[start..], &mut output[1..2]),
        Ok(false)
    );
    assert!(decoder.can_read_without_input());
    // The end was decoded ahead, but is only reported with the last output.
    assert_eq!(decoder.total_in() as usize, bits.data.len());
    assert_eq!(decoder.decompress(&[], &mut output[2..258]), Ok(false));
    assert!(decoder.can_read_without_input());
    assert_eq!(decoder.decompress(&[], &mut output[258..]), Ok(true));
    assert_eq!(output, [b'a'; 259]);
    assert_eq!(decoder.decompress(&[], &mut []), Ok(true));
}

#[test]
fn dictionary_id_is_big_endian_and_consumed_only_when_complete() {
    let data = [0x78, 0x20, 0x12, 0x34, 0x56, 0x78, 0xff];
    let mut decoder = Inflater::new(true);
    for cut in 0..6 {
        decoder.reset(true);
        assert_eq!(decoder.decompress(&data[..cut], &mut []), Ok(false));
        assert_eq!(decoder.total_in(), cut as u64);
        assert_eq!(
            decoder.decompress(&data[cut..], &mut []),
            Err(Error::NeedDict(0x12345678))
        );
        assert_eq!(decoder.total_in(), 6);
        assert_eq!(decoder.total_out(), 0);
    }
}

#[test]
fn checksum_error_reports_written_prefix_and_is_sticky() {
    let bytes = vec![0xff; 70000];
    let mut encoded = encode(&bytes, true, 6);
    *encoded.last_mut().unwrap() ^= 1;
    let size = encoded.len();
    encoded.extend_from_slice(b"tail");
    let mut decoder = Inflater::new(true);
    let mut output = vec![0; bytes.len()];
    assert_eq!(
        decoder.decompress(&encoded, &mut output),
        Err(Error::ChecksumMismatch)
    );
    assert_eq!(bytes, output);
    assert_eq!(
        decoder.decompress(b"tail", &mut output),
        Err(Error::ChecksumMismatch)
    );
    assert_eq!(decoder.total_in(), size as u64);
    assert_eq!(decoder.total_out(), bytes.len() as u64);
    decoder.reset(false);
    assert_eq!(decoder.decompress(&[3, 0], &mut []), Ok(true));
    assert_eq!(decoder.total_out(), 0);
}

#[test]
fn checksum_error_waits_for_bytes_decoded_ahead() {
    let mut bytes: Vec<_> = (0..10000u32).flat_map(|i| (i / 7).to_le_bytes()).collect();
    bytes.extend_from_slice(&[b'x'; 1000]);
    let mut encoded = encode(&bytes, true, 6);
    *encoded.last_mut().unwrap() ^= 1;
    // With more input after it and a long last match, some of these rooms end
    // inside that match, in a call that also reads the trailer.
    let size = encoded.len();
    encoded.extend_from_slice(&[0; 32]);
    let mut decoder = Inflater::new(true);
    let mut waited = false;
    for room in (1..=300).chain([4096, 65535]) {
        decoder.reset(true);
        let mut output = vec![0; bytes.len()];
        let error = loop {
            let (from, to) = (decoder.total_in() as usize, decoder.total_out() as usize);
            let end = output.len().min(to + room);
            match decoder.decompress(&encoded[from..], &mut output[to..end]) {
                Ok(done) => assert!(!done),
                Err(error) => break error,
            }
            if decoder.total_in() as usize == size {
                waited |= (decoder.total_out() as usize) < bytes.len();
                assert!(
                    decoder.can_read_without_input() || decoder.total_out() as usize == bytes.len()
                );
            }
        };
        assert_eq!(error, Error::ChecksumMismatch);
        assert_eq!(decoder.total_in(), size as u64);
        assert_eq!(decoder.total_out(), bytes.len() as u64, "room {room}");
        assert!(output == bytes, "room {room}");
    }
    assert!(waited, "no call decoded the trailer ahead of its output");
}

#[derive(Default)]
struct Stream {
    data: Vec<u8>,
    bits: usize,
}

impl Stream {
    fn put(&mut self, value: u32, width: usize) {
        for shift in 0..width {
            if self.bits % 8 == 0 {
                self.data.push(0);
            }
            *self.data.last_mut().unwrap() |= (((value >> shift) & 1) as u8) << (self.bits % 8);
            self.bits += 1;
        }
    }

    fn code(&mut self, value: u32, width: usize) {
        self.put(value.reverse_bits() >> (32 - width), width);
    }

    fn stored(bytes: &[u8]) -> Self {
        let len = bytes.len() as u16;
        let mut data = vec![0]; // non-final, stored
        data.extend_from_slice(&len.to_le_bytes());
        data.extend_from_slice(&(!len).to_le_bytes());
        data.extend_from_slice(bytes);
        Self {
            bits: data.len() * 8,
            data,
        }
    }

    // A complete four-bit precode spelling lengths 0..15 directly.
    fn dynamic(&mut self, lit: &[u8], dist: &[u8]) {
        self.put(5, 3);
        self.put((lit.len() - 257) as u32, 5);
        self.put((dist.len() - 1) as u32, 5);
        self.put(15, 4);
        for _ in 0..3 {
            self.put(0, 3);
        }
        for _ in 0..16 {
            self.put(4, 3);
        }
        for &width in lit.iter().chain(dist) {
            self.code(width as u32, 4);
        }
    }
}

#[test]
fn longest_codes_and_singleton_trees() {
    let mut lit = [0; 258];
    let mut dist = [0; 16];
    for (i, width) in dist.iter_mut().enumerate() {
        *width = (i + 1).min(15) as u8;
    }
    lit[..14].copy_from_slice(&dist[..14]);
    lit[256..].fill(15);
    let mut bits = Stream::stored(&[b'x'; 193]);
    bits.dynamic(&lit, &dist);
    bits.code(0x3ffe, 14); // literal 13
    bits.code(0x7fff, 15); // length 3
    bits.code(0x7fff, 15); // distance 193
    bits.put(0, 6);
    bits.code(0x7ffe, 15); // EOB
    let mut expected = vec![b'x'; 193];
    expected.extend_from_slice(b"\rxxx");
    assert_eq!(decompress_to_vec(&bits.data).unwrap(), expected);
    stream(&bits.data, &expected, false, &[(1, 1)]);
    stream(&bits.data, &expected, false, &[(1000, 1024)]);

    let mut bits = Stream::default();
    let mut lit = [0; 257];
    lit[256] = 1;
    bits.dynamic(&lit, &[0]);
    bits.code(0, 1);
    stream(&bits.data, &[], false, &[(1, 1)]);
}

// The decoder copies a match at once if its length and distance allow it, up to
// one of two lengths, which it picks by the codes of the block.
#[test]
fn short_matches_at_every_close_distance() {
    let numbers = |first: usize, plain: usize, step: usize, count: usize| {
        let mut base = first;
        let next = move |i: usize| {
            let extra = if i < plain { 0 } else { i / step - 1 };
            base += 1 << extra;
            (base - (1 << extra), extra)
        };
        (0..count).map(next).collect::<Vec<_>>()
    };
    let lengths = numbers(3, 8, 4, 18);
    let distances = numbers(1, 4, 2, 13);
    for (i, &(length, length_extra)) in lengths.iter().enumerate() {
        // Whether other lengths, of 17 and 18, seem to be frequent.
        for often in [false, true] {
            let other = if often && i != 11 { 268 } else { b'b' as usize };
            let mut lit = [0; 286];
            (lit[257 + i], lit[other]) = (1, 2);
            (lit[b'a' as usize], lit[256]) = (3, 3);
            for (j, &(distance, distance_extra)) in distances.iter().enumerate() {
                let mut dist = [0; 30];
                (dist[j], dist[if j == 0 { 1 } else { 0 }]) = (1, 1);
                let mut expected: Vec<u8> = (0..300u32).map(|i| (i * i / 7) as u8).collect();
                let mut bits = Stream::stored(&expected);
                bits.dynamic(&lit, &dist);
                let mut round = 0;
                // Smaller blocks are not worth the setup.
                while bits.data.len() < 9000 {
                    let more = round % (1 << length_extra);
                    let farther = (round >> length_extra) % (1 << distance_extra);
                    // After one literal, two or none.
                    for _ in 0..round % 3 {
                        bits.code(6, 3);
                    }
                    expected.resize(expected.len() + round % 3, b'a');
                    bits.code(0, 1);
                    bits.put(more as u32, length_extra);
                    bits.code((j != 0) as u32, 1);
                    bits.put(farther as u32, distance_extra);
                    for _ in 0..length + more {
                        expected.push(expected[expected.len() - distance - farther]);
                    }
                    round += 1;
                }
                bits.code(7, 3);
                let case = (length, distance, often);
                assert!(
                    decompress_to_vec(&bits.data).unwrap() == expected,
                    "{case:?}"
                );
                stream(&bits.data, &expected, false, &[(5000, 1024)]);
            }
        }
    }
}

#[test]
fn maximum_distance_wraps_history_across_blocks_and_calls() {
    let mut expected: Vec<_> = (0..49000).map(|i| (i % 251) as u8).collect();
    let mut bits = Stream::stored(&expected);
    bits.put(3, 3);
    for _ in 0..150 {
        bits.code(0xc5, 8);
        bits.code(29, 5);
        bits.put(8191, 13);
        let src = expected.len() - 32768;
        expected.extend_from_within(src..src + 258);
    }
    bits.code(0, 7);
    assert_eq!(decompress_to_vec(&bits.data).unwrap(), expected);
    stream(
        &bits.data,
        &expected,
        false,
        &[(1023, 997), (9, 3), (300, 1000)],
    );
    let mut decoder = Inflater::new(false);
    let mut output = vec![0; expected.len()];
    assert_eq!(
        decoder.decompress(&bits.data, &mut output[..49000]),
        Ok(false)
    );
    let start = decoder.total_in() as usize;
    assert_eq!(
        decoder.decompress(&bits.data[start..], &mut output[49000..]),
        Ok(true)
    );
    assert_eq!(output, expected);
    // A zlib CINFO of zero advertises only 256 history bytes.
    decoder.reset(true);
    assert_eq!(decoder.decompress(&[0x08, 0x1d], &mut output), Ok(false));
    assert_eq!(
        decoder.decompress(&bits.data, &mut output),
        Err(Error::Malformed)
    );
    assert_eq!(decoder.total_out(), 49000);

    let mut compat = Inflater::new_compatible(true);
    let mut wire = vec![0x08, 0x1d];
    wire.extend_from_slice(&bits.data);
    wire.extend_from_slice(&simd_adler32::adler32(&expected.as_slice()).to_be_bytes());
    for _ in 0..2 {
        output.fill(0);
        assert_eq!(compat.decompress(&wire, &mut output), Ok(true));
        assert_eq!(output, expected);
        compat.reset(true);
    }
    *wire.last_mut().unwrap() ^= 1;
    assert_eq!(
        compat.decompress(&wire, &mut output),
        Err(Error::ChecksumMismatch)
    );
    compat.reset(true);
    assert_eq!(
        compat.decompress(&[0x88, 0x1c], &mut output),
        Err(Error::Malformed)
    );
}

fn canonical(widths: &[u8]) -> Vec<u32> {
    let mut codes = vec![0; widths.len()];
    let mut next = 0;
    for width in 1..=15 {
        next <<= 1;
        for (code, _) in codes.iter_mut().zip(widths).filter(|(_, &w)| w == width) {
            *code = next;
            next += 1;
        }
    }
    codes
}

#[test]
fn neighboring_literals_with_codes_of_all_widths() {
    // Few short codes and many long ones, or the other way around.
    let mut few = [0; 286];
    let mut many = [0; 286];
    let mut next = 0;
    for (width, count) in [(2, 1), (3, 1), (4, 2), (5, 4), (6, 8), (7, 30)] {
        few[next..next + count].fill(width);
        next += count;
    }
    let literals = next;
    (few[256], few[257]) = (7, 7);
    next = 0;
    for (width, count) in [(4, 13), (5, 4), (7, 6), (9, 4), (10, 6)] {
        many[next..next + count].fill(width);
        next += count;
    }
    (many[256], many[257]) = (10, 10);
    for (lit, literals) in [(few, literals), (many, next)] {
        let codes = canonical(&lit);
        let mut expected = b"some earlier output ".repeat(10);
        let mut bits = Stream::stored(&expected);
        let mut dist = [0; 30];
        dist[..2].fill(1);
        bits.dynamic(&lit, &dist);
        // Every pair, at even and odd places.
        for turn in 0..8 {
            for first in 0..literals {
                for second in 0..literals {
                    for byte in [first, second] {
                        bits.code(codes[byte], lit[byte].into());
                        expected.push(byte as u8);
                    }
                }
            }
            if turn % 2 == 0 {
                bits.code(codes[0], lit[0].into());
                expected.push(0);
            }
        }
        bits.code(codes[256], lit[256].into());
        assert!(decompress_to_vec(&bits.data).unwrap() == expected);
        stream(&bits.data, &expected, false, &[(5000, 1024)]);
        stream(&bits.data, &expected, false, &[(usize::MAX / 2, 1024)]);
    }
}

#[test]
fn distances_with_codes_of_many_widths() {
    let mut lit = [0; 286];
    (lit[257], lit[258], lit[b'a' as usize], lit[256]) = (1, 2, 3, 3);
    let mut dist = [0; 30];
    let mut end = 4;
    for (width, count) in [(2, 1), (3, 2), (4, 4), (5, 8)] {
        dist[end..end + count].fill(width);
        end += count;
    }
    let codes = canonical(&dist);
    let mut expected: Vec<u8> = (0..1000u32).map(|i| (i * i / 7) as u8).collect();
    let mut bits = Stream::stored(&expected);
    bits.dynamic(&lit, &dist);
    // Every pair of distance codes, at even and odd places.
    for turn in 0..40 {
        for first in 4..end {
            for second in 4..end {
                for (symbol, length) in [(first, 3), (second, 4)] {
                    if length == 3 {
                        bits.code(0, 1);
                    } else {
                        bits.code(2, 2);
                    }
                    bits.code(codes[symbol], dist[symbol].into());
                    let extra = symbol / 2 - 1;
                    let farther = (turn * 37 + second) % (1 << extra);
                    bits.put(farther as u32, extra);
                    let distance = ((2 + symbol % 2) << extra) + 1 + farther;
                    for _ in 0..length {
                        expected.push(expected[expected.len() - distance]);
                    }
                }
            }
        }
        bits.code(6, 3);
        expected.push(b'a');
    }
    bits.code(7, 3);
    assert!(decompress_to_vec(&bits.data).unwrap() == expected);
    stream(&bits.data, &expected, false, &[(5000, 1024)]);
}

/// A match may start after the buffer's limit, if one before it in the same
/// step of the loop reached past that limit.
#[test]
fn near_matches_after_longer_ones_at_any_buffer_limit() {
    let mut lit = [0; 286];
    (lit[257], lit[267]) = (1, 2);
    (lit[b'a' as usize], lit[256]) = (3, 3);
    let mut dist = [0; 30];
    (dist[2], dist[8]) = (1, 1);
    for start in 300..340u32 {
        let history: Vec<u8> = (0..start).map(|i| (i * i / 7) as u8).collect();
        let mut bits = Stream::stored(&history);
        bits.dynamic(&lit, &dist);
        for _ in 0..10_000 {
            // 16 bytes from 17 back, then 3 from 3 back.
            bits.code(2, 2);
            bits.put(1, 1);
            bits.code(1, 1);
            bits.put(0, 3);
            bits.code(0, 1);
            bits.code(0, 1);
        }
        bits.code(7, 3);
        let expected = decompress_to_vec(&bits.data).unwrap();
        stream(&bits.data, &expected, false, &[(usize::MAX / 2, 1024)]);
        let mut output = vec![0; expected.len()];
        let done = Inflater::new(false).decompress(&bits.data, &mut output);
        assert_eq!(done, Ok(true), "{start}");
        assert!(output == expected, "{start}");
    }
}

#[test]
fn distances_too_far_keep_the_output_before_them() {
    let mut lit = [0; 286];
    (lit[257], lit[b'a' as usize]) = (1, 2);
    (lit[b'b' as usize], lit[256]) = (3, 3);
    // Past a small window, or before the start of the output.
    let small = (8..15).map(|log| (log, 20_000, (1usize << log) + 1));
    let early = [(15, 200, 1025), (15, 1000, 1025), (15, 20_000, 24_577)];
    for (log, history, distance) in small.chain(early) {
        let high = (distance - 1).ilog2() as usize;
        let symbol = 2 * high + ((distance - 1) >> (high - 1) & 1);
        let mut dist = [0; 30];
        (dist[0], dist[symbol]) = (1, 1);
        for literals in 0..8 {
            let mut expected: Vec<u8> = (0..history).map(|i| (i % 251) as u8).collect();
            let mut bits = Stream::stored(&expected);
            bits.dynamic(&lit, &dist);
            for _ in 0..literals {
                bits.code(2, 2);
            }
            expected.resize(history + literals, b'a');
            bits.code(0, 1);
            bits.code(1, 1);
            bits.put((distance - 1) as u32 & ((1 << (high - 1)) - 1), high - 1);
            // Smaller blocks are not worth the setup.
            for _ in 0..40_000 {
                bits.code(2, 2);
            }
            bits.code(7, 3);

            let cmf = (log - 8) << 4 | 8u32;
            let mut wire = vec![cmf as u8, ((31 - cmf * 256 % 31) % 31) as u8];
            wire.extend_from_slice(&bits.data);
            let mut decoder = Inflater::new(true);
            let mut output = vec![0; 80_000];
            let result = decoder.decompress(&wire, &mut output);
            let case = (log, history, distance, literals);
            assert_eq!(result, Err(Error::Malformed), "{case:?}");
            let done = decoder.total_out() as usize;
            assert!(output[..done] == expected[..], "{case:?}: {done}");
        }
    }
}

/// Matches may reach exactly as far as the zlib header's window, in every kind
/// of block and however the stream is split.
#[test]
fn matches_reach_exactly_the_advertised_window() {
    let mut fixed = (vec![8; 288], vec![5; 32]);
    fixed.0[144..256].fill(9);
    fixed.0[256..280].fill(7);
    let mut dynamic = (vec![8; 286], vec![5; 30]);
    dynamic.0[..60].fill(9);
    dynamic.1[..2].fill(4);

    let mut decoder = Inflater::new(true);
    for log in 8..=15 {
        let window = 1usize << log;
        for (is_fixed, (lit, dist)) in [(true, &fixed), (false, &dynamic)] {
            for distance in [window - 1, window, window + 1] {
                if distance > 32768 {
                    continue; // DEFLATE cannot express it.
                }
                let mut expected: Vec<_> = (0..window + 50).map(|i| (i % 251) as u8).collect();
                let mut bits = Stream::stored(&expected);
                if is_fixed {
                    bits.put(3, 3);
                } else {
                    bits.dynamic(lit, dist);
                }
                let (codes, reaches) = (canonical(lit), canonical(dist));
                let literals = |bits: &mut Stream, expected: &mut Vec<u8>| {
                    for byte in 0..40 {
                        bits.code(codes[byte], lit[byte].into());
                        expected.push(byte as u8);
                    }
                };
                literals(&mut bits, &mut expected);
                let before = expected.len();
                bits.code(codes[285], lit[285].into());
                let high = (distance - 1).ilog2();
                let symbol = 2 * high as usize + ((distance - 1) >> (high - 1) & 1);
                bits.code(reaches[symbol], dist[symbol].into());
                bits.put(
                    (distance - 1) as u32 & ((1 << (high - 1)) - 1),
                    high as usize - 1,
                );
                expected
                    .extend_from_within(before - distance..before - distance + 258.min(distance));
                while expected.len() < before + 258 {
                    expected.push(expected[expected.len() - distance]);
                }
                literals(&mut bits, &mut expected);
                bits.code(codes[256], lit[256].into());

                let cmf = (log - 8) << 4 | 8u32;
                let mut wire = vec![cmf as u8, ((31 - cmf * 256 % 31) % 31) as u8];
                wire.extend_from_slice(&bits.data);
                wire.extend_from_slice(&simd_adler32::adler32(&expected.as_slice()).to_be_bytes());

                for (read, room) in [
                    (usize::MAX, usize::MAX),
                    (usize::MAX, 9000),
                    (1, 1),
                    (700, 301),
                ] {
                    decoder.reset(true);
                    let mut output = vec![0; 80000];
                    let result = loop {
                        let from = decoder.total_in() as usize;
                        let to = decoder.total_out() as usize;
                        let input = &wire[from..wire.len().min(from.saturating_add(read))];
                        let end = output.len().min(to.saturating_add(room));
                        match decoder.decompress(input, &mut output[to..end]) {
                            Ok(false) => continue,
                            other => break other,
                        }
                    };
                    let case = (window, is_fixed, distance, read, room);
                    let done = decoder.total_out() as usize;
                    if distance <= window {
                        assert_eq!(result, Ok(true), "{case:?}");
                        assert!(output[..done] == expected[..], "{case:?}");
                    } else {
                        assert_eq!(result, Err(Error::Malformed), "{case:?}");
                        assert!(output[..done] == expected[..before], "{case:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn malformed_blocks_trees_and_distances_are_rejected() {
    let mut decoder = Inflater::new(false);
    let mut output = [0; 100];
    for (zlib, input) in [
        (true, &[0x78, 0][..]),    // bad FCHECK
        (true, &[0x88, 0x1c]),     // CINFO too large
        (false, &[7]),             // reserved block type
        (false, &[1, 1, 0, 0, 0]), // invalid stored length complement
        (false, &[0xfd, 0, 0]),    // invalid HLIT
        (false, &[5, 0, 0, 0]),    // empty precode
    ] {
        decoder.reset(zlib);
        assert_eq!(
            decoder.decompress(input, &mut output),
            Err(Error::Malformed)
        );
        assert_eq!(decoder.total_out(), 0);
    }
    for tree in [vec![0; 257], vec![1; 257], vec![10; 257]] {
        let mut bits = Stream::default();
        bits.dynamic(&tree, &[0]);
        decoder.reset(false);
        assert_eq!(
            decoder.decompress(&bits.data, &mut output),
            Err(Error::Malformed)
        );
    }
    let mut bits = Stream::stored(b"abc");
    bits.put(3, 3);
    bits.code(1, 7); // length 3
    bits.code(3, 5); // distance 4, only 3 bytes of history
    decoder.reset(false);
    assert_eq!(
        decoder.decompress(&bits.data, &mut output),
        Err(Error::Malformed)
    );
    assert_eq!(decoder.total_in(), bits.data.len() as u64);
    assert_eq!(decoder.total_out(), 3);
    assert_eq!(&output[..3], b"abc");
    decoder.reset(false);
    assert_eq!(
        decoder.decompress(&bits.data[8..], &mut output),
        Err(Error::Malformed)
    );
    assert_eq!(decoder.total_out(), 0);
}
