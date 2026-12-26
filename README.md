# blood-deflate

Fast DEFLATE, zlib and gzip compression and decompression in safe Rust.

[![crates.io](https://img.shields.io/crates/v/blood-deflate.svg)](https://crates.io/crates/blood-deflate) [![docs.rs](https://img.shields.io/docsrs/blood-deflate)](https://docs.rs/blood-deflate) [![License: MIT AND BSD-3-Clause](https://img.shields.io/crates/l/blood-deflate.svg)](#license)

- **Fast.** Decompresses 2.6 to 2.8 times as fast as miniz_oxide, flate2's default engine. Compresses 3.3 to 3.9 times as fast at level 6, and the output is 0.1% larger.
- **Safe.** The library forbids `unsafe` code. Its two dependencies, `simd-adler32` and `crc32fast`, use some for the zlib and gzip checksums.
- **Portable.** Builds with Rust 1.67 and without `std`. It needs no C compiler and no special CPU features.
- **Streaming.** Input and output can come in pieces of any size.

This crate is new, and the API may still change.

## Speed

![Bar chart of speed compared with miniz_oxide on 84 real files. On an AMD Ryzen 9 9950X3D and an Apple M1, blood-deflate is fastest at decompression and at levels 1 and 6. At level 9, sirocco is slightly faster on the M1.](https://raw.githubusercontent.com/wolfiesch/blood-deflate/main/charts/speed.svg)

![Compression speed against space saved at levels 1, 6 and 9 for blood-deflate, sirocco, zlib-rs and miniz_oxide on both machines.](https://raw.githubusercontent.com/wolfiesch/blood-deflate/main/charts/tradeoff.svg)

How many times as fast blood-deflate is as each Rust engine, all through [flate2](https://github.com/rust-lang/flate2-rs), on 84 real files. In parentheses: how the size of its output compares.

| | | miniz_oxide (flate2's default) | zlib-rs | sirocco |
|---|---|---|---|---|
| AMD Ryzen 9 9950X3D | Decompress | 2.59x | 1.62x | 1.22x |
|  | Compress, level 1 | 1.83x (10.5% smaller) | 1.19x (23.3% smaller) | 1.43x (0.8% smaller) |
|  | Compress, level 6 | 3.94x (0.1% larger) | 1.85x (0.4% smaller) | 1.35x (0.3% smaller) |
|  | Compress, level 9 | 4.47x (2.6% smaller) | 3.38x (2.0% smaller) | 1.04x (2.7% smaller) |
| Apple M1 | Decompress | 2.82x | 1.76x | 1.15x |
|  | Compress, level 1 | 1.73x (10.5% smaller) | 1.28x (23.3% smaller) | 1.36x (0.8% smaller) |
|  | Compress, level 6 | 3.26x (0.1% larger) | 1.78x (0.4% smaller) | 1.19x (0.3% smaller) |
|  | Compress, level 9 | 3.94x (2.6% smaller) | 3.13x (2.0% smaller) | 0.96x (2.7% smaller) |

Each speed is a geometric mean over the files. The charts and the table show version 0.1.0.

[EVIDENCE.md](https://github.com/wolfiesch/blood-deflate/blob/main/EVIDENCE.md) has every measurement, and a list of every case where blood-deflate is slower or writes more. The main ones:

- **Decompressing many tiny inputs.** In version 0.1.0, with a new decoder for each input, sirocco is faster up to 4 KiB. blood-deflate runs at 0.53 to 0.62 times its speed at 64 bytes, 0.73 to 0.79 at 256 bytes and 0.95 to 0.96 at 4 KiB. If you reuse one decoder with `reset`, it runs at 0.88 to 1.00 times sirocco's speed.
- **Compressing inputs of about 1 KiB with a reused compressor.** At level 6, version 0.1.1 runs at 0.83 to 0.87 times sirocco's speed. With a new compressor for each input it is 1.04 to 1.10 times as fast.
- **ZIP files at level 9.** It runs at 0.88 to 0.95 times sirocco's speed, with 1.7% smaller output.

To repeat the measurements, run `python3 bench/bench.py`.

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

The zlib format is the one inside PNG and PDF files. For raw DEFLATE, as used inside ZIP files, call `deflate` and `Inflater::new(false)`. For `.gz` files, call `gzip` and `gzip::Decoder`:

```rust
use blood_deflate::{gzip, gzip::Decoder};

let original = b"the quick brown fox ".repeat(100);
let file = gzip(&original, 6);

let mut decoder = Decoder::new();
let mut decoded = vec![0; original.len()];
assert!(decoder.decompress(&file, &mut decoded).unwrap());
assert_eq!(decoded, original);
```

A gzip file can hold several streams, one after another. The decoder stops after each one: call `reset` and go on with the rest of the input.

To compress many separate inputs, reuse a `Deflater` and an output `Vec<u8>`. Each call appends a complete stream, so clear the `Vec` in between if you want one stream at a time.

### Levels

| Level | Good for |
|---|---|
| 0 | Storing without compression |
| 1, 2 | Speed |
| 3 to 5 | Fast with a better ratio |
| 6 | A good default |
| 7 to 9 | Favoring size over speed |
| 10 | The smallest output |

### Streaming

**Compress** with `Encoder::new(zlib, level)` or `Encoder::gzip(level)`. Each call to `compress` takes new input and output slices. Advance them by `Progress::consumed` and `Progress::written`, and pass `Flush::Finish` at the end until `done` is true. `Flush::Sync` lets a reader decode everything so far. `Flush::Full` also lets it start reading from that point.

**Decompress** with `inflate::Inflater::new(zlib)` or `gzip::Decoder::new()`. After each call to `decompress`, advance the slices by the changes in `total_in()` and `total_out()`. The stream is complete only when the call returns `Ok(true)`. With a small output slice, a call may read up to 64 KiB of output ahead, so check `can_read_without_input()` before you wait for more input.

### Several threads

To compress files from the command line on every core, use [wolf-zip](https://github.com/wolfiesch/blood-deflate/tree/main/cli), which takes gzip's options.

`Deflater::deflate_part` compresses one part of an input, with what comes before it as history. Compress the parts on any threads in any order, and join the outputs in order to get one DEFLATE stream.

### Limits

- One-shot compression needs the whole input in memory. The streaming encoder buffers up to 512 KiB of input. If you pass everything in one first `Finish` call, it may buffer the whole result.
- Preset dictionaries are not supported. A zlib stream that needs one gives `Error::NeedDict` with its ID.
- For untrusted input, limit the total output yourself. An output slice limits only one call.
- Some old files state a smaller zlib window than they use. `Inflater::new_compatible` accepts them.

## Testing

- **Decompression** is fuzzed against C zlib. Both must return the same bytes and agree on whether the input is valid, whether it arrives whole or in pieces.
- **Compression** is fuzzed at every level. libdeflate and miniz_oxide must both unpack the result to the original data.
- **Streaming** is fuzzed by compressing in random steps and decompressing again.
- **gzip** files with random headers, parts and damage are fuzzed against C zlib in the same way.
- **The test suite** covers one-byte buffers, input cut off at every point, damaged streams and wrong checksums.

[EVIDENCE.md](https://github.com/wolfiesch/blood-deflate/blob/main/EVIDENCE.md#fuzzing) lists the fuzzing done for each version.

To fuzz it yourself, install `cargo-fuzz` and run `cargo +nightly fuzz run decode`, `reuse`, `gzip`, `stream`, `bytes` or `shapes`.

## Where it comes from

The compressor and decompressor started as a port from the standard library of the [Blood](https://github.com/anomalyco/blood) language, which in turn builds on [libdeflate](https://github.com/ebiggers/libdeflate) and [Zstandard](https://github.com/facebook/zstd). Both have changed since, to be faster and to compress charts and small files better.

`Deflater::matching_blood()` still writes the same bytes as Blood v0.0.22. Blood numbers its levels differently: its levels 0 to 9 are 0, 2, 1, 3, 4, 6, 7, 8, 9 and 10 here. To check this against Blood itself, build the program in `parity/` and run `bash parity/run.sh PATH_TO_BINARY`.

This project is independent of Blood and its authors.

## License

MIT for the port and for the Blood and libdeflate work it derives from, and BSD-3-Clause for the parts that follow Zstandard. [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) has the full texts. Keep it with binary distributions.
