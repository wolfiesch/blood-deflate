//! The Rust side of `bench/race.sh`. Reads the same pack file as `parity/main.blood`.
//!
//! race pack OUT FILE... : writes the files as one pack: a count, their sizes, then their bytes.
//! race PACK BLOOD_LEVEL ROUNDS OUT : compresses every file, prints nanoseconds for each round.
use std::time::Instant;

/// The level here that writes the same bytes as each of Blood's levels.
const SAME_AS_BLOOD: [u8; 10] = [0, 2, 1, 3, 4, 6, 7, 8, 9, 10];

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args[1] == "pack" {
        let files: Vec<Vec<u8>> = args[3..]
            .iter()
            .map(|f| std::fs::read(f).unwrap())
            .collect();
        let mut pack = (files.len() as u64).to_le_bytes().to_vec();
        for file in &files {
            pack.extend((file.len() as u64).to_le_bytes());
        }
        pack.extend(files.concat());
        std::fs::write(&args[2], pack).unwrap();
        return;
    }
    let pack = std::fs::read(&args[1]).unwrap();
    let level = SAME_AS_BLOOD[args[2].parse::<usize>().unwrap()];
    let rounds: usize = args[3].parse().unwrap();
    let word = |i: usize| u64::from_le_bytes(pack[i * 8..][..8].try_into().unwrap()) as usize;
    let count = word(0);
    // Like the Blood program: one reused encoder and one output buffer with room for everything.
    let mut encoder = blood_deflate::Deflater::matching_blood();
    let mut out = Vec::with_capacity(pack.len());
    for _ in 0..rounds {
        out.clear();
        let mut at = 8 + count * 8;
        let start = Instant::now();
        for i in 0..count {
            let len = word(1 + i);
            encoder.deflate(&pack[at..at + len], level, &mut out);
            at += len;
        }
        println!("{}", start.elapsed().as_nanos());
    }
    std::fs::write(&args[4], &out).unwrap();
}
