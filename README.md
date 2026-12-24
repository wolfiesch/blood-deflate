# blood-deflate

Fast one-shot DEFLATE and zlib compression in safe Rust.

This is a port of the encoder in the standard library of [Blood](https://github.com/anomalyco/blood). The design and the speed are Blood's work, which in turn builds on [libdeflate](https://github.com/ebiggers/libdeflate) and [Zstandard](https://github.com/facebook/zstd). This crate makes it available to Rust programs, and its output matches Blood v0.0.22 byte for byte at every level.

Choose a level by comparing both output size and encoding time. Level numbers do not mean the same thing across encoders.

## Use

```toml
[dependencies]
blood-deflate = "0.1"
```

```rust
// One call. Any DEFLATE decoder reads the result.
let stream = blood_deflate::deflate(&data, 6);

// Many inputs: reuse the tables and append to your own buffer.
let mut encoder = blood_deflate::Deflater::new();
let mut out = Vec::new();
for part in parts {
    encoder.zlib(part, 6, &mut out);
}
```

`deflate` writes a raw DEFLATE stream (for ZIP and similar containers). `zlib` adds the zlib header and checksum (for PNG, PDF and HTTP).

| Level | Good for |
|---|---|
| 0 | Storing without compression |
| 2 | The highest speed. Level 1 is a little slower and smaller. |
| 3 | Fast with a better ratio |
| 6 | A good default |
| 9 | The smallest output |

## Limits

- The whole input must be in memory. There is no streaming interface.
- There is no decompressor. [`zlib-rs`](https://crates.io/crates/zlib-rs), [`zune-inflate`](https://crates.io/crates/zune-inflate) and [`miniz_oxide`](https://crates.io/crates/miniz_oxide) all read the output.
- There is no gzip wrapper yet.
- For smaller output, also try libdeflate levels 10 to 12 and zenflate's higher efforts.

## Benchmarks

Run `bash bench/run.sh results 5` with Rust 1.100, curl and unzip. It reads the Silesia corpus into memory, verifies each raw DEFLATE stream with libdeflate, then times five rounds on one thread. Each level reuses an encoder. The TSV files report best and worst time, bytes, throughput and compressed size as a percentage of input. Set `BENCH_ONLY='blood-deflate,libdeflate (C),sirocco'` to limit the comparison.

## Correctness

- `#![forbid(unsafe_code)]` applies to the library. Its one dependency, `simd-adler32`, uses unsafe code for the zlib checksum.
- Checksums of Blood's own output are checked in, and `cargo test` compares every level with them.
- Two one-shot fuzz targets ran for 20 minutes each with overflow checks on, about 11.9 million runs in total. After correcting the harness's output bound, no encoder failures were found. Each stream had to decode in both libdeflate and miniz_oxide and match the output from a fresh encoder.
- Each of the 5,610 inputs the fuzzers kept, plus 400 random ones of up to 4 MiB, was then compressed by Blood itself at levels 0 to 9. All output was identical.

To repeat this, run `cargo +nightly fuzz run shapes` (or `bytes`), then `parity/run.sh`, which needs a Blood v0.0.22 toolchain.

Rust 1.88 or later. This is a first release: the API may still change.

## License

MIT for the port and for the Blood and libdeflate work it derives from, BSD-3-Clause for the parts that follow Zstandard. [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) has the full texts; keep it with binary distributions.

This project is independent of Blood and its authors.
