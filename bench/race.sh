#!/usr/bin/env bash
# bench/race.sh BLOOD_BINARY [ROUNDS]: times this crate against Blood on the Silesia corpus at
# Blood's levels 1, 3, 6 and 9, taking turns, and checks that both write the same bytes.
# Build BLOOD_BINARY from parity/ with Blood v0.0.22. Run bench/run.sh once first to get the corpus.
# On x86, set RUSTFLAGS="-C target-cpu=x86-64-v3" to build for the same CPUs as Blood does.
set -euo pipefail
blood=$(realpath "$1"); rounds=${2:-8}
cd "$(dirname "$0")"
cargo build --release --target-dir target --bin race
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
./target/release/race pack "$tmp/silesia" data/silesia/*
median() { sort -n "$1" | awk '{ t[NR] = $1 } END { print (t[int((NR + 1) / 2)] + t[int(NR / 2) + 1]) / 2e6 }'; }
for level in 1 3 6 9; do
  for ((r = 0; r < rounds; r++)); do
    order="blood rust"; ((r % 2)) && order="rust blood"
    for who in $order; do
      if [ $who = blood ]; then "$blood" "$tmp/silesia" $level 3 reuse "$tmp/blood"
      else ./target/release/race "$tmp/silesia" $level 3 "$tmp/rust"; fi >> "$tmp/$who.$level"
    done
  done
  cmp "$tmp/blood" "$tmp/rust"
  b=$(median "$tmp/blood.$level"); r=$(median "$tmp/rust.$level")
  awk -v l=$level -v b="$b" -v r="$r" 'BEGIN { printf "Blood level %d: same bytes, Blood %.0f ms, Rust %.0f ms, Rust speed %.2fx\n", l, b, r, b / r }'
done
