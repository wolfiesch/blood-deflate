#![no_main]
//! Every level, both parsers, the streaming encoder and parts of a stream must write the same bytes
//! as the released version in `Cargo.toml`. Parts must also decode.
use ferroflate_fuzz::expand;
use libfuzzer_sys::fuzz_target;

macro_rules! stream {
    ($lib:ident, $wrap:expr, $levels:expr, $flush:expr, $room:expr, $parts:expr) => {{
        use $lib::{Encoder, Flush};
        let flush = [Flush::None, Flush::Partial, Flush::Sync, Flush::Full][$flush];
        let mut encoder = match $wrap {
            2 => Encoder::gzip($levels[0]),
            wrap => Encoder::new(wrap == 1, $levels[0]),
        };
        let (mut wire, mut buf) = (Vec::new(), vec![0; $room]);
        for (i, mut part) in $parts.into_iter().enumerate() {
            encoder.set_level($levels[i]);
            let mode = if i == 0 { flush } else { Flush::Finish };
            loop {
                let p = encoder.compress(part, &mut buf, mode);
                part = &part[p.consumed..];
                wire.extend_from_slice(&buf[..p.written]);
                if part.is_empty() && !encoder.has_pending_output() {
                    break;
                }
                assert!(p.consumed + p.written > 0);
            }
        }
        wire
    }};
}

fuzz_target!(|input: &[u8]| {
    let [flags, levels, split, room, program @ ..] = input else {
        return;
    };
    let data = match flags & 1 {
        0 => expand(program, [1 << 10, 1 << 13, 1 << 16, 1 << 19][usize::from(flags >> 1 & 3)]),
        _ => program.to_vec(),
    };
    let (one, two) = data.split_at(data.len() * usize::from(*split) / 256);
    let levels = [levels % 11, levels / 11 % 11];
    if flags & 8 != 0 {
        let flush = usize::from(flags >> 5 & 3);
        let wrap = [0, 1, 2, 2][usize::from(flags >> 4 & 1 | flags >> 6 & 2)];
        let room = 1 + usize::from(*room) * 13;
        let new = stream!(ferroflate, wrap, levels, flush, room, [one, two]);
        let old = stream!(released, wrap, levels, flush, room, [one, two]);
        assert!(new == old, "stream differs from the released version");
        return;
    }
    if flags & 32 != 0 {
        let mut wires = [Vec::new(), Vec::new()];
        let mut encoder = ferroflate::Deflater::new();
        let mut old = released::Deflater::new();
        for (input, start, level, last) in
            [(one, 0, levels[0], false), (&data[..], one.len(), levels[1], true)]
        {
            encoder.deflate_part(input, start, level, last, &mut wires[0]);
            old.deflate_part(input, start, level, last, &mut wires[1]);
        }
        assert!(wires[0] == wires[1], "parts differ from the released version");
        let back = miniz_oxide::inflate::decompress_to_vec(&wires[0]).expect("bad parts");
        assert!(back == data, "parts decode wrongly");
        return;
    }
    let blood = flags & 16 != 0;
    let mut encoder = match blood {
        true => ferroflate::Deflater::matching_blood(),
        false => ferroflate::Deflater::new(),
    };
    for (part, level) in [(one, levels[0]), (two, levels[1]), (one, levels[0])] {
        let mut old = match blood {
            true => released::Deflater::matching_blood(),
            false => released::Deflater::new(),
        };
        let (mut a, mut b) = (Vec::new(), Vec::new());
        encoder.deflate(part, level, &mut a);
        old.deflate(part, level, &mut b);
        assert!(a == b, "output differs from the released version");
    }
});
