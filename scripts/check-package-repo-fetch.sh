#!/bin/sh
# Tests scripts/package-repo-fetch.sh with made-up releases, a throwaway signing key and stand-ins for gh
# and curl. Needs openssl 3, sha256sum and jq.
set -eu
src=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir "$tmp/scripts" "$tmp/bin" "$tmp/releases"
cp "$src/package-repo-fetch.sh" "$tmp/scripts/"
openssl genpkey -algorithm ed25519 -out "$tmp/key.pem"
openssl pkey -in "$tmp/key.pem" -pubout > "$tmp/scripts/install.sh"

# gh api lists $TAGS, the newest by date first; gh release download <tag> -R <repo> -D <dir> copies that release.
cat > "$tmp/bin/gh" <<EOF
#!/bin/sh
if [ "\$1" = api ]; then
  printf '%s\n' \$TAGS | jq -nR '[inputs | {tag_name: ., draft: false, prerelease: false, assets: [{name: "a.deb"}]}]' | jq -r "\$4"
else cp -R "$tmp/releases/\$3" "\$7"; fi
EOF
# curl ... -o <file> ... answers with \$LIVE, or 404 without it.
cat > "$tmp/bin/curl" <<'EOF'
#!/bin/sh
while [ "$1" != -o ]; do shift; done
case $LIVE in "") printf 404 ;; down) printf 500 ;; *) echo "$LIVE" > "$2"; printf 200 ;; esac
EOF
chmod +x "$tmp/bin/gh" "$tmp/bin/curl"

release() { # <tag> <version in the file names>
  dir="$tmp/releases/$1"
  mkdir "$dir"
  for name in "cozzle-$2-1.aarch64.rpm" "cozzle-$2-1.x86_64.rpm" "cozzle_$2-1_amd64.deb" "cozzle_$2-1_arm64.deb"; do
    echo "$name" > "$dir/$name"
  done
  sign "$1"
}
sign() { # <tag>
  (cd "$tmp/releases/$1" && rm -f SHA256SUMS.txt* && sha256sum ./* | sed 's|\./||' > "$tmp/sums" && mv "$tmp/sums" SHA256SUMS.txt)
  openssl pkeyutl -sign -inkey "$tmp/key.pem" -rawin -in "$tmp/releases/$1/SHA256SUMS.txt" -out "$tmp/releases/$1/SHA256SUMS.txt.sig"
}
fetch() { # <live version> <tags>
  rm -rf "$tmp/out"
  LIVE=$1 TAGS=$2 PATH="$tmp/bin:$PATH" sh "$tmp/scripts/package-repo-fetch.sh" "$tmp/out" > "$tmp/log" 2>&1
}
passes() { # <what> <live version> <tags>
  fetch "$2" "$3" || { echo "check-package-repo-fetch: refused $1" >&2; cat "$tmp/log" >&2; exit 1; }
}
refuses() { # <what> <expected message> <live version> <tags>
  ! fetch "$3" "$4" || { echo "check-package-repo-fetch: accepted $1" >&2; exit 1; }
  grep -q "$2" "$tmp/log" || { echo "check-package-repo-fetch: $1: another error" >&2; cat "$tmp/log" >&2; exit 1; }
}

release v0.9.0 0.9.0
release v0.10.0 0.10.0
passes "the first version" "" "v0.10.0 v0.9.0"
set -- "$tmp/out"/*.deb "$tmp/out"/*.rpm
[ $# -eq 8 ] || { echo "check-package-repo-fetch: $# packages instead of 8" >&2; exit 1; }
passes "a newer version" v0.9.0 "v0.10.0 v0.9.0"
passes "the same version" v0.10.0 "v0.10.0 v0.9.0"
refuses "an older version than the repository has" "older than v0.11.0" v0.11.0 "v0.10.0 v0.9.0"
refuses "an unreadable repository version" "answered 500" down "v0.10.0"
refuses "a strange repository version" "unexpected version in the repository" "<html>" "v0.10.0"

# By version, not by date, and never an odd tag. Both ways to ask give the same version.
newest() { # <expected> <live version> <tags>
  passes "$3" "$2" "$3"
  [ "$(cat "$tmp/out/VERSION")" = "$1" ] || { echo "check-package-repo-fetch: wrong VERSION for $3" >&2; exit 1; }
  [ "$(TAGS=$3 PATH="$tmp/bin:$PATH" sh "$tmp/scripts/package-repo-fetch.sh" --newest)" = "$1" ] \
    || { echo "check-package-repo-fetch: wrong --newest for $3" >&2; exit 1; }
}
release v0.9.1 0.9.1
newest v0.10.0 v0.10.0 "v0.9.1 v0.10.0 v0.9.0"
newest v0.10.0 v0.10.0 "v0.9.1 v0.9.0 v0.10.0"
[ ! -e "$tmp/out/cozzle_0.9.0-1_amd64.deb" ]
newest v0.10.0 "" "v99.0.0-rc1 v99 nightly v99.0.0.1 v099.0.0 v0.10.0"
refuses "only odd tags" "no release has" "" "v99.0.0-rc1 nightly"
refuses "a patch of an older line alone" "older than v0.10.0" v0.10.0 v0.9.1
[ ! -e "$tmp/out/VERSION" ] || { echo "check-package-repo-fetch: VERSION after a refusal" >&2; exit 1; }

release v0.12.0 0.9.0
refuses "an old release under a new tag" "signed list does not name exactly" "" v0.12.0
release v0.13.0 0.13.0
rm "$tmp/releases/v0.13.0/cozzle_0.13.0-1_arm64.deb"
refuses "a missing file" "release does not have exactly" "" v0.13.0
sign v0.13.0
refuses "a missing package" "signed list does not name exactly" "" v0.13.0
release v0.14.0 0.14.0
echo extra > "$tmp/releases/v0.14.0/other_0.14.0-1_amd64.deb"
refuses "an extra file" "release does not have exactly" "" v0.14.0
sign v0.14.0
refuses "an extra package" "signed list does not name exactly" "" v0.14.0
release v0.15.0 0.15.0
echo changed > "$tmp/releases/v0.15.0/cozzle_0.15.0-1_arm64.deb"
refuses "a changed file" "checksum mismatch" "" v0.15.0
release v0.16.0 0.16.0
echo >> "$tmp/releases/v0.16.0/SHA256SUMS.txt"
refuses "a changed list" "signature check" "" v0.16.0
echo "check-package-repo-fetch: passed"
