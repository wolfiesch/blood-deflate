# blood-deflate 0.1.2: measurements

The same measurements as for 0.1.0 in [EVIDENCE.md](EVIDENCE.md), repeated with version 0.1.2. That page explains the method and lists the fuzzing.

The tables come from these runs:

- AMD Ryzen 9 9950X3D: commit `723153073`, rustc 1.100.0, 10 rounds, timed processes pinned to CPU 11.
- Apple M1: commit `723153073`, rustc 1.100.0, 8 rounds.

A process counts only if it started at a 1-minute load average of 4 or less. Others were discarded and repeated, whatever their timings. Four of the ten rounds on the Ryzen were repeated for all engines, because a Rust build and a language-model test had been running on the machine. The limit for this, a round more than 1% slower than the others, was set before the results were known. On the M1, one of the five rounds of flate2's benchmark was repeated for all engines, because one engine took 5% longer in it than in its other rounds. The repeated times count, whatever they were.

The ZIP rows ("Unzip wheels and Office files" and "Make ZIP files") use version 9.0.5 of the `zip` crate. The measurements of 0.1.0 and 0.1.1 used 7.4.0. The change moves the times of these rows a little, and not equally for every engine, so they can't be compared exactly with those of the earlier versions.

## Real files and Silesia

Each cell is the speed of blood-deflate relative to that engine, as geometric mean over the files / total time. Above 1.00, blood-deflate is faster. For compression, the percentage is the size of its output against that engine's; minus means smaller.

Each piece gets a new compressor or decompressor.

### AMD Ryzen 9 9950X3D, 10 rounds

**Real files, decompression**

| Task | blood-deflate MB/s | miniz_oxide | zlib-rs | sirocco | zlib-ng (C) |
|---|---|---|---|---|---|
| Unpack .crate files | 2943 | 3.64 / 2.83 | 2.07 / 1.70 | 1.57 / 1.39 | 2.08 / 1.68 |
| Unpack .crate files, 8 KiB reads | 3503 | 3.81 / 3.14 | 2.83 / 2.28 | 1.57 / 1.46 | 2.98 / 2.49 |
| Unzip wheels and Office files | 1743 | 2.25 / 2.16 | 1.40 / 1.38 | 1.07 / 1.05 | 1.42 / 1.41 |
| Decompress PNG data | 3365 | 2.60 / 2.84 | 1.78 / 2.04 | 1.36 / 1.48 | 1.69 / 1.94 |

**Real files, compression**

| Task | Level | blood-deflate MB/s | miniz_oxide | zlib-rs | sirocco | zlib-ng (C) |
|---|---|---|---|---|---|---|
| Make .crate files | 1 | 1016 | 2.19 / 2.12, -15.1% | 1.21 / 1.19, -19.8% | 1.52 / 1.50, +0.3% | 1.34 / 1.36, -19.8% |
| Make .crate files | 6 | 420 | 4.40 / 4.90, +0.3% | 2.11 / 2.14, -0.8% | 1.49 / 1.43, -0.4% | 2.14 / 2.17, -0.8% |
| Make .crate files | 9 | 225 | 4.36 / 4.88, -3.3% | 2.69 / 2.50, -3.2% | 1.16 / 1.07, -3.0% | 2.98 / 2.76, -3.2% |
| Make ZIP files | 1 | 777 | 1.87 / 1.98, -8.5% | 1.18 / 1.49, -16.2% | 1.42 / 1.44, +0.3% | 1.18 / 1.54, -16.2% |
| Make ZIP files | 6 | 321 | 3.00 / 3.23, +0.1% | 1.80 / 1.93, -0.3% | 1.33 / 1.39, -0.0% | 1.81 / 1.92, -0.3% |
| Make ZIP files | 9 | 208 | 2.89 / 3.31, -1.7% | 1.99 / 2.23, -1.8% | 1.05 / 1.11, -1.5% | 2.23 / 2.49, -1.8% |
| Write PNG files | 1 | 1014 | 1.69 / 1.79, -8.8% | 1.23 / 1.36, -27.7% | 1.40 / 1.45, -1.8% | 1.25 / 1.37, -27.7% |
| Write PNG files | 6 | 483 | 4.72 / 6.07, +0.0% | 1.84 / 2.13, -0.1% | 1.35 / 1.52, -0.4% | 1.78 / 2.06, -0.1% |
| Write PNG files | 9 | 335 | 7.50 / 8.64, -2.2% | 7.37 / 7.91, -0.9% | 1.19 / 1.39, -2.5% | 7.88 / 8.45, -0.9% |

