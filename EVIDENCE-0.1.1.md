# ferroflate 0.1.1: measurements

This version was published as `blood-deflate`.

The same measurements as for 0.1.0 in [EVIDENCE.md](EVIDENCE.md), repeated with version 0.1.1. That page explains the method and lists the fuzzing.

The tables come from these runs:

- AMD Ryzen 9 9950X3D: commit `e76eede85`, rustc 1.100.0, 10 rounds, timed processes pinned to CPU 11.
- Apple M1: commit `e76eede85`, rustc 1.100.0, 8 rounds.

A process counts only if it started at a 1-minute load average of 4 or less. Others were discarded and repeated, whatever their timings.

The ZIP rows ("Unzip wheels and Office files" and "Make ZIP files") use version 7.4.0 of the `zip` crate, as for 0.1.0. `bench/bench.py` has since moved to 9.0.5, which changes the times of these rows a little, and not equally for every engine.

## Real files and Silesia

Each cell is the speed of ferroflate relative to that engine, as geometric mean over the files / total time. Above 1.00, ferroflate is faster. For compression, the percentage is the size of its output against that engine's; minus means smaller.

Each piece gets a new compressor or decompressor.

### AMD Ryzen 9 9950X3D, 10 rounds

**Real files, decompression**

| Task | ferroflate MB/s | miniz_oxide | zlib-rs | sirocco | zlib-ng (C) |
|---|---|---|---|---|---|
| Unpack .crate files | 2635 | 3.25 / 2.53 | 1.84 / 1.53 | 1.41 / 1.25 | 1.88 / 1.54 |
| Unpack .crate files, 8 KiB reads | 3064 | 3.45 / 2.76 | 2.55 / 2.00 | 1.43 / 1.28 | 2.73 / 2.24 |
| Unzip wheels and Office files | 1738 | 2.26 / 2.15 | 1.35 / 1.34 | 1.05 / 1.04 | 1.38 / 1.38 |
| Decompress PNG data | 3178 | 2.46 / 2.69 | 1.69 / 1.93 | 1.29 / 1.41 | 1.62 / 1.86 |

**Real files, compression**

| Task | Level | ferroflate MB/s | miniz_oxide | zlib-rs | sirocco | zlib-ng (C) |
|---|---|---|---|---|---|---|
| Make .crate files | 1 | 1015 | 2.19 / 2.12, -15.1% | 1.23 / 1.21, -19.8% | 1.52 / 1.50, +0.3% | 1.35 / 1.38, -19.8% |
| Make .crate files | 6 | 401 | 4.27 / 4.68, +0.3% | 2.04 / 2.04, -0.8% | 1.45 / 1.37, -0.4% | 2.06 / 2.06, -0.8% |
| Make .crate files | 9 | 205 | 4.04 / 4.45, -3.8% | 2.46 / 2.26, -3.8% | 1.08 / 0.98, -3.6% | 2.75 / 2.51, -3.8% |
| Make ZIP files | 1 | 770 | 1.87 / 1.99, -8.5% | 1.20 / 1.54, -16.2% | 1.42 / 1.44, +0.3% | 1.19 / 1.54, -16.2% |
| Make ZIP files | 6 | 310 | 2.91 / 3.14, +0.1% | 1.74 / 1.87, -0.3% | 1.29 / 1.35, -0.0% | 1.74 / 1.85, -0.3% |
| Make ZIP files | 9 | 191 | 2.68 / 3.04, -1.9% | 1.83 / 2.02, -2.0% | 0.97 / 1.02, -1.7% | 2.05 / 2.26, -2.0% |
| Write PNG files | 1 | 1007 | 1.70 / 1.79, -8.8% | 1.24 / 1.38, -27.7% | 1.39 / 1.45, -1.8% | 1.24 / 1.36, -27.7% |
| Write PNG files | 6 | 468 | 4.62 / 5.94, +0.0% | 1.76 / 2.06, -0.1% | 1.30 / 1.49, -0.4% | 1.71 / 1.99, -0.1% |
| Write PNG files | 9 | 318 | 7.17 / 8.30, -2.4% | 6.95 / 7.49, -1.1% | 1.13 / 1.33, -2.7% | 7.43 / 8.00, -1.1% |

