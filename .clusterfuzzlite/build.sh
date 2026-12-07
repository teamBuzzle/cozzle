#!/bin/bash -eu
# Build every cargo-fuzz target and package fuzz/seeds/<target>/ as its seed corpus.
cd "$SRC/cozzle"
cargo fuzz build -O --debug-assertions
for f in fuzz/fuzz_targets/*.rs; do
  name=$(basename "${f%.*}")
  cp "fuzz/target/x86_64-unknown-linux-gnu/release/$name" "$OUT/"
  zip -j -q "$OUT/${name}_seed_corpus.zip" fuzz/seeds/"$name"/*
done
