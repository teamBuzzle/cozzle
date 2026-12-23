#!/bin/sh
# Tests which release file scripts/install.sh takes, per system, with stand-ins for curl and uname: the
# file must carry the version of the release's tag. Then installs small stand-in archives on Linux paths in a
# temporary folder, with and without the license notices. Downloads nothing.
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

# The whole install, from a local release. `openssl` fails, so the script checks only the checksum, as it does on
# systems without Ed25519; the signature check needs the real key.
name=cozzle-v1.10.0-linux-x86_64
mkdir -p "$tmp/bin" "$tmp/release/$name"
cp "$tmp/uname" "$tmp/ldconfig" "$tmp/bin/"
printf '#!/bin/sh\nexit 1\n' > "$tmp/bin/openssl"
cat > "$tmp/bin/curl" <<EOF
#!/bin/sh
for arg; do
  case \$arg in https:*) url=\$arg ;; esac
  if [ "\${last:-}" = -o ]; then out=\$arg; fi
  last=\$arg
done
case \$url in *api.github.com*) cp "$tmp/latest.json" "\$out" ;; *) cp "$tmp/release/\${url##*/}" "\$out" ;; esac
EOF
chmod +x "$tmp/bin"/*
for file in "$name.tar.gz" SHA256SUMS.txt SHA256SUMS.txt.sig; do
  echo "\"browser_download_url\": \"https://github.com/teamBuzzle/cozzle/releases/download/v1.10.0/$file\""
done > "$tmp/latest.json"
for file in cozzle cozzle-cli; do printf '#!/bin/sh\n' > "$tmp/release/$name/$file"; done
chmod +x "$tmp/release/$name"/cozzle*
echo icon > "$tmp/release/$name/cozzle.png"
echo "Exec=cozzle" > "$tmp/release/$name/cozzle.desktop"
: > "$tmp/release/SHA256SUMS.txt.sig"
installs() { # <folder>; installs the stand-in release into it
  (cd "$tmp/release" && tar -czf "$name.tar.gz" "$name" && sha256sum "$name.tar.gz" > SHA256SUMS.txt)
  SYSTEM=Linux MACHINE=x86_64 PREFIX=/usr DESTDIR="$1" PATH="$tmp/bin:$PATH" sh "$install" > "$tmp/log" 2>&1 \
    && [ -x "$1/usr/bin/cozzle" ] || { echo "check-install: the install failed" >&2; cat "$tmp/log" >&2; exit 1; }
}
# A release from before the notices.
installs "$tmp/old"
[ ! -e "$tmp/old/usr/share/licenses" ] || { echo "check-install: notices from nowhere" >&2; exit 1; }
mkdir "$tmp/release/$name/licenses"
echo own > "$tmp/release/$name/licenses/LICENSE"
echo others > "$tmp/release/$name/licenses/THIRD-PARTY-NOTICES.txt"
installs "$tmp/new"
for file in LICENSE THIRD-PARTY-NOTICES.txt; do
  cmp "$tmp/release/$name/licenses/$file" "$tmp/new/usr/share/licenses/cozzle/$file" \
    || { echo "check-install: $file was not installed" >&2; exit 1; }
done
echo "check-install: passed"