**Silesia, whole and in pieces, decompression**

| Task | ferroflate MB/s | miniz_oxide | zlib-rs | sirocco | zlib-ng (C) | fdeflate | libdeflate (C) |
|---|---|---|---|---|---|---|---|
| Decompress Silesia | 2398 | 3.09 / 3.05 | 1.82 / 1.80 | 1.53 / 1.51 | 1.89 / 1.87 | 2.07 / 2.03 | 1.39 / 1.43 |
| Decompress pieces of 256 bytes | 252 | 3.24 / 2.77 | 2.13 / 1.96 | 1.19 / 1.08 | 1.72 / 1.74 | 2.36 / 2.27 | 1.17 / 1.08 |
| Decompress pieces of 1024 bytes | 441 | 2.23 / 2.19 | 1.58 / 1.58 | 1.02 / 1.02 | 1.42 / 1.41 | 1.63 / 1.59 | 1.03 / 1.02 |
| Decompress pieces of 4096 bytes | 721 | 1.95 / 1.91 | 1.31 / 1.30 | 0.97 / 0.97 | 1.27 / 1.26 | 1.34 / 1.31 | 0.98 / 0.98 |
| Decompress pieces of 65536 bytes | 2129 | 2.95 / 2.94 | 1.77 / 1.75 | 1.46 / 1.45 | 1.82 / 1.80 | 1.97 / 1.93 | 1.32 / 1.34 |

**Silesia, whole and in pieces, compression**

| Task | Level | ferroflate MB/s | miniz_oxide | zlib-rs | sirocco | zlib-ng (C) | fdeflate | libdeflate (C) |
|---|---|---|---|---|---|---|---|---|
| Compress Silesia | 1 | 680 | 2.22 / 2.24, -13.7% | 1.53 / 1.51, -19.7% | 1.46 / 1.46, -1.9% | 1.57 / 1.55, -19.7% | 0.41 / 0.42, -71.6% | 1.85 / 1.82, +2.9% |
| Compress Silesia | 6 | 295 | 6.05 / 6.15, +0.7% | 2.43 / 2.40, -0.5% | 1.63 / 1.60, -0.4% | 2.36 / 2.34, -0.5% |  | 1.59 / 1.56, +1.6% |
| Compress Silesia | 9 | 174 | 5.76 / 6.35, -3.3% | 3.02 / 3.24, -3.0% | 1.30 / 1.27, -3.9% | 3.39 / 3.60, -3.0% |  | 1.76 / 1.90, -1.8% |
| Compress pieces of 256 bytes | 6 | 75 | 1.83 / 1.82, -2.3% | 2.23 / 2.24, -1.1% | 1.41 / 1.41, -1.0% | 2.04 / 2.10, -1.1% |  | 1.68 / 1.66, -0.1% |
| Compress pieces of 1024 bytes | 6 | 116 | 1.44 / 1.43, +0.0% | 1.56 / 1.59, -1.5% | 1.02 / 1.02, -1.3% | 1.66 / 1.73, -1.5% |  | 1.07 / 1.06, +0.1% |
| Compress pieces of 4096 bytes | 6 | 195 | 1.99 / 2.00, +1.0% | 1.50 / 1.50, -1.3% | 1.12 / 1.12, -0.9% | 1.62 / 1.64, -1.3% |  | 1.17 / 1.16, +1.3% |
| Compress pieces of 65536 bytes | 6 | 278 | 4.48 / 4.52, +0.5% | 2.09 / 2.07, -1.0% | 1.48 / 1.47, -0.6% | 2.06 / 2.05, -1.0% |  | 1.46 / 1.45, +1.3% |

### Apple M1, 8 rounds

**Real files, decompression**

| Task | ferroflate MB/s | miniz_oxide | zlib-rs | sirocco | zlib-ng (C) |
|---|---|---|---|---|---|
| Unpack .crate files | 2186 | 3.88 / 3.58 | 2.07 / 1.89 | 1.29 / 1.22 | 2.39 / 2.15 |
| Unpack .crate files, 8 KiB reads | 2139 | 3.92 / 3.51 | 2.63 / 2.44 | 1.30 / 1.22 | 2.99 / 2.70 |
| Unzip wheels and Office files | 1119 | 2.60 / 2.52 | 1.46 / 1.45 | 1.04 / 1.03 | 1.63 / 1.64 |
| Decompress PNG data | 1976 | 2.43 / 2.61 | 1.80 / 2.03 | 1.17 / 1.26 | 2.60 / 2.64 |

