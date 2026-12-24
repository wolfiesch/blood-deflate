#![no_main]
//! Compresses two generated inputs of up to 512 KiB through one encoder.
use blood_deflate_fuzz::{check, expand};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|input: &[u8]| {
    let [levels, split, program @ ..] = input else {
        return;
    };
    let (a, b) = program.split_at(program.len() * *split as usize / 256);
    let mut encoder = blood_deflate::Deflater::new();
    check(&mut encoder, &expand(a, 1 << 19), levels % 10);
    check(&mut encoder, &expand(b, 1 << 19), levels / 10 % 10);
});
