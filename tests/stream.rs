//! Streaming encoder interoperability and progress under backpressure.
use ferroflate::{deflate, zlib, Encoder, Flush, Progress};
use flate2::{Decompress, FlushDecompress, Status};

fn push(e: &mut Encoder, mut data: &[u8], mode: Flush, width: usize, wire: &mut Vec<u8>) {
    let mut buf = vec![0; width];
    loop {
        let p = e.compress(data, &mut buf, mode);
        data = &data[p.consumed..];
        wire.extend_from_slice(&buf[..p.written]);
        assert_eq!(
            p.done,
            mode == Flush::Finish && data.is_empty() && !e.has_pending_output()
        );
        if data.is_empty() && !e.has_pending_output() {
            break;
        }
        assert!(p.consumed + p.written > 0);
    }
    assert_eq!(
        e.compress(&[], &mut buf, mode),
        Progress {
            done: mode == Flush::Finish,
            ..Progress::default()
        }
    );
}

#[test]
fn first_finish_matches_one_shot_even_with_one_byte_output() {
    let input = b"abcabcdabcdef012345".repeat(16000);
    for wrap in [false, true] {
        let mut e = Encoder::new(wrap, 0);
        for level in 0..=10 {
            e.reset();
            e.set_level(level);
            for bytes in [&input[..], &[], b"a", b"abc", b"abcd"] {
                e.reset();
                assert_eq!(
                    e.compress(bytes, &mut [], Flush::Finish),
                    Progress::default()
                );
                let mut wire = Vec::new();
                push(&mut e, bytes, Flush::Finish, 1, &mut wire);
                let expected = if wrap {
                    zlib(bytes, level)
                } else {
                    deflate(bytes, level)
                };
                assert!(
                    wire == expected,
                    "wrap={wrap} level={level} n={}",
                    bytes.len()
                );
            }
        }
    }
}

#[test]
fn decoder_can_read_each_flush_and_restart_after_full() {
    for wrap in [false, true] {
        for level in 0..=10 {
            let mut encoder = Encoder::new(wrap, level);
            let mut decoder = Decompress::new(wrap);
            let mut wire = Vec::new();
            let mut expected = Vec::new();
            let mut decoded = Vec::with_capacity(1 << 20);
            let mut restart = (0, 0);
            for (bytes, mode) in [
                (vec![], Flush::Sync),
                (b"abc".to_vec(), Flush::Partial),
                (b"test".repeat(90), Flush::Partial),
                (b"repeated!".repeat(5000), Flush::Sync),
                (vec![1; 70001], Flush::Full),
                (b"repeated!".repeat(1000), Flush::Finish),
            ] {
                expected.extend_from_slice(&bytes);
                push(&mut encoder, &bytes, mode, 1, &mut wire);
                let status = decoder
                    .decompress_vec(
                        &wire[decoder.total_in() as usize..],
                        &mut decoded,
                        FlushDecompress::None,
                    )
                    .unwrap();
                assert_eq!(status == Status::StreamEnd, mode == Flush::Finish);
                assert!(decoded == expected, "{mode:?}, level {level}, wrap {wrap}");
                if matches!(mode, Flush::Sync | Flush::Full) {
                    assert!(wire.ends_with(&[0, 0, 255, 255]));
                }
                if mode == Flush::Full {
                    restart = (wire.len(), expected.len());
                }
            }
            let suffix = miniz_oxide::inflate::decompress_to_vec(&wire[restart.0..]).unwrap();
            assert_eq!(suffix, expected[restart.1..]);
        }
    }
}

#[test]
fn partial_and_sync_reuse_history_but_full_forgets() {
    let bytes: Vec<_> = (0..=255).collect();
    for level in 1..=10 {
        for mode in [Flush::Partial, Flush::Sync, Flush::Full] {
            let mut encoder = Encoder::new(false, level);
            let mut wire = Vec::new();
            push(&mut encoder, &bytes, mode, 11, &mut wire);
            push(&mut encoder, &bytes, Flush::Finish, 1, &mut wire);
            assert_eq!(
                miniz_oxide::inflate::decompress_to_vec(&wire).unwrap(),
                bytes.repeat(2)
            );
            if mode == Flush::Full {
                assert_eq!(wire.len(), 527);
            } else {
                assert!(wire.len() < 300);
            }
            if mode == Flush::Partial {
                assert_eq!((wire[261], wire[262] & 7), (2, 4));
            }
        }
    }
}

