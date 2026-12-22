#!/bin/sh
# 개발·시험 부산물을 치운다. 기본은 지울 것만 보여 주고, `--yes`일 때 지운다.
#
#   scripts/clean-dev.sh [--yes] [--max-gb N]
#     (a) .claude/worktrees/* 중 브랜치 커밋이 모두 main에 들어간 깨끗한 worktree를 지우고 브랜치도 지운다.
#         살아 있는 프로세스가 잠근 것, 바뀐 파일이 있는 것은 건드리지 않고 목록만 보인다.
#     (b) 남은 worktree의 target/ 중 7일 넘게 쓰지 않은 것을 지운다.
#     (c) 메인 target/debug가 N GB(기본 15)를 넘으면 `cargo clean --profile dev`를 권하고, --yes면 돌린다.
#     (c2) worktree들이 함께 쓰는 빌드 폴더(~/.cargo/build/cozzle)가 N GB를 넘으면 통째로 지운다.
#     (d) 부모가 끝나 남은 시험용 터미널 호스트(이 저장소의 target/ 아래 cozzle-cli)와 웹 서버를 끈다.
#         사용자가 설치한 cozzle과 그 호스트는 경로가 달라 걸리지 않는다.
#     (e) /tmp·$TMPDIR의 하루 넘은 cozzle 시험 부산물(cozzle-*, 시험 스크립트의 임시 폴더)을 지운다.
#     (f) Deletes the clones the Chromium engine left of test apps (bundle id test.cozzle.*) that no process
#         uses. The installed app cleans up its own (src/cef_clones.rs).
set -eu

yes=
max_gb=15
while [ $# -gt 0 ]; do
  case $1 in
    --yes) yes=1 ;;
    --max-gb) max_gb=$2; shift ;;
    -h|--help) sed -n '2,14p' "$0"; exit 0 ;;
    *) echo "clean-dev: 모르는 인자 $1" >&2; exit 2 ;;
  esac
  shift
done

# worktree 안에서 불러도 메인 저장소를 기준으로 한다.
common=$(git -C "$(dirname "$0")" rev-parse --path-format=absolute --git-common-dir)
root=$(dirname "$common")
me=$(id -un)

# 지울 것을 보여 주고, --yes면 실제로 한다.
act() {
  echo "  $1"
  shift
  if [ -n "$yes" ]; then "$@" || echo "    실패: $*" >&2; fi
}

echo "[a] 합쳐진 worktree"
subjects=$(mktemp)
trap 'rm -f "$subjects"' EXIT
git -C "$root" log --format=%s main > "$subjects"
kept=
git -C "$root" worktree list --porcelain | awk '
  /^worktree / { if (p) print p "\t" b "\t" l; p = substr($0, 10); b = ""; l = "" }
  /^branch / { b = substr($0, 19) }
  /^locked/ { l = ($0 == "locked") ? "locked" : substr($0, 8) }
  END { if (p) print p "\t" b "\t" l }' > "$subjects.wt"
while IFS="$(printf '\t')" read -r wt branch lock; do
  case $wt in "$root"/.claude/worktrees/*) ;; *) continue ;; esac
  name=${wt##*/}
  if [ -n "$lock" ]; then
    lpid=$(printf '%s\n' "$lock" | sed -n 's/.*pid \([0-9][0-9]*\).*/\1/p')
    if [ -z "$lpid" ] || kill -0 "$lpid" 2>/dev/null; then
      kept="$kept\n  $name: 쓰는 중(잠금)"; continue
    fi
  fi
  if [ -n "$(git -C "$wt" status --porcelain 2>/dev/null)" ]; then
    kept="$kept\n  $name: 바뀐 파일 있음"; continue
  fi
  [ -n "$branch" ] || { kept="$kept\n  $name: 브랜치 없음"; continue; }
  # cherry가 같은 변경으로 못 찾은 커밋(+)은 제목이 main에 있는지 본다(충돌을 풀며 합친 경우).
  left=0
  for sha in $(git -C "$root" cherry main "$branch" | sed -n 's/^+ //p'); do
    grep -Fxq -- "$(git -C "$root" log -1 --format=%s "$sha")" "$subjects" || left=$((left + 1))
  done
  if [ $left -gt 0 ]; then
    kept="$kept\n  $name: main에 없는 커밋 ${left}개"; continue
  fi
  [ -z "$lock" ] || act "$name 잠금 풀기(끝난 pid)" git -C "$root" worktree unlock "$wt"
  act "$name 지우기 + 브랜치 $branch" sh -c 'git -C "$1" worktree remove "$2" && git -C "$1" branch -D "$3"' _ "$root" "$wt" "$branch"
done < "$subjects.wt"
rm -f "$subjects.wt"
[ -z "$kept" ] || printf "  남김:$kept\n"