**Real files, compression**

| Task | Level | ferroflate MB/s | miniz_oxide | zlib-rs | sirocco | zlib-ng (C) |
|---|---|---|---|---|---|---|
| Make .crate files | 1 | 651 | 1.91 / 1.87, -15.1% | 1.29 / 1.33, -19.8% | 1.37 / 1.36, +0.3% | 1.37 / 1.41, -19.8% |
| Make .crate files | 6 | 279 | 3.48 / 3.80, +0.3% | 1.95 / 1.96, -0.8% | 1.25 / 1.22, -0.4% | 1.69 / 1.72, -0.8% |
| Make .crate files | 9 | 135 | 3.35 / 3.53, -3.8% | 2.14 / 1.96, -3.8% | 0.93 / 0.86, -3.6% | 2.17 / 1.97, -3.8% |
| Make ZIP files | 1 | 501 | 1.80 / 1.93, -8.5% | 1.27 / 1.57, -16.2% | 1.42 / 1.43, +0.3% | 1.24 / 1.58, -16.2% |
| Make ZIP files | 6 | 216 | 2.62 / 2.83, +0.1% | 1.75 / 1.88, -0.3% | 1.22 / 1.24, -0.0% | 1.52 / 1.67, -0.3% |
| Make ZIP files | 9 | 125 | 2.34 / 2.65, -1.9% | 1.63 / 1.80, -2.0% | 0.89 / 0.90, -1.7% | 1.63 / 1.82, -2.0% |
| Write PNG files | 1 | 624 | 1.56 / 1.66, -8.8% | 1.29 / 1.41, -27.7% | 1.34 / 1.39, -1.8% | 1.56 / 1.63, -27.7% |
| Write PNG files | 6 | 307 | 3.68 / 4.48, +0.0% | 1.74 / 1.98, -0.1% | 1.16 / 1.29, -0.4% | 1.65 / 1.81, -0.1% |
| Write PNG files | 9 | 208 | 6.14 / 6.77, -2.4% | 6.19 / 6.62, -1.1% | 1.03 / 1.17, -2.7% | 6.43 / 6.89, -1.1% |

**Silesia, whole and in pieces, decompression**

| Task | ferroflate MB/s | miniz_oxide | zlib-rs | sirocco | zlib-ng (C) | fdeflate | libdeflate (C) |
|---|---|---|---|---|---|---|---|
| Decompress Silesia | 1520 | 3.37 / 3.29 | 2.03 / 1.98 | 1.35 / 1.33 | 2.80 / 2.71 | 1.81 / 1.77 | 1.15 / 1.16 |
| Decompress pieces of 256 bytes | 155 | 3.55 / 2.99 | 1.97 / 1.75 | 1.27 / 1.10 | 1.75 / 1.68 | 2.70 / 2.46 | 1.17 / 1.01 |
| Decompress pieces of 1024 bytes | 289 | 2.40 / 2.34 | 1.53 / 1.53 | 1.05 / 1.04 | 1.59 / 1.58 | 1.78 / 1.73 | 0.98 / 0.97 |
| Decompress pieces of 4096 bytes | 509 | 2.18 / 2.11 | 1.46 / 1.45 | 0.99 / 0.99 | 1.69 / 1.67 | 1.44 / 1.40 | 0.98 / 0.98 |
| Decompress pieces of 65536 bytes | 1346 | 3.17 / 3.13 | 1.94 / 1.91 | 1.30 / 1.28 | 2.61 / 2.55 | 1.74 / 1.70 | 1.12 / 1.13 |

**Silesia, whole and in pieces, compression**

