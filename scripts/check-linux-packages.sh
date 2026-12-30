#!/bin/sh
# Container test of the Linux packages and their repositories. Nothing is compiled: it packages an
# unpacked Linux release (default: the newest GitHub release for this machine's architecture,
# fetched with `gh`).
#
#   scripts/check-linux-packages.sh [unpacked release dir, named cozzle-<tag>-linux-<arch>]
#
# 1. Builds the .deb and .rpm at the real version and at 99.0.0 (scripts/package-linux.sh).
# 2. Lints them: lintian and rpmlint with no error or warning left.
# 3. Builds signed repositories with a throwaway key (scripts/package-repo.sh) and serves them
#    over HTTP on a private Docker network.
# 4. On each distribution image: adds the repository the way the user docs say, installs cozzle
#    with hard dependencies only, runs it, compares the installed files, upgrades to 99.0.0,
#    removes it, and checks that an index signed by another key is refused, and so is one that was
#    changed after it was signed.
# A container has no display, so this cannot check that the window opens; it checks that the
# executables load all their libraries and that the CLI runs.
# Needs docker. Everything it starts is named cozzle-pkgcheck-<pid>-* and removed on exit.
set -eu

# The newest Fedora and the oldest one still supported; raise the number when it reaches end of life.
APT_IMAGES="ubuntu:24.04 ubuntu:26.04 debian:stable"
DNF_IMAGES="fedora:latest fedora:44"

root=$(cd "$(dirname "$0")/.." && pwd)
arch=$(uname -m | sed 's/^arm64$/aarch64/; s/^amd64$/x86_64/')
id="cozzle-pkgcheck-$$"
# Under target/ (git-ignored): some Docker setups can only mount folders below the home folder.
work="$root/target/pkgtest/$id"
log="$root/target/pkgtest/check-linux-packages.log"
mkdir -p "$work"
: > "$log"

# Downloads that had to be tried again since the last result, so that the job's page shows a slow mirror. The
# rest of the output is in the log, which is kept only when the check fails.
shown=0
retries() {
  count=$(grep -cE '^(apt|dnf): try [0-9]+ failed$' "$log" || true)
  if [ "$count" -gt "$shown" ]; then
    grep -E '^(apt|dnf): try [0-9]+ failed$' "$log" | tail -n "$((count - shown))" | sed 's/^/RETRY: /'
  fi
  shown=$count
}
fail() { retries; echo "FAIL: $*" >&2; echo "log: $log" >&2; tail -n 30 "$log" >&2; exit 1; }
pass() { retries; echo "PASS: $*"; }

cleanup() {
  trap - EXIT HUP INT TERM
  # Files written by root inside the containers: remove them there.
  docker exec "$id-repo" sh -c 'rm -rf /work/* /work/.[!.]*' >/dev/null 2>&1 || true
  docker ps -aq --filter "name=$id-" | while read -r c; do docker rm -f "$c" >/dev/null 2>&1 || true; done
  docker network rm "$id" >/dev/null 2>&1 || true
  rm -rf "$work"
}
trap cleanup EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM

