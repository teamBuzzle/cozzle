#!/bin/sh
# Tests which release file scripts/install.sh takes, per system, with stand-ins for curl and uname: the
# file must carry the version of the release's tag. Then installs small stand-in archives on Linux paths in a
# temporary folder, with and without the license notices. Then compares the install page for agents
# (docs/AGENT_INSTALL.md) and the prompt that points to it with the files they name. Downloads nothing.
#   check-install.sh [--real]    --real: also install the latest Linux release, downloaded from GitHub, in the
#   temporary folder, with the signature check
set -eu
real=${1:-}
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

cd "$(dirname "$install")/.."
page=docs/AGENT_INSTALL.md
wrong() { echo "check-install: $1" >&2; exit 1; }
prompt() { sed -n '/^Install cozzle (https/,/^```$/p' "$1"; }
prompt README.md > "$tmp/prompt"
grep -q "/cozzle/main/$page " "$tmp/prompt" || wrong "the prompt in README.md does not name $page"
for file in README.*.md docs/wiki/Getting-Started.md docs/wiki/Getting-Started-ko.md; do
  prompt "$file" | cmp -s - "$tmp/prompt" || wrong "the install prompt in $file differs from README.md"
done
# Every file of this repository that the page links to, with its heading.
# shellcheck disable=SC2013 # links have no spaces
for link in $(grep -oE 'cozzle/(blob/)?main/[^) ]+|\]\(wiki/[^)]+' "$page" | sed -E 's#^cozzle/(blob/)?main/##; s#^\]\(#docs/#'); do
  file=${link%%#*}
  [ -f "$file" ] || wrong "$page links to $file, which does not exist"
  case $link in *#*) ;; *) continue ;; esac
  sed -n 's/^##* //p' "$file" | tr '[:upper:]' '[:lower:]' | sed 's/[^a-z0-9 -]//g; s/ /-/g' | grep -qx -- "${link#*#}" \
    || wrong "$page links to $link, a heading that does not exist"
done
# What the page tells the agent to look for in the script's output, and where the script installs.
for text in "Installed: " "Signature verified" "checking the SHA-256 checksum only" "checksum mismatch" \
  "signature check failed" "cozzle needs WebKitGTK 4.1" "cozzle install:" "Downloading " "cozzle-hook-linux-" \
  "applications/cozzle.desktop" "icons/hicolor/512x512/apps/cozzle.png" "licenses/cozzle"; do
  grep -qF -- "$text" "$page" || wrong "$page does not mention \"$text\""
  grep -qF -- "$text" "$install" || wrong "install.sh no longer has \"$text\", which $page names"
done
# shellcheck disable=SC2016 # literal text of both files
{ grep -qF 'cozzle-$tag-windows-x86_64.zip' "$page" && grep -qF 'cozzle-$TAG-windows-x86_64.zip' .github/workflows/release.yml; } \
  || wrong "the Windows zip has another name in $page than in release.yml"

if [ "$real" = --real ]; then
  # Only the API call gets a token, when there is one: runners share the small number of requests GitHub
  # allows without it. The library check is about the user's desktop, so ldconfig stays a stand-in.
  mkdir "$tmp/real"
  cp "$tmp/uname" "$tmp/ldconfig" "$tmp/real/"
  cat > "$tmp/real/curl" <<EOF
#!/bin/sh
case "\$*" in
  *api.github.com*) [ -z "\${GITHUB_TOKEN:-}" ] || set -- -H "Authorization: Bearer \$GITHUB_TOKEN" "\$@" ;;
esac
exec "$(command -v curl)" --retry 3 "\$@"
EOF
  chmod +x "$tmp/real/curl"
  if ! SYSTEM=Linux MACHINE=x86_64 PREFIX=/usr DESTDIR="$tmp/latest" PATH="$tmp/real:$PATH" sh "$install" > "$tmp/log" 2>&1 \
    || ! grep -q "^Signature verified$" "$tmp/log"; then
    cat "$tmp/log" >&2
    wrong "the latest release was not installed with a verified signature"
  fi
  for file in bin/cozzle bin/cozzle-cli bin/cozzle-hook-linux-x86_64 share/applications/cozzle.desktop; do
    [ -s "$tmp/latest/usr/$file" ] || wrong "the latest release has no $file"
  done
  grep -o "Downloading .*" "$tmp/log"
fi
echo "check-install: passed"
