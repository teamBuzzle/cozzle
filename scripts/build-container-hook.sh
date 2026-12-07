#!/bin/sh
# Builds the container hook forwarder (container-hook/) as static Linux binaries and copies them to
# <out-dir>/cozzle-hook-linux-<arch>. The app mounts the one for its own architecture into agent
# containers. No C toolchain is needed: musl targets link with rust-lld on macOS and Linux.
#
#   scripts/build-container-hook.sh <out-dir> [aarch64|x86_64]...
#     Default architecture: this machine's.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
out=${1:?usage: build-container-hook.sh <out-dir> [arch...]}
shift
[ $# -ge 1 ] || set -- "$(uname -m | sed 's/^arm64$/aarch64/')"
mkdir -p "$out"
for arch in "$@"; do
  case $arch in
    aarch64 | x86_64) ;;
    *) echo "build-container-hook: unsupported architecture: $arch" >&2; exit 1 ;;
  esac
  target="$arch-unknown-linux-musl"
  rustup target add "$target" >/dev/null
  "$root/scripts/build-release.sh" --manifest-path "$root/container-hook/Cargo.toml" \
    --target "$target" --config "target.$target.linker='rust-lld'"
  dir=$(cd "$root/container-hook" && cargo metadata --format-version 1 --no-deps \
    | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')
  cp "$dir/$target/release/cozzle-hook" "$out/cozzle-hook-linux-$arch"
done