| Task | Level | ferroflate MB/s | miniz_oxide | zlib-rs | sirocco | zlib-ng (C) | fdeflate | libdeflate (C) |
|---|---|---|---|---|---|---|---|---|
| Compress Silesia | 1 | 490 | 2.11 / 2.14, -13.7% | 1.69 / 1.67, -19.7% | 1.46 / 1.45, -1.9% | 1.92 / 1.89, -19.7% | 0.40 / 0.41, -71.6% | 1.78 / 1.76, +2.9% |
| Compress Silesia | 6 | 207 | 4.73 / 4.86, +0.7% | 2.31 / 2.28, -0.5% | 1.42 / 1.40, -0.4% | 2.08 / 2.05, -0.5% |  | 1.54 / 1.52, +1.6% |
| Compress Silesia | 9 | 118 | 4.34 / 5.02, -3.3% | 2.64 / 2.86, -3.0% | 1.12 / 1.10, -3.9% | 2.74 / 2.96, -3.0% |  | 1.76 / 2.00, -1.8% |
| Compress pieces of 256 bytes | 6 | 53 | 7.99 / 10.44, -2.3% | 2.63 / 2.64, -1.1% | 1.38 / 1.38, -1.0% | 2.07 / 2.12, -1.1% |  | 2.20 / 2.18, -0.1% |
| Compress pieces of 1024 bytes | 6 | 84 | 4.02 / 4.79, +0.0% | 1.80 / 1.82, -1.5% | 1.01 / 1.01, -1.3% | 1.64 / 1.71, -1.5% |  | 1.25 / 1.24, +0.1% |
| Compress pieces of 4096 bytes | 6 | 143 | 3.39 / 3.50, +1.0% | 1.71 / 1.72, -1.3% | 1.10 / 1.10, -0.9% | 1.58 / 1.61, -1.3% |  | 1.21 / 1.21, +1.3% |
| Compress pieces of 65536 bytes | 6 | 192 | 3.60 / 3.75, +0.5% | 1.95 / 1.98, -1.0% | 1.26 / 1.28, -0.6% | 1.74 / 1.77, -1.0% |  | 1.35 / 1.38, +1.3% |

miniz_oxide's times for compressing pieces of 1024 and 4096 bytes varied by up to 1.4 times between rounds, so its values in those two rows are uncertain. The other engines stayed within 2%.

## flate2's own benchmark

`benches/backends.rs`, unmodified, on Silesia. Each number is the median of five runs. Output sizes are in parentheses, summed over all files or all small streams of that size.

**AMD Ryzen 9 9950X3D, whole files, MB/s (higher is better)**

| Case | miniz_oxide | zlib-rs | sirocco | ferroflate |
|---|---|---|---|---|
| compress level 1, Compress | 309 (87.6 MB) | 468 (94.1 MB) | 472 (77.1 MB) | 714 (75.6 MB) |
| compress level 6, Compress | 48 (68.1 MB) | 122 (68.9 MB) | 183 (68.9 MB) | 298 (68.6 MB) |
| compress level 9, Compress | 27 (67.8 MB) | 54 (67.6 MB) | 135 (68.2 MB) | 175 (65.5 MB) |
| compress level 6, write::DeflateEncoder, 64 KiB | 48 (68.1 MB) | 122 (68.9 MB) | 183 (68.9 MB) | 294 (68.6 MB) |
| decompress, one decompress_vec | 786 | 1387 | 1528 | 2304 |
| decompress, read::DeflateDecoder, 64 KiB | 729 | 1213 | 1565 | 2368 |

**AMD Ryzen 9 9950X3D, small streams, ns per stream (lower is better)**