**Silesia, whole and in pieces, decompression**

| Task | blood-deflate MB/s | miniz_oxide | zlib-rs | sirocco | zlib-ng (C) | fdeflate | libdeflate (C) |
|---|---|---|---|---|---|---|---|
| Decompress Silesia | 2647 | 3.41 / 3.37 | 2.01 / 1.98 | 1.69 / 1.67 | 2.09 / 2.06 | 2.29 / 2.24 | 1.54 / 1.57 |
| Decompress pieces of 256 bytes | 246 | 3.17 / 2.71 | 2.08 / 1.91 | 1.17 / 1.06 | 1.68 / 1.70 | 2.30 / 2.21 | 1.14 / 1.06 |
| Decompress pieces of 1024 bytes | 432 | 2.18 / 2.15 | 1.54 / 1.54 | 1.00 / 1.00 | 1.39 / 1.38 | 1.58 / 1.55 | 1.00 / 0.99 |
| Decompress pieces of 4096 bytes | 730 | 1.97 / 1.93 | 1.32 / 1.32 | 0.98 / 0.98 | 1.28 / 1.27 | 1.35 / 1.32 | 0.99 / 0.99 |
| Decompress pieces of 65536 bytes | 2300 | 3.18 / 3.17 | 1.90 / 1.89 | 1.58 / 1.57 | 1.96 / 1.95 | 2.11 / 2.09 | 1.42 / 1.45 |

**Silesia, whole and in pieces, compression**

| Task | Level | blood-deflate MB/s | miniz_oxide | zlib-rs | sirocco | zlib-ng (C) | fdeflate | libdeflate (C) |
|---|---|---|---|---|---|---|---|---|
| Compress Silesia | 1 | 678 | 2.20 / 2.23, -13.7% | 1.52 / 1.51, -19.7% | 1.46 / 1.45, -1.9% | 1.56 / 1.54, -19.7% | 0.41 / 0.42, -71.6% | 1.84 / 1.81, +2.9% |
| Compress Silesia | 6 | 303 | 6.19 / 6.31, +0.7% | 2.49 / 2.46, -0.5% | 1.67 / 1.64, -0.4% | 2.41 / 2.40, -0.5% |  | 1.62 / 1.60, +1.6% |
| Compress Silesia | 9 | 187 | 6.18 / 6.85, -3.1% | 3.25 / 3.49, -2.7% | 1.39 / 1.37, -3.6% | 3.65 / 3.89, -2.7% |  | 1.89 / 2.05, -1.5% |
| Compress pieces of 256 bytes | 6 | 75 | 1.83 / 1.83, -2.3% | 2.24 / 2.25, -1.1% | 1.42 / 1.41, -1.0% | 2.06 / 2.11, -1.1% |  | 1.68 / 1.67, -0.1% |
| Compress pieces of 1024 bytes | 6 | 117 | 1.44 / 1.44, +0.0% | 1.57 / 1.60, -1.5% | 1.03 / 1.02, -1.3% | 1.67 / 1.75, -1.5% |  | 1.07 / 1.06, +0.1% |
| Compress pieces of 4096 bytes | 6 | 203 | 2.08 / 2.07, +1.0% | 1.57 / 1.56, -1.3% | 1.16 / 1.16, -0.9% | 1.69 / 1.70, -1.3% |  | 1.22 / 1.21, +1.3% |
| Compress pieces of 65536 bytes | 6 | 287 | 4.61 / 4.66, +0.5% | 2.14 / 2.13, -1.0% | 1.52 / 1.51, -0.6% | 2.11 / 2.11, -1.0% |  | 1.50 / 1.49, +1.3% |

Over a whole row, the slowest round took at most 12% longer than the fastest, for every engine.

### Apple M1, 8 rounds

**Real files, decompression**

| Task | blood-deflate MB/s | miniz_oxide | zlib-rs | sirocco | zlib-ng (C) |
|---|---|---|---|---|---|
| Unpack .crate files | 2446 | 4.28 / 3.99 | 2.30 / 2.13 | 1.42 / 1.35 | 2.64 / 2.40 |
| Unpack .crate files, 8 KiB reads | 2379 | 4.34 / 3.91 | 2.92 / 2.73 | 1.44 / 1.36 | 3.30 / 3.00 |
| Unzip wheels and Office files | 1128 | 2.63 / 2.57 | 1.51 / 1.51 | 1.06 / 1.05 | 1.69 / 1.70 |
| Decompress PNG data | 2066 | 2.53 / 2.73 | 1.88 / 2.12 | 1.22 / 1.31 | 2.71 / 2.76 |