if [ $# -ge 1 ]; then
  rel=$(cd "$1" && pwd)
else
  mkdir "$work/dl"
  gh release download -R teamBuzzle/cozzle -p "cozzle-*-linux-$arch.tar.gz" -D "$work/dl" >> "$log" 2>&1 \
    || fail "could not download the newest release"
  tar -xzf "$work/dl"/*.tar.gz -C "$work/dl"
  rel=$(ls -d "$work/dl"/cozzle-*-linux-"$arch")
fi
name=$(basename "$rel")
case $name in
  cozzle-v*-linux-"$arch") ;;
  *) fail "expected a folder named cozzle-<tag>-linux-$arch, got $name" ;;
esac
version=${name#cozzle-v}
version=${version%-linux-"$arch"}
# The release workflow puts these in; the last release may be from before it did.
if [ ! -d "$rel/licenses" ]; then
  mkdir "$rel/licenses"
  cp "$root/LICENSE" "$rel/licenses/"
  "$root/scripts/third-party-notices.py" "$rel/licenses/THIRD-PARTY-NOTICES.txt" "$arch-unknown-linux-gnu"
fi
case $arch in x86_64) deb_arch=amd64 ;; *) deb_arch=arm64 ;; esac

# Put before the scripts that run in the containers. A mirror in the middle of a sync gives missing or
# wrong files for a moment, so a download gets three tries. Error-Mode: a half update is a failure.
# Our own package is only downloaded with it and installed without, so that it has to install at once.
apt_get='apt_get() { # <options and packages>
  try=1
  until apt-get update -q -o APT::Update::Error-Mode=any \
    && apt-get install -y -q --no-install-recommends "$@"; do
    [ "$try" -lt 3 ] || return 1
    echo "apt: try $try failed"
    try=$((try + 1))
    sleep 45
  done
}'
# The same for Fedora. dnf waits on a mirror that sends 1000 bytes a second (minrate), which once took half an
# hour. Below 100 kB/s for 20 s it now goes on to the next mirror, and one try ends after 4 minutes. Only the
# download is repeated and cut off; what it got stays in the cache, and the caller installs it once. Status 75
# says that the download failed, so that it is not reported as a fault of the package.
dnf_opts='--setopt=timeout=20 --setopt=minrate=100k --setopt=max_parallel_downloads=10'
dnf_get="dnf_get() { # <dnf command and packages>
  try=1
  until timeout 240 dnf -y $dnf_opts \"\$@\" --downloadonly; do
    echo \"dnf: try \$try failed\"
    [ \"\$try\" -lt 3 ] || return 75
    try=\$((try + 1))
    sleep 15
  done
}"
# Says why a Fedora step failed. Either way it is a failure.
dnf_failed() { # <status> <what failed> <file with dnf's output>
  [ "$1" != 75 ] || fail "could not download Fedora packages in 3 tries, which says nothing about the cozzle package ($2): $(grep -v '^dnf: try' "$3" | grep . | tail -n 1)"
  fail "$2"
}

docker network create "$id" >> "$log"
# The builder: packages, signs and serves. Its tools are the ones the publish workflow installs.
docker run -d --name "$id-repo" --network "$id" --network-alias repo \
  -v "$root:/src:ro" -v "$rel:/rel/$name:ro" -v "$work:/work" ubuntu:24.04 sleep infinity >> "$log"
builder() { { echo "$apt_get"; cat; } | docker exec -i -e DEBIAN_FRONTEND=noninteractive "$id-repo" sh -eu >> "$log" 2>&1; }

builder <<EOF || fail "could not prepare the builder container"
apt_get apt-utils createrepo-c rpm gnupg python3 curl ca-certificates xz-utils
/src/scripts/package-linux.sh /rel/$name $version $arch /work/pkg
mkdir /work/both && cp /work/pkg/* /work/both/
/src/scripts/package-linux.sh /rel/$name 99.0.0 $arch /work/both
EOF
[ -f "$work/pkg/cozzle_$version-1_$deb_arch.deb" ] && [ -f "$work/pkg/cozzle-$version-1.$arch.rpm" ] \
  || fail "package-linux.sh did not write the expected file names"
pass "built cozzle_$version-1_$deb_arch.deb ($(wc -c < "$work/pkg/cozzle_$version-1_$deb_arch.deb" | tr -d ' ') bytes) and cozzle-$version-1.$arch.rpm ($(wc -c < "$work/pkg/cozzle-$version-1.$arch.rpm" | tr -d ' ') bytes)"

docker run --rm --name "$id-lintian" -v "$work/pkg:/pkg:ro" -e DEBIAN_FRONTEND=noninteractive debian:stable sh -euc "$apt_get"'
  apt_get lintian
  lintian --allow-root --fail-on error,warning /pkg/*.deb' >> "$log" 2>&1 || fail "lintian reported errors or warnings"
pass "lintian: no errors or warnings (debian:stable)"
docker run --rm --name "$id-rpmlint" -v "$work/pkg:/pkg:ro" -v "$root/packaging/linux:/cfg:ro" fedora:latest sh -euc "$dnf_get"'
  dnf_get install rpmlint
  dnf -y -q install rpmlint || exit 76
  rpmlint --strict -c /cfg/rpmlint.toml /pkg/*.rpm || exit 1' > "$work/rpmlint.out" 2>&1 || {
  status=$?
  cat "$work/rpmlint.out" >> "$log"
  [ "$status" != 76 ] || fail "rpmlint could not be installed"
  dnf_failed "$status" "rpmlint reported errors or warnings" "$work/rpmlint.out"
}
cat "$work/rpmlint.out" >> "$log"
pass "rpmlint: $(tail -n 1 "$work/rpmlint.out" | sed 's/;.*//; s/^ *//')"

# Two throwaway keys: the repository key (with a passphrase, as in production) and a stranger's.
# Four sites: `one` holds the real version, `two` adds 99.0.0, `bad` is signed by the stranger
# but still offers the real public key, like a tampered mirror. `changed` keeps the real signatures,
# but its apt package lists and its repomd.xml were changed after signing, at the same size.
builder <<EOF || fail "could not build the test repositories"
umask 077
mkdir /root/key /root/stranger
head -c 24 /dev/urandom | base64 > /root/passphrase
GNUPGHOME=/root/key gpg --batch -q --pinentry-mode loopback --passphrase-file /root/passphrase \
  --quick-generate-key "cozzle package test" rsa4096 sign 1d
GNUPGHOME=/root/stranger gpg --batch -q --pinentry-mode loopback --passphrase "" \
  --quick-generate-key "stranger" rsa4096 sign 1d
fpr() { GNUPGHOME=\$1 gpg --batch --with-colons --list-secret-keys | awk -F: '\$1 == "fpr" { print \$10; exit }'; }
umask 022
export COZZLE_REPO_URL=http://repo
GNUPGHOME=/root/key COZZLE_SIGNING_FPR=\$(fpr /root/key) COZZLE_SIGNING_PASSPHRASE_FILE=/root/passphrase \
  /src/scripts/package-repo.sh /work/pkg /work/one
GNUPGHOME=/root/key COZZLE_SIGNING_FPR=\$(fpr /root/key) COZZLE_SIGNING_PASSPHRASE_FILE=/root/passphrase \
  /src/scripts/package-repo.sh /work/both /work/two
GNUPGHOME=/root/stranger COZZLE_SIGNING_FPR=\$(fpr /root/stranger) /src/scripts/package-repo.sh /work/pkg /work/bad
cp /work/one/cozzle.asc /work/bad/cozzle.asc
cp -a /work/one /work/changed
find /work/changed/apt/dists -type f -path '*/binary-*' > /root/lists
[ -s /root/lists ]
while read -r list; do printf tampered | dd of="\$list" bs=1 seek=64 conv=notrunc status=none; done < /root/lists
sed -i 's/<revision>./<revision>x/' /work/changed/rpm/repodata/repomd.xml
! cmp -s /work/one/rpm/repodata/repomd.xml /work/changed/rpm/repodata/repomd.xml || exit 1
ln -s one /work/www
EOF
docker exec -d "$id-repo" python3 -m http.server 80 --directory /work/www
serve() { docker exec "$id-repo" ln -sfn "$1" /work/www; }
pass "built signed repositories (apt + rpm) with a throwaway RSA 4096 key; site with 2 versions: $(du -sk "$work/two" | cut -f1) KiB"

# Runs a script in the image's container; its output goes to the log.
in_box() { { echo "$apt_get"; echo "$dnf_get"; cat; } | docker exec -i -e DEBIAN_FRONTEND=noninteractive "$box" sh -eu >> "$log" 2>&1; }
# Prints one value from the container.
ask() { docker exec "$box" sh -c "$1" 2>> "$log" | tr -d '\r'; }

common="/usr/bin/cozzle
/usr/bin/cozzle-cli
/usr/bin/cozzle-hook-linux-$arch
/usr/share/applications/cozzle.desktop
/usr/share/icons/hicolor/512x512/apps/cozzle.png
/usr/share/licenses/cozzle/LICENSE
/usr/share/licenses/cozzle/THIRD-PARTY-NOTICES.txt"

# Checks shared by both families once the package is installed. $1 lists the package's files.
check_installed() {
  got=$(ask "$1" | sort)
  [ "$got" = "$(printf '%s\n' "$expected" | sort)" ] || { echo "$got" >> "$log"; fail "$image: unexpected file list"; }
  pass "$image: the package owns exactly the $(printf '%s\n' "$expected" | wc -l | tr -d ' ') expected files"
  missing=$(ask "ldd /usr/bin/cozzle /usr/bin/cozzle-cli | grep 'not found' || true")
  [ -z "$missing" ] || fail "$image: missing libraries: $missing"
  pass "$image: ldd finds every library of cozzle and cozzle-cli (hard dependencies only)"
  # Neither executable has a mode that works without the app or a display, so a start is enough:
  # the loader must resolve every library, and what the program then says is shown.
  for exe in "cozzle-cli --version" "cozzle --version"; do
    said=$(ask "timeout 20 $exe 2>&1 | head -n 1; true")
    case $said in
      *"error while loading shared libraries"* | *"not found"*) fail "$image: $exe -> $said" ;;
    esac
    pass "$image: $exe starts (no display) -> ${said:-no output}"
  done
}

