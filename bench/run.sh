#!/usr/bin/env bash
# bench/run.sh OUT_DIR [ROUNDS]: times every encoder on the Silesia corpus, whole and cut into
# 64 KiB and 4 KiB inputs. Needs Rust 1.100 or later, curl and unzip.
set -euo pipefail
mkdir -p "$1"; out=$(cd "$1" && pwd); rounds=${2:-5}
cd "$(dirname "$0")"; mkdir -p data
if [ ! -f data/silesia/xml ]; then
  curl -fsSL -o data/silesia.zip https://sun.aei.polsl.pl/~sdeor/corpus/silesia.zip
  unzip -qo data/silesia.zip -d data/silesia
fi
cargo build --release --target-dir target
{ rustc --version; uname -sm; sysctl -n machdep.cpu.brand_string 2>/dev/null || grep -m1 'model name' /proc/cpuinfo; } | tee "$out/machine.txt"
for chunk in 0 65536 4096; do
  uptime >> "$out/machine.txt"
  ./target/release/bench "$rounds" $chunk data/silesia/* | tee "$out/silesia-$chunk.tsv"
done
uptime >> "$out/machine.txt"
