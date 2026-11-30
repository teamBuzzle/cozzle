#!/bin/sh
# 릴리스 서명용 자체 서명 코드 서명 인증서(.p12)를 만든다.
#
#   scripts/make-signing-cert.sh <출력 폴더>
#
# Developer ID 없이도 릴리스마다 같은 인증서로 서명하면 macOS가 업데이트한 앱을 같은 앱으로 보고
# 알림·폴더 접근 권한을 다시 묻지 않는다. 한 번만 만들어 저장소 Secrets에 넣고 계속 쓴다(바꾸면 권한을 다시 묻는다).
# 비밀(키·비밀번호)은 0600 파일로만 쓰고 화면에 내지 않는다. 출력 폴더는 저장소 밖에 두고 커밋하지 않는다.
# 인증서에 OU(팀 ID)를 넣지 않는다. 앱 안 업데이터는 팀 ID가 없으면 번들 id로 같은 출처인지 본다.
set -eu

fail() { echo "make-signing-cert: $*" >&2; exit 1; }
[ $# -eq 1 ] || fail "usage: scripts/make-signing-cert.sh <output folder>"
out=$1
[ -e "$out" ] && fail "$out already exists; pick a new folder so an existing certificate is never overwritten"
command -v openssl >/dev/null 2>&1 || fail "openssl is required"

umask 077
mkdir -p "$out"
name="cozzle self-signed code signing"
key="$out/cozzle-signing.key"
cert="$out/cozzle-signing.pem"
p12="$out/cozzle-signing.p12"
pass="$out/cozzle-signing.p12.password"

openssl rand -hex 24 > "$pass"
# 코드 서명 용도만 갖는 리프 인증서. 오래 쓰도록 20년으로 둔다.
openssl req -x509 -newkey rsa:3072 -sha256 -days 7300 -nodes \
  -keyout "$key" -out "$cert" -subj "/CN=$name" \
  -addext "basicConstraints=critical,CA:false" \
  -addext "keyUsage=critical,digitalSignature" \
  -addext "extendedKeyUsage=critical,codeSigning" 2>/dev/null
# macOS의 security import는 새 기본 암호화(AES·PBKDF2) p12를 못 읽는 판이 있어 지원하면 옛 형식으로 묶는다.
legacy=
openssl pkcs12 -help 2>&1 | grep -q -- '-legacy' && legacy=-legacy
# shellcheck disable=SC2086
openssl pkcs12 -export $legacy -inkey "$key" -in "$cert" -name "$name" \
  -out "$p12" -passout "file:$pass"
base64 < "$p12" | tr -d '\n' > "$p12.base64"
rm -f "$key"

fingerprint=$(openssl x509 -in "$cert" -noout -fingerprint -sha256)
cat <<EOF
Created in $out (keep this folder private and out of git):
  cozzle-signing.p12            certificate and private key
  cozzle-signing.p12.base64     the same, base64 encoded for GitHub Secrets
  cozzle-signing.p12.password   its password
  cozzle-signing.pem            the public certificate
$fingerprint

Add the secrets (gh reads the values from the files, nothing is printed):
  gh secret set MACOS_SELF_SIGNED_P12_BASE64 -R teamBuzzle/cozzle < "$p12.base64"
  gh secret set MACOS_SELF_SIGNED_PASSWORD -R teamBuzzle/cozzle < "$pass"

The next release is signed with it. Keep a backup: a new certificate makes macOS ask for permissions again.
EOF
