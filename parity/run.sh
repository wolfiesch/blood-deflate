#!/usr/bin/env bash
# parity/run.sh BLOOD_BINARY: compares this crate with Blood on every fuzz corpus case and 400
# random programs, at every level. Build BLOOD_BINARY from this directory with Blood v0.0.22.
set -euo pipefail
blood=$(realpath "$1"); cd "$(dirname "$0")/../fuzz"
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
cargo run --release --example pack -- "$out" $(ls -d corpus/* 2>/dev/null)
for level in 0 1 2 3 4 5 6 7 8 9; do
  "$blood" "$out/cases.pk" $level 1 reuse "$out/blood.$level" >/dev/null
  cmp "$out/rust.$level" "$out/blood.$level"; cmp "$out/rust.$level.sizes" "$out/blood.$level.sizes"
  echo "level $level: identical, $(wc -c < "$out/blood.$level") bytes"
done