echo "[b] 7일 넘게 안 쓴 worktree target/"
for t in "$root"/.claude/worktrees/*/target; do
  [ -d "$t" ] && [ ! -L "$t" ] || continue
  # 빌드하면 target/<profile>/{deps,.fingerprint} 폴더 시각이 바뀐다.
  [ -z "$(find "$t" -maxdepth 3 -type d -mtime -7 2>/dev/null | head -1)" ] || continue
  act "$(du -sh "$t" 2>/dev/null | cut -f1) $t" rm -rf "$t"
done

echo "[c] 메인 target/debug"
if [ -d "$root/target/debug" ]; then
  kb=$(du -sk "$root/target/debug" 2>/dev/null | cut -f1)
  gb=$((kb / 1024 / 1024))
  if [ "$gb" -ge "$max_gb" ]; then
    act "${gb}GB ≥ ${max_gb}GB: cargo clean --profile dev" cargo clean --manifest-path "$root/Cargo.toml" --profile dev
  else
    echo "  ${gb}GB (기준 ${max_gb}GB 아래)"
  fi
fi

# Agent sessions share one build dir across worktrees (.claude/settings.json). Old dependency
# builds pile up there, so clear it whole once it grows past twice the limit.
echo "[c2] shared build dir"
shared="${CARGO_HOME:-$HOME/.cargo}/build/cozzle"
if [ -d "$shared" ]; then
  if [ -n "$yes" ]; then "$(dirname "$0")/prune-build-dir.py" "$shared"; else "$(dirname "$0")/prune-build-dir.py" --dry-run "$shared"; fi
  # One set of dependencies (about 12 GB) and up to 10 GB of cozzle's own files are normal here.
  max_gb=$((max_gb * 2))
  kb=$(du -sk "$shared" 2>/dev/null | cut -f1)
  gb=$((kb / 1024 / 1024))
  if [ "$gb" -ge "$max_gb" ]; then
    act "${gb}GB ≥ ${max_gb}GB: rm -rf $shared" rm -rf "$shared"
  else
    echo "  ${gb}GB (limit ${max_gb}GB)"
  fi
fi

echo "[d] 남은 시험 프로세스"
tmpdir=${TMPDIR:-/tmp}
tmpdir=${tmpdir%/}
ps -axo pid=,ppid=,user=,command= | while read -r p pp u cmd; do
  # 부모가 끝난(1) 내 프로세스만. 시험이 돌고 있으면 부모가 살아 있다.
  [ "$pp" = 1 ] && [ "$u" = "$me" ] || continue
  case $cmd in
    "$root"/*/target/*/cozzle-cli\ pty-host*|"$root"/target/*/cozzle-cli\ pty-host*) ;;
    *http.server*)
      dir=$(printf '%s\n' "$cmd" | sed -n 's/.*--directory \([^ ]*\).*/\1/p')
      case $dir in
        "$root"/*) ;;
        # 시험 스크립트의 임시 폴더가 이미 지워진 웹 서버.
        "$tmpdir"/tmp.*) [ ! -e "$dir" ] || continue ;;
        *) continue ;;
      esac ;;
    *) continue ;;
  esac
  act "pid $p: $cmd" kill "$p"
done

echo "[e] 임시 폴더의 시험 부산물"
for d in /tmp "$tmpdir"; do
  # 앱 업데이트가 쓰는 cozzle-update는 남긴다.
  find -H "$d" -maxdepth 1 -user "$me" ! -type l -name 'cozzle-*' ! -name cozzle-update -mtime +0 2>/dev/null
  # 시험 스크립트(scripts/check-*.sh)의 임시 폴더: app.log와 run/이 있다.
  find -H "$d" -maxdepth 1 -user "$me" -type d -name 'tmp.*' -mtime +0 2>/dev/null | while read -r t; do
    [ -f "$t/app.log" ] && [ -d "$t/run" ] && echo "$t"
  done
done | sort -u | while read -r f; do
  act "$f" rm -rf "$f"
done

echo "[f] engine clones of test apps"
if temp=$(getconf DARWIN_USER_TEMP_DIR 2>/dev/null); then
  for clone in "$(dirname "$temp")"/X/test.cozzle.*.code_sign_clone/code_sign_clone.??????; do
    # A real folder of this user, and not a new one: an app may be starting right now.
    [ ! -L "${clone%/*}" ] || continue
    [ -n "$(find "$clone" -maxdepth 0 -type d -user "$me" -mmin +1 2>/dev/null)" ] || continue
    # The app that made the clone runs this very file. Anything lsof prints, also an error, keeps the clone.
    program=$(echo "$clone"/*/Contents/MacOS/cozzle)
    [ -f "$program" ] && [ -z "$(lsof -t -- "$program" 2>&1)" ] || continue
    act "$clone" rm -rf "$clone"
  done
fi

[ -n "$yes" ] || echo "보이기만 했습니다. 지우려면 --yes를 붙입니다."