**Real files, compression**

| Task | Level | blood-deflate MB/s | miniz_oxide | zlib-rs | sirocco | zlib-ng (C) |
|---|---|---|---|---|---|---|
| Make .crate files | 1 | 655 | 1.94 / 1.88, -15.1% | 1.30 / 1.34, -19.8% | 1.37 / 1.36, +0.3% | 1.37 / 1.41, -19.8% |
| Make .crate files | 6 | 292 | 3.65 / 3.98, +0.3% | 2.04 / 2.05, -0.8% | 1.30 / 1.27, -0.4% | 1.76 / 1.79, -0.8% |
| Make .crate files | 9 | 155 | 3.81 / 4.05, -3.3% | 2.45 / 2.25, -3.2% | 1.06 / 0.99, -3.0% | 2.48 / 2.27, -3.2% |
| Make ZIP files | 1 | 504 | 1.81 / 1.90, -8.5% | 1.28 / 1.57, -16.2% | 1.42 / 1.42, +0.3% | 1.23 / 1.56, -16.2% |
| Make ZIP files | 6 | 225 | 2.72 / 2.94, +0.1% | 1.80 / 1.95, -0.3% | 1.25 / 1.28, -0.0% | 1.56 / 1.72, -0.3% |
| Make ZIP files | 9 | 142 | 2.62 / 3.01, -1.7% | 1.82 / 2.05, -1.8% | 0.99 / 1.02, -1.5% | 1.82 / 2.05, -1.8% |
| Write PNG files | 1 | 627 | 1.57 / 1.66, -8.8% | 1.30 / 1.41, -27.7% | 1.35 / 1.40, -1.8% | 1.56 / 1.64, -27.7% |
| Write PNG files | 6 | 325 | 3.91 / 4.74, +0.0% | 1.83 / 2.07, -0.1% | 1.24 / 1.37, -0.4% | 1.76 / 1.91, -0.1% |
| Write PNG files | 9 | 223 | 6.61 / 7.26, -2.2% | 6.67 / 7.09, -0.9% | 1.11 / 1.25, -2.5% | 6.93 / 7.38, -0.9% |

**Silesia, whole and in pieces, decompression**

| Task | blood-deflate MB/s | miniz_oxide | zlib-rs | sirocco | zlib-ng (C) | fdeflate | libdeflate (C) |
|---|---|---|---|---|---|---|---|
| Decompress Silesia | 1657 | 3.67 / 3.58 | 2.21 / 2.16 | 1.47 / 1.45 | 3.06 / 2.95 | 1.97 / 1.93 | 1.25 / 1.27 |
| Decompress pieces of 256 bytes | 158 | 3.63 / 3.06 | 2.01 / 1.79 | 1.29 / 1.13 | 1.79 / 1.72 | 2.76 / 2.52 | 1.20 / 1.04 |
| Decompress pieces of 1024 bytes | 292 | 2.41 / 2.35 | 1.54 / 1.54 | 1.06 / 1.05 | 1.60 / 1.59 | 1.79 / 1.74 | 0.99 / 0.98 |
| Decompress pieces of 4096 bytes | 511 | 2.19 / 2.12 | 1.46 / 1.46 | 0.99 / 0.99 | 1.70 / 1.68 | 1.44 / 1.41 | 0.98 / 0.98 |
| Decompress pieces of 65536 bytes | 1446 | 3.38 / 3.36 | 2.07 / 2.05 | 1.38 / 1.37 | 2.79 / 2.74 | 1.85 / 1.83 | 1.19 / 1.22 |

**Silesia, whole and in pieces, compression**

