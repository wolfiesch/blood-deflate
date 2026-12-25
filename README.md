# blood-deflate

Raw DEFLATE and zlib compression and decompression in safe Rust.

This crate ports the encoder and adapts the decoder from the [Blood](https://github.com/anomalyco/blood) standard library. Blood's encoder builds on [libdeflate](https://github.com/ebiggers/libdeflate) and [Zstandard](https://github.com/facebook/zstd). The default encoder has since moved on from Blood's, mainly to make charts and small files smaller. `Deflater::matching_blood()` still gives byte-for-byte the same one-shot output as Blood v0.0.22 at every one of its settings, under different level numbers.

Start with level 6. If you compress thousands of independent small records, benchmark those records separately. A 4 KiB stream has far less history to draw on than a whole file.

## Use

```toml
[dependencies]
blood-deflate = "0.1"
```

```rust
use blood_deflate::{inflate::Inflater, zlib};

let original = b"the quick brown fox ".repeat(100);
let compressed = zlib(&original, 6);

let mut decoder = Inflater::new(true); // expect a zlib header and checksum
let mut decoded = vec![0; original.len()];
assert!(decoder.decompress(&compressed, &mut decoded).unwrap());
assert_eq!(decoded, original);
```

Use `deflate` and `Inflater::new(false)` for raw DEFLATE, as used inside ZIP. Use `zlib` and `Inflater::new(true)` for the wrapped format used inside PNG and PDF. For many independent inputs, reuse a `Deflater` and an output `Vec<u8>`. Both `Deflater::deflate` and `Deflater::zlib` append a complete stream, so clear the buffer between records if you want one stream at a time.

Levels go from 0 to 10. They are numbered so that, on large inputs, a level is usually faster and smaller than the same level of sirocco or zlib-rs. Blood's own numbers differ: with `Deflater::matching_blood()`, its levels 0 to 9 are 0, 2, 1, 3, 4, 6, 7, 8, 9 and 10 here. Level 5 is new.

| Level | Good for |
|---|---|
| 0 | Storing without compression |
| 1, 2 | Speed |
| 3 to 5 | Fast with a better ratio |
| 6 | A good default |
| 7 to 9 | Favoring size over speed |
| 10 | The smallest output |

## Streaming

`Encoder::new(zlib, level)` accepts new input and output slices on each call to `compress`. Advance them by `Progress::consumed` and `Progress::written`. Use `Flush::None` for normal writes, `Sync` for a decodable prefix, `Full` for a restart point, and `Finish` until `done` is true. `Partial` flushes without aligning to the next byte.

`inflate::Inflater::new(zlib)` decodes one stream. Use changes in `total_in()` and `total_out()` to advance the slices after `decompress`. Only `Ok(true)` means the stream is complete. With a small output slice, a call may read ahead by up to 64 KiB of output, so check `can_read_without_input()` before waiting for more input. If the input ends without completion, drain pending output before reporting truncation. For legacy files that understate the zlib window, `new_compatible` allows references up to 32 KiB back within the decoded history.

## Limits

- One-shot compression needs the whole input in memory. Streaming buffers up to 512 KiB of new input, encodes longer slices in place up to 2 MiB at a time, and keeps up to 32 KiB of history across chunks, `Partial` and `Sync`. `Full` clears that history. A single initial `Finish` uses the one-shot parser and may buffer the entire compressed result.
- Decompression is not the fastest available. On 24 Rust packages, 24 ZIP files and 36 PNGs, sirocco decoded about 7 to 14% faster. blood-deflate decoded about 1.2 to 1.9 times as fast as zlib-rs and 1.7 to 2.8 times as fast as miniz_oxide.
- Results depend on the data. These compare with sirocco at the same level, on both machines below:
  - Charts (28 Matplotlib PNGs): at levels 1 and 2, output was 4 to 5% larger but took about 0.6 times as long. At level 3 it was the same size and still faster. At levels 4 to 9 it was 3 to 6% smaller, but sirocco was up to 1.4 times as fast. Level 7 took 1.2 times as long as level 6 here without saving anything, and level 8 saved 0.7%.
  - Files from ZIP archives (483 files, 1 KB to 900 KB): at levels 1 to 3, blood-deflate was faster, with output up to 2% larger. At levels 7 to 9, sirocco was 1.1 to 1.8 times as fast, with output up to 2% larger.
  - Photos (24 PNGs): blood-deflate was faster at every level from 1 to 9. Output was between 3% smaller and 1% larger.
  - Records of 1 KiB at level 6 took about 10 to 30% longer than sirocco on the Ryzen.
- There is no gzip wrapper or preset dictionary support. This crate is independent of `flate2`. The decompression results used an experimental `flate2` adapter that is not included, on a Ryzen 9 9950X3D and an M4 Pro.
- For untrusted input, set a limit on total decompressed bytes. A fixed-size output slice limits only one call.

## Benchmarks

Each cell is compressed size, then the best and worst of three rounds. The input is the 212 MB Silesia corpus, as raw DEFLATE on one thread, with inputs in memory and each encoder reused. Lower is better for both. Every encoder uses a default release build with fat LTO.

Apple M1:

| Input | Level | blood-deflate | sirocco | zlib-rs | libdeflate (C) |
|---|---|---|---|---|---|
| Whole files | 1 | 35.67%, 0.44 to 0.46 s | 36.36%, 0.61 to 0.62 s | 44.41%, 0.76 to 0.79 s | 34.68%, 0.78 to 0.81 s |
| Whole files | 3 | 33.81%, 0.71 to 0.76 s | 34.30%, 0.89 to 0.93 s | 33.88%, 1.64 to 1.72 s | 33.11%, 1.15 to 1.22 s |
| Whole files | 6 | 32.36%, 1.04 to 1.11 s | 32.49%, 1.46 to 1.50 s | 32.51%, 2.37 to 2.50 s | 31.85%, 1.58 to 1.67 s |
| Whole files | 9 | 30.92%, 1.90 to 1.99 s | 32.17%, 2.03 to 2.12 s | 31.88%, 5.25 to 5.51 s | 31.48%, 3.68 to 3.82 s |
| 64 KiB pieces | 1 | 36.73%, 0.46 to 0.48 s | 36.87%, 0.66 to 0.67 s | 45.41%, 0.69 to 0.71 s | 35.77%, 0.76 to 0.77 s |
| 64 KiB pieces | 3 | 34.99%, 0.75 to 0.77 s | 35.26%, 0.92 to 0.94 s | 35.03%, 1.60 to 1.66 s | 34.24%, 1.14 to 1.15 s |
| 64 KiB pieces | 6 | 33.52%, 1.09 to 1.11 s | 33.72%, 1.41 to 1.45 s | 33.85%, 2.27 to 2.30 s | 33.08%, 1.55 to 1.56 s |
| 64 KiB pieces | 9 | 32.35%, 1.97 to 1.99 s | 33.45%, 1.90 to 1.94 s | 33.23%, 4.79 to 4.93 s | 32.76%, 3.40 to 3.42 s |
| 4 KiB pieces | 1 | 43.66%, 0.67 to 0.68 s | 42.88%, 0.88 to 0.92 s | 53.49%, 0.71 to 0.72 s | 42.37%, 0.90 to 0.90 s |
| 4 KiB pieces | 3 | 42.55%, 0.84 to 0.86 s | 42.01%, 1.06 to 1.11 s | 42.02%, 2.00 to 2.04 s | 41.36%, 1.31 to 1.31 s |
| 4 KiB pieces | 6 | 41.19%, 1.40 to 1.43 s | 41.37%, 1.40 to 1.43 s | 41.55%, 2.25 to 2.29 s | 40.67%, 1.58 to 1.58 s |
| 4 KiB pieces | 9 | 40.55%, 2.16 to 2.16 s | 41.28%, 1.58 to 1.61 s | 40.81%, 3.23 to 3.36 s | 40.55%, 2.18 to 2.22 s |

AMD Ryzen 9 9950X3D, pinned to one core of a machine that was busy with other work:

| Input | Level | blood-deflate | sirocco | zlib-rs | libdeflate (C) |
|---|---|---|---|---|---|
| Whole files | 1 | 35.67%, 0.31 to 0.31 s | 36.36%, 0.45 to 0.45 s | 44.41%, 0.47 to 0.47 s | 34.68%, 0.57 to 0.57 s |
| Whole files | 3 | 33.81%, 0.46 to 0.46 s | 34.30%, 0.67 to 0.68 s | 33.88%, 1.04 to 1.04 s | 33.11%, 0.83 to 0.84 s |
| Whole files | 6 | 32.36%, 0.72 to 0.72 s | 32.49%, 1.17 to 1.17 s | 32.51%, 1.74 to 1.75 s | 31.85%, 1.15 to 1.15 s |
| Whole files | 9 | 30.92%, 1.37 to 1.37 s | 32.17%, 1.58 to 1.58 s | 31.88%, 4.03 to 4.04 s | 31.48%, 2.41 to 2.42 s |
| 64 KiB pieces | 1 | 36.73%, 0.33 to 0.33 s | 36.87%, 0.48 to 0.48 s | 45.41%, 0.44 to 0.44 s | 35.77%, 0.57 to 0.57 s |
| 64 KiB pieces | 3 | 34.99%, 0.48 to 0.48 s | 35.26%, 0.69 to 0.69 s | 35.03%, 1.01 to 1.01 s | 34.24%, 0.83 to 0.84 s |
| 64 KiB pieces | 6 | 33.52%, 0.78 to 0.78 s | 33.72%, 1.12 to 1.12 s | 33.85%, 1.59 to 1.59 s | 33.08%, 1.12 to 1.13 s |
| 64 KiB pieces | 9 | 32.35%, 1.39 to 1.39 s | 33.45%, 1.47 to 1.47 s | 33.23%, 3.54 to 3.54 s | 32.76%, 2.17 to 2.19 s |
| 4 KiB pieces | 1 | 43.66%, 0.47 to 0.47 s | 42.88%, 0.64 to 0.64 s | 53.49%, 0.46 to 0.47 s | 42.37%, 0.63 to 0.64 s |
| 4 KiB pieces | 3 | 42.55%, 0.62 to 0.62 s | 42.01%, 0.79 to 0.79 s | 42.02%, 1.33 to 1.33 s | 41.36%, 0.96 to 0.96 s |
| 4 KiB pieces | 6 | 41.19%, 1.00 to 1.00 s | 41.37%, 1.09 to 1.12 s | 41.55%, 1.50 to 1.50 s | 40.67%, 1.17 to 1.17 s |
| 4 KiB pieces | 9 | 40.55%, 1.52 to 1.52 s | 41.28%, 1.21 to 1.25 s | 40.81%, 2.30 to 2.32 s | 40.55%, 1.53 to 1.54 s |

- On whole files at levels 1 to 9, blood-deflate was faster than sirocco 0.4.2 on both machines, by 1.04 to 1.61 times, with output 0.4 to 3.9% smaller.
- On whole files, it was also faster than zlib-rs 0.6.10 at every level measured (1, 2, 3, 6 and 9), by 1.5 to 3 times, with smaller output.
- On whole files at levels 1, 2, 3, 5 and 6, blood-deflate's output was 0.8 to 3.4% larger than libdeflate's. libdeflate took 1.4 to 2.1 times as long. Its levels 10 and 12 were the smallest measured.
- On 4 KiB pieces at levels 1 and 3, blood-deflate was about 1.3 times as fast as sirocco, with output 1.3 to 1.8% larger. At level 9 sirocco was 1.3 to 1.4 times as fast, with output 2% larger.
- On x86, building your program with `RUSTFLAGS="-C target-cpu=x86-64-v3"` made levels 3 to 10 3 to 9% faster on this Ryzen, with output of the same size. Levels 1 and 2 did not change. The program then needs a CPU with AVX2 and BMI2, such as Intel Haswell or later.
- These are warm runs at commit `adc36a1`. The slowest round took up to 4% longer than the fastest on the Ryzen and up to 19% longer on the M1, so treat close results as ties. The `x86-64-v3` run was noisier, up to 40%, and its figures compare best rounds.

[bench/results.tsv](https://github.com/wolfiesch/blood-deflate/blob/main/bench/results.tsv) has every level measured, including the `x86-64-v3` build.

To repeat the tables, run `BENCH_ONLY='blood-deflate,libdeflate (C),sirocco,zlib-rs' bash bench/run.sh results 3` with Rust 1.100, curl and unzip. A warmup round checks every stream with libdeflate. Omit `BENCH_ONLY` to include all encoders.

To race this crate against Blood itself, build the program in `parity/` with Blood v0.0.22, then run `bash bench/race.sh PATH_TO_BINARY`. It uses the corpus that `bench/run.sh` downloads.

## Correctness

- `#![forbid(unsafe_code)]` applies to the library. Its one dependency, `simd-adler32`, uses unsafe code for the zlib checksum.
- Checksums of Blood's own output are checked in, and `cargo test` compares them with `Deflater::matching_blood()` at the matching level. The default encoder and level 5 are checked by decoding.
- At `522458b`, three fuzz targets ran for 10 minutes each, 2,412,550 executions in total, and found no failures. Two check one-shot output with both libdeflate and miniz_oxide and compare reused with fresh encoders. The third varies flushes, levels, buffer sizes and malformed decoder input.
- At `adc36a1`, one-shot raw output from `Deflater::matching_blood()` matched Blood v0.0.22 byte for byte on 7,809 cases at each of Blood's levels 0 to 9. That includes 7,409 retained corpus entries and 400 generated cases up to 4 MiB. It does not promise identical output for different flush boundaries.

To generate new cases, use `cargo +nightly fuzz run shapes`, `bytes`, `stream` or `decode` with cargo-fuzz. Build the comparison program in `parity/` with Blood v0.0.22, then run `bash parity/run.sh PATH_TO_BINARY` from the repository root.

Rust 1.67 or later. The crate needs only `alloc` when you turn off the default `std` feature, which picks the fastest checksum at run time. This is a first release: the API may still change.

## License

MIT for the port and for the Blood and libdeflate work it derives from, BSD-3-Clause for the parts that follow Zstandard. [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) has the full texts; keep it with binary distributions.

This project is independent of Blood and its authors.