#[test]
fn small_block_ignores_a_longer_match_just_outside_the_window() {
    // The leading '?' moves position zero one byte beyond the 32 KiB window.
    // Its seven-byte match must not displace the nearby six-byte match.
    let tail = b"?abcdefgY!";
    let encode = |first| {
        let mut history = vec![b'.'; 32_768];
        history[..8].copy_from_slice(b"abcdefgZ");
        history[0] = first;
        history[32_760..].copy_from_slice(b"abcdefz!");
        let mut encoder = Encoder::new(false, 9);
        let mut wire = Vec::new();
        push(&mut encoder, &history, Flush::Sync, 29, &mut wire);
        let start = wire.len();
        push(&mut encoder, tail, Flush::Finish, 1, &mut wire);
        history.extend_from_slice(tail);
        assert_eq!(
            miniz_oxide::inflate::decompress_to_vec(&wire).unwrap(),
            history
        );
        wire.split_off(start)
    };
    assert_eq!(encode(b'a'), encode(b'x'));
}

#[test]
fn matches_across_unaligned_and_automatic_boundaries() {
    let mut state = 1234567u32;
    // One automatic chunk, so the tail must match across its boundary.
    const CHUNK: usize = 512 * 1024;
    let random: Vec<_> = (0..CHUNK)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as u8
        })
        .collect();
    for level in 1..=10 {
        for n in [4095, 4096, 4097, 32767, 32768, 32769, CHUNK] {
            let mut encoder = Encoder::new(true, level);
            let mut wire = Vec::new();
            let mode = if n == CHUNK { Flush::None } else { Flush::Sync };
            push(&mut encoder, &random[..n], mode, 29, &mut wire);
            let before = wire.len();
            let offset = n.saturating_sub(32768);
            let mut tail = vec![37, 12, 9];
            tail.extend_from_slice(&random[offset + 3..offset + 3003]);
            push(&mut encoder, &tail, Flush::Finish, 7, &mut wire);
            let back = miniz_oxide::inflate::decompress_to_vec_zlib(&wire).unwrap();
            assert!(back[..n] == random[..n] && back[n..] == tail);
            assert!(wire.len() - before < 1000, "level {level}, n {n}");
        }
    }
}

#[test]
fn long_slices_continue_earlier_input_and_each_other() {
    // Runs, text-like repeats and noise, so key settings change between chunks.
    let mut state = 7u32;
    let input: Vec<u8> = (0..5_600_000usize)
        .map(|i| {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            match i >> 18 & 3 {
                0 => 7,
                1 => (i % 977 / 7) as u8,
                2 => (state >> 24) as u8,
                _ => b"etaoin shrdlu"[(state >> 24) as usize % 13],
            }
        })
        .collect();
    for level in 0..=10 {
        // The output buffer holds everything, or fills up between chunks.
        for width in [6_000_000, 40_000] {
            let mut encoder = Encoder::new(true, level);
            let mut wire = Vec::new();
            let mut at = 0;
            for (n, mode) in [
                (100, Flush::None),
                (3_000_000, Flush::None),
                (600_000, Flush::Sync),
                (10, Flush::Partial),
                (524_288, Flush::None),
                (900_000, Flush::Full),
                (33_000, Flush::None),
                (input.len() - 5_057_398, Flush::Finish),
            ] {
                push(&mut encoder, &input[at..at + n], mode, width, &mut wire);
                at += n;
            }
            assert_eq!(at, input.len());
            let back = miniz_oxide::inflate::decompress_to_vec_zlib(&wire).unwrap();
            assert!(back == input, "level {level}, width {width}");
        }
    }
}

#[test]
fn chunked_stream_level_change_and_reset_with_pending_output() {
    let input: Vec<_> = (0..820000u32)
        .map(|i| (i.wrapping_mul(312357953) >> 19) as u8)
        .collect();
    for wrap in [false, true] {
        for level in 0..=10 {
            let mut e = Encoder::new(wrap, level);
            let p = e.compress(&input[..5000], &mut [0; 1], Flush::Finish);
            assert!(!p.done && e.has_pending_output());
            e.reset();
            let mut wire = Vec::new();
            push(&mut e, &input[..7], Flush::None, 3, &mut wire);
            push(&mut e, &input[7..550000], Flush::None, 19, &mut wire);
            assert!(wire.len() > 2);
            e.set_level(0);
            push(&mut e, &input[550000..], Flush::Finish, 41, &mut wire);
            let mut back = vec![0; input.len() + 1];
            let mut d = Decompress::new(wrap);
            assert_eq!(
                d.decompress(&wire, &mut back, FlushDecompress::Finish)
                    .unwrap(),
                Status::StreamEnd
            );
            assert_eq!(d.total_in(), wire.len() as u64);
            assert!(input == back[..d.total_out() as usize]);
        }
    }
}