| Task | Level | blood-deflate MB/s | miniz_oxide | zlib-rs | sirocco | zlib-ng (C) | fdeflate | libdeflate (C) |
|---|---|---|---|---|---|---|---|---|
| Compress Silesia | 1 | 490 | 2.11 / 2.14, -13.7% | 1.69 / 1.67, -19.7% | 1.45 / 1.44, -1.9% | 1.92 / 1.88, -19.7% | 0.40 / 0.41, -71.6% | 1.77 / 1.75, +2.9% |
| Compress Silesia | 6 | 213 | 4.86 / 5.01, +0.7% | 2.38 / 2.35, -0.5% | 1.46 / 1.44, -0.4% | 2.14 / 2.11, -0.5% |  | 1.59 / 1.56, +1.6% |
| Compress Silesia | 9 | 130 | 4.75 / 5.55, -3.1% | 2.89 / 3.16, -2.7% | 1.23 / 1.22, -3.6% | 3.00 / 3.27, -2.7% |  | 1.93 / 2.20, -1.5% |
| Compress pieces of 256 bytes | 6 | 52 | 8.83 / 11.31, -2.3% | 2.58 / 2.59, -1.1% | 1.35 / 1.35, -1.0% | 2.04 / 2.09, -1.1% |  | 2.16 / 2.15, -0.1% |
| Compress pieces of 1024 bytes | 6 | 84 | 4.56 / 5.26, +0.0% | 1.79 / 1.81, -1.5% | 1.00 / 1.00, -1.3% | 1.63 / 1.70, -1.5% |  | 1.25 / 1.24, +0.1% |
| Compress pieces of 4096 bytes | 6 | 151 | 3.84 / 3.89, +1.0% | 1.80 / 1.80, -1.3% | 1.16 / 1.16, -0.9% | 1.67 / 1.69, -1.3% |  | 1.28 / 1.27, +1.3% |
| Compress pieces of 65536 bytes | 6 | 191 | 3.54 / 3.74, +0.5% | 1.92 / 1.97, -1.0% | 1.24 / 1.27, -0.6% | 1.71 / 1.76, -1.0% |  | 1.33 / 1.37, +1.3% |

miniz_oxide's times for compressing pieces of 256, 1024 and 4096 bytes varied by up to 1.6 times between rounds, so its values in those rows are uncertain. The other engines stayed within 11% for pieces, as averages over the files. blood-deflate's speed changes from process to process when it compresses pieces of 65536 bytes with a new compressor for each: some processes take up to 1.3 times as long as others for files such as `nci` and `mr`, with the same output. The table has the median, which is a slow run for these two files. The extra time is spent in the macOS kernel, on the memory of each new compressor. In a separate test with all 12 Silesia files, reusing one compressor avoided it in 20 of 20 processes, and `MallocMediumZone=0`, a setting of macOS's memory allocator, in 5 of 5. In one of the eight rounds, zlib-rs took up to 1.7 times as long as in the others to make ZIP files. The tables use the median of the rounds, so that round hardly changes them.

## flate2's own benchmark

`benches/backends.rs`, unmodified, on Silesia. Each number is the median of five runs. Output sizes are in parentheses, summed over all files or all small streams of that size.

**AMD Ryzen 9 9950X3D, whole files, MB/s (higher is better)**

| Case | miniz_oxide | zlib-rs | sirocco | blood-deflate |
|---|---|---|---|---|
| compress level 1, Compress | 308 (87.6 MB) | 467 (94.1 MB) | 471 (77.1 MB) | 700 (75.6 MB) |
| compress level 6, Compress | 48 (68.1 MB) | 122 (68.9 MB) | 182 (68.9 MB) | 304 (68.6 MB) |
| compress level 9, Compress | 27 (67.8 MB) | 53 (67.6 MB) | 135 (68.2 MB) | 188 (65.7 MB) |
| compress level 6, write::DeflateEncoder, 64 KiB | 48 (68.1 MB) | 122 (68.9 MB) | 182 (68.9 MB) | 301 (68.6 MB) |
| decompress, one decompress_vec | 781 | 1373 | 1525 | 2523 |
| decompress, read::DeflateDecoder, 64 KiB | 722 | 1198 | 1557 | 2598 |

**AMD Ryzen 9 9950X3D, small streams, ns per stream (lower is better)**

