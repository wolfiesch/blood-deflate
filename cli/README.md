# wolf-zip

Compress and decompress `.gz` files on every core, with gzip's options. Written in safe Rust on top of [blood-deflate](https://github.com/wolfiesch/blood-deflate).

```console
cargo install wolf-zip
```

## Use

```console
wolf-zip big.log              # replaces big.log with big.log.gz
wolf-zip -d big.log.gz        # and back
tar c folder | wolf-zip -9 > folder.tar.gz
wolf-zip -p 4 -k big.log      # 4 threads, keep big.log
```

Any gzip reader can read the files. The same input, level and block size give the same bytes on any number of threads.

To use it in place of gzip, link it under the names `gzip`, `gunzip` and `zcat` in a folder that comes first in your `PATH`.

## Differences from GNU gzip

- **More levels.** `-0` stores without compressing, and `--level 10` gives the smallest files, slowly. `-6`, the default, and `-7` are the same: both use level 7 of blood-deflate.
- **Decompression** decodes on one thread and writes on another. More threads do not help.
- **Not supported:** `.Z` and `.zip` files, `--rsyncable`, `--ascii`, and the date and checksum columns of `-lv`.

## License

The same as blood-deflate: MIT and BSD-3-Clause. THIRD-PARTY-NOTICES.md has the full texts. Keep it with binary distributions.
