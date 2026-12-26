# blood-deflate

Fast DEFLATE, zlib and gzip compression and decompression in safe Rust.

[![crates.io](https://img.shields.io/crates/v/blood-deflate.svg)](https://crates.io/crates/blood-deflate) [![docs.rs](https://img.shields.io/docsrs/blood-deflate)](https://docs.rs/blood-deflate) [![License: MIT AND BSD-3-Clause](https://img.shields.io/crates/l/blood-deflate.svg)](#license)

- **Fast.** Decompresses 2.7 to 3.0 times as fast as miniz_oxide, flate2's default engine. Compresses 3.5 to 4.1 times as fast at level 6, and the output is 0.1% larger.
- **Safe.** The library forbids `unsafe` code. Its two dependencies, `simd-adler32` and `crc32fast`, use some for the zlib and gzip checksums.
- **Portable.** Builds with Rust 1.67 and without `std`. It needs no C compiler and no special CPU features.
- **Streaming.** Input and output can come in pieces of any size.

This crate is new, and the API may still change.

## Speed

![Bar chart of speed compared with miniz_oxide on 84 real files. On an AMD Ryzen 9 9950X3D and an Apple M1, blood-deflate is fastest on average at decompression and at levels 1, 6 and 9. At level 9, it is 1.14 times as fast as sirocco on the Ryzen and 1.06 times on the M1.](https://raw.githubusercontent.com/wolfiesch/blood-deflate/main/charts/speed.svg)

![Compression speed against space saved at levels 1, 6 and 9 for blood-deflate, sirocco, zlib-rs and miniz_oxide on both machines.](https://raw.githubusercontent.com/wolfiesch/blood-deflate/main/charts/tradeoff.svg)

How many times as fast blood-deflate is as each Rust engine, all through [flate2](https://github.com/rust-lang/flate2-rs), on 84 real files. In parentheses: how the size of its output compares.

| | | miniz_oxide (flate2's default) | zlib-rs | sirocco |
|---|---|---|---|---|
| AMD Ryzen 9 9950X3D | Decompress | 2.75x | 1.73x | 1.32x |
|  | Compress, level 1 | 1.88x (10.5% smaller) | 1.21x (23.3% smaller) | 1.44x (0.8% smaller) |
|  | Compress, level 6 | 4.07x (0.1% larger) | 1.90x (0.4% smaller) | 1.38x (0.3% smaller) |
|  | Compress, level 9 | 4.89x (2.3% smaller) | 3.80x (1.7% smaller) | 1.14x (2.4% smaller) |
| Apple M1 | Decompress | 2.97x | 1.87x | 1.22x |
|  | Compress, level 1 | 1.73x (10.5% smaller) | 1.29x (23.3% smaller) | 1.37x (0.8% smaller) |
|  | Compress, level 6 | 3.46x (0.1% larger) | 1.88x (0.4% smaller) | 1.26x (0.3% smaller) |
|  | Compress, level 9 | 4.33x (2.3% smaller) | 3.46x (1.7% smaller) | 1.06x (2.4% smaller) |

Each speed is a geometric mean over the files. The charts and the table show version 0.1.2.

[EVIDENCE-0.1.2.md](https://github.com/wolfiesch/blood-deflate/blob/main/EVIDENCE-0.1.2.md) has every measurement, and a list of every case where blood-deflate is slower or writes more. The main ones:

- **Decompressing inputs of about 4 KiB.** It runs at 0.98 to 1.00 times sirocco's speed.
- **Compressing inputs of about 1 KiB with a reused compressor.** At level 6, it runs at 0.83 to 0.87 times sirocco's speed, and at 0.96 times for 256 bytes on the M1. With a new compressor for each 1 KiB input, it is 1.00 to 1.06 times as fast.
- **ZIP files at level 9.** Many of them compress more slowly than with sirocco: 15 of 24 on the M1 and 11 of 24 on the Ryzen. On average, it runs at 0.99 times sirocco's speed on the M1 and 1.05 times on the Ryzen, but one Office file raises both numbers a lot, as it compresses about 4 times as fast. Without that file, the averages are 0.93 and 0.98. The output is 1.5% smaller.
- **PNG images other than photos at level 9.** The 12 photos compress 1.50 times as fast as with sirocco on the M1, and 1.76 times on the Ryzen. The other 24 images average 0.96 and 0.98 times. Over all 84 real files, blood-deflate is faster on 48 on the M1 and on 57 on the Ryzen.
- **256-byte inputs that barely compress.** On the M1, pieces of the Silesia file `sao` that are stored without compression take 4 to 9% longer to decompress than with version 0.1.1 in a test of the decoder alone, about 1 to 2 ns per piece. The full benchmark does not show it.
- **Decompressing inputs of 256 bytes to 1 KiB on the Ryzen.** In the full benchmark, this takes 2.3% longer than with version 0.1.1. In a test of the decoder alone, averaged over ten placements of the code in memory, it takes 2.2% less time at 256 bytes and 0.9% less at 1 KiB.
- **Compressing inputs of about 64 KiB with a new compressor for each, on the M1.** In some processes, this takes up to 1.5 times as long as with a reused compressor, because macOS spends extra time on the memory of each new compressor. Reusing one compressor avoided this in every run of our test. Version 0.1.1 has it too: of 20 starts, 14 were slow for `nci` and 18 for `mr`, against 12 and 17 with 0.1.2.

To repeat the measurements, run `python3 bench/bench.py`.

## Use

```toml
[dependencies]
blood-deflate = "0.2"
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
