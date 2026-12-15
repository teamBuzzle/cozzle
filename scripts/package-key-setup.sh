#!/bin/sh
# One-time setup by the owner: creates the key that signs the Linux package repositories, stores
# it in the secrets of teamBuzzle/cozzle-packages and writes a backup.
#
#   scripts/package-key-setup.sh [--rotate] <new-backup-dir>
#
# - RSA 4096, signing only, expires in 5 years, protected by a random passphrase.
# - Secrets (sent on stdin, never shown): COZZLE_PACKAGES_GPG_KEY, COZZLE_PACKAGES_GPG_PASSPHRASE.
# - <new-backup-dir> must not exist and must be outside any git repository. It receives the
#   private key, the passphrase and a revocation certificate (0700 folder, 0600 files).
#   Move it to offline storage, then delete it from this machine.
# - Refuses when the secrets already exist; --rotate replaces them (lost or exposed key).
# Prints only the fingerprint and the expiry date. Needs gpg, gh (signed in as an admin of the
# repository) and openssl. COZZLE_PACKAGES_REPO and COZZLE_SIGNING_UID override the defaults.
set -eu

REPO=${COZZLE_PACKAGES_REPO:-teamBuzzle/cozzle-packages}
# A name without a mailbox: there is no address that receives mail for this key.
uid=${COZZLE_SIGNING_UID:-cozzle packages (https://github.com/teamBuzzle/cozzle)}

fail() { echo "package-key-setup: $*" >&2; exit 1; }

rotate=
if [ "${1:-}" = --rotate ]; then rotate=1; shift; fi
[ $# -eq 1 ] || fail "usage: package-key-setup.sh [--rotate] <new-backup-dir>"
backup=$1
for tool in gpg gh openssl; do
  command -v "$tool" >/dev/null 2>&1 || fail "$tool is required"
done
[ ! -e "$backup" ] || fail "$backup already exists"
parent=$(cd "$(dirname "$backup")" 2>/dev/null && pwd) || fail "the parent folder of $backup does not exist"
if git -C "$parent" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  fail "$backup is inside a git repository; choose a folder outside any repository"
fi

names=$(gh secret list -R "$REPO" --json name --jq '.[].name') || fail "cannot read the secrets of $REPO"
if [ -z "$rotate" ] && printf '%s\n' "$names" | grep -q '^COZZLE_PACKAGES_GPG_'; then
  fail "$REPO already has a signing key; use --rotate only when it is lost or exposed"
fi

umask 077
work=$(mktemp -d)
export GNUPGHOME="$work/gnupg"
# The agent holds the unlocked key in memory, so stop it before its folder goes.
trap 'gpgconf --kill all >/dev/null 2>&1 || true; rm -rf "$work"' EXIT
mkdir "$GNUPGHOME"
openssl rand -base64 32 > "$work/passphrase"
gpg --batch --quiet --pinentry-mode loopback --passphrase-file "$work/passphrase" \
  --quick-generate-key "$uid" rsa4096 sign 5y 2>/dev/null || fail "could not create the key"
fpr=$(gpg --batch --with-colons --list-secret-keys | awk -F: '$1 == "fpr" { print $10; exit }')
[ ${#fpr} -eq 40 ] || fail "could not read the new key's fingerprint"
gpg --batch --quiet --pinentry-mode loopback --passphrase-file "$work/passphrase" \
  --armor --output "$work/private-key.asc" --export-secret-keys "$fpr"
[ -s "$GNUPGHOME/openpgp-revocs.d/$fpr.rev" ] || fail "gpg wrote no revocation certificate"

# The backup first: if a secret upload fails, the key that may already be stored is not lost.
mkdir "$backup"
cp "$work/private-key.asc" "$work/passphrase" "$backup/"
cp "$GNUPGHOME/openpgp-revocs.d/$fpr.rev" "$backup/revocation-certificate.asc"
gpg --batch --armor --export "$fpr" > "$backup/cozzle.asc"

gh secret set COZZLE_PACKAGES_GPG_KEY -R "$REPO" < "$work/private-key.asc" >/dev/null \
  || fail "could not store COZZLE_PACKAGES_GPG_KEY"
gh secret set COZZLE_PACKAGES_GPG_PASSPHRASE -R "$REPO" < "$work/passphrase" >/dev/null \
  || fail "could not store COZZLE_PACKAGES_GPG_PASSPHRASE"

expires=$(gpg --batch --with-colons --list-keys "$fpr" | awk -F: '$1 == "pub" { print $7; exit }')
echo "Fingerprint: $fpr"
echo "Expires:     $(date -u -d "@$expires" +%Y-%m-%d 2>/dev/null || date -u -r "$expires" +%Y-%m-%d)"
echo "Backup:      $backup (private key, passphrase, revocation certificate)"
echo "Next: move the backup to offline storage and delete it from this machine, then run"
echo "  gh workflow run publish.yml -R $REPO"
