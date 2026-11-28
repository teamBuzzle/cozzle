#!/bin/sh
# Cozzle 설치 스크립트(macOS).
#   curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | sh
# 최신 릴리스의 유니버설 zip을 받아 SHA256SUMS.txt로 확인하고 /Applications(쓸 수 없으면 ~/Applications)에 넣는다.
# 앱이 "지금 업데이트"로 같은 방식의 업데이트를 하도록 ~/.config/cozzle/install.json에 설치 방식과 위치를 적는다.
set -eu

REPO=teamBuzzle/cozzle
API="https://api.github.com/repos/$REPO/releases/latest"

fail() { echo "cozzle 설치: $*" >&2; exit 1; }

[ "$(uname -s)" = Darwin ] || fail "지금은 macOS만 지원합니다"
for tool in curl shasum ditto; do
  command -v "$tool" >/dev/null 2>&1 || fail "$tool 이(가) 필요합니다"
done

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

curl -fsSL --proto '=https' -H 'Accept: application/vnd.github+json' "$API" -o "$work/latest.json" \
  || fail "최신 릴리스를 찾지 못했습니다"
# jq 없이 asset 주소만 뽑는다. 이 저장소의 릴리스 주소만 받는다.
urls=$(grep -o '"browser_download_url": *"[^"]*"' "$work/latest.json" | sed 's/.*"\(https:[^"]*\)"$/\1/' \
  | grep "^https://github.com/$REPO/releases/download/")
zip_url=$(printf '%s\n' "$urls" | grep -- '-macos-universal\.zip$' | head -n 1)
sums_url=$(printf '%s\n' "$urls" | grep '/SHA256SUMS\.txt$' | head -n 1)
[ -n "$zip_url" ] && [ -n "$sums_url" ] || fail "릴리스에 zip이나 SHA256SUMS.txt가 없습니다"
zip_name=${zip_url##*/}

echo "받는 중: $zip_name"
curl -fL --proto '=https' --proto-redir '=https' --progress-bar "$zip_url" -o "$work/$zip_name"
curl -fsSL --proto '=https' --proto-redir '=https' "$sums_url" -o "$work/SHA256SUMS.txt"
(cd "$work" && grep " $zip_name\$" SHA256SUMS.txt | shasum -a 256 -c -) >/dev/null \
  || fail "체크섬이 맞지 않습니다"

ditto -x -k "$work/$zip_name" "$work/unpacked"
[ -d "$work/unpacked/Cozzle.app" ] || fail "zip 안에 Cozzle.app이 없습니다"

dir=/Applications
if ! [ -w "$dir" ]; then
  dir="$HOME/Applications"
  mkdir -p "$dir"
fi
target="$dir/Cozzle.app"
if [ -e "$target" ]; then
  rm -rf "$target.old"
  mv "$target" "$target.old"
fi
if ! ditto "$work/unpacked/Cozzle.app" "$target"; then
  [ -e "$target.old" ] && mv "$target.old" "$target"
  fail "$dir 에 넣지 못했습니다"
fi
rm -rf "$target.old"
xattr -dr com.apple.quarantine "$target" 2>/dev/null || true

mkdir -p "$HOME/.config/cozzle"
printf '{"method":"script","path":"%s"}\n' "$target" > "$HOME/.config/cozzle/install.json"
echo "설치했습니다: $target"
