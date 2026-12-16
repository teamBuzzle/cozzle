#!/bin/sh
# Builds the static site of the cozzle package repositories from a folder of .deb and .rpm files:
#
#   scripts/package-repo.sh <dir with .deb/.rpm> <out-dir>
#
#   <out-dir>/apt/   pool/ and dists/stable/ (Packages, by-hash, Release, InRelease, Release.gpg)
#   <out-dir>/rpm/   packages/*.rpm (signed), repodata/ (repomd.xml.asc), cozzle.repo
#   <out-dir>/cozzle.asc   the public key, exported from the keyring
#
# Needs apt-ftparchive (apt-utils), createrepo_c, rpmsign (rpm) and gpg.
#   COZZLE_SIGNING_FPR              fingerprint of the signing key; its secret key is in GNUPGHOME
#   COZZLE_SIGNING_PASSPHRASE_FILE  optional file holding the key's passphrase
#   COZZLE_REPO_URL                 where the site is served (default below)
# This script never creates a key and never prints key material.
set -eu

fail() { echo "package-repo: $*" >&2; exit 1; }

[ $# -eq 2 ] || fail "usage: package-repo.sh <dir with .deb/.rpm> <out-dir>"
in=$(cd "$1" && pwd)
base=${COZZLE_REPO_URL:-https://teambuzzle.github.io/cozzle-packages}
base=${base%/}
fpr=${COZZLE_SIGNING_FPR:-}
case $fpr in
  *[!0-9A-Fa-f]* | "") fail "COZZLE_SIGNING_FPR must be the 40-digit fingerprint of the signing key" ;;
esac
[ ${#fpr} -eq 40 ] || fail "COZZLE_SIGNING_FPR must be the 40-digit fingerprint of the signing key"
pass=${COZZLE_SIGNING_PASSPHRASE_FILE:-}
[ -z "$pass" ] || [ -r "$pass" ] || fail "cannot read COZZLE_SIGNING_PASSPHRASE_FILE"
for tool in apt-ftparchive createrepo_c rpmsign gpg gzip xz sha256sum; do
  command -v "$tool" >/dev/null 2>&1 || fail "$tool is required"
done
gpg --batch --list-secret-keys "$fpr" >/dev/null 2>&1 || fail "no secret key $fpr in the keyring"
ls "$in"/*.deb >/dev/null 2>&1 || fail "no .deb in $in"
ls "$in"/*.rpm >/dev/null 2>&1 || fail "no .rpm in $in"

mkdir -p "$2"
out=$(cd "$2" && pwd)
[ -z "$(ls -A "$out")" ] || fail "$out is not empty"

# gpg reads the passphrase from the file itself; it is never an argument or in the environment.
sign() { # <gpg arguments...>
  if [ -n "$pass" ]; then
    gpg --batch --yes --pinentry-mode loopback --passphrase-file "$pass" \
      --local-user "$fpr!" --digest-algo SHA512 "$@"
  else
    gpg --batch --yes --local-user "$fpr!" --digest-algo SHA512 "$@"
  fi
}

gpg --batch --armor --export "$fpr" > "$out/cozzle.asc"

# apt
pool=pool/main/c/cozzle
mkdir -p "$out/apt/$pool"
cp "$in"/*.deb "$out/apt/$pool/"
cd "$out/apt"
for arch in amd64 arm64; do
  dir="dists/stable/main/binary-$arch"
  mkdir -p "$dir"
  apt-ftparchive --arch "$arch" packages pool > "$dir/Packages"
  gzip -9 -n -k "$dir/Packages"
  xz -k "$dir/Packages"
done
apt-ftparchive \
  -o APT::FTPArchive::Release::Origin=cozzle \
  -o APT::FTPArchive::Release::Label=cozzle \
  -o APT::FTPArchive::Release::Suite=stable \
  -o APT::FTPArchive::Release::Codename=stable \
  -o APT::FTPArchive::Release::Components=main \
  -o "APT::FTPArchive::Release::Architectures=amd64 arm64" \
  -o APT::FTPArchive::Release::Acquire-By-Hash=yes \
  release dists/stable > "$out/Release.new"
mv "$out/Release.new" dists/stable/Release
# by-hash copies, so a client never pairs a new Release with an old index while the site changes.
for file in dists/stable/main/binary-*/Packages*; do
  dir="$(dirname "$file")/by-hash/SHA256"
  mkdir -p "$dir"
  cp "$file" "$dir/$(sha256sum "$file" | cut -d' ' -f1)"
done
sign --clearsign --output dists/stable/InRelease dists/stable/Release
sign --armor --detach-sign --output dists/stable/Release.gpg dists/stable/Release

# rpm
mkdir -p "$out/rpm/packages"
cp "$in"/*.rpm "$out/rpm/packages/"
cd "$out/rpm"
# rpm's default gpg path does not exist on every system, so name the gpg found on PATH.
extra="--batch"
[ -z "$pass" ] || extra="--batch --pinentry-mode loopback --passphrase-file $pass"
rpmsign --define "__gpg $(command -v gpg)" --define "_gpg_name $fpr" --define "_gpg_digest_algo sha512" \
  --define "_gpg_sign_cmd_extra_args $extra" --addsign packages/*.rpm >/dev/null
createrepo_c --quiet .
sign --armor --detach-sign --output repodata/repomd.xml.asc repodata/repomd.xml
cat > cozzle.repo <<EOF
[cozzle]
name=cozzle
baseurl=$base/rpm
enabled=1
gpgcheck=1
repo_gpgcheck=1
gpgkey=$base/cozzle.asc
EOF

cat > "$out/index.html" <<EOF
<!doctype html>
<meta charset="utf-8">
<title>cozzle package repositories</title>
<h1>cozzle package repositories</h1>
<p>apt: <code>$base/apt</code> (suite <code>stable</code>, component <code>main</code>).
rpm: <a href="rpm/cozzle.repo">rpm/cozzle.repo</a>. Signing key: <a href="cozzle.asc">cozzle.asc</a>.</p>
<p>Install steps and source: <a href="https://github.com/teamBuzzle/cozzle">github.com/teamBuzzle/cozzle</a>.</p>
EOF

# Check what was just signed against the exported public key alone.
check=$(mktemp -d)
trap 'rm -rf "$check"' EXIT
gpg --batch --quiet --no-default-keyring --keyring "$check/ring.kbx" --import "$out/cozzle.asc" 2>/dev/null
gpg --batch --no-default-keyring --keyring "$check/ring.kbx" --verify "$out/apt/dists/stable/InRelease" >/dev/null 2>&1 \
  || fail "InRelease does not verify with cozzle.asc"
gpg --batch --no-default-keyring --keyring "$check/ring.kbx" --verify "$out/rpm/repodata/repomd.xml.asc" \
  "$out/rpm/repodata/repomd.xml" >/dev/null 2>&1 || fail "repomd.xml.asc does not verify with cozzle.asc"
echo "package-repo: built $out for $base"
