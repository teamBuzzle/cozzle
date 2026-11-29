#!/bin/sh
# 편집 탭에 글이 들어가고 휠로 스크롤되는지 디버그 앱으로 확인한다(화면을 찍지 않는다).
#
#   scripts/check-editor-input.sh
#     디버그로 빌드해 임시 HOME·임시 폴더로 뒤에서 띄우고, 파일 목록에서 파일을 열어
#     입력·스크롤·편집기 누르기 뒤의 상태(`COZZLE_TEST_INPUT`의 `dump`)를 검사한 뒤 띄운 앱만 끈다.
#     좌표는 기본 창 크기(1440×900)와 오른쪽 파일 목록의 첫 줄 기준이다.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
command -v jq >/dev/null || { echo "check-editor-input: jq가 필요합니다" >&2; exit 1; }
cargo build --manifest-path "$root/Cargo.toml" --bin cozzle
tmp=$(mktemp -d)
mkdir -p "$tmp/home" "$tmp/run" "$tmp/ws" "$tmp/out"
i=1
while [ $i -le 300 ]; do echo "line $i"; i=$((i + 1)); done > "$tmp/ws/long.txt"
: > "$tmp/input"
HOME=$tmp/home XDG_RUNTIME_DIR=$tmp/run COZZLE_TEST_INPUT=$tmp/input \
  "$root/target/debug/cozzle" "$tmp/ws" > "$tmp/app.log" 2>&1 &
pid=$!
trap 'kill $pid 2>/dev/null || true; rm -rf "$tmp"' EXIT

# 처음 셸 탭이 보지 않는 터미널로 본문 뒤에 그려진 채로 편집 탭을 연다.
cat >> "$tmp/input" <<IN
wait 3000
down 1220 45
up 1220 45
wait 500
type XYZ
pan 600 400 -300
wait 300
down 600 300
up 600 300
wait 300
type Q
wait 300
draw
dump $tmp/out/state.json
IN
n=0
until [ -s "$tmp/out/state.json" ]; do
  n=$((n + 1))
  [ $n -le 60 ] || { echo "check-editor-input: 상태를 받지 못했습니다" >&2; exit 1; }
  sleep 1
done

# 편집기를 누른 뒤에도 입력을 받고(Q), 휠로 내려가 있어야 한다.
jq -e '.editor
  | (.value | startswith("XYZline 1\n"))
    and (.value | test("Q"))
    and .scroll_y < 0
    and .focused' "$tmp/out/state.json" >/dev/null || {
  echo "check-editor-input: 실패" >&2
  jq -c '.editor | del(.value)' "$tmp/out/state.json" >&2
  exit 1
}
echo "check-editor-input: ok"