check_gone() { # <query that prints something only when the package is installed>
  left=$(ask "for f in $(printf '%s ' $expected); do [ ! -e \$f ] || echo \$f; done")
  [ -z "$left" ] || fail "$image: files left after removal: $left"
  [ -z "$(ask "$1")" ] || fail "$image: the package is still installed"
  pass "$image: removed; no package file is left"
}

check_apt() {
  image=$1
  box="$id-$(echo "$image" | tr ':/.' '---')"
  expected="$common
/usr/share/doc/cozzle/changelog.Debian.gz
/usr/share/doc/cozzle/copyright
/usr/share/lintian/overrides/cozzle"
  serve one
  docker run -d --name "$box" --network "$id" "$image" sleep infinity >> "$log"
  in_box <<'EOF' || fail "$image: adding the repository or installing failed"
apt_get ca-certificates curl
install -d -m 0755 /etc/apt/keyrings
curl -fsSL http://repo/cozzle.asc -o /etc/apt/keyrings/cozzle.asc
cat > /etc/apt/sources.list.d/cozzle.sources <<SRC
Types: deb
URIs: http://repo/apt
Suites: stable
Components: main
Signed-By: /etc/apt/keyrings/cozzle.asc
SRC
apt_get --download-only cozzle
apt-get install -y -q --no-install-recommends cozzle
EOF
  got=$(ask "dpkg-query -W -f '\${Version}' cozzle")
  [ "$got" = "$version-1" ] || fail "$image: installed version is '$got'"
  pass "$image: apt-get install --no-install-recommends cozzle -> $got"
  check_installed "dpkg -L cozzle | while read -r f; do [ -d \"\$f\" ] || echo \"\$f\"; done"
  serve two
  in_box <<'EOF' || fail "$image: upgrade failed"
apt_get --download-only --only-upgrade cozzle
apt-get install -y -q --only-upgrade --no-install-recommends cozzle
EOF
  got=$(ask "dpkg-query -W -f '\${Version}' cozzle")
  [ "$got" = 99.0.0-1 ] || fail "$image: version after the upgrade is '$got'"
  pass "$image: apt upgrade $version-1 -> $got"
  in_box <<'EOF' || fail "$image: purge failed"
apt-get purge -y -q cozzle
EOF
  check_gone "dpkg-query -W -f '\${Status}' cozzle 2>/dev/null | grep 'ok installed' || true"
  refused_by_apt bad "index signed by another key" 'NO_PUBKEY|not signed|BADSIG|Missing key'
  # With the address, because a mirror of the distribution in the middle of a sync gives the same error.
  refused_by_apt changed "package list changed after signing" 'http://repo/.*(Hash Sum mismatch|unexpected size)'
  docker rm -f "$box" >> "$log"
}

