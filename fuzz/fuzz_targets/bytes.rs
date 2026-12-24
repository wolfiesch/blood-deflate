#![no_main]
//! Compresses the fuzz input itself at a level it picks.
use libfuzzer_sys::fuzz_target;

fuzz_target!(|input: &[u8]| {
    if let Some((&level, data)) = input.split_first() {
        blood_deflate_fuzz::check(&mut blood_deflate::Deflater::new(), data, level % 12);
    }
});
