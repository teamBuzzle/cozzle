#!/bin/sh
# Builds the cozzle .deb and .rpm from an unpacked Linux release (the folder inside
# cozzle-<tag>-linux-<arch>.tar.gz). Nothing is compiled: the packages hold the released files.
#
#   scripts/package-linux.sh <unpacked-release-dir> <version> <x86_64|aarch64> <out-dir>
#
# Writes <out-dir>/cozzle_<version>-1_<amd64|arm64>.deb and cozzle-<version>-1.<arch>.rpm
# (packaging/linux/nfpm.yaml). Uses `nfpm` from PATH; without one it downloads the pinned release
# and checks its SHA-256. SOURCE_DATE_EPOCH, when set, is the time of the packaged files and of
# the changelog entry.
set -eu

NFPM_VERSION=2.49.2
# sha256 of nfpm_<version>_<OS>_<arch>.tar.gz, from the release's checksums.txt.
nfpm_sha256() {
  case $1 in
    Linux_x86_64) echo 494554fc9105c0bcea5c5e8e6cb9b4ac155ff5b22f27501c9e9e8d8803ca1c15 ;;
    Linux_arm64) echo c8fbda66464c76d0dff238ac6edbca5d818c14b333a10611f7dd9a492b7cefde ;;
    Darwin_x86_64) echo 9d1da4552d61985a234904fb09323b0df334392e439f5957e3bff85408e71d1e ;;
    Darwin_arm64) echo fefbb37d38ab236eb467d01ae231354e87bdeca49556fab0a3799d75de1900c5 ;;
    *) return 1 ;;
  esac
}

fail() { echo "package-linux: $*" >&2; exit 1; }

[ $# -eq 4 ] || fail "usage: package-linux.sh <unpacked-release-dir> <version> <x86_64|aarch64> <out-dir>"
root=$(cd "$(dirname "$0")/.." && pwd)
src=$(cd "$1" && pwd)
version=${2#v}
arch=$3
mkdir -p "$4"
out=$(cd "$4" && pwd)

case $version in
  *[!0-9A-Za-z.+~]* | "" | [!0-9]*) fail "not a version: $2" ;;
esac
case $arch in
  x86_64) pkg_arch=amd64 ;;
  aarch64) pkg_arch=arm64 ;;
  *) fail "unsupported architecture: $arch" ;;
esac
for file in cozzle cozzle-cli "cozzle-hook-linux-$arch" cozzle.desktop cozzle.png; do
  [ -f "$src/$file" ] || fail "missing $file in $src"
done

# The packages promise glibc 2.39 (packaging/linux/nfpm.yaml). A newer build system would link newer
# symbols, and the package would install where the app cannot start.
for file in cozzle cozzle-cli; do
  needs=$(LC_ALL=C grep -a -o 'GLIBC_2\.[0-9]*' "$src/$file" | cut -d. -f2 | sort -n | tail -n 1)
  [ "${needs:-0}" -le 39 ] || fail "$file needs glibc 2.$needs, but the packages promise 2.39"
done

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT

nfpm=$(command -v nfpm || true)
if [ -z "$nfpm" ]; then
  host="$(uname -s)_$(uname -m | sed 's/^aarch64$/arm64/; s/^amd64$/x86_64/')"
  want=$(nfpm_sha256 "$host") || fail "no pinned nfpm for $host; install nfpm $NFPM_VERSION"
  tarball="nfpm_${NFPM_VERSION}_$host.tar.gz"
  curl -fsSL --proto '=https' --proto-redir '=https' -o "$stage/$tarball" \
    "https://github.com/goreleaser/nfpm/releases/download/v$NFPM_VERSION/$tarball" \
    || fail "could not download $tarball"
  if command -v sha256sum >/dev/null 2>&1; then
    got=$(sha256sum "$stage/$tarball" | cut -d' ' -f1)
  else
    got=$(shasum -a 256 "$stage/$tarball" | cut -d' ' -f1)
  fi
  [ "$got" = "$want" ] || fail "checksum mismatch for $tarball"
  mkdir "$stage/nfpm"
  tar -xzf "$stage/$tarball" -C "$stage/nfpm" nfpm
  nfpm="$stage/nfpm/nfpm"
fi

# Debian copyright file in the machine-readable format: the header, then the license text indented.
{
  printf '%s\n' \
    'Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/' \
    'Upstream-Name: cozzle' \
    'Source: https://github.com/teamBuzzle/cozzle' \
    '' \
    'Files: *' \
    'Copyright: 2026 teamBuzzle' \
    'License: Expat'
  sed -e '1,/^$/d' -e '/^Copyright (c)/d' -e 's/^$/./' -e 's/^/ /' "$root/LICENSE" | sed '1{/^ \.$/d;}'
} > "$stage/copyright"

epoch=${SOURCE_DATE_EPOCH:-$(date +%s)}
stamp=$(date -u -d "@$epoch" +%Y-%m-%dT%H:%M:%SZ 2>/dev/null || date -u -r "$epoch" +%Y-%m-%dT%H:%M:%SZ)
cat > "$stage/changelog.yaml" <<EOF
- semver: $version-1
  date: $stamp
  packager: Buzzle team <teamBuzzle@users.noreply.github.com>
  deb:
    urgency: medium
    distributions:
      - stable
  changes:
    - note: "Release notes: https://github.com/teamBuzzle/cozzle/releases/tag/v$version"
EOF

# nfpm resolves the paths in the config from the working directory.
ln -s "$src" "$stage/release"
cp "$root/LICENSE" "$root/packaging/linux/lintian-overrides" "$stage/"
export COZZLE_PKG_VERSION="$version" COZZLE_PKG_ARCH="$pkg_arch" COZZLE_PKG_HOOK_ARCH="$arch"
cd "$stage"
for format in deb rpm; do
  "$nfpm" package --config "$root/packaging/linux/nfpm.yaml" --packager "$format" --target "$out/"
done
