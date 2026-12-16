#!/bin/sh
# Release build that is reproducible: the same source, Rust toolchain and system packages give the
# same bytes, wherever the checkout, the cargo home and the target directory are. The release
# workflow builds with it, and CI builds twice in different places and compares the hashes.
#
#   scripts/build-release.sh [cargo build arguments, e.g. --target aarch64-apple-darwin]
#
# Absolute paths reach the binaries through panic messages of dependencies (their source sits in the
# cargo home), so they are rewritten to fixed names. SOURCE_DATE_EPOCH (the commit time) is the
# standard clock for tools that would otherwise stamp the build time.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
# A release is a tag on a main commit; the version comes from the tag, not from main's Cargo.toml.
"$root/scripts/set-version.sh"
cargo_home=${CARGO_HOME:-$HOME/.cargo}
target_dir=${CARGO_TARGET_DIR:-$root/target}
if [ -z "${SOURCE_DATE_EPOCH:-}" ]; then
  SOURCE_DATE_EPOCH=$(git -C "$root" log -1 --format=%ct)
  export SOURCE_DATE_EPOCH
fi
# The unit separator keeps paths with spaces in one flag. When several prefixes match, rustc applies
# the last one, so the more specific target directory comes last.
sep=$(printf '\037')
CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$root=/cozzle$sep--remap-path-prefix=$cargo_home=/cargo$sep--remap-path-prefix=$target_dir=/target"
# The macOS linker derives the binary's UUID from its output before rustc strips the debug notes,
# and those notes name the static libraries by their absolute paths. -S leaves them out at link time.
# Only for Apple targets: the flag goes to the C compiler driver there, not to rust-lld.
case " $* " in
  *apple-darwin*) apple=true ;;
  *--target*) apple=false ;;
  *) if [ "$(uname -s)" = Darwin ]; then apple=true; else apple=false; fi ;;
esac
if [ "$apple" = true ]; then
  CARGO_ENCODED_RUSTFLAGS="$CARGO_ENCODED_RUSTFLAGS$sep-Clink-arg=-Wl,-S"
fi
export CARGO_ENCODED_RUSTFLAGS
# C code that build scripts compile (tree-sitter and its grammars) keeps source paths too, through
# assert messages and symbol names. The cc crate adds CFLAGS and CXXFLAGS; they split on spaces, so
# these mappings need paths without spaces.
maps="-ffile-prefix-map=$root=/cozzle -ffile-prefix-map=$cargo_home=/cargo -ffile-prefix-map=$target_dir=/target"
# The optional Chromium engine's C++ wrapper is compiled from its SDK folder.
[ -z "${CEF_PATH:-}" ] || maps="$maps -ffile-prefix-map=$CEF_PATH=/engine-sdk"
CFLAGS="${CFLAGS:+$CFLAGS }$maps"
CXXFLAGS="${CXXFLAGS:+$CXXFLAGS }$maps"
export CFLAGS CXXFLAGS
# ahash, through zed-xim on Linux, draws its hash keys at compile time from const-random. A fixed seed
# gives the same keys every build; they are readable in the released binary anyway.
CONST_RANDOM_SEED=cozzle-release
export CONST_RANDOM_SEED
# Zig builds libghostty-vt on Linux (other systems link a prebuilt library); see zig-one-cpu.sh.
if [ "$(uname -s)" = Linux ] && COZZLE_ZIG=${ZIG:-$(command -v zig)}; then
  ZIG=$root/scripts/zig-one-cpu.sh
  export COZZLE_ZIG ZIG
fi
cd "$root"
exec cargo build --release --locked "$@"