| Case | Bytes | miniz_oxide | zlib-rs | sirocco | ferroflate |
|---|---|---|---|---|---|
| compress, fresh | 64 | 3705 (15947 KB) | 4100 (14638 KB) | 2636 (14630 KB) | 1397 (14329 KB) |
| compress, reset | 64 | 3115 (15947 KB) | 3147 (14638 KB) | 1539 (14630 KB) | 1375 (14329 KB) |
| decompress, fresh | 64 | 1264 | 569 | 338 | 272 |
| decompress, reset | 64 | 758 | 377 | 231 | 221 |
| compress, fresh | 256 | 5923 (11639 KB) | 7362 (11487 KB) | 4544 (11474 KB) | 3392 (11351 KB) |
| compress, reset | 256 | 5290 (11639 KB) | 6177 (11487 KB) | 3363 (11474 KB) | 3331 (11351 KB) |
| decompress, fresh | 256 | 2755 | 1916 | 1097 | 1021 |
| decompress, reset | 256 | 2240 | 1722 | 988 | 928 |
| compress, fresh | 1024 | 12347 (9233 KB) | 13873 (9383 KB) | 8929 (9359 KB) | 8750 (9236 KB) |
| compress, reset | 1024 | 11734 (9233 KB) | 12530 (9383 KB) | 7574 (9359 KB) | 8716 (9236 KB) |
| decompress, fresh | 1024 | 5074 | 3582 | 2365 | 2320 |
| decompress, reset | 1024 | 4549 | 3366 | 2252 | 2218 |
| compress, fresh | 4096 | 41717 (7892 KB) | 31689 (8073 KB) | 23467 (8039 KB) | 20590 (7972 KB) |
| compress, reset | 4096 | 40786 (7892 KB) | 30322 (8073 KB) | 22034 (8039 KB) | 20280 (7972 KB) |
| decompress, fresh | 4096 | 10701 | 7239 | 5484 | 5659 |
| decompress, reset | 4096 | 10169 | 7011 | 5357 | 5557 |
| compress, fresh | 16384 | 196661 (7023 KB) | 108328 (7184 KB) | 89805 (7163 KB) | 67898 (7105 KB) |
| compress, reset | 16384 | 195322 (7023 KB) | 106994 (7184 KB) | 88329 (7163 KB) | 67300 (7105 KB) |
| decompress, fresh | 16384 | 29830 | 19075 | 15518 | 14101 |
| decompress, reset | 16384 | 29332 | 18815 | 15387 | 13919 |
| compress, fresh | 65536 | 1174040 (6409 KB) | 540541 (6522 KB) | 380135 (6517 KB) | 246797 (6461 KB) |
| compress, reset | 65536 | 1171636 (6409 KB) | 539676 (6522 KB) | 376325 (6517 KB) | 244074 (6461 KB) |
| decompress, fresh | 65536 | 96861 | 59396 | 49965 | 32444 |
| decompress, reset | 65536 | 96476 | 59164 | 49734 | 32206 |

**Apple M1, whole files, MB/s (higher is better)**

| Case | miniz_oxide | zlib-rs | sirocco | ferroflate |
|---|---|---|---|---|
| compress level 1, Compress | 229 (87.6 MB) | 296 (94.1 MB) | 339 (77.1 MB) | 502 (75.6 MB) |
| compress level 6, Compress | 42 (68.1 MB) | 91 (68.9 MB) | 148 (68.9 MB) | 209 (68.6 MB) |
| compress level 9, Compress | 23 (67.8 MB) | 41 (67.6 MB) | 107 (68.2 MB) | 119 (65.5 MB) |
| compress level 6, write::DeflateEncoder, 64 KiB | 42 (68.1 MB) | 91 (68.9 MB) | 147 (68.9 MB) | 206 (68.6 MB) |
| decompress, one decompress_vec | 462 | 783 | 1146 | 1558 |
| decompress, read::DeflateDecoder, 64 KiB | 424 | 718 | 1129 | 1491 |

**Apple M1, small streams, ns per stream (lower is better)**

