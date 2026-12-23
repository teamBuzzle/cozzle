#!/bin/sh
# Opens release files and fails unless each one holds cozzle's license and the third-party notices.
#
#   scripts/check-release-notices.sh <file>...    .zip .tar.gz .deb .rpm, and .dmg on macOS
#   scripts/check-release-notices.sh --test       tests this script with small archives
#
# The license must be the one in the repository. The notices must be the generated file: its heading, the terminal
# engine and the bundled font, which show that crates and other components are both in it.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
mounted=
cleanup() {
  [ -z "$mounted" ] || hdiutil detach -quiet "$mounted" || true
  rm -rf "$work"
}
trap cleanup EXIT
fail() { echo "check-release-notices: $1" >&2; exit 1; }

open_file() { # <file> <empty folder>
  case $1 in
    *.zip) unzip -q "$1" -d "$2" ;;
    *.tar.gz) tar -xzf "$1" -C "$2" ;;
    *.deb) dpkg-deb -x "$1" "$2" ;;
    *.rpm)
      # rpm2archive comes with rpm2cpio and needs no cpio. It writes <file>.tgz next to the file it gets.
      if command -v rpm2archive > /dev/null; then
        cp "$1" "$work/package.rpm" && rpm2archive "$work/package.rpm" && tar -xzf "$work/package.rpm.tgz" -C "$2"
        rm -f "$work/package.rpm" "$work/package.rpm.tgz"
      else
        bsdtar -xf "$1" -C "$2"
      fi
      ;;
    *.dmg)
      hdiutil attach -quiet -nobrowse -readonly -mountpoint "$2" "$1"
      mounted=$2
      ;;
    *) fail "cannot open $1" ;;
  esac
}

check() { # <file>
  name=$(basename "$1")
  dir="$work/$name"
  mkdir "$dir"
  open_file "$1" "$dir" || fail "could not open $name"
  # A bundle or package has both files in one folder, next to each other.
  notices=$(find "$dir" -type f -name THIRD-PARTY-NOTICES.txt)
  [ "$(printf '%s\n' "$notices" | grep -c .)" = 1 ] || fail "$name: expected one THIRD-PARTY-NOTICES.txt, found: ${notices:-none}"
  license=$(dirname "$notices")/LICENSE
  [ -f "$license" ] || fail "$name: no LICENSE next to the notices"
  cmp -s "$license" "$root/LICENSE" || fail "$name: LICENSE is not the repository's"
  head -n 1 "$notices" | grep -qx "Third-party notices for cozzle" || fail "$name: the notices are not the generated file"
  for part in "libghostty-vt " "damascene-fonts-jetbrains-mono " "Rust standard library "; do
    grep -q "^$part" "$notices" || fail "$name: the notices do not list $part"
  done
  if [ -n "$mounted" ]; then
    hdiutil detach -quiet "$mounted"
    mounted=
  fi
  echo "check-release-notices: $name has both"
}

if [ "${1:-}" = --test ]; then
  good="$work/good/licenses"
  mkdir -p "$good"
  cp "$root/LICENSE" "$good/"
  printf '%s\n' "Third-party notices for cozzle" "libghostty-vt 1" "damascene-fonts-jetbrains-mono 1" "Rust standard library -" \
    > "$good/THIRD-PARTY-NOTICES.txt"
  tar -czf "$work/good.tar.gz" -C "$work" good
  (cd "$work" && zip -qr good.zip good)
  "$0" "$work/good.tar.gz" "$work/good.zip"
  refused() { # <why>
    tar -czf "$work/bad.tar.gz" -C "$work" good
    if "$0" "$work/bad.tar.gz" > /dev/null 2>&1; then fail "a file passed: $1"; fi
  }
  mv "$good/LICENSE" "$work/kept"
  refused "without LICENSE"
  echo other > "$good/LICENSE"
  refused "with another license"
  mv "$work/kept" "$good/LICENSE"
  mv "$good/THIRD-PARTY-NOTICES.txt" "$work/kept"
  refused "without the notices"
  grep -v libghostty "$work/kept" > "$good/THIRD-PARTY-NOTICES.txt"
  refused "with incomplete notices"
  echo "check-release-notices: tests passed"
  exit 0
fi

[ $# -gt 0 ] || fail "no files given"
for file in "$@"; do
  [ -f "$file" ] || fail "no such file: $file"
  check "$file"
done
