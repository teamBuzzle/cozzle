#!/bin/sh
# Tests which release file scripts/install.sh takes, per system, with stand-ins for curl and uname: the
# file must carry the version of the release's tag. Downloads and installs nothing.
set -eu
install=$(cd "$(dirname "$0")" && pwd)/install.sh
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
# The first call gets the release; the download of the file itself then stops the script.
cat > "$tmp/curl" <<EOF
#!/bin/sh
case "\$*" in *api.github.com*) ;; *) exit 22 ;; esac
while [ "\$1" != -o ]; do shift; done
cp "$tmp/latest.json" "\$2"
EOF
cat > "$tmp/uname" <<'EOF'
#!/bin/sh
if [ "$1" = -m ]; then echo "$MACHINE"; else echo "$SYSTEM"; fi
EOF
for tool in sysctl ditto shasum; do printf '#!/bin/sh\nexit 1\n' > "$tmp/$tool"; done
printf '#!/bin/sh\necho libwebkit2gtk-4.1.so.0\n' > "$tmp/ldconfig"
chmod +x "$tmp"/*

check() { # <system> <machine> <tag> <file> <expected output>
  for file in "$4" SHA256SUMS.txt SHA256SUMS.txt.sig; do
    echo "\"browser_download_url\": \"https://github.com/teamBuzzle/cozzle/releases/download/$3/$file\""
  done > "$tmp/latest.json"
  SYSTEM=$1 MACHINE=$2 DESTDIR="$tmp/stage" PATH="$tmp:$PATH" sh "$install" > "$tmp/log" 2>&1 || true
  grep -q "$5" "$tmp/log" && [ ! -e "$tmp/stage" ] \
    || { echo "check-install: $1 $2, $4 in $3: expected \"$5\"" >&2; cat "$tmp/log" >&2; exit 1; }
}
for case in "Darwin arm64 macos-arm64.zip" "Darwin x86_64 macos-x86_64.zip" "Darwin arm64 macos-universal.zip" \
  "Linux x86_64 linux-x86_64.tar.gz" "Linux aarch64 linux-aarch64.tar.gz"; do
  # shellcheck disable=SC2086 # three words
  set -- $case
  check "$1" "$2" v1.10.0 "cozzle-v1.10.0-$3" "Downloading cozzle-v1.10.0-$3"
  check "$1" "$2" v1.10.0 "cozzle-v1.9.0-$3" "does not belong to the release v1.10.0"
  check "$1" "$2" v1.1 "cozzle-v1.10.0-$3" "does not belong to the release v1.1,"
done
echo "check-install: passed"
