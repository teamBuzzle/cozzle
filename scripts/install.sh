#!/bin/sh
# cozzle 설치 스크립트(macOS·Linux).
#   curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | sh
#   curl -fsSL .../install.sh | PREFIX=/opt/cozzle DESTDIR=/tmp/stage sh
# Downloads the latest release, checks the signature of SHA256SUMS.txt and the file's hash, and installs it.
# - macOS: 이 아키텍처용 zip(없으면 유니버설 zip)의 앱을 /Applications(쓸 수 없으면 ~/Applications)에 넣는다.
#   앱이 "지금 업데이트"로 같은 방식의 업데이트를 하도록 ~/.config/cozzle/install.json에 설치 방식과 위치를 적는다.
# - Linux(x86_64·aarch64): tar.gz의 cozzle·cozzle-cli를 ~/.local/bin에, 메뉴 항목(.desktop)과 아이콘을 ~/.local/share에 넣는다.
#   새 버전은 이 스크립트를 다시 돌려 받는다.
# PREFIX moves the install: the app goes to $PREFIX/Applications on macOS, and the executables to
# $PREFIX/bin and the menu entry and icon to $PREFIX/share on Linux. DESTDIR is prepended to every
# path for a staged install (packaging); the installed files still refer to the paths without it, and
# no user config is written.
set -eu

REPO=teamBuzzle/cozzle
API="https://api.github.com/repos/$REPO/releases/latest"
# Signs SHA256SUMS.txt (raw ed25519). The same key is UPDATE_KEY in src/update.rs, and the release
# workflow checks its signature against this block.
UPDATE_KEY='
-----BEGIN PUBLIC KEY-----
MCowBQYDK2VwAyEA3jfGUNA6bCoVIRmM3BzSx+a7Z6Ttzxm1cyEg3mdEmzk=
-----END PUBLIC KEY-----
'

fail() { echo "cozzle install: $*" >&2; exit 1; }

case "${PREFIX:-/}" in /*) ;; *) fail "PREFIX must be an absolute path" ;; esac
case "${DESTDIR:-/}" in /*) ;; *) fail "DESTDIR must be an absolute path" ;; esac
stage=${DESTDIR:-}

os=$(uname -s)
case "$os" in
  Darwin)
    # 이 아키텍처만 든 zip(유니버설의 절반 크기)을 먼저 찾고, 없는 옛 릴리스는 유니버설 zip을 받는다.
    # Rosetta로 돈 셸은 uname -m이 x86_64라서 Apple 실리콘인지 sysctl로 다시 본다.
    if [ "$(uname -m)" = arm64 ] || [ "$(sysctl -n hw.optional.arm64 2>/dev/null)" = 1 ]; then
      arch_suffix='-macos-arm64\.zip'
    else
      arch_suffix='-macos-x86_64\.zip'
    fi
    suffix='-macos-universal\.zip'
    tools="curl shasum ditto"
    ;;
  Linux)
    case "$(uname -m)" in
      x86_64 | amd64) suffix='-linux-x86_64\.tar\.gz' ;;
      aarch64 | arm64) suffix='-linux-aarch64\.tar\.gz' ;;
      *) fail "only x86_64 and aarch64 are supported on Linux" ;;
    esac
    tools="curl sha256sum tar"
    # The app links WebKitGTK 4.1 directly (the browser tabs), so it cannot start without it.
    webkit=libwebkit2gtk-4.1.so.0
    if ! { ldconfig -p 2>/dev/null | grep -q "$webkit"; } \
      && ! ls /usr/lib/*/"$webkit" /usr/lib64/"$webkit" /usr/lib/"$webkit" >/dev/null 2>&1; then
      fail "cozzle needs WebKitGTK 4.1. Install it first, for example on Debian or Ubuntu: sudo apt install libwebkit2gtk-4.1-0 (Fedora: sudo dnf install webkit2gtk4.1, Arch: sudo pacman -S webkit2gtk-4.1)"
    fi
    ;;
  *) fail "only macOS and Linux are supported (on Windows, download the zip from the releases page)" ;;
