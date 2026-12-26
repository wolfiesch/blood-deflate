# ferroflate as a flate2 backend: measurements

Up to version 0.2.0, ferroflate was called `blood-deflate`. Version 0.2.1 only changes the name.

See [the 0.2.2 measurements](EVIDENCE-0.2.2.md) for all twelve engines and [Changes in 0.2.2](#changes-in-022) for the compressor changes.

Measured with version 0.1.0, unless a section says otherwise. [EVIDENCE-0.1.1.md](EVIDENCE-0.1.1.md) and [EVIDENCE-0.1.2.md](EVIDENCE-0.1.2.md) have the same tables for versions 0.1.1 and 0.1.2. [Changes in 0.1.1](#changes-in-011), [Changes in 0.1.2](#changes-in-012) and [Changes in 0.2.0](#changes-in-020) sum up what is different.

This compares ferroflate with the engines flate2 offers today, and with fdeflate and libdeflate. It covers what was asked for in the discussion of flate2's default backend: compression and decompression on varied inputs, geometric mean and total time, output size, a harness anyone can run, and safety.

## Reproduce it

```
python3 bench/bench.py
```

The script downloads 120 public files, checks their SHA-256, builds every engine and times them in rotating order. The [benchmark guide](bench/README.md) describes how each type of output is checked. Every number in "Real files and Silesia" comes from the script.

The tables come from these runs:

- AMD Ryzen 9 9950X3D: commit `c3354e455`, rustc 1.100.0, 10 rounds, timed processes pinned to CPU 11.
- Apple M1: commit `c3354e455`, rustc 1.100.0, 8 rounds.

These machines also do other work. A process counts only if it started at a 1-minute load average of 4 or less. Others were discarded and repeated, whatever their timings.

## Real files and Silesia

Each cell is the speed of ferroflate relative to that engine, as geometric mean over the files / total time. Above 1.00, ferroflate is faster. For compression, the percentage is the size of its output against that engine's; minus means smaller.

Each piece gets a new compressor or decompressor. All engines except fdeflate and libdeflate run through flate2.

fdeflate compresses at a single fast level, so it appears only at level 1. fdeflate and libdeflate have no flate2 backend. libdeflate needs the whole input and output in memory, so it cannot serve flate2's streaming interface.

### AMD Ryzen 9 9950X3D, 10 rounds

**Real files, decompression**

| Task | ferroflate MB/s | miniz_oxide | zlib-rs | sirocco | zlib-ng (C) |
|---|---|---|---|---|---|
| Unpack .crate files | 2639 | 3.30 / 2.59 | 1.88 / 1.56 | 1.39 / 1.25 | 1.85 / 1.52 |
| Unpack .crate files, 8 KiB reads | 3100 | 3.51 / 2.87 | 2.64 / 2.11 | 1.42 / 1.31 | 2.67 / 2.21 |
| Unzip wheels and Office files | 1664 | 2.18 / 2.10 | 1.29 / 1.30 | 1.00 / 1.00 | 1.30 / 1.30 |
| Decompress PNG data | 3117 | 2.47 / 2.69 | 1.70 / 1.93 | 1.28 / 1.39 | 1.57 / 1.80 |

**Real files, compression**

| Task | Level | ferroflate MB/s | miniz_oxide | zlib-rs | sirocco | zlib-ng (C) |
|---|---|---|---|---|---|---|
| Make .crate files | 1 | 1009 | 2.15 / 2.08, -15.1% | 1.20 / 1.18, -19.8% | 1.51 / 1.50, +0.3% | 1.34 / 1.36, -19.8% |
| Make .crate files | 6 | 403 | 4.30 / 4.72, +0.3% | 2.07 / 2.07, -0.8% | 1.47 / 1.39, -0.4% | 2.08 / 2.08, -0.8% |
| Make .crate files | 9 | 198 | 3.92 / 4.32, -3.8% | 2.33 / 2.16, -3.8% | 1.05 / 0.95, -3.6% | 2.66 / 2.43, -3.8% |
| Make ZIP files | 1 | 767 | 1.84 / 1.95, -8.5% | 1.16 / 1.46, -16.2% | 1.42 / 1.43, +0.3% | 1.19 / 1.54, -16.2% |
| Make ZIP files | 6 | 310 | 2.92 / 3.15, +0.1% | 1.76 / 1.88, -0.3% | 1.30 / 1.36, -0.0% | 1.76 / 1.87, -0.3% |
| Make ZIP files | 9 | 186 | 2.63 / 2.98, -1.9% | 1.78 / 1.97, -2.0% | 0.95 / 1.00, -1.7% | 2.01 / 2.21, -2.0% |
| Write PNG files | 1 | 994 | 1.64 / 1.73, -8.8% | 1.22 / 1.35, -27.7% | 1.38 / 1.43, -1.8% | 1.25 / 1.36, -27.7% |
| Write PNG files | 6 | 467 | 4.55 / 5.91, +0.0% | 1.78 / 2.08, -0.1% | 1.31 / 1.50, -0.4% | 1.72 / 2.01, -0.1% |
| Write PNG files | 9 | 309 | 6.95 / 8.02, -2.4% | 6.63 / 7.18, -1.1% | 1.11 / 1.30, -2.7% | 7.22 / 7.77, -1.1% |

**Silesia, whole and in pieces, decompression**

| Task | ferroflate MB/s | miniz_oxide | zlib-rs | sirocco | zlib-ng (C) | fdeflate | libdeflate (C) |
|---|---|---|---|---|---|---|---|
| Decompress Silesia | 2370 | 3.08 / 3.04 | 1.81 / 1.79 | 1.52 / 1.51 | 1.89 / 1.86 | 2.06 / 2.02 | 1.40 / 1.43 |
| Decompress pieces of 256 bytes | 181 | 2.04 / 2.01 | 1.34 / 1.41 | 0.75 / 0.78 | 1.08 / 1.26 | 1.48 / 1.64 | 0.74 / 0.79 |
| Decompress pieces of 1024 bytes | 378 | 1.91 / 1.89 | 1.35 / 1.36 | 0.88 / 0.88 | 1.22 / 1.22 | 1.39 / 1.36 | 0.89 / 0.89 |
| Decompress pieces of 4096 bytes | 701 | 1.89 / 1.87 | 1.27 / 1.27 | 0.94 / 0.94 | 1.23 / 1.23 | 1.29 / 1.28 | 0.97 / 0.97 |
| Decompress pieces of 65536 bytes | 2109 | 2.95 / 2.92 | 1.77 / 1.74 | 1.46 / 1.45 | 1.83 / 1.80 | 1.96 / 1.93 | 1.33 / 1.36 |

**Silesia, whole and in pieces, compression**

| Task | Level | ferroflate MB/s | miniz_oxide | zlib-rs | sirocco | zlib-ng (C) | fdeflate | libdeflate (C) |
|---|---|---|---|---|---|---|---|---|
| Compress Silesia | 1 | 678 | 2.23 / 2.25, -13.7% | 1.54 / 1.52, -19.7% | 1.47 / 1.46, -1.9% | 1.57 / 1.55, -19.7% | 0.41 / 0.42, -71.6% | 1.88 / 1.84, +2.9% |
| Compress Silesia | 6 | 297 | 6.12 / 6.22, +0.7% | 2.46 / 2.42, -0.5% | 1.65 / 1.62, -0.4% | 2.40 / 2.38, -0.5% |  | 1.63 / 1.60, +1.6% |
| Compress Silesia | 9 | 167 | 5.56 / 6.13, -3.3% | 2.91 / 3.12, -3.0% | 1.25 / 1.22, -3.9% | 3.29 / 3.48, -3.0% |  | 1.72 / 1.86, -1.8% |
| Compress pieces of 256 bytes | 6 | 66 | 1.61 / 1.61, -2.3% | 1.97 / 1.98, -1.1% | 1.25 / 1.24, -1.0% | 1.81 / 1.85, -1.1% |  | 1.51 / 1.49, -0.1% |
| Compress pieces of 1024 bytes | 6 | 102 | 1.28 / 1.26, +0.0% | 1.40 / 1.40, -1.5% | 0.91 / 0.90, -1.3% | 1.49 / 1.54, -1.5% |  | 0.96 / 0.95, +0.1% |
| Compress pieces of 4096 bytes | 6 | 195 | 2.01 / 2.01, +1.0% | 1.52 / 1.52, -1.3% | 1.12 / 1.13, -0.9% | 1.64 / 1.66, -1.3% |  | 1.19 / 1.19, +1.3% |
| Compress pieces of 65536 bytes | 6 | 280 | 4.56 / 4.59, +0.5% | 2.11 / 2.10, -1.0% | 1.50 / 1.49, -0.6% | 2.09 / 2.08, -1.0% |  | 1.49 / 1.48, +1.3% |

### Apple M1, 8 rounds

**Real files, decompression**

| Task | ferroflate MB/s | miniz_oxide | zlib-rs | sirocco | zlib-ng (C) |
|---|---|---|---|---|---|
| Unpack .crate files | 2203 | 3.88 / 3.59 | 2.08 / 1.91 | 1.29 / 1.23 | 2.39 / 2.17 |
| Unpack .crate files, 8 KiB reads | 2139 | 3.92 / 3.51 | 2.63 / 2.45 | 1.30 / 1.22 | 2.98 / 2.70 |
| Unzip wheels and Office files | 1101 | 2.54 / 2.47 | 1.42 / 1.42 | 1.01 / 1.00 | 1.59 / 1.61 |
| Decompress PNG data | 1995 | 2.45 / 2.63 | 1.82 / 2.05 | 1.17 / 1.26 | 2.63 / 2.66 |

**Real files, compression**

| Task | Level | ferroflate MB/s | miniz_oxide | zlib-rs | sirocco | zlib-ng (C) |
|---|---|---|---|---|---|---|
| Make .crate files | 1 | 653 | 1.93 / 1.88, -15.1% | 1.30 / 1.34, -19.8% | 1.37 / 1.35, +0.3% | 1.37 / 1.41, -19.8% |
| Make .crate files | 6 | 279 | 3.48 / 3.80, +0.3% | 1.94 / 1.96, -0.8% | 1.24 / 1.21, -0.4% | 1.68 / 1.71, -0.8% |
| Make .crate files | 9 | 136 | 3.38 / 3.56, -3.8% | 2.16 / 1.97, -3.8% | 0.94 / 0.87, -3.6% | 2.19 / 1.99, -3.8% |
| Make ZIP files | 1 | 499 | 1.79 / 1.91, -8.5% | 1.26 / 1.56, -16.2% | 1.39 / 1.40, +0.3% | 1.22 / 1.55, -16.2% |
| Make ZIP files | 6 | 209 | 2.53 / 2.74, +0.1% | 1.68 / 1.81, -0.3% | 1.16 / 1.19, -0.0% | 1.45 / 1.60, -0.3% |
| Make ZIP files | 9 | 125 | 2.35 / 2.65, -1.9% | 1.63 / 1.80, -2.0% | 0.88 / 0.90, -1.7% | 1.62 / 1.81, -2.0% |
| Write PNG files | 1 | 626 | 1.56 / 1.66, -8.8% | 1.29 / 1.41, -27.7% | 1.34 / 1.39, -1.8% | 1.56 / 1.64, -27.7% |
| Write PNG files | 6 | 308 | 3.68 / 4.49, +0.0% | 1.74 / 1.97, -0.1% | 1.17 / 1.30, -0.4% | 1.65 / 1.81, -0.1% |
| Write PNG files | 9 | 208 | 6.16 / 6.78, -2.4% | 6.21 / 6.63, -1.1% | 1.04 / 1.17, -2.7% | 6.44 / 6.90, -1.1% |

**Silesia, whole and in pieces, decompression**

| Task | ferroflate MB/s | miniz_oxide | zlib-rs | sirocco | zlib-ng (C) | fdeflate | libdeflate (C) |
|---|---|---|---|---|---|---|---|
| Decompress Silesia | 1525 | 3.37 / 3.30 | 2.03 / 1.99 | 1.35 / 1.33 | 2.81 / 2.72 | 1.81 / 1.77 | 1.15 / 1.17 |
| Decompress pieces of 256 bytes | 114 | 2.20 / 2.20 | 1.22 / 1.29 | 0.79 / 0.81 | 1.08 / 1.23 | 1.67 / 1.81 | 0.73 / 0.75 |
| Decompress pieces of 1024 bytes | 256 | 2.10 / 2.06 | 1.34 / 1.35 | 0.93 / 0.92 | 1.40 / 1.40 | 1.56 / 1.53 | 0.86 / 0.86 |
| Decompress pieces of 4096 bytes | 494 | 2.10 / 2.05 | 1.40 / 1.41 | 0.96 / 0.96 | 1.63 / 1.62 | 1.39 / 1.36 | 0.94 / 0.95 |
| Decompress pieces of 65536 bytes | 1356 | 3.18 / 3.15 | 1.95 / 1.92 | 1.30 / 1.29 | 2.62 / 2.57 | 1.74 / 1.71 | 1.12 / 1.14 |

**Silesia, whole and in pieces, compression**

| Task | Level | ferroflate MB/s | miniz_oxide | zlib-rs | sirocco | zlib-ng (C) | fdeflate | libdeflate (C) |
|---|---|---|---|---|---|---|---|---|
| Compress Silesia | 1 | 490 | 2.11 / 2.13, -13.7% | 1.69 / 1.67, -19.7% | 1.45 / 1.44, -1.9% | 1.92 / 1.89, -19.7% | 0.40 / 0.41, -71.6% | 1.77 / 1.75, +2.9% |
| Compress Silesia | 6 | 206 | 4.69 / 4.83, +0.7% | 2.30 / 2.27, -0.5% | 1.41 / 1.39, -0.4% | 2.07 / 2.04, -0.5% |  | 1.53 / 1.51, +1.6% |
| Compress Silesia | 9 | 118 | 4.33 / 5.03, -3.3% | 2.63 / 2.86, -3.0% | 1.12 / 1.10, -3.9% | 2.74 / 2.96, -3.0% |  | 1.75 / 2.00, -1.8% |
| Compress pieces of 256 bytes | 6 | 46 | 6.54 / 8.27, -2.3% | 2.27 / 2.27, -1.1% | 1.19 / 1.19, -1.0% | 1.78 / 1.82, -1.1% |  | 1.90 / 1.88, -0.1% |
| Compress pieces of 1024 bytes | 6 | 71 | 3.43 / 3.86, +0.0% | 1.54 / 1.54, -1.5% | 0.86 / 0.85, -1.3% | 1.41 / 1.45, -1.5% |  | 1.07 / 1.06, +0.1% |
| Compress pieces of 4096 bytes | 6 | 64 | 1.81 / 1.53, +1.0% | 0.92 / 0.77, -1.3% | 0.59 / 0.49, -0.9% | 0.85 / 0.72, -1.3% |  | 0.66 / 0.54, +1.3% |
| Compress pieces of 65536 bytes | 6 | 180 | 3.33 / 3.51, +0.5% | 1.80 / 1.85, -1.0% | 1.16 / 1.19, -0.6% | 1.61 / 1.66, -1.0% |  | 1.25 / 1.28, +1.3% |

## flate2's own benchmark

`benches/backends.rs`, unmodified, on Silesia. Each number is the median of five runs. Output sizes are in parentheses, summed over all files or all small streams of that size.

**AMD Ryzen 9 9950X3D, whole files, MB/s (higher is better)**

| Case | miniz_oxide | zlib-rs | sirocco | ferroflate |
|---|---|---|---|---|
| compress level 1, Compress | 308 (87.6 MB) | 469 (94.1 MB) | 471 (77.1 MB) | 712 (75.6 MB) |
| compress level 6, Compress | 48 (68.1 MB) | 122 (68.9 MB) | 182 (68.9 MB) | 300 (68.6 MB) |
| compress level 9, Compress | 27 (67.8 MB) | 54 (67.6 MB) | 135 (68.2 MB) | 170 (65.5 MB) |
| compress level 6, write::DeflateEncoder, 64 KiB | 48 (68.1 MB) | 122 (68.9 MB) | 183 (68.9 MB) | 295 (68.6 MB) |
| decompress, one decompress_vec | 784 | 1378 | 1536 | 2315 |
| decompress, read::DeflateDecoder, 64 KiB | 726 | 1209 | 1566 | 2375 |

**AMD Ryzen 9 9950X3D, small streams, ns per stream (lower is better)**

| Case | Bytes | miniz_oxide | zlib-rs | sirocco | ferroflate |
|---|---|---|---|---|---|
| compress, fresh | 64 | 3719 (15947 KB) | 4130 (14638 KB) | 2645 (14630 KB) | 1391 (14329 KB) |
| compress, reset | 64 | 3130 (15947 KB) | 3183 (14638 KB) | 1530 (14630 KB) | 1361 (14329 KB) |
| decompress, fresh | 64 | 1261 | 572 | 337 | 544 |
| decompress, reset | 64 | 758 | 379 | 231 | 263 |
| compress, fresh | 256 | 6020 (11639 KB) | 7304 (11487 KB) | 4528 (11474 KB) | 3795 (11351 KB) |
| compress, reset | 256 | 5474 (11639 KB) | 6187 (11487 KB) | 3365 (11474 KB) | 3738 (11351 KB) |
| decompress, fresh | 256 | 2762 | 1940 | 1094 | 1386 |
| decompress, reset | 256 | 2254 | 1734 | 985 | 1092 |
| compress, fresh | 1024 | 12512 (9233 KB) | 13911 (9383 KB) | 8954 (9359 KB) | 9882 (9236 KB) |
| compress, reset | 1024 | 11832 (9233 KB) | 12606 (9383 KB) | 7566 (9359 KB) | 9835 (9236 KB) |
| decompress, fresh | 1024 | 5057 | 3603 | 2360 | 2671 |
| decompress, reset | 1024 | 4533 | 3381 | 2248 | 2368 |
| compress, fresh | 4096 | 41979 (7892 KB) | 31826 (8073 KB) | 23463 (8039 KB) | 20870 (7972 KB) |
| compress, reset | 4096 | 41173 (7892 KB) | 30520 (8073 KB) | 22038 (8039 KB) | 20208 (7972 KB) |
| decompress, fresh | 4096 | 10760 | 7277 | 5478 | 5743 |
| decompress, reset | 4096 | 10270 | 7065 | 5351 | 5430 |
| compress, fresh | 16384 | 197716 (7023 KB) | 108647 (7184 KB) | 89793 (7163 KB) | 68497 (7105 KB) |
| compress, reset | 16384 | 196731 (7023 KB) | 107685 (7184 KB) | 88308 (7163 KB) | 67651 (7105 KB) |
| decompress, fresh | 16384 | 29981 | 19153 | 15508 | 13902 |
| decompress, reset | 16384 | 29463 | 18895 | 15378 | 13587 |
| compress, fresh | 65536 | 1181358 (6409 KB) | 540718 (6522 KB) | 379923 (6517 KB) | 246134 (6461 KB) |
| compress, reset | 65536 | 1180560 (6409 KB) | 539739 (6522 KB) | 376437 (6517 KB) | 243304 (6461 KB) |
| decompress, fresh | 65536 | 97433 | 59016 | 49937 | 32379 |
| decompress, reset | 65536 | 96936 | 58775 | 49782 | 32076 |

**Apple M1, whole files, MB/s (higher is better)**

| Case | miniz_oxide | zlib-rs | sirocco | ferroflate |
|---|---|---|---|---|
| compress level 1, Compress | 230 (87.6 MB) | 296 (94.1 MB) | 342 (77.1 MB) | 501 (75.6 MB) |
| compress level 6, Compress | 42 (68.1 MB) | 91 (68.9 MB) | 149 (68.9 MB) | 207 (68.6 MB) |
| compress level 9, Compress | 23 (67.8 MB) | 41 (67.6 MB) | 107 (68.2 MB) | 119 (65.5 MB) |
| compress level 6, write::DeflateEncoder, 64 KiB | 42 (68.1 MB) | 90 (68.9 MB) | 147 (68.9 MB) | 204 (68.6 MB) |
| decompress, one decompress_vec | 460 | 783 | 1146 | 1561 |
| decompress, read::DeflateDecoder, 64 KiB | 424 | 718 | 1130 | 1489 |

**Apple M1, small streams, ns per stream (lower is better)**

| Case | Bytes | miniz_oxide | zlib-rs | sirocco | ferroflate |
|---|---|---|---|---|---|
| compress, fresh | 64 | 9170 (15947 KB) | 9884 (14638 KB) | 5202 (14630 KB) | 2174 (14329 KB) |
| compress, reset | 64 | 6752 (15947 KB) | 6112 (14638 KB) | 2237 (14630 KB) | 2141 (14329 KB) |
| decompress, fresh | 64 | 2688 | 1127 | 730 | 1369 |
| decompress, reset | 64 | 1617 | 533 | 342 | 377 |
| compress, fresh | 256 | 11367 (11639 KB) | 13846 (11487 KB) | 7379 (11474 KB) | 5540 (11351 KB) |
| compress, reset | 256 | 9465 (11639 KB) | 10084 (11487 KB) | 4502 (11474 KB) | 5480 (11351 KB) |
| decompress, fresh | 256 | 5191 | 2979 | 1849 | 2522 |
| decompress, reset | 256 | 4124 | 2466 | 1487 | 1575 |
| compress, fresh | 1024 | 19830 (9233 KB) | 22367 (9383 KB) | 12706 (9359 KB) | 14263 (9236 KB) |
| compress, reset | 1024 | 18228 (9233 KB) | 19475 (9383 KB) | 10060 (9359 KB) | 14179 (9236 KB) |
| decompress, fresh | 1024 | 8516 | 5471 | 3699 | 4187 |
| decompress, reset | 1024 | 7505 | 5009 | 3323 | 3339 |
| compress, fresh | 4096 | 66199 (7892 KB) | 48907 (8073 KB) | 31642 (8039 KB) | 29722 (7972 KB) |
| compress, reset | 4096 | 59499 (7892 KB) | 46047 (8073 KB) | 28904 (8039 KB) | 28427 (7972 KB) |
| decompress, fresh | 4096 | 17032 | 11638 | 7900 | 8260 |
| decompress, reset | 4096 | 16181 | 11234 | 7533 | 7549 |
| compress, fresh | 16384 | 301965 (7023 KB) | 159344 (7184 KB) | 111838 (7163 KB) | 102654 (7105 KB) |
| compress, reset | 16384 | 275110 (7023 KB) | 157091 (7184 KB) | 108965 (7163 KB) | 90328 (7105 KB) |
| decompress, fresh | 16384 | 48187 | 32114 | 21774 | 20546 |
| decompress, reset | 16384 | 47414 | 31727 | 21410 | 19924 |
| compress, fresh | 65536 | 1612173 (6409 KB) | 737217 (6522 KB) | 469674 (6517 KB) | 382261 (6461 KB) |
| compress, reset | 65536 | 1591066 (6409 KB) | 734230 (6522 KB) | 461427 (6517 KB) | 348589 (6461 KB) |
| decompress, fresh | 65536 | 163275 | 103002 | 69544 | 51907 |
| decompress, reset | 65536 | 161509 | 102669 | 69135 | 51044 |

## Where ferroflate loses

Every case above in which it is slower by either measure, or writes more bytes. Generated from the same data.

**Larger output**

- AMD Ryzen 9 9950X3D: Make .crate files, level 1, against sirocco: +0.3%
- AMD Ryzen 9 9950X3D: Make .crate files, level 6, against miniz_oxide: +0.3%
- AMD Ryzen 9 9950X3D: Make ZIP files, level 1, against sirocco: +0.3%
- AMD Ryzen 9 9950X3D: Make ZIP files, level 6, against miniz_oxide: +0.1%
- AMD Ryzen 9 9950X3D: Compress Silesia, level 1, against libdeflate (C): +2.9%
- AMD Ryzen 9 9950X3D: Compress Silesia, level 6, against miniz_oxide: +0.7%
- AMD Ryzen 9 9950X3D: Compress Silesia, level 6, against libdeflate (C): +1.6%
- AMD Ryzen 9 9950X3D: Compress pieces of 1024 bytes, level 6, against libdeflate (C): +0.1%
- AMD Ryzen 9 9950X3D: Compress pieces of 4096 bytes, level 6, against miniz_oxide: +1.0%
- AMD Ryzen 9 9950X3D: Compress pieces of 4096 bytes, level 6, against libdeflate (C): +1.3%
- AMD Ryzen 9 9950X3D: Compress pieces of 65536 bytes, level 6, against miniz_oxide: +0.5%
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
- Apple M1: Compress Silesia, level 1, against libdeflate (C): +2.9%
- Apple M1: Compress Silesia, level 6, against miniz_oxide: +0.7%
- Apple M1: Compress Silesia, level 6, against libdeflate (C): +1.6%
- Apple M1: Compress pieces of 1024 bytes, level 6, against libdeflate (C): +0.1%
- Apple M1: Compress pieces of 4096 bytes, level 6, against miniz_oxide: +1.0%
- Apple M1: Compress pieces of 4096 bytes, level 6, against libdeflate (C): +1.3%
- Apple M1: Compress pieces of 65536 bytes, level 6, against miniz_oxide: +0.5%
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

- AMD Ryzen 9 9950X3D: Make .crate files, level 9, against sirocco: 1.05 / 0.95
- AMD Ryzen 9 9950X3D: Make ZIP files, level 9, against sirocco: 0.95 / 1.00
- AMD Ryzen 9 9950X3D: Decompress pieces of 256 bytes, against sirocco: 0.75 / 0.78
- AMD Ryzen 9 9950X3D: Decompress pieces of 256 bytes, against libdeflate (C): 0.74 / 0.79
- AMD Ryzen 9 9950X3D: Decompress pieces of 1024 bytes, against sirocco: 0.88 / 0.88
- AMD Ryzen 9 9950X3D: Decompress pieces of 1024 bytes, against libdeflate (C): 0.89 / 0.89
- AMD Ryzen 9 9950X3D: Decompress pieces of 4096 bytes, against sirocco: 0.94 / 0.94
- AMD Ryzen 9 9950X3D: Decompress pieces of 4096 bytes, against libdeflate (C): 0.97 / 0.97
- AMD Ryzen 9 9950X3D: Compress Silesia, level 1, against fdeflate: 0.41 / 0.42
- AMD Ryzen 9 9950X3D: Compress pieces of 1024 bytes, level 6, against sirocco: 0.91 / 0.90
- AMD Ryzen 9 9950X3D: Compress pieces of 1024 bytes, level 6, against libdeflate (C): 0.96 / 0.95
- AMD Ryzen 9 9950X3D, flate2's benchmark: decompress, fresh, 64 bytes, against sirocco: 0.62
- AMD Ryzen 9 9950X3D, flate2's benchmark: decompress, reset, 64 bytes, against sirocco: 0.88
- AMD Ryzen 9 9950X3D, flate2's benchmark: compress, reset, 256 bytes, against sirocco: 0.90
- AMD Ryzen 9 9950X3D, flate2's benchmark: decompress, fresh, 256 bytes, against sirocco: 0.79
- AMD Ryzen 9 9950X3D, flate2's benchmark: decompress, reset, 256 bytes, against sirocco: 0.90
- AMD Ryzen 9 9950X3D, flate2's benchmark: compress, fresh, 1024 bytes, against sirocco: 0.91
- AMD Ryzen 9 9950X3D, flate2's benchmark: compress, reset, 1024 bytes, against sirocco: 0.77
- AMD Ryzen 9 9950X3D, flate2's benchmark: decompress, fresh, 1024 bytes, against sirocco: 0.88
- AMD Ryzen 9 9950X3D, flate2's benchmark: decompress, reset, 1024 bytes, against sirocco: 0.95
- AMD Ryzen 9 9950X3D, flate2's benchmark: decompress, fresh, 4096 bytes, against sirocco: 0.95
- AMD Ryzen 9 9950X3D, flate2's benchmark: decompress, reset, 4096 bytes, against sirocco: 0.99
- Apple M1: Make .crate files, level 9, against sirocco: 0.94 / 0.87
- Apple M1: Make ZIP files, level 9, against sirocco: 0.88 / 0.90
- Apple M1: Decompress pieces of 256 bytes, against sirocco: 0.79 / 0.81
- Apple M1: Decompress pieces of 256 bytes, against libdeflate (C): 0.73 / 0.75
- Apple M1: Decompress pieces of 1024 bytes, against sirocco: 0.93 / 0.92
- Apple M1: Decompress pieces of 1024 bytes, against libdeflate (C): 0.86 / 0.86
- Apple M1: Decompress pieces of 4096 bytes, against sirocco: 0.96 / 0.96
- Apple M1: Decompress pieces of 4096 bytes, against libdeflate (C): 0.94 / 0.95
- Apple M1: Compress Silesia, level 1, against fdeflate: 0.40 / 0.41
- Apple M1: Compress pieces of 1024 bytes, level 6, against sirocco: 0.86 / 0.85
- Apple M1: Compress pieces of 4096 bytes, level 6, against zlib-rs: 0.92 / 0.77
- Apple M1: Compress pieces of 4096 bytes, level 6, against sirocco: 0.59 / 0.49
- Apple M1: Compress pieces of 4096 bytes, level 6, against zlib-ng (C): 0.85 / 0.72
- Apple M1: Compress pieces of 4096 bytes, level 6, against libdeflate (C): 0.66 / 0.54
- Apple M1, flate2's benchmark: decompress, fresh, 64 bytes, against zlib-rs: 0.82
- Apple M1, flate2's benchmark: decompress, fresh, 64 bytes, against sirocco: 0.53
- Apple M1, flate2's benchmark: decompress, reset, 64 bytes, against sirocco: 0.91
- Apple M1, flate2's benchmark: compress, reset, 256 bytes, against sirocco: 0.82
- Apple M1, flate2's benchmark: decompress, fresh, 256 bytes, against sirocco: 0.73
- Apple M1, flate2's benchmark: decompress, reset, 256 bytes, against sirocco: 0.94
- Apple M1, flate2's benchmark: compress, fresh, 1024 bytes, against sirocco: 0.89
- Apple M1, flate2's benchmark: compress, reset, 1024 bytes, against sirocco: 0.71
- Apple M1, flate2's benchmark: decompress, fresh, 1024 bytes, against sirocco: 0.88
- Apple M1, flate2's benchmark: decompress, fresh, 4096 bytes, against sirocco: 0.96

## Changes in 0.1.1

Everything above was measured with 0.1.0. Version 0.1.1 is faster at compressing and decompressing small inputs. The compressed output does not change. [EVIDENCE-0.1.1.md](EVIDENCE-0.1.1.md) repeats all measurements with it.

This is the compression speed at level 6 relative to sirocco, for pieces of the Silesia files. In parentheses: the file with the lowest value. "New" means a new compressor for each piece, "reused" means one compressor with `reset`. Above 1.00, ferroflate is faster.

| Input | Ryzen, new | Ryzen, reused | M1, new | M1, reused |
|---|---:|---:|---:|---:|
| 256 bytes | 1.39 (1.21) | 0.99 (0.82) | 1.55 (1.36) | 0.94 (0.79) |
| 1024 bytes | 1.04 (0.96) | 0.87 (0.79) | 1.10 (0.99) | 0.83 (0.74) |
| 2048 bytes | 1.17 (0.87) | 1.06 (0.80) | 1.18 (0.94) | 1.00 (0.77) |
| 4096 bytes | 1.14 (0.78) | 1.08 (0.73) | 1.12 (0.82) | 1.02 (0.75) |

- **1 KiB with a reused compressor** is still slower than sirocco.
- **4 KiB on an Apple M1.** In 0.1.0, a new compressor for each input could take up to five times as long as usual there, because each one allocated buffers larger than 32 KiB. In 0.1.1, inputs of this size use smaller buffers.

- **Decompressing small inputs.** A new decompressor now allocates the tables for dynamic Huffman codes only when a stream uses them. In flate2's benchmark, this is the speed relative to sirocco with a new decompressor for each input:

| Input | Ryzen, 0.1.0 | Ryzen, 0.1.1 | M1, 0.1.0 | M1, 0.1.1 |
|---|---:|---:|---:|---:|
| 64 bytes | 0.62 | 1.24 | 0.53 | 1.42 |
| 256 bytes | 0.79 | 1.07 | 0.73 | 1.09 |
| 1024 bytes | 0.88 | 1.02 | 0.88 | 1.04 |
| 4096 bytes | 0.95 | 0.97 | 0.96 | 1.00 |
| 16384 bytes | 1.12 | 1.10 | 1.06 | 1.06 |
| 65536 bytes | 1.54 | 1.54 | 1.34 | 1.34 |

## Changes in 0.1.2

Version 0.1.2 decompresses whole files faster: the Silesia files take 9% less time on the Ryzen and 8% less on the M1. Very short streams with fixed codes are faster too. Short streams with dynamic codes take about as long as before. Compression changes only at level 9, which is faster and writes slightly larger output: 0.29% more for `silesia.tar` in blocks of 512 KiB. The other levels write the same bytes as before. [EVIDENCE-0.1.2.md](EVIDENCE-0.1.2.md) repeats all measurements with it.

This is the decompression time of 0.1.2 divided by that of 0.1.1, so below 1.00 means 0.1.2 is faster. Ranges for short streams cover streams from libdeflate and flate2, with new and reused decoders. "Repeated" means the same 20 streams over and over, which lets the processor learn them; the other rows decode many different streams once. The test for short streams favours whichever version runs second, so their numbers are divided by the result of comparing 0.1.1 with itself in the same way. The 256-byte rows for fixed codes and stored blocks use pieces of the Silesia file `sao`. The Ryzen numbers are medians over builds that place the code differently in memory: ten builds for each row.

| Input | Ryzen 9 9950X3D | Apple M1 |
|---|---:|---:|
| 30 bytes, fixed codes | 0.93 to 0.94 | 0.83 |
| 30 bytes, fixed codes, repeated | 0.95 | 0.79 |
| 100 bytes, fixed codes | 0.96 | 0.96 |
| 100 bytes, fixed codes, repeated | 0.97 | 0.94 |
| 100 bytes, dynamic codes | 0.99 to 1.00 | 0.99 to 1.00 |
| 100 bytes, dynamic codes, repeated | 1.00 | 0.97 |
| 256 bytes, fixed codes | 0.98 to 0.99 | 0.98 to 0.99 |
| 256 bytes, fixed codes, repeated | 0.99 | 0.97 |
| 256 bytes, stored blocks | 0.98 to 1.02 | 1.05 to 1.09 |
| 256 bytes, stored blocks, repeated | 1.00 | 1.04 to 1.05 |
| 300 bytes, fixed codes | 0.98 to 0.99 | 0.99 |
| 300 bytes, fixed codes, repeated | 0.98 | 0.97 |
| 300 bytes, dynamic codes | 0.99 to 1.00 | 1.00 |
| 300 bytes, dynamic codes, repeated | 1.01 | 0.98 to 0.99 |
| 1000 bytes, dynamic codes | 1.00 | 1.00 |
| 1000 bytes, dynamic codes, repeated | 1.00 | 0.99 to 1.00 |
| 4000 bytes, dynamic codes | 1.00 | 1.00 |
| 4000 bytes, dynamic codes, repeated | 1.00 | 1.00 |
| Silesia files, 256 bytes, average | 0.98 | 0.99 |
| Silesia files, 1 KiB, average | 0.99 | 0.99 |
| Silesia files, 16 KiB, average | 0.98 to 0.99 | 0.98 |
| Silesia files, 64 KiB, average | 0.93 to 0.94 | 0.93 to 0.94 |
| Silesia files, 256 KiB, average | 0.91 | 0.92 |
| Silesia files, whole, average | 0.91 | 0.92 |
| Silesia files, whole, each file | 0.84 to 0.94 | 0.86 to 0.95 |

- **Level 9.** Over the 60 PNG and .crate files, compression runs at 1.10 times the speed of 0.1.1 on the M1 and 1.07 times on the Ryzen, on average. The 24 ZIP files are left out, because their benchmark uses a newer version of the `zip` crate than for 0.1.1. Over all 84 files, the output is 0.30% larger in total, and at most 2.42% larger for a single file.
- **Slower on the M1: 256-byte inputs that barely compress.** Pieces of the Silesia file `sao` that are stored without compression take 4 to 9% longer in a test of the decoder alone, about 1 to 2 ns per piece. The full benchmark does not show it.
- **Slower on the Ryzen in the full benchmark: 256 bytes to 1 KiB.** Decompressing pieces of 256 and 1024 bytes takes 2.3% longer than with 0.1.1, on average over the 12 Silesia files. In the test of the decoder alone, averaged over ten placements of the code in memory, it takes 2.2% less time at 256 bytes and 0.9% less at 1 KiB.
- **Not fixed: inputs of about 64 KiB with a new compressor for each, on the M1.** At level 6, compressing them takes up to 1.5 times as long in some processes as with a reused compressor, because macOS spends extra time on the memory of each new compressor. Reusing one compressor avoided this in every run of our test. Version 0.1.1 has it too: of 20 starts, 14 were slow for `nci` and 18 for `mr`, against 12 and 17 with 0.1.2. A start counts as slow if it takes more than 1.15 times as long as with the reused compressor.
- **Small pieces.** In streams that alternate 64 KiB of fixed blocks with 16 KiB of dynamic ones, fed in pieces of 512 to 4096 bytes, `dickens` takes 13 to 14% less time on the Ryzen, and `ooffice` 1 to 3% less. Over all the block mixes measured, pieces of 512 to 16384 bytes take 4.2% less time on average, and none of them takes longer than before.

## Changes in 0.2.0

Version 0.2.0 reads and writes gzip. The code that searches for matches and the DEFLATE decoder are those of 0.1.2.

- **Write gzip** with `gzip`, `Deflater::gzip` or `Encoder::gzip`. The header has no name or time, so the same input and level always give the same file.
- **Read gzip** with `gzip::Decoder`, in pieces of any size. It checks the header, the checksum and the length. It reads one member at a time, so call `reset` before the next one in a file with several.
- **Compress on several threads** with `Deflater::deflate_part`, which compresses one part of an input and can refer to the data before it. [wolf-zip](cli/README.md), a gzip program, is built on it and writes the same file with any number of threads.
- **One more dependency:** `crc32fast`, for the gzip checksum.

### File sizes at the default level

For each of the 120 files in [bench/files.json](bench/files.json), we ran `wolf-zip -6 -c -p8` and `pigz -6 -c -p8` (pigz 2.8), reading from standard input and keeping each program's default block size. We checked that both outputs decompressed to the original bytes.

| Input | Files | wolf-zip bytes | pigz bytes | Smaller with wolf-zip |
|---|---:|---:|---:|---:|
| Silesia | 12 | 66,859,171 | 68,237,777 | 10 |
| Packages | 48 | 10,839,739 | 10,971,950 | 37 |
| PNG | 36 | 11,087,656 | 11,118,118 | 32 |
| ZIP | 24 | 8,324,378 | 8,350,659 | 15 |
| Total | 120 | 97,110,944 | 98,678,504 | 94 |

## Changes in 0.2.2

Level 9 now searches a single chain of matches for independent inputs up to 64 KiB. When earlier data is available, or the input is larger, the compressor can skip the second chain on easy stretches and catch up when it needs both again. This can change the compressed bytes. `Deflater::matching_blood()` keeps the original search.

Short blocks need less setup. The decoder and public API are unchanged from 0.2.1. The [benchmark](bench/README.md) now calls five more Rust engines directly on Silesia. These engines do not take part in the file tests through flate2.

## Safety

| Engine | `unsafe` blocks | `unsafe` functions |
|---|---|---|
| miniz_oxide | 0, forbidden | 0 |
| ferroflate | 0, forbidden | 0 |
| sirocco | 1, only with `std` | 0 |
| zlib-rs | 390 | 116 |

miniz_oxide and ferroflate both take the zlib checksum from simd-adler32, which has 8 `unsafe` blocks and 28 `unsafe` functions.

ferroflate builds with Rust 1.67, the same minimum as flate2.

### Fuzzing

`decode` compares results with C zlib, for whole inputs and for inputs in pieces. Its starting inputs include 130 streams from real files. `stream` compresses in random steps and decompresses again. `bytes` and `shapes` compress arbitrary and structured data, and both libdeflate and miniz_oxide must unpack the result. `reuse`, new in 0.1.1, decodes three streams through one decoder, some with a small zlib window, and each must decode as it would in a new decoder. `gzip`, new in 0.2.0, builds gzip files with random headers and parts, damages some of them, and decodes them whole and in pieces. Both must give the same data and the same verdict as C zlib. A failure is a crash, a hang, running out of memory or a wrong result.

Version 0.1.0:

| Target | Hours | Inputs | Failures |
|---|---|---|---|
| decode | 3.0 | 8,255,760 | 0 |
| stream | 3.0 | 895,654 | 0 |
| bytes | 3.0 | 6,004,056 | 0 |
| shapes | 3.0 | 691,260 | 0 |

Version 0.1.1, on x86-64. Hours are added up over parallel fuzzing processes:

| Target | Hours | Inputs | Failures |
|---|---|---|---|
| decode | 7.0 | 15,064,752 | 0 |
| reuse | 7.0 | 2,393,569 | 0 |
| stream | 4.0 | 1,525,042 | 0 |
| bytes | 4.0 | 11,857,114 | 0 |
| shapes | 4.0 | 815,636 | 0 |

Each target also ran for 35 minutes on an Apple M5, with no failures.

Version 0.1.2, on x86-64, counted the same way. The commit is the one the fuzzing programs were built from:

| Target | Commit | Hours | Inputs | Failures |
|---|---|---|---|---|
| decode | 7231530 | 6.0 | 7,348,265 | 0 |
| reuse | 7231530 | 6.0 | 1,566,760 | 0 |
| stream | 7231530 | 6.0 | 1,672,082 | 0 |
| bytes | 806b671 | 4.2 | 12,336,629 | 0 |
| shapes | 806b671 | 4.1 | 1,319,690 | 0 |
| bytes, level 9 only | 806b671 | 3.7 | 8,379,061 | 0 |
| shapes, level 9 only | 806b671 | 3.5 | 753,205 | 0 |

The library code in 7231530 is that of the release. 806b671 has the same compressor, but an earlier version of the decompressor. On ARM, `decode`, `reuse` and `stream` also ran for 35 minutes each on an Apple M1, built from 7231530. Every target ran for 35 minutes on an Apple M4, built from 5af6622, which has the same compressor and a slightly earlier decompressor. None of these runs failed.

Version 0.2.0, commit `1c1017b` on x86-64. The total counts 32 parallel fuzzing processes running for 15 minutes each:

| Target | Hours | Inputs | Failures |
|---|---|---|---|
| gzip | 8.0 | 10,286,605 | 0 |

Version 0.2.2, built from `80efd64c` before the version bump. The release has the same library source and dependencies. These are libFuzzer executions, not distinct inputs. Both platforms ran without sanitizers.

| Target | x86-64 | Apple silicon | Failures |
|---|---:|---:|---:|
| bytes | 32,412,866 | 6,827,759 | 0 |
| shapes | 2,147,586 | 415,804 | 0 |
| stream | 2,415,356 | 661,693 | 0 |
| decode | 22,307,092 | 5,148,170 | 0 |
| reuse | 2,800,396 | 722,125 | 0 |
| gzip | 10,498,453 | 1,755,084 | 0 |

Separate runs used four test variants. `six` reuses a compressor at level 6 and checks that both independent decoders recover the input. It also compares one-shot output with `d6f0e77`, the parent of `80efd64c`. `same` checks byte equality with that parent across levels, including streaming, flushes and parts. These comparisons isolate the short-block changes, not the change from 0.2.1. The last two variants always select level 9.

| Variant | x86-64 | Apple silicon | Failures |
|---|---:|---:|---:|
| six | 3,016,708 | 871,207 | 0 |
| same | 2,472,429 | 919,011 | 0 |
| bytes, level 9 only | 13,418,014 | 3,221,336 | 0 |
| shapes, level 9 only | 722,888 | 254,103 | 0 |