refused_by_apt() { # <site> <what is wrong with it> <what apt says>
  serve "$1"
  refused=$(ask "rm -rf /var/lib/apt/lists/*; apt-get update 2>&1 | grep -m1 -E '$3' || true")
  [ -n "$refused" ] || fail "$image: apt did not refuse: $2"
  ask "apt-get install -y --no-install-recommends cozzle >/dev/null 2>&1 || true" > /dev/null
  [ -z "$(ask "dpkg-query -W -f '\${Status}' cozzle 2>/dev/null | grep 'ok installed' || true")" ] || fail "$image: apt installed cozzle: $2"
  pass "$image: $2 is refused -> $refused"
}

check_dnf() {
  image=$1
  box="$id-$(echo "$image" | tr ':/.' '---')"
  expected="$common"
  serve one
  docker run -d --name "$box" --network "$id" "$image" sleep infinity >> "$log"
  in_box <<'EOF' || dnf_failed $? "$image: adding the repository or installing failed" "$log"
curl -fsSL http://repo/rpm/cozzle.repo -o /etc/yum.repos.d/cozzle.repo
dnf_get install --setopt=install_weak_deps=False cozzle
dnf -y install --setopt=install_weak_deps=False cozzle
EOF
  got=$(ask "rpm -q --qf '%{VERSION}-%{RELEASE}' cozzle")
  [ "$got" = "$version-1" ] || fail "$image: installed version is '$got'"
  pass "$image: dnf install cozzle (no weak dependencies, gpgcheck and repo_gpgcheck on) -> $got"
  check_installed "rpm -ql cozzle | grep -v '/\\.build-id'"
  serve two
  in_box <<'EOF' || dnf_failed $? "$image: upgrade failed" "$log"
dnf_get upgrade --refresh cozzle
dnf -y upgrade cozzle
EOF
  got=$(ask "rpm -q --qf '%{VERSION}-%{RELEASE}' cozzle")
  [ "$got" = 99.0.0-1 ] || fail "$image: version after the upgrade is '$got'"
  pass "$image: dnf upgrade $version-1 -> $got"
  in_box <<'EOF' || fail "$image: remove failed"
dnf -y remove cozzle
EOF
  check_gone "rpm -q cozzle 2>/dev/null | grep '^cozzle-' || true"
  refused_by_dnf bad "index signed by another key"
  refused_by_dnf changed "index changed after signing"
  docker rm -f "$box" >> "$log"
}

refused_by_dnf() { # <site> <what is wrong with it>
  serve "$1"
  # A slow Fedora mirror can end a try before dnf gets to our index, so no refusal means another try.
  refused=
  for _ in 1 2 3; do
    refused=$(ask "dnf clean all >/dev/null 2>&1; timeout 240 dnf -y $dnf_opts install --setopt=install_weak_deps=False cozzle 2>&1 | grep -m1 -i -E 'signature|gpg|pgp' || true")
    [ -z "$refused" ] || break
    [ -z "$(ask "rpm -q cozzle 2>/dev/null | grep '^cozzle-' || true")" ] || break
    echo "RETRY: $image: dnf ended before it refused the index"
  done
  [ -n "$refused" ] || fail "$image: dnf did not refuse: $2"
  [ -z "$(ask "rpm -q cozzle 2>/dev/null | grep '^cozzle-' || true")" ] || fail "$image: dnf installed cozzle: $2"
  pass "$image: $2 is refused -> $refused"
}

for image in $APT_IMAGES; do check_apt "$image"; done
for image in $DNF_IMAGES; do check_dnf "$image"; done
pass "all images: $APT_IMAGES $DNF_IMAGES ($arch)"
