# ferroflate 0.2.2: measurements

The [benchmark](bench/README.md) compares five engines through flate2 on real files and twelve engines on Silesia. See [what changed](EVIDENCE.md#changes-in-022) and [the fuzzing results](EVIDENCE.md#fuzzing).

We timed `90755cdd68d271f1063ca0abaf56abb31dab7845`. Its manifest still says 0.2.1, but its library source and dependency versions match 0.2.2. The results are for one thread with data in memory, not for command-line startup or disk throughput.

The tables come from these runs:

- AMD Ryzen 9 9950X3D: commit `90755cdd6`, rustc 1.100.0, 10 rounds, timed processes pinned to CPU 11.
- Apple M1: commit `90755cdd6`, rustc 1.100.0, 8 rounds.

Run `python3 bench/bench.py --rounds 10 --max-load 4` with `BENCH_CPU=11` on Linux, or use `--rounds 8` without pinning on the M1. Each host built fresh release binaries with the benchmark lockfiles and checked the 120 input files against their hashes. All processes started at a one-minute load average of 4 or less. No rounds were discarded. Each timed process in this suite had a 30-minute limit, with four hours for the entire run on each machine, including flate2's own suite.

For the file tests and Silesia pieces, the first call warms up and the second counts. For each whole Silesia file, compression runs once and decompression takes the best of three calls. Each file contributes its median over the rounds. `samples.tsv` records the timings, `builds.jsonl` the versions and binary hashes, and `environment.json` the source hashes in each run's results directory.

The ZIP rows ("Unzip wheels and Office files" and "Make ZIP files") use version 9.0.5 of the `zip` crate. The measurements of 0.1.0 and 0.1.1 used 7.4.0. The change moves the times of these rows a little, and not equally for every engine, so they can't be compared exactly with those of the earlier versions.

## Real files and Silesia

Each cell is the speed of ferroflate relative to that engine, as geometric mean over the files / total time. Above 1.00, ferroflate is faster. For compression, the percentage is the size of its output against that engine's; minus means smaller.

Each piece gets a new compressor or decompressor.

flate2 can't use deflate-turbo, zune-inflate, zenflate, zflate, giong-flate, fdeflate and libdeflate, so they are called directly and don't appear in the tables for real files. zune-inflate always returns a new buffer, so its times include allocating one. zenflate runs at its libdeflate levels, because its own scale goes from 0 to 200. fdeflate has a single fast level.

### AMD Ryzen 9 9950X3D, 10 rounds

**Real files, decompression**

| Task | ferroflate MB/s | miniz_oxide | zlib-rs | sirocco | zlib-ng (C) |
|---|---|---|---|---|---|
| Unpack .crate files | 2946 | 3.60 / 2.81 | 2.05 / 1.72 | 1.56 / 1.39 | 2.08 / 1.69 |
| Unpack .crate files, 8 KiB reads | 3496 | 3.78 / 3.11 | 2.85 / 2.42 | 1.57 / 1.45 | 2.98 / 2.49 |
| Unzip wheels and Office files | 1748 | 2.25 / 2.16 | 1.40 / 1.39 | 1.08 / 1.06 | 1.43 / 1.42 |
| Decompress PNG data | 3356 | 2.58 / 2.82 | 1.78 / 2.04 | 1.38 / 1.49 | 1.69 / 1.94 |

**Real files, compression**

| Task | Level | ferroflate MB/s | miniz_oxide | zlib-rs | sirocco | zlib-ng (C) |
|---|---|---|---|---|---|---|
| Make .crate files | 1 | 1016 | 2.28 / 2.19, -15.1% | 1.21 / 1.19, -19.8% | 1.53 / 1.50, +0.3% | 1.35 / 1.37, -19.8% |
| Make .crate files | 6 | 428 | 4.47 / 4.97, +0.3% | 2.15 / 2.18, -0.8% | 1.52 / 1.45, -0.4% | 2.19 / 2.21, -0.8% |
| Make .crate files | 9 | 265 | 4.93 / 5.74, -2.6% | 3.04 / 2.94, -2.6% | 1.32 / 1.26, -2.4% | 3.43 / 3.30, -2.6% |
| Make ZIP files | 1 | 798 | 2.01 / 2.10, -8.5% | 1.25 / 1.54, -16.2% | 1.49 / 1.48, +0.3% | 1.25 / 1.59, -16.2% |
| Make ZIP files | 6 | 340 | 3.21 / 3.40, +0.1% | 1.94 / 2.04, -0.3% | 1.42 / 1.47, -0.0% | 1.95 / 2.05, -0.3% |
| Make ZIP files | 9 | 243 | 3.39 / 3.84, -1.4% | 2.35 / 2.60, -1.4% | 1.23 / 1.29, -1.1% | 2.64 / 2.92, -1.4% |
| Write PNG files | 1 | 1011 | 1.72 / 1.82, -8.8% | 1.22 / 1.36, -27.7% | 1.42 / 1.47, -1.8% | 1.25 / 1.37, -27.7% |
| Write PNG files | 6 | 489 | 4.81 / 6.14, +0.0% | 1.86 / 2.15, -0.1% | 1.36 / 1.55, -0.4% | 1.81 / 2.09, -0.1% |
| Write PNG files | 9 | 356 | 8.20 / 9.18, -1.9% | 8.06 / 8.42, -0.6% | 1.30 / 1.49, -2.2% | 8.61 / 8.99, -0.6% |

**Silesia, whole and in pieces, engines of flate2, decompression**

| Task | ferroflate MB/s | miniz_oxide | zlib-rs | sirocco | zlib-ng (C) |
|---|---|---|---|---|---|
| Decompress Silesia | 2651 | 3.41 / 3.37 | 2.01 / 1.98 | 1.69 / 1.67 | 2.10 / 2.06 |
| Decompress pieces of 256 bytes | 249 | 3.21 / 2.75 | 2.10 / 1.93 | 1.17 / 1.07 | 1.70 / 1.73 |
| Decompress pieces of 1024 bytes | 439 | 2.22 / 2.18 | 1.56 / 1.56 | 1.02 / 1.01 | 1.41 / 1.41 |
| Decompress pieces of 4096 bytes | 732 | 1.98 / 1.94 | 1.33 / 1.32 | 0.98 / 0.98 | 1.28 / 1.28 |
| Decompress pieces of 65536 bytes | 2311 | 3.19 / 3.18 | 1.91 / 1.90 | 1.58 / 1.57 | 1.97 / 1.96 |

**Silesia, whole and in pieces, engines of flate2, compression**

| Task | Level | ferroflate MB/s | miniz_oxide | zlib-rs | sirocco | zlib-ng (C) |
|---|---|---|---|---|---|---|
| Compress Silesia | 1 | 686 | 2.22 / 2.26, -13.7% | 1.53 / 1.52, -19.7% | 1.47 / 1.46, -1.9% | 1.57 / 1.56, -19.7% |
| Compress Silesia | 6 | 305 | 6.22 / 6.34, +0.7% | 2.51 / 2.47, -0.5% | 1.67 / 1.65, -0.4% | 2.43 / 2.42, -0.5% |
| Compress Silesia | 9 | 197 | 6.44 / 7.18, -2.8% | 3.38 / 3.65, -2.5% | 1.45 / 1.44, -3.4% | 3.80 / 4.08, -2.5% |
| Compress pieces of 256 bytes | 6 | 102 | 2.47 / 2.47, -2.3% | 3.02 / 3.04, -1.1% | 1.90 / 1.91, -1.0% | 2.77 / 2.86, -1.1% |
| Compress pieces of 1024 bytes | 6 | 160 | 1.97 / 1.97, +0.0% | 2.14 / 2.19, -1.5% | 1.40 / 1.40, -1.3% | 2.28 / 2.40, -1.5% |
| Compress pieces of 4096 bytes | 6 | 268 | 2.74 / 2.74, +1.0% | 2.06 / 2.07, -1.3% | 1.53 / 1.53, -0.9% | 2.23 / 2.26, -1.3% |
| Compress pieces of 65536 bytes | 6 | 289 | 4.63 / 4.69, +0.5% | 2.16 / 2.15, -1.0% | 1.53 / 1.52, -0.6% | 2.13 / 2.13, -1.0% |

**Silesia, whole and in pieces, engines called directly, decompression**

| Task | ferroflate MB/s | deflate-turbo | zune-inflate | zenflate | zflate | giong-flate | fdeflate | libdeflate (C) |
|---|---|---|---|---|---|---|---|---|
| Decompress Silesia | 2651 | 1.84 / 1.80 | 2.71 / 2.78 | 1.73 / 1.78 | 1.13 / 1.12 | 1.54 / 1.57 | 2.29 / 2.25 | 1.54 / 1.58 |
| Decompress pieces of 256 bytes | 249 | 1.99 / 1.97 | 1.53 / 1.42 | 1.29 / 1.27 | 2.30 / 1.93 | 2.14 / 2.02 | 2.32 / 2.24 | 1.15 / 1.07 |
| Decompress pieces of 1024 bytes | 439 | 1.53 / 1.51 | 1.25 / 1.23 | 1.16 / 1.16 | 1.30 / 1.27 | 1.52 / 1.50 | 1.61 / 1.57 | 1.02 / 1.01 |
| Decompress pieces of 4096 bytes | 732 | 1.23 / 1.21 | 1.28 / 1.25 | 1.10 / 1.11 | 0.92 / 0.91 | 1.20 / 1.19 | 1.35 / 1.32 | 1.00 / 0.99 |
| Decompress pieces of 65536 bytes | 2311 | 1.75 / 1.73 | 2.32 / 2.33 | 1.66 / 1.69 | 1.07 / 1.07 | 1.48 / 1.50 | 2.12 / 2.10 | 1.42 / 1.46 |

**Silesia, whole and in pieces, engines called directly, compression**

| Task | Level | ferroflate MB/s | deflate-turbo | zune-inflate | zenflate | zflate | giong-flate | fdeflate | libdeflate (C) |
|---|---|---|---|---|---|---|---|---|---|
| Compress Silesia | 1 | 686 | 1.65 / 1.67, +2.9% | 1.84 / 1.95, -3.3% | 2.20 / 2.20, +2.9% | 1.99 / 1.96, +2.9% | 1.93 / 1.95, -4.2% | 0.41 / 0.43, -71.6% | 1.85 / 1.83, +2.9% |
| Compress Silesia | 6 | 305 | 1.74 / 1.71, +1.6% | 2.60 / 2.57, +1.6% | 1.83 / 1.80, +1.6% | 1.97 / 1.94, +1.6% | 2.43 / 2.38, +1.5% |  | 1.64 / 1.61, +1.6% |
| Compress Silesia | 9 | 197 | 2.00 / 2.15, -1.2% | 3.59 / 4.11, -1.2% | 2.07 / 2.23, -1.2% | 2.92 / 3.38, -1.2% | 3.34 / 3.73, -1.3% |  | 1.97 / 2.15, -1.2% |
| Compress pieces of 256 bytes | 6 | 102 | 4.10 / 4.08, +0.0% | 2.91 / 2.89, +0.0% | 2.44 / 2.43, -0.1% | 6.42 / 6.36, -0.9% | 2.74 / 2.74, +0.0% |  | 2.27 / 2.26, -0.1% |
| Compress pieces of 1024 bytes | 6 | 160 | 2.27 / 2.27, +0.1% | 1.99 / 1.99, +0.1% | 1.59 / 1.59, +0.1% | 2.98 / 2.96, -1.2% | 1.97 / 1.98, +0.2% |  | 1.46 / 1.46, +0.1% |
| Compress pieces of 4096 bytes | 6 | 268 | 1.97 / 1.95, +1.3% | 2.21 / 2.20, +1.3% | 1.70 / 1.69, +1.3% | 2.15 / 2.11, -0.8% | 2.17 / 2.18, +1.3% |  | 1.61 / 1.60, +1.3% |
| Compress pieces of 65536 bytes | 6 | 289 | 1.61 / 1.60, +1.4% | 2.33 / 2.32, +1.3% | 1.97 / 1.96, +1.3% | 1.82 / 1.80, +1.3% | 2.19 / 2.17, +1.3% |  | 1.51 / 1.51, +1.3% |

On the Ryzen, the largest spread in total time for a row was about 1.16 times from fastest to slowest round, for deflate-turbo and zflate compressing whole files at level 6.

### Apple M1, 8 rounds

**Real files, decompression**

| Task | ferroflate MB/s | miniz_oxide | zlib-rs | sirocco | zlib-ng (C) |
|---|---|---|---|---|---|
| Unpack .crate files | 2450 | 4.30 / 3.99 | 2.29 / 2.12 | 1.44 / 1.36 | 2.66 / 2.41 |
| Unpack .crate files, 8 KiB reads | 2391 | 4.35 / 3.92 | 2.91 / 2.73 | 1.45 / 1.39 | 3.30 / 3.01 |
| Unzip wheels and Office files | 1125 | 2.62 / 2.55 | 1.51 / 1.50 | 1.07 / 1.05 | 1.69 / 1.70 |
| Decompress PNG data | 2064 | 2.53 / 2.73 | 1.88 / 2.12 | 1.21 / 1.30 | 2.71 / 2.76 |

**Real files, compression**

| Task | Level | ferroflate MB/s | miniz_oxide | zlib-rs | sirocco | zlib-ng (C) |
|---|---|---|---|---|---|---|
| Make .crate files | 1 | 657 | 1.94 / 1.88, -15.1% | 1.30 / 1.35, -19.8% | 1.38 / 1.36, +0.3% | 1.37 / 1.41, -19.8% |
| Make .crate files | 6 | 292 | 3.66 / 3.97, +0.3% | 2.04 / 2.05, -0.8% | 1.31 / 1.27, -0.4% | 1.77 / 1.79, -0.8% |
| Make .crate files | 9 | 173 | 4.15 / 4.49, -2.6% | 2.67 / 2.50, -2.6% | 1.16 / 1.10, -2.4% | 2.71 / 2.52, -2.6% |
| Make ZIP files | 1 | 521 | 1.89 / 1.97, -8.5% | 1.34 / 1.62, -16.2% | 1.48 / 1.47, +0.3% | 1.28 / 1.61, -16.2% |
| Make ZIP files | 6 | 236 | 2.88 / 3.09, +0.1% | 1.91 / 2.04, -0.3% | 1.33 / 1.35, -0.0% | 1.66 / 1.82, -0.3% |
| Make ZIP files | 9 | 163 | 3.04 / 3.47, -1.4% | 2.12 / 2.35, -1.4% | 1.15 / 1.17, -1.1% | 2.12 / 2.37, -1.4% |
| Write PNG files | 1 | 628 | 1.57 / 1.66, -8.8% | 1.30 / 1.41, -27.7% | 1.35 / 1.40, -1.8% | 1.57 / 1.64, -27.7% |
| Write PNG files | 6 | 324 | 3.90 / 4.72, +0.0% | 1.83 / 2.06, -0.1% | 1.24 / 1.36, -0.4% | 1.76 / 1.91, -0.1% |
| Write PNG files | 9 | 234 | 7.05 / 7.60, -1.9% | 7.13 / 7.45, -0.6% | 1.19 / 1.31, -2.2% | 7.41 / 7.75, -0.6% |

**Silesia, whole and in pieces, engines of flate2, decompression**

| Task | ferroflate MB/s | miniz_oxide | zlib-rs | sirocco | zlib-ng (C) |
|---|---|---|---|---|---|
| Decompress Silesia | 1658 | 3.68 / 3.59 | 2.21 / 2.16 | 1.47 / 1.45 | 3.06 / 2.95 |
| Decompress pieces of 256 bytes | 159 | 3.65 / 3.08 | 2.01 / 1.79 | 1.30 / 1.13 | 1.79 / 1.72 |
| Decompress pieces of 1024 bytes | 292 | 2.42 / 2.36 | 1.54 / 1.54 | 1.06 / 1.05 | 1.61 / 1.59 |
| Decompress pieces of 4096 bytes | 511 | 2.19 / 2.12 | 1.46 / 1.46 | 1.00 / 0.99 | 1.70 / 1.68 |
| Decompress pieces of 65536 bytes | 1448 | 3.39 / 3.36 | 2.08 / 2.05 | 1.38 / 1.38 | 2.79 / 2.74 |

**Silesia, whole and in pieces, engines of flate2, compression**

| Task | Level | ferroflate MB/s | miniz_oxide | zlib-rs | sirocco | zlib-ng (C) |
|---|---|---|---|---|---|---|
| Compress Silesia | 1 | 493 | 2.12 / 2.15, -13.7% | 1.70 / 1.68, -19.7% | 1.46 / 1.45, -1.9% | 1.93 / 1.90, -19.7% |
| Compress Silesia | 6 | 214 | 4.89 / 5.04, +0.7% | 2.40 / 2.37, -0.5% | 1.47 / 1.45, -0.4% | 2.16 / 2.13, -0.5% |
| Compress Silesia | 9 | 136 | 4.93 / 5.78, -2.8% | 2.99 / 3.29, -2.5% | 1.27 / 1.27, -3.4% | 3.11 / 3.40, -2.5% |
| Compress pieces of 256 bytes | 6 | 75 | 13.25 / 18.33, -2.3% | 3.70 / 3.71, -1.1% | 1.93 / 1.93, -1.0% | 2.90 / 2.98, -1.1% |
| Compress pieces of 1024 bytes | 6 | 120 | 6.95 / 8.46, +0.0% | 2.56 / 2.61, -1.5% | 1.43 / 1.44, -1.3% | 2.34 / 2.45, -1.5% |
| Compress pieces of 4096 bytes | 6 | 190 | 5.12 / 5.27, +1.0% | 2.27 / 2.28, -1.3% | 1.46 / 1.46, -0.9% | 2.10 / 2.13, -1.3% |
| Compress pieces of 65536 bytes | 6 | 183 | 3.42 / 3.59, +0.5% | 1.85 / 1.89, -1.0% | 1.19 / 1.21, -0.6% | 1.65 / 1.69, -1.0% |

**Silesia, whole and in pieces, engines called directly, decompression**

| Task | ferroflate MB/s | deflate-turbo | zune-inflate | zenflate | zflate | giong-flate | fdeflate | libdeflate (C) |
|---|---|---|---|---|---|---|---|---|
| Decompress Silesia | 1658 | 1.60 / 1.56 | 2.56 / 2.47 | 1.48 / 1.50 | 1.50 / 1.48 | 1.51 / 1.49 | 1.97 / 1.93 | 1.25 / 1.27 |
| Decompress pieces of 256 bytes | 159 | 2.31 / 2.21 | 1.96 / 1.79 | 1.46 / 1.36 | 1.79 / 1.48 | 2.49 / 2.24 | 2.76 / 2.52 | 1.20 / 1.04 |
| Decompress pieces of 1024 bytes | 292 | 1.61 / 1.58 | 1.55 / 1.52 | 1.20 / 1.19 | 1.15 / 1.13 | 1.68 / 1.64 | 1.80 / 1.75 | 0.99 / 0.98 |
| Decompress pieces of 4096 bytes | 511 | 1.26 / 1.24 | 1.49 / 1.46 | 1.13 / 1.12 | 1.05 / 1.04 | 1.33 / 1.30 | 1.44 / 1.40 | 0.98 / 0.98 |
| Decompress pieces of 65536 bytes | 1448 | 1.52 / 1.50 | 2.32 / 2.42 | 1.44 / 1.45 | 1.41 / 1.40 | 1.45 / 1.45 | 1.85 / 1.83 | 1.20 / 1.22 |

**Silesia, whole and in pieces, engines called directly, compression**

| Task | Level | ferroflate MB/s | deflate-turbo | zune-inflate | zenflate | zflate | giong-flate | fdeflate | libdeflate (C) |
|---|---|---|---|---|---|---|---|---|---|
| Compress Silesia | 1 | 493 | 1.65 / 1.68, +2.9% | 1.93 / 1.99, -3.3% | 2.15 / 2.13, +2.9% | 1.99 / 1.96, +2.9% | 1.93 / 1.94, -4.2% | 0.40 / 0.41, -71.6% | 1.78 / 1.76, +2.9% |
| Compress Silesia | 6 | 214 | 1.74 / 1.71, +1.6% | 2.56 / 2.53, +1.6% | 1.81 / 1.78, +1.6% | 1.87 / 1.83, +1.6% | 2.29 / 2.26, +1.5% |  | 1.60 / 1.57, +1.6% |
| Compress Silesia | 9 | 136 | 1.97 / 2.10, -1.2% | 3.35 / 3.80, -1.2% | 2.19 / 2.49, -1.2% | 2.76 / 3.31, -1.2% | 2.91 / 3.29, -1.3% |  | 2.00 / 2.29, -1.2% |
| Compress pieces of 256 bytes | 6 | 75 | 5.72 / 6.68, +0.0% | 7.99 / 8.43, +0.0% | 3.23 / 3.22, -0.1% | 5.08 / 5.05, -0.0% | 8.70 / 10.62, +0.0% |  | 3.09 / 3.07, -0.1% |
| Compress pieces of 1024 bytes | 6 | 120 | 2.86 / 2.86, +0.1% | 4.21 / 4.33, +0.1% | 1.92 / 1.91, +0.1% | 2.59 / 2.58, +0.1% | 4.55 / 5.14, +0.2% |  | 1.79 / 1.78, +0.1% |
| Compress pieces of 4096 bytes | 6 | 190 | 2.72 / 2.88, +1.3% | 3.07 / 3.06, +1.3% | 1.77 / 1.76, +1.3% | 1.97 / 1.95, +1.3% | 3.29 / 3.37, +1.3% |  | 1.61 / 1.60, +1.3% |
| Compress pieces of 65536 bytes | 6 | 183 | 1.43 / 1.46, +1.4% | 2.10 / 2.12, +1.3% | 1.63 / 1.61, +1.3% | 1.49 / 1.52, +1.3% | 1.81 / 1.84, +1.3% |  | 1.28 / 1.31, +1.3% |

On the M1, times for compressing 256-byte pieces varied by a factor of 1.96 for giong-flate, 1.75 for miniz_oxide and 1.49 for zune-inflate. Treat comparisons on small pieces with care. For zflate, compressed sizes differed between machines in 32 of the 48 file and piece-size combinations. Each machine's table uses its own sizes, which stayed constant over all rounds.

## flate2's own benchmark

We used `benches/backends.rs` unmodified from [flate2 at 5ee4f4c](https://github.com/rust-lang/flate2-rs/tree/5ee4f4c533cc22071f7e4284400adf6083c43dd3), with the [backend patch](bench/flate2.patch). Each run takes the best of three attempts for whole files and the best of five for small streams. We report the median of five runs on Silesia, reversing engine order each round. Output sizes are in parentheses, summed over all files or all small streams of that size.

On the M1, miniz_oxide's times with a fresh compressor varied by up to 7.37 times between runs for 64 to 4096 bytes. At 65536 bytes, ferroflate's times with a fresh compressor varied by 1.29 times. The tables keep fresh and reset measurements separate.

**AMD Ryzen 9 9950X3D, whole files, MB/s (higher is better)**

| Case | miniz_oxide | zlib-rs | sirocco | ferroflate |
|---|---|---|---|---|
| compress level 1, Compress | 309 (87.6 MB) | 469 (94.1 MB) | 474 (77.1 MB) | 719 (75.6 MB) |
| compress level 6, Compress | 48 (68.1 MB) | 122 (68.9 MB) | 183 (68.9 MB) | 305 (68.6 MB) |
| compress level 9, Compress | 27 (67.8 MB) | 54 (67.6 MB) | 136 (68.2 MB) | 197 (65.9 MB) |
| compress level 6, write::DeflateEncoder, 64 KiB | 48 (68.1 MB) | 122 (68.9 MB) | 183 (68.9 MB) | 300 (68.6 MB) |
| decompress, one decompress_vec | 784 | 1383 | 1533 | 2494 |
| decompress, read::DeflateDecoder, 64 KiB | 725 | 1206 | 1565 | 2560 |

**AMD Ryzen 9 9950X3D, small streams, ns per stream (lower is better)**

| Case | Bytes | miniz_oxide | zlib-rs | sirocco | ferroflate |
|---|---|---|---|---|---|
| compress, fresh | 64 | 3720 (15947 KB) | 4124 (14638 KB) | 2650 (14630 KB) | 1069 (14329 KB) |
| compress, reset | 64 | 3130 (15947 KB) | 3116 (14638 KB) | 1538 (14630 KB) | 1045 (14329 KB) |
| decompress, fresh | 64 | 1273 | 555 | 339 | 267 |
| decompress, reset | 64 | 757 | 377 | 232 | 216 |
| compress, fresh | 256 | 6011 (11639 KB) | 7231 (11487 KB) | 4531 (11474 KB) | 2472 (11351 KB) |
| compress, reset | 256 | 5366 (11639 KB) | 6175 (11487 KB) | 3351 (11474 KB) | 2403 (11351 KB) |
| decompress, fresh | 256 | 2778 | 1908 | 1101 | 1030 |
| decompress, reset | 256 | 2253 | 1722 | 989 | 931 |
| compress, fresh | 1024 | 12448 (9233 KB) | 13915 (9383 KB) | 8945 (9359 KB) | 6247 (9236 KB) |
| compress, reset | 1024 | 11775 (9233 KB) | 12523 (9383 KB) | 7592 (9359 KB) | 6172 (9236 KB) |
| decompress, fresh | 1024 | 5034 | 3570 | 2367 | 2335 |
| decompress, reset | 1024 | 4516 | 3359 | 2253 | 2231 |
| compress, fresh | 4096 | 41625 (7892 KB) | 31674 (8073 KB) | 23436 (8039 KB) | 15208 (7972 KB) |
| compress, reset | 4096 | 40700 (7892 KB) | 30302 (8073 KB) | 22018 (8039 KB) | 14849 (7972 KB) |
| decompress, fresh | 4096 | 10780 | 7233 | 5485 | 5574 |
| decompress, reset | 4096 | 10269 | 6995 | 5361 | 5455 |
| compress, fresh | 16384 | 196699 (7023 KB) | 108368 (7184 KB) | 89720 (7163 KB) | 58543 (7105 KB) |
| compress, reset | 16384 | 195052 (7023 KB) | 107085 (7184 KB) | 88352 (7163 KB) | 58021 (7105 KB) |
| decompress, fresh | 16384 | 29837 | 19039 | 15554 | 13686 |
| decompress, reset | 16384 | 29301 | 18796 | 15402 | 13393 |
| compress, fresh | 65536 | 1172334 (6409 KB) | 540396 (6522 KB) | 380069 (6517 KB) | 241651 (6461 KB) |
| compress, reset | 65536 | 1170304 (6409 KB) | 540021 (6522 KB) | 376645 (6517 KB) | 238505 (6461 KB) |
| decompress, fresh | 65536 | 96860 | 58964 | 50062 | 30447 |
| decompress, reset | 65536 | 96337 | 58821 | 49864 | 29724 |

**Apple M1, whole files, MB/s (higher is better)**

| Case | miniz_oxide | zlib-rs | sirocco | ferroflate |
|---|---|---|---|---|
| compress level 1, Compress | 230 (87.6 MB) | 296 (94.1 MB) | 343 (77.1 MB) | 505 (75.6 MB) |
| compress level 6, Compress | 42 (68.1 MB) | 91 (68.9 MB) | 149 (68.9 MB) | 216 (68.6 MB) |
| compress level 9, Compress | 23 (67.8 MB) | 41 (67.6 MB) | 108 (68.2 MB) | 137 (65.9 MB) |
| compress level 6, write::DeflateEncoder, 64 KiB | 42 (68.1 MB) | 91 (68.9 MB) | 148 (68.9 MB) | 213 (68.6 MB) |
| decompress, one decompress_vec | 462 | 785 | 1147 | 1704 |
| decompress, read::DeflateDecoder, 64 KiB | 424 | 718 | 1130 | 1624 |

**Apple M1, small streams, ns per stream (lower is better)**

| Case | Bytes | miniz_oxide | zlib-rs | sirocco | ferroflate |
|---|---|---|---|---|---|
| compress, fresh | 64 | 34247 (15947 KB) | 9796 (14638 KB) | 5251 (14630 KB) | 1520 (14329 KB) |
| compress, reset | 64 | 6816 (15947 KB) | 6110 (14638 KB) | 2238 (14630 KB) | 1491 (14329 KB) |
| decompress, fresh | 64 | 2720 | 1142 | 728 | 453 |
| decompress, reset | 64 | 1654 | 533 | 342 | 309 |
| compress, fresh | 256 | 11491 (11639 KB) | 13437 (11487 KB) | 7409 (11474 KB) | 3390 (11351 KB) |
| compress, reset | 256 | 9481 (11639 KB) | 10083 (11487 KB) | 4496 (11474 KB) | 3338 (11351 KB) |
| decompress, fresh | 256 | 5245 | 2970 | 1878 | 1649 |
| decompress, reset | 256 | 4128 | 2466 | 1486 | 1339 |
| compress, fresh | 1024 | 35448 (9233 KB) | 22355 (9383 KB) | 12775 (9359 KB) | 8500 (9236 KB) |
| compress, reset | 1024 | 18196 (9233 KB) | 19491 (9383 KB) | 10057 (9359 KB) | 8432 (9236 KB) |
| decompress, fresh | 1024 | 8534 | 5470 | 3689 | 3490 |
| decompress, reset | 1024 | 7513 | 5009 | 3313 | 3162 |
| compress, fresh | 4096 | 86929 (7892 KB) | 48970 (8073 KB) | 31635 (8039 KB) | 21512 (7972 KB) |
| compress, reset | 4096 | 59454 (7892 KB) | 46079 (8073 KB) | 28896 (8039 KB) | 20971 (7972 KB) |
| decompress, fresh | 4096 | 17037 | 11615 | 7910 | 7896 |
| decompress, reset | 4096 | 16103 | 11209 | 7530 | 7557 |
| compress, fresh | 16384 | 294455 (7023 KB) | 159557 (7184 KB) | 111887 (7163 KB) | 77968 (7105 KB) |
| compress, reset | 16384 | 274417 (7023 KB) | 156789 (7184 KB) | 108995 (7163 KB) | 76879 (7105 KB) |
| decompress, fresh | 16384 | 48125 | 32065 | 21771 | 19995 |
| decompress, reset | 16384 | 47249 | 31704 | 21407 | 19457 |
| compress, fresh | 65536 | 1413657 (6409 KB) | 737436 (6522 KB) | 472953 (6517 KB) | 374481 (6461 KB) |
| compress, reset | 65536 | 1396828 (6409 KB) | 735339 (6522 KB) | 463378 (6517 KB) | 334336 (6461 KB) |
| decompress, fresh | 65536 | 163109 | 102897 | 69528 | 48566 |
| decompress, reset | 65536 | 161394 | 102539 | 69138 | 47483 |

## Where ferroflate loses

These lists use unrounded ratios. They include a row when either speed ratio is below 0.995 or total output is more than 0.05% larger. Close results can change order between builds.

**Larger output**

- AMD Ryzen 9 9950X3D: Make .crate files, level 1, against sirocco: +0.3%
- AMD Ryzen 9 9950X3D: Make .crate files, level 6, against miniz_oxide: +0.3%
- AMD Ryzen 9 9950X3D: Make ZIP files, level 1, against sirocco: +0.3%
- AMD Ryzen 9 9950X3D: Make ZIP files, level 6, against miniz_oxide: +0.1%
- AMD Ryzen 9 9950X3D: Compress Silesia, level 6, against miniz_oxide: +0.7%
- AMD Ryzen 9 9950X3D: Compress pieces of 4096 bytes, level 6, against miniz_oxide: +1.0%
- AMD Ryzen 9 9950X3D: Compress pieces of 65536 bytes, level 6, against miniz_oxide: +0.5%
- AMD Ryzen 9 9950X3D: Compress Silesia, level 1, against deflate-turbo: +2.9%
- AMD Ryzen 9 9950X3D: Compress Silesia, level 1, against zenflate: +2.9%
- AMD Ryzen 9 9950X3D: Compress Silesia, level 1, against zflate: +2.9%
- AMD Ryzen 9 9950X3D: Compress Silesia, level 1, against libdeflate (C): +2.9%
- AMD Ryzen 9 9950X3D: Compress Silesia, level 6, against deflate-turbo: +1.6%
- AMD Ryzen 9 9950X3D: Compress Silesia, level 6, against zune-inflate: +1.6%
- AMD Ryzen 9 9950X3D: Compress Silesia, level 6, against zenflate: +1.6%
- AMD Ryzen 9 9950X3D: Compress Silesia, level 6, against zflate: +1.6%
- AMD Ryzen 9 9950X3D: Compress Silesia, level 6, against giong-flate: +1.5%
- AMD Ryzen 9 9950X3D: Compress Silesia, level 6, against libdeflate (C): +1.6%
- AMD Ryzen 9 9950X3D: Compress pieces of 1024 bytes, level 6, against deflate-turbo: +0.1%
- AMD Ryzen 9 9950X3D: Compress pieces of 1024 bytes, level 6, against zune-inflate: +0.1%
- AMD Ryzen 9 9950X3D: Compress pieces of 1024 bytes, level 6, against zenflate: +0.1%
- AMD Ryzen 9 9950X3D: Compress pieces of 1024 bytes, level 6, against giong-flate: +0.2%
- AMD Ryzen 9 9950X3D: Compress pieces of 1024 bytes, level 6, against libdeflate (C): +0.1%
- AMD Ryzen 9 9950X3D: Compress pieces of 4096 bytes, level 6, against deflate-turbo: +1.3%
- AMD Ryzen 9 9950X3D: Compress pieces of 4096 bytes, level 6, against zune-inflate: +1.3%
- AMD Ryzen 9 9950X3D: Compress pieces of 4096 bytes, level 6, against zenflate: +1.3%
- AMD Ryzen 9 9950X3D: Compress pieces of 4096 bytes, level 6, against giong-flate: +1.3%
- AMD Ryzen 9 9950X3D: Compress pieces of 4096 bytes, level 6, against libdeflate (C): +1.3%
- AMD Ryzen 9 9950X3D: Compress pieces of 65536 bytes, level 6, against deflate-turbo: +1.4%
- AMD Ryzen 9 9950X3D: Compress pieces of 65536 bytes, level 6, against zune-inflate: +1.3%
- AMD Ryzen 9 9950X3D: Compress pieces of 65536 bytes, level 6, against zenflate: +1.3%
- AMD Ryzen 9 9950X3D: Compress pieces of 65536 bytes, level 6, against zflate: +1.3%
- AMD Ryzen 9 9950X3D: Compress pieces of 65536 bytes, level 6, against giong-flate: +1.3%
- AMD Ryzen 9 9950X3D: Compress pieces of 65536 bytes, level 6, against libdeflate (C): +1.3%
- AMD Ryzen 9 9950X3D, flate2's benchmark: compress level 6, Compress, against miniz_oxide: +0.7%
- AMD Ryzen 9 9950X3D, flate2's benchmark: compress level 6, write::DeflateEncoder, 64 KiB, against miniz_oxide: +0.7%
- AMD Ryzen 9 9950X3D, flate2's benchmark: compress, fresh, 4096 bytes, against miniz_oxide: +1.0%
- AMD Ryzen 9 9950X3D, flate2's benchmark: compress, reset, 4096 bytes, against miniz_oxide: +1.0%
- AMD Ryzen 9 9950X3D, flate2's benchmark: compress, fresh, 16384 bytes, against miniz_oxide: +1.2%
- AMD Ryzen 9 9950X3D, flate2's benchmark: compress, reset, 16384 bytes, against miniz_oxide: +1.2%
- AMD Ryzen 9 9950X3D, flate2's benchmark: compress, fresh, 65536 bytes, against miniz_oxide: +0.8%
- AMD Ryzen 9 9950X3D, flate2's benchmark: compress, reset, 65536 bytes, against miniz_oxide: +0.8%
- Apple M1: Make .crate files, level 1, against sirocco: +0.3%
- Apple M1: Make .crate files, level 6, against miniz_oxide: +0.3%
- Apple M1: Make ZIP files, level 1, against sirocco: +0.3%
- Apple M1: Make ZIP files, level 6, against miniz_oxide: +0.1%
- Apple M1: Compress Silesia, level 6, against miniz_oxide: +0.7%
- Apple M1: Compress pieces of 4096 bytes, level 6, against miniz_oxide: +1.0%
- Apple M1: Compress pieces of 65536 bytes, level 6, against miniz_oxide: +0.5%
- Apple M1: Compress Silesia, level 1, against deflate-turbo: +2.9%
- Apple M1: Compress Silesia, level 1, against zenflate: +2.9%
- Apple M1: Compress Silesia, level 1, against zflate: +2.9%
- Apple M1: Compress Silesia, level 1, against libdeflate (C): +2.9%
- Apple M1: Compress Silesia, level 6, against deflate-turbo: +1.6%
- Apple M1: Compress Silesia, level 6, against zune-inflate: +1.6%
- Apple M1: Compress Silesia, level 6, against zenflate: +1.6%
- Apple M1: Compress Silesia, level 6, against zflate: +1.6%
- Apple M1: Compress Silesia, level 6, against giong-flate: +1.5%
- Apple M1: Compress Silesia, level 6, against libdeflate (C): +1.6%
- Apple M1: Compress pieces of 1024 bytes, level 6, against deflate-turbo: +0.1%
- Apple M1: Compress pieces of 1024 bytes, level 6, against zune-inflate: +0.1%
- Apple M1: Compress pieces of 1024 bytes, level 6, against zenflate: +0.1%
- Apple M1: Compress pieces of 1024 bytes, level 6, against zflate: +0.1%
- Apple M1: Compress pieces of 1024 bytes, level 6, against giong-flate: +0.2%
- Apple M1: Compress pieces of 1024 bytes, level 6, against libdeflate (C): +0.1%
- Apple M1: Compress pieces of 4096 bytes, level 6, against deflate-turbo: +1.3%
- Apple M1: Compress pieces of 4096 bytes, level 6, against zune-inflate: +1.3%
- Apple M1: Compress pieces of 4096 bytes, level 6, against zenflate: +1.3%
- Apple M1: Compress pieces of 4096 bytes, level 6, against zflate: +1.3%
- Apple M1: Compress pieces of 4096 bytes, level 6, against giong-flate: +1.3%
- Apple M1: Compress pieces of 4096 bytes, level 6, against libdeflate (C): +1.3%
- Apple M1: Compress pieces of 65536 bytes, level 6, against deflate-turbo: +1.4%
- Apple M1: Compress pieces of 65536 bytes, level 6, against zune-inflate: +1.3%
- Apple M1: Compress pieces of 65536 bytes, level 6, against zenflate: +1.3%
- Apple M1: Compress pieces of 65536 bytes, level 6, against zflate: +1.3%
- Apple M1: Compress pieces of 65536 bytes, level 6, against giong-flate: +1.3%
- Apple M1: Compress pieces of 65536 bytes, level 6, against libdeflate (C): +1.3%
- Apple M1, flate2's benchmark: compress level 6, Compress, against miniz_oxide: +0.7%
- Apple M1, flate2's benchmark: compress level 6, write::DeflateEncoder, 64 KiB, against miniz_oxide: +0.7%
- Apple M1, flate2's benchmark: compress, fresh, 4096 bytes, against miniz_oxide: +1.0%
- Apple M1, flate2's benchmark: compress, reset, 4096 bytes, against miniz_oxide: +1.0%
- Apple M1, flate2's benchmark: compress, fresh, 16384 bytes, against miniz_oxide: +1.2%
- Apple M1, flate2's benchmark: compress, reset, 16384 bytes, against miniz_oxide: +1.2%
- Apple M1, flate2's benchmark: compress, fresh, 65536 bytes, against miniz_oxide: +0.8%
- Apple M1, flate2's benchmark: compress, reset, 65536 bytes, against miniz_oxide: +0.8%

**Slower**

- AMD Ryzen 9 9950X3D: Decompress pieces of 4096 bytes, against sirocco: 0.98 / 0.98
- AMD Ryzen 9 9950X3D: Decompress pieces of 4096 bytes, against zflate: 0.92 / 0.91
- AMD Ryzen 9 9950X3D: Decompress pieces of 4096 bytes, against libdeflate (C): 1.00 / 0.99
- AMD Ryzen 9 9950X3D: Compress Silesia, level 1, against fdeflate: 0.41 / 0.43
- AMD Ryzen 9 9950X3D, flate2's benchmark: decompress, fresh, 4096 bytes, against sirocco: 0.98
- AMD Ryzen 9 9950X3D, flate2's benchmark: decompress, reset, 4096 bytes, against sirocco: 0.98
- Apple M1: Decompress pieces of 4096 bytes, against sirocco: 1.00 / 0.99
- Apple M1: Decompress pieces of 1024 bytes, against libdeflate (C): 0.99 / 0.98
- Apple M1: Decompress pieces of 4096 bytes, against libdeflate (C): 0.98 / 0.98
- Apple M1: Compress Silesia, level 1, against fdeflate: 0.40 / 0.41