esac
for tool in $tools; do
  command -v "$tool" >/dev/null 2>&1 || fail "$tool is required"
done

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

curl -fsSL --proto '=https' -H 'Accept: application/vnd.github+json' "$API" -o "$work/latest.json" \
  || fail "could not find the latest release"
# jq 없이 asset 주소만 뽑는다. 이 저장소의 릴리스 주소만 받는다.
urls=$(grep -o '"browser_download_url": *"[^"]*"' "$work/latest.json" | sed 's/.*"\(https:[^"]*\)"$/\1/' \
  | grep "^https://github.com/$REPO/releases/download/")
file_url=
[ -n "${arch_suffix:-}" ] && file_url=$(printf '%s\n' "$urls" | grep -- "$arch_suffix\$" | head -n 1 || true)
[ -n "$file_url" ] || file_url=$(printf '%s\n' "$urls" | grep -- "$suffix\$" | head -n 1 || true)
sums_url=$(printf '%s\n' "$urls" | grep '/SHA256SUMS\.txt$' | head -n 1 || true)
sig_url=$(printf '%s\n' "$urls" | grep '/SHA256SUMS\.txt\.sig$' | head -n 1 || true)
[ -n "$file_url" ] && [ -n "$sums_url" ] && [ -n "$sig_url" ] \
  || fail "the release has no file for this OS, no SHA256SUMS.txt or no signature"
asset=${file_url##*/}
# The signature does not say which release the list is of. The file name in it does, so it must carry the
# version of the release's tag; else an older signed file could be served as a newer release.
tag=${file_url#"https://github.com/$REPO/releases/download/"}
tag=${tag%/"$asset"}
case $asset in
  "cozzle-$tag-"*) ;;
  *) fail "the file $asset does not belong to the release $tag, so nothing was installed" ;;
esac

echo "Downloading $asset"
curl -fL --proto '=https' --proto-redir '=https' --progress-bar "$file_url" -o "$work/$asset"
curl -fsSL --proto '=https' --proto-redir '=https' "$sums_url" -o "$work/SHA256SUMS.txt"
curl -fsSL --proto '=https' --proto-redir '=https' "$sig_url" -o "$work/SHA256SUMS.txt.sig"
# Ed25519 needs OpenSSL 3 (pkeyutl -rawin), which most Linux systems have. The openssl that ships
# with macOS cannot read Ed25519 keys, so there this checks only the SHA-256 checksum below. That
# loses little: this script itself comes over the same HTTPS channel as the release files, so anyone
# who could swap them could swap the script and its key too. The app's own updater, which does not
# trust that channel, always checks the signature.
printf '%s\n' "$UPDATE_KEY" > "$work/update-key.pem"
if command -v openssl >/dev/null 2>&1 \
  && openssl pkey -pubin -in "$work/update-key.pem" -noout >/dev/null 2>&1 \
  && openssl pkeyutl -help 2>&1 | grep -q -- '-rawin'; then
  openssl pkeyutl -verify -pubin -inkey "$work/update-key.pem" -rawin \
    -in "$work/SHA256SUMS.txt" -sigfile "$work/SHA256SUMS.txt.sig" >/dev/null 2>&1 \
    || fail "signature check failed"
  echo "Signature verified"
else
  echo "No openssl with Ed25519 support; checking the SHA-256 checksum only"
fi
if [ "$os" = Darwin ]; then
  check="shasum -a 256 -c -"
else
  check="sha256sum -c -"
fi
(cd "$work" && grep " $asset\$" SHA256SUMS.txt | $check) >/dev/null \
  || fail "checksum mismatch"