| Case | Bytes | miniz_oxide | zlib-rs | sirocco | blood-deflate |
|---|---|---|---|---|---|
| compress, fresh | 64 | 3730 (15947 KB) | 4137 (14638 KB) | 2663 (14630 KB) | 1386 (14329 KB) |
| compress, reset | 64 | 3147 (15947 KB) | 3110 (14638 KB) | 1552 (14630 KB) | 1363 (14329 KB) |
| decompress, fresh | 64 | 1271 | 566 | 337 | 273 |
| decompress, reset | 64 | 764 | 378 | 232 | 217 |
| compress, fresh | 256 | 6064 (11639 KB) | 7354 (11487 KB) | 4544 (11474 KB) | 3394 (11351 KB) |
| compress, reset | 256 | 5291 (11639 KB) | 6194 (11487 KB) | 3370 (11474 KB) | 3323 (11351 KB) |
| decompress, fresh | 256 | 2776 | 1933 | 1103 | 1021 |
| decompress, reset | 256 | 2258 | 1747 | 991 | 929 |
| compress, fresh | 1024 | 12508 (9233 KB) | 13967 (9383 KB) | 8939 (9359 KB) | 8841 (9236 KB) |
| compress, reset | 1024 | 11808 (9233 KB) | 12624 (9383 KB) | 7596 (9359 KB) | 8764 (9236 KB) |
| decompress, fresh | 1024 | 5061 | 3596 | 2368 | 2331 |
| decompress, reset | 1024 | 4581 | 3385 | 2259 | 2209 |
| compress, fresh | 4096 | 42057 (7892 KB) | 31893 (8073 KB) | 23540 (8039 KB) | 19758 (7972 KB) |
| compress, reset | 4096 | 41212 (7892 KB) | 30500 (8073 KB) | 22168 (8039 KB) | 19486 (7972 KB) |
| decompress, fresh | 4096 | 10754 | 7292 | 5500 | 5580 |
| decompress, reset | 4096 | 10218 | 7038 | 5366 | 5447 |
| compress, fresh | 16384 | 197358 (7023 KB) | 109080 (7184 KB) | 90281 (7163 KB) | 67581 (7105 KB) |
| compress, reset | 16384 | 195608 (7023 KB) | 107736 (7184 KB) | 88849 (7163 KB) | 67045 (7105 KB) |
| decompress, fresh | 16384 | 30000 | 19210 | 15597 | 13738 |
| decompress, reset | 16384 | 29577 | 18905 | 15454 | 13434 |
| compress, fresh | 65536 | 1182050 (6409 KB) | 543488 (6522 KB) | 382708 (6517 KB) | 242973 (6461 KB) |
| compress, reset | 65536 | 1176401 (6409 KB) | 543430 (6522 KB) | 378313 (6517 KB) | 240955 (6461 KB) |
| decompress, fresh | 65536 | 97300 | 59535 | 50253 | 30576 |
| decompress, reset | 65536 | 96856 | 59316 | 50100 | 29905 |

miniz_oxide's times varied between runs by up to 1.16 times and zlib-rs's by up to 1.14 times. The other two stayed within 10%.

**Apple M1, whole files, MB/s (higher is better)**

| Case | miniz_oxide | zlib-rs | sirocco | blood-deflate |
|---|---|---|---|---|
| compress level 1, Compress | 230 (87.6 MB) | 296 (94.1 MB) | 343 (77.1 MB) | 503 (75.6 MB) |
| compress level 6, Compress | 42 (68.1 MB) | 90 (68.9 MB) | 149 (68.9 MB) | 214 (68.6 MB) |
| compress level 9, Compress | 23 (67.8 MB) | 41 (67.6 MB) | 107 (68.2 MB) | 131 (65.7 MB) |
| compress level 6, write::DeflateEncoder, 64 KiB | 42 (68.1 MB) | 90 (68.9 MB) | 147 (68.9 MB) | 209 (68.6 MB) |
| decompress, one decompress_vec | 462 | 782 | 1146 | 1679 |
| decompress, read::DeflateDecoder, 64 KiB | 424 | 718 | 1130 | 1586 |

**Apple M1, small streams, ns per stream (lower is better)**

