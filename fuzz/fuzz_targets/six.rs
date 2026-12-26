#![no_main]
//! Level 6 through one reused encoder, mostly short inputs. Every stream must decode in two
//! independent decoders and match the released version in `Cargo.toml` byte for byte.
use ferroflate_fuzz::{check, expand};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|input: &[u8]| {
    let [flags, split, program @ ..] = input else {
        return;
    };
    let data = match flags & 1 {
        0 => expand(program, [1 << 10, 1 << 13, 1 << 16, 1 << 17][usize::from(flags >> 1 & 3)]),
        _ => program.to_vec(),
    };
    let (one, two) = data.split_at(data.len() * usize::from(*split) / 256);
    let mut encoder = ferroflate::Deflater::new();
    for part in [one, two, one] {
        check(&mut encoder, part, 6);
        assert!(
            ferroflate::deflate(part, 6) == released::deflate(part, 6),
            "output differs from the released version"
        );
    }
});