if [ "$os" = Linux ]; then
  mkdir "$work/unpacked"
  tar -xzf "$work/$asset" -C "$work/unpacked"
  src="$work/unpacked/${asset%.tar.gz}"
  [ -x "$src/cozzle" ] && [ -x "$src/cozzle-cli" ] || fail "no cozzle executables in the tar.gz"
  if [ -n "${PREFIX:-}" ]; then
    bin="$PREFIX/bin"
    share="$PREFIX/share"
  else
    bin="$HOME/.local/bin"
    share="${XDG_DATA_HOME:-$HOME/.local/share}"
  fi
  mkdir -p "$stage$bin" "$stage$share/applications" "$stage$share/icons/hicolor/512x512/apps"
  # Copy next to the old file and rename over it, so a running cozzle keeps its file.
  for exe in cozzle cozzle-cli; do
    cp "$src/$exe" "$stage$bin/.$exe.new"
    mv -f "$stage$bin/.$exe.new" "$stage$bin/$exe"
  done
  # The hook forwarder for agent containers, next to the app.
  for hook in "$src"/cozzle-hook-linux-*; do
    [ -f "$hook" ] || continue
    name=$(basename "$hook")
    cp "$hook" "$stage$bin/.$name.new"
    mv -f "$stage$bin/.$name.new" "$stage$bin/$name"
  done
  cp "$src/cozzle.png" "$stage$share/icons/hicolor/512x512/apps/cozzle.png"
  # Releases before the notices have no such folder.
  if [ -d "$src/licenses" ]; then
    mkdir -p "$stage$share/licenses/cozzle"
    cp "$src/licenses/LICENSE" "$src/licenses/THIRD-PARTY-NOTICES.txt" "$stage$share/licenses/cozzle/"
  fi
  # The desktop session's PATH may lack the bin folder, so the entry names the installed path.
  sed "s|^Exec=cozzle|Exec=$bin/cozzle|" "$src/cozzle.desktop" > "$stage$share/applications/cozzle.desktop"
  echo "Installed: $stage$bin/cozzle"
  case ":$PATH:" in
    *":$bin:"*) ;;
    *) echo "Add $bin to your PATH to run cozzle from a terminal" ;;
  esac
  exit 0
fi

ditto -x -k "$work/$asset" "$work/unpacked"
# v0.2.0까지의 zip에는 Cozzle.app이 들어 있다.
new=
for name in cozzle.app Cozzle.app; do
  if [ -d "$work/unpacked/$name" ]; then new="$work/unpacked/$name"; break; fi
done
[ -n "$new" ] || fail "no cozzle.app in the zip"

if [ -n "${PREFIX:-}" ]; then
  dir="$PREFIX/Applications"
else
  dir=/Applications
  if [ -z "$stage" ] && ! [ -w "$dir" ]; then
    dir="$HOME/Applications"
  fi
fi
installed="$dir/cozzle.app"
dir="$stage$dir"
mkdir -p "$dir" || fail "could not create $dir"
target="$dir/cozzle.app"
# 옛 이름 Cozzle.app도 바꾼다. 대소문자를 가리지 않는 APFS에서는 두 이름이 같은 자리라
# 옛 앱을 임시 이름으로 옮긴 뒤 새 앱을 놓아야 이름이 소문자가 된다.
old="$dir/.cozzle-old-$$.app"
prev=
for name in cozzle.app Cozzle.app; do
  if [ -e "$dir/$name" ]; then
    prev="$dir/$name"
    rm -rf "$old"
    mv "$prev" "$old"
    break
  fi
done
if ! ditto "$new" "$target"; then
  rm -rf "$target"
  [ -n "$prev" ] && mv "$old" "$prev"
  fail "could not install into $dir"
fi
rm -rf "$old"
xattr -dr com.apple.quarantine "$target" 2>/dev/null || true

# The app updates itself in place at this path. A staged install is not this user's install.
if [ -z "$stage" ]; then
  mkdir -p "$HOME/.config/cozzle"
  printf '{"method":"script","path":"%s"}\n' "$installed" > "$HOME/.config/cozzle/install.json"
fi
echo "Installed: $target"