| Case | Bytes | miniz_oxide | zlib-rs | sirocco | blood-deflate |
|---|---|---|---|---|---|
| compress, fresh | 64 | 9047 (15947 KB) | 9835 (14638 KB) | 5237 (14630 KB) | 2054 (14329 KB) |
| compress, reset | 64 | 6810 (15947 KB) | 6119 (14638 KB) | 2240 (14630 KB) | 2009 (14329 KB) |
| decompress, fresh | 64 | 2742 | 1122 | 708 | 462 |
| decompress, reset | 64 | 1650 | 533 | 342 | 309 |
| compress, fresh | 256 | 11406 (11639 KB) | 13459 (11487 KB) | 7395 (11474 KB) | 4772 (11351 KB) |
| compress, reset | 256 | 9467 (11639 KB) | 10089 (11487 KB) | 4500 (11474 KB) | 4710 (11351 KB) |
| decompress, fresh | 256 | 5229 | 2979 | 1855 | 1651 |
| decompress, reset | 256 | 4144 | 2468 | 1486 | 1340 |
| compress, fresh | 1024 | 19946 (9233 KB) | 22342 (9383 KB) | 12861 (9359 KB) | 12144 (9236 KB) |
| compress, reset | 1024 | 18178 (9233 KB) | 19471 (9383 KB) | 10062 (9359 KB) | 12055 (9236 KB) |
| decompress, fresh | 1024 | 8513 | 5470 | 3702 | 3498 |
| decompress, reset | 1024 | 7498 | 5006 | 3326 | 3170 |
| compress, fresh | 4096 | 66201 (7892 KB) | 49005 (8073 KB) | 31751 (8039 KB) | 27400 (7972 KB) |
| compress, reset | 4096 | 59495 (7892 KB) | 46071 (8073 KB) | 28920 (8039 KB) | 26845 (7972 KB) |
| decompress, fresh | 4096 | 17106 | 11642 | 7907 | 7908 |
| decompress, reset | 4096 | 16123 | 11216 | 7531 | 7566 |
| compress, fresh | 16384 | 301772 (7023 KB) | 159318 (7184 KB) | 111915 (7163 KB) | 87212 (7105 KB) |
| compress, reset | 16384 | 274538 (7023 KB) | 156620 (7184 KB) | 109044 (7163 KB) | 86098 (7105 KB) |
| decompress, fresh | 16384 | 48178 | 32096 | 21770 | 20045 |
| decompress, reset | 16384 | 47280 | 31757 | 21445 | 19468 |
| compress, fresh | 65536 | 1611686 (6409 KB) | 737498 (6522 KB) | 493429 (6517 KB) | 437624 (6461 KB) |
| compress, reset | 65536 | 1590748 (6409 KB) | 734663 (6522 KB) | 463765 (6517 KB) | 335362 (6461 KB) |
| decompress, fresh | 65536 | 163052 | 103071 | 69559 | 48590 |
| decompress, reset | 65536 | 161492 | 102713 | 69140 | 47560 |

With a new compressor for each input, miniz_oxide's times varied between runs by up to 6.0 times at 256 to 4096 bytes and 1.3 times at 16384 bytes, so its values in those rows are uncertain. At 65536 bytes, sirocco's varied by up to 1.15 times. Over all runs since 0.1.0, blood-deflate's ranged from 338,000 to 452,000 ns, and four of the five here were near the slow end. The cause may be the same as for the pieces of 65536 bytes above, but was not measured here.

## Where blood-deflate loses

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

- AMD Ryzen 9 9950X3D: Decompress pieces of 1024 bytes, against libdeflate (C): 1.00 / 0.99
- AMD Ryzen 9 9950X3D: Decompress pieces of 4096 bytes, against sirocco: 0.98 / 0.98
- AMD Ryzen 9 9950X3D: Decompress pieces of 4096 bytes, against libdeflate (C): 0.99 / 0.99
- AMD Ryzen 9 9950X3D: Compress Silesia, level 1, against fdeflate: 0.41 / 0.42
- AMD Ryzen 9 9950X3D, flate2's benchmark: compress, reset, 1024 bytes, against sirocco: 0.87
- AMD Ryzen 9 9950X3D, flate2's benchmark: decompress, fresh, 4096 bytes, against sirocco: 0.99
- AMD Ryzen 9 9950X3D, flate2's benchmark: decompress, reset, 4096 bytes, against sirocco: 0.99
- Apple M1: Make .crate files, level 9, against sirocco: 1.06 / 0.99
- Apple M1: Make ZIP files, level 9, against sirocco: 0.99 / 1.02
- Apple M1: Decompress pieces of 1024 bytes, against libdeflate (C): 0.99 / 0.98
- Apple M1: Decompress pieces of 4096 bytes, against sirocco: 0.99 / 0.99
- Apple M1: Decompress pieces of 4096 bytes, against libdeflate (C): 0.98 / 0.98
- Apple M1: Compress Silesia, level 1, against fdeflate: 0.40 / 0.41
- Apple M1, flate2's benchmark: compress, reset, 256 bytes, against sirocco: 0.96
- Apple M1, flate2's benchmark: compress, reset, 1024 bytes, against sirocco: 0.83