| Case | Bytes | miniz_oxide | zlib-rs | sirocco | ferroflate |
|---|---|---|---|---|---|
| compress, fresh | 64 | 9092 (15947 KB) | 9836 (14638 KB) | 5243 (14630 KB) | 2058 (14329 KB) |
| compress, reset | 64 | 6712 (15947 KB) | 6079 (14638 KB) | 2235 (14630 KB) | 2017 (14329 KB) |
| decompress, fresh | 64 | 2713 | 1117 | 705 | 498 |
| decompress, reset | 64 | 1595 | 533 | 342 | 332 |
| compress, fresh | 256 | 11672 (11639 KB) | 13390 (11487 KB) | 7322 (11474 KB) | 4784 (11351 KB) |
| compress, reset | 256 | 9342 (11639 KB) | 10076 (11487 KB) | 4501 (11474 KB) | 4726 (11351 KB) |
| decompress, fresh | 256 | 5213 | 2970 | 1858 | 1708 |
| decompress, reset | 256 | 4160 | 2468 | 1487 | 1374 |
| compress, fresh | 1024 | 44051 (9233 KB) | 22435 (9383 KB) | 12701 (9359 KB) | 12166 (9236 KB) |
| compress, reset | 1024 | 18124 (9233 KB) | 19474 (9383 KB) | 10067 (9359 KB) | 12098 (9236 KB) |
| decompress, fresh | 1024 | 8485 | 5472 | 3686 | 3530 |
| decompress, reset | 1024 | 7488 | 5012 | 3317 | 3191 |
| compress, fresh | 4096 | 81641 (7892 KB) | 48874 (8073 KB) | 31631 (8039 KB) | 28763 (7972 KB) |
| compress, reset | 4096 | 59499 (7892 KB) | 46000 (8073 KB) | 28921 (8039 KB) | 28246 (7972 KB) |
| decompress, fresh | 4096 | 17061 | 11635 | 7901 | 7940 |
| decompress, reset | 4096 | 16139 | 11222 | 7535 | 7591 |
| compress, fresh | 16384 | 313149 (7023 KB) | 159363 (7184 KB) | 111876 (7163 KB) | 90898 (7105 KB) |
| compress, reset | 16384 | 274501 (7023 KB) | 156524 (7184 KB) | 108991 (7163 KB) | 90444 (7105 KB) |
| decompress, fresh | 16384 | 48179 | 32126 | 21761 | 20469 |
| decompress, reset | 16384 | 47273 | 31734 | 21431 | 20047 |
| compress, fresh | 65536 | 1666462 (6409 KB) | 736963 (6522 KB) | 494176 (6517 KB) | 379967 (6461 KB) |
| compress, reset | 65536 | 1591169 (6409 KB) | 734015 (6522 KB) | 463888 (6517 KB) | 344710 (6461 KB) |
| decompress, fresh | 65536 | 163111 | 103063 | 69540 | 51838 |
| decompress, reset | 65536 | 161548 | 102645 | 69132 | 51082 |

With a new compressor for each input, miniz_oxide's times varied between runs by up to 2.8 times at 1024 bytes and 1.4 times at 4096 bytes, so its values in those two rows are uncertain. The other engines stayed within 2%.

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

- AMD Ryzen 9 9950X3D: Make .crate files, level 9, against sirocco: 1.08 / 0.98
- AMD Ryzen 9 9950X3D: Make ZIP files, level 9, against sirocco: 0.97 / 1.02
- AMD Ryzen 9 9950X3D: Decompress pieces of 4096 bytes, against sirocco: 0.97 / 0.97
- AMD Ryzen 9 9950X3D: Decompress pieces of 4096 bytes, against libdeflate (C): 0.98 / 0.98
- AMD Ryzen 9 9950X3D: Compress Silesia, level 1, against fdeflate: 0.41 / 0.42
- AMD Ryzen 9 9950X3D, flate2's benchmark: compress, reset, 1024 bytes, against sirocco: 0.87
- AMD Ryzen 9 9950X3D, flate2's benchmark: decompress, fresh, 4096 bytes, against sirocco: 0.97
- AMD Ryzen 9 9950X3D, flate2's benchmark: decompress, reset, 4096 bytes, against sirocco: 0.96
- Apple M1: Make .crate files, level 9, against sirocco: 0.93 / 0.86
- Apple M1: Make ZIP files, level 9, against sirocco: 0.89 / 0.90
- Apple M1: Decompress pieces of 1024 bytes, against libdeflate (C): 0.98 / 0.97
- Apple M1: Decompress pieces of 4096 bytes, against sirocco: 0.99 / 0.99
- Apple M1: Decompress pieces of 4096 bytes, against libdeflate (C): 0.98 / 0.98
- Apple M1: Compress Silesia, level 1, against fdeflate: 0.40 / 0.41
- Apple M1, flate2's benchmark: compress, reset, 256 bytes, against sirocco: 0.95
- Apple M1, flate2's benchmark: compress, reset, 1024 bytes, against sirocco: 0.83
- Apple M1, flate2's benchmark: decompress, reset, 4096 bytes, against sirocco: 0.99
