# blood-deflate

Raw DEFLATE and zlib compression and decompression in safe Rust.

This crate ports the encoder and adapts the decoder from the [Blood](https://github.com/anomalyco/blood) standard library. Blood's encoder builds on [libdeflate](https://github.com/ebiggers/libdeflate) and [Zstandard](https://github.com/facebook/zstd). Every setting of Blood v0.0.22 is available here with byte-for-byte the same one-shot output, under different level numbers.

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

Levels go from 0 to 10. They are numbered so that a level aims to be faster and smaller than the same level of other encoders. Blood's own numbers differ: its levels 0 to 9 are 0, 2, 1, 3, 4, 6, 7, 8, 9 and 10 here, and level 5 is new.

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

`inflate::Inflater::new(zlib)` decodes one stream. Use changes in `total_in()` and `total_out()` to advance the slices after `decompress`. Only `Ok(true)` means the stream is complete. If the input ends without completion, drain pending output before reporting truncation. For legacy files that understate the zlib window, `new_compatible` allows references up to 32 KiB back within the decoded history.

## Limits

- One-shot compression needs the whole input in memory. Streaming buffers up to 512 KiB of new input and keeps up to 32 KiB of history across chunks, `Partial` and `Sync`. `Full` clears that history. A single initial `Finish` uses the one-shot parser and may buffer the entire compressed result.
- Decompression is not the fastest available. On 24 Rust packages, 24 ZIP files and 36 PNGs, sirocco decoded about 5 to 15% faster. blood-deflate decoded about 1.2 to 1.5 times as fast as zlib-rs and 1.7 to 2.9 times as fast as miniz_oxide.
- Results depend on the data. On screenshot and chart PNGs at level 6, sirocco was faster with slightly larger output. On photo PNGs, blood-deflate was faster and slightly smaller.
- There is no gzip wrapper or preset dictionary support. This crate is independent of `flate2`. The results above used an experimental `flate2` adapter that is not included. Both ran on a Ryzen 9 9950X3D and an M4 Pro.
- For untrusted input, set a limit on total decompressed bytes. A fixed-size output slice limits only one call.

## Benchmarks

Each cell is compressed size, then the best and worst of three rounds. The input is the 212 MB Silesia corpus, as raw DEFLATE on one thread, with inputs in memory and each encoder reused. Lower is better for both.

Apple M4 Pro:

| Input | Level | blood-deflate | libdeflate (C) | sirocco |
|---|---|---|---|---|
| Whole files | 1 | 34.64%, 0.39–0.40 s | 34.68%, 0.58–0.59 s | 36.36%, 0.45–0.46 s |
| Whole files | 6 | 31.51%, 0.88–0.89 s | 31.85%, 1.22–1.23 s | 32.49%, 1.06–1.06 s |
| Whole files | 9 | 30.74%, 1.86–1.87 s | 31.48%, 2.80–2.83 s | 32.17%, 1.42–1.43 s |
| 64 KiB pieces | 1 | 37.25%, 0.33–0.33 s | 35.77%, 0.56–0.56 s | 36.87%, 0.46–0.47 s |
| 64 KiB pieces | 6 | 32.86%, 0.92–0.93 s | 33.08%, 1.14–1.15 s | 33.72%, 0.98–0.99 s |
| 64 KiB pieces | 9 | 32.18%, 1.83–1.84 s | 32.76%, 2.39–2.43 s | 33.45%, 1.27–1.28 s |
| 4 KiB pieces | 1 | 43.66%, 0.46–0.47 s | 42.37%, 0.67–0.68 s | 42.88%, 0.59–0.60 s |
| 4 KiB pieces | 6 | 40.67%, 1.10–1.12 s | 40.67%, 1.18–1.20 s | 41.37%, 0.93–0.94 s |
| 4 KiB pieces | 9 | 40.36%, 1.86–1.89 s | 40.55%, 1.51–1.54 s | 41.28%, 1.04–1.05 s |

AMD Ryzen 5 3600, on a shared virtual machine with noisy timings:

| Input | Level | blood-deflate | libdeflate (C) | sirocco |
|---|---|---|---|---|
| Whole files | 1 | 34.64%, 0.66–0.74 s | 34.68%, 1.00–1.04 s | 36.36%, 0.91–0.99 s |
| Whole files | 6 | 31.51%, 2.02–2.76 s | 31.85%, 2.26–3.10 s | 32.49%, 2.22–2.30 s |
| Whole files | 9 | 30.74%, 4.05–4.33 s | 31.48%, 4.52–5.59 s | 32.17%, 2.98–3.28 s |
| 64 KiB pieces | 1 | 37.25%, 0.58–0.66 s | 35.77%, 1.00–1.10 s | 36.87%, 0.95–1.02 s |
| 64 KiB pieces | 6 | 32.86%, 2.33–3.00 s | 33.08%, 2.18–2.60 s | 33.72%, 2.17–2.25 s |
| 64 KiB pieces | 9 | 32.18%, 4.45–4.95 s | 32.76%, 4.34–4.78 s | 33.45%, 2.90–3.03 s |
| 4 KiB pieces | 1 | 43.66%, 1.13–1.71 s | 42.37%, 1.44–2.19 s | 42.88%, 1.38–1.69 s |
| 4 KiB pieces | 6 | 40.67%, 2.90–3.55 s | 40.67%, 2.84–3.25 s | 41.37%, 2.32–2.77 s |
| 4 KiB pieces | 9 | 40.36%, 5.10–7.51 s | 40.55%, 3.23–3.88 s | 41.28%, 2.52–2.93 s |

- On whole files at level 6, blood-deflate made the smallest output of the three. On the M4 Pro it was also the fastest. On the Ryzen the ranges overlap.
- On 4 KiB pieces, sirocco was faster at levels 6 and 9 on both machines, with larger output. libdeflate was also faster at level 9.
- These are warm runs at commit `5c88d4d`. Later changes kept the one-shot output identical. Times for the same binary moved by up to 7% between passes on the M4 Pro and 19% on the Ryzen, so treat close results as ties.

[bench/results.tsv](https://github.com/wolfiesch/blood-deflate/blob/main/bench/results.tsv) has every level measured, a separate zlib-rs comparison and a rerun of blood-deflate at `c1c0769`.

To repeat the tables, run `BENCH_ONLY='blood-deflate,libdeflate (C),sirocco' bash bench/run.sh results 3` with Rust 1.100, curl and unzip. A warmup round checks every stream with libdeflate. Omit `BENCH_ONLY` to include all encoders.

## Correctness

- `#![forbid(unsafe_code)]` applies to the library. Its one dependency, `simd-adler32`, uses unsafe code for the zlib checksum.
- Checksums of Blood's own output are checked in, and `cargo test` compares them with the matching level here. Level 5 has no Blood counterpart, so it is checked by decoding.
- Two one-shot targets ran for 20 minutes each on the initial port, about 11.9 million executions in total. After correcting the harness's output bound, no encoder failures were found. The harness checks both libdeflate and miniz_oxide decoding and compares reused and fresh encoders.
- A separate two-minute campaign ran 45,953 streaming cases, varying flushes, levels, buffer sizes and malformed decoder input. No failures were found. The retained streaming corpus was replayed after the short-input changes.
- At `c1c0769572`, the raw one-shot encoder matched Blood v0.0.22 byte for byte on 7,809 cases at every level from 0 through 9. That includes 7,409 retained corpus entries and 400 generated cases up to 4 MiB. This checks individual stream lengths as well as bytes. It does not promise identical output for different flush boundaries.

To generate new cases, use `cargo +nightly fuzz run shapes`, `bytes` or `stream` with cargo-fuzz. Build the comparison program in `parity/` with Blood v0.0.22, then run `bash parity/run.sh PATH_TO_BINARY` from the repository root.

Rust 1.75 or later. The crate needs only `alloc` when you turn off the default `std` feature, which picks the fastest checksum at run time. This is a first release: the API may still change.

## License

MIT for the port and for the Blood and libdeflate work it derives from, BSD-3-Clause for the parts that follow Zstandard. [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) has the full texts; keep it with binary distributions.

This project is independent of Blood and its authors.
