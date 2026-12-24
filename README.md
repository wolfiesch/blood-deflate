# blood-deflate

Raw DEFLATE and zlib compression and decompression in safe Rust.

This crate ports the encoder and adapts the decoder from the [Blood](https://github.com/anomalyco/blood) standard library. Blood's encoder builds on [libdeflate](https://github.com/ebiggers/libdeflate) and [Zstandard](https://github.com/facebook/zstd). The one-shot encoder targets byte-for-byte agreement with Blood v0.0.22 at levels 0 to 9.

Choose a level by comparing both output size and encoding time. Level numbers do not mean the same thing across encoders.

## Use

```toml
[dependencies]
blood-deflate = { path = "../blood-deflate" }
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
| 1, 2 | Speed. On whole Silesia files, 2 favors speed over size. |
| 3 | Fast with a better ratio |
| 6 | A good default |
| 9 | The smallest output |

## Streaming

`Encoder::new(zlib, level)` accepts new input and output slices on each call to `compress`. Advance them by `Progress::consumed` and `Progress::written`. Use `Flush::None` for normal writes, `Sync` for a decodable prefix, `Full` for a restart point, and `Finish` until `done` is true. `Partial` flushes without aligning to the next byte.

`inflate::Inflater::new(zlib)` decodes one stream. Use changes in `total_in()` and `total_out()` to advance the slices after `decompress`. Only `Ok(true)` means the stream is complete. If the input ends without completion, drain pending output before reporting truncation. For legacy files that understate the zlib window, `new_compatible` allows references up to 32 KiB back within the decoded history.

## Limits

- Streaming compression buffers up to 256 KiB of new input and retains 32 KiB of history across chunks, `Partial` and `Sync`. `Full` clears that history. A single initial `Finish` uses the one-shot parser and may buffer the entire compressed result.
- No gzip wrapper or preset dictionary support.
- For smaller output, also try libdeflate levels 10 to 12 and zenflate's higher efforts.

## Benchmarks

Run `BENCH_ONLY='blood-deflate,libdeflate (C),sirocco' bash bench/run.sh results 3` with Rust 1.100, curl and unzip. It reads Silesia into memory, verifies each raw DEFLATE stream with libdeflate in a warmup, then times three rounds on one thread. Each level reuses an encoder. Omit `BENCH_ONLY` to include all encoders.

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
