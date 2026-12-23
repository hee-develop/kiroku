#!/usr/bin/env bash
# 코드 서명용 자체 서명 인증서를 한 번만 만들어 키체인에 넣고, 지문을 저장소에 적는다.
#
# 사용법: scripts/signing/create-identity.sh [--backup <p12 경로>] [--force-new]
#
#   --backup <경로>  개인 키를 비밀번호로 보호한 .p12 파일로도 내보낸다(비밀번호는 입력으로 받는다).
#   --force-new      저장소에 지문이 이미 있어도 새 인증서를 만든다. 모든 사용자가 권한을
#                    다시 허용해야 하므로 인증서를 잃어버려 되살릴 수 없을 때만 쓴다.
#
# 환경 변수 KIROKU_SIGNING_KEYCHAIN으로 대상 키체인을 바꿀 수 있다(기본은 로그인 키체인).
# 인증서와 개인 키는 저장소에 넣지 않는다. 저장소에 남는 것은 지문 파일 하나뿐이다.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=common.sh
source "$here/common.sh"

backup=""
force_new=0
while [ $# -gt 0 ]; do
  case "$1" in
    --backup)
      [ $# -ge 2 ] || { echo "--backup에는 경로가 필요합니다." >&2; exit 2; }
      backup="$2"
      shift 2
      ;;
    --force-new)
      force_new=1
      shift
      ;;
    -h | --help)
      sed -n '2,11p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *)
      echo "알 수 없는 인자: $1" >&2
      exit 2
      ;;
  esac
done

keychain="$(signing_keychain)"
if [ ! -f "$keychain" ]; then
  echo "오류: 키체인을 찾을 수 없습니다: $keychain" >&2
  exit 1
fi

expected="$(expected_fingerprint)"
existing="$(identity_hashes_in_keychain || true)"

# 1) 이미 있으면 만들지 않는다.
if [ -n "$existing" ] && [ "$force_new" -eq 0 ]; then
  count="$(printf '%s\n' "$existing" | wc -l | tr -d ' ')"
  if [ -n "$expected" ]; then
    if printf '%s\n' "$existing" | grep -qx "$expected"; then
      echo "서명 신원이 이미 있습니다. 새로 만들지 않습니다."
      echo "  이름: $KIROKU_SIGNING_NAME"
      echo "  지문: $expected"
      exit 0
    fi
    echo "오류: 키체인에 \"$KIROKU_SIGNING_NAME\" 신원이 있지만 저장소에 적힌 지문과 다릅니다." >&2
    echo "      저장소: $expected" >&2
    printf '%s\n' "$existing" | sed 's/^/      키체인: /' >&2
    echo "      저장소의 지문이 맞다면 백업한 개인 키를 복원하고, 키체인의 다른 인증서는 지워 주세요." >&2
    exit 1
  fi
  if [ "$count" -ne 1 ]; then
    echo "오류: 키체인에 \"$KIROKU_SIGNING_NAME\" 신원이 $count개 있습니다. 하나만 남기고 다시 실행해 주세요." >&2
    printf '%s\n' "$existing" | sed 's/^/      /' >&2
    exit 1
  fi
  printf '%s\n' "$existing" > "$KIROKU_FINGERPRINT_FILE.tmp"
  {
    echo "# Kiroku 서명 인증서의 SHA-1 지문. scripts/signing/create-identity.sh가 적는다."
    echo "# 이 인증서가 바뀌면 모든 사용자가 마이크 등의 권한을 다시 허용해야 한다(설계 문서 12.1)."
    cat "$KIROKU_FINGERPRINT_FILE.tmp"
  } > "$KIROKU_FINGERPRINT_FILE"
  rm -f "$KIROKU_FINGERPRINT_FILE.tmp"
  echo "키체인에 이미 있는 신원의 지문을 저장소에 적었습니다."
  echo "  이름: $KIROKU_SIGNING_NAME"
  echo "  지문: $existing"
  echo "  파일: $KIROKU_FINGERPRINT_FILE"
  exit 0
fi

# 2) 지문 파일은 있는데 키체인에 신원이 없으면 새로 만들지 않는다.
if [ -n "$expected" ] && [ "$force_new" -eq 0 ]; then
  echo "오류: 저장소에는 서명 신원의 지문이 있지만 키체인에 그 신원이 없습니다." >&2
  echo "      지문: $expected" >&2
  echo "      백업해 둔 개인 키를 복원해 주세요:" >&2
  echo "        security import <백업.p12> -k \"$keychain\" -T /usr/bin/codesign" >&2
  echo "      인증서를 다시 만들면 지정 요구 사항이 바뀌어 모든 사용자가 권한을 다시 허용해야 하므로 만들지 않습니다." >&2
  echo "      복원할 수 없을 때만 --force-new로 새로 만들 수 있습니다." >&2
  exit 1
fi

if [ "$force_new" -eq 1 ] && [ -n "$expected" ]; then
  echo "경고: --force-new로 새 인증서를 만듭니다. 이전 지문($expected)으로 서명한 앱과 지정 요구 사항이 달라집니다." >&2
fi

# 3) 만든다.
command -v openssl >/dev/null || { echo "오류: openssl이 필요합니다." >&2; exit 1; }

backup_pass=""
if [ -n "$backup" ]; then
  if [ -e "$backup" ]; then
    echo "오류: 백업 경로에 이미 파일이 있습니다: $backup" >&2
    exit 1
  fi
  if [ -n "${KIROKU_SIGNING_BACKUP_PASSWORD:-}" ]; then
    backup_pass="$KIROKU_SIGNING_BACKUP_PASSWORD"
  else
    printf '백업 파일의 비밀번호: ' >&2
    read -r -s backup_pass
    printf '\n비밀번호 확인: ' >&2
    read -r -s backup_pass2
    printf '\n' >&2
    if [ -z "$backup_pass" ] || [ "$backup_pass" != "$backup_pass2" ]; then
      echo "오류: 비밀번호가 비었거나 서로 다릅니다." >&2
      exit 1
    fi
  fi
fi

umask 077
work="$(mktemp -d "${TMPDIR:-/tmp}/kiroku-signing.XXXXXX")"
cleanup() { rm -rf "$work"; }
trap cleanup EXIT

cat > "$work/cert.cnf" <<CNF
[req]
distinguished_name = dn
x509_extensions = ext
prompt = no
[dn]
CN = $KIROKU_SIGNING_NAME
[ext]
basicConstraints = critical,CA:false
keyUsage = critical,digitalSignature
extendedKeyUsage = critical,codeSigning
subjectKeyIdentifier = hash
CNF

# 유효 기간은 100년이다. 만료되면 새로 서명할 수 없어 인증서를 다시 만들어야 하고,
# 그러면 모든 사용자가 권한을 다시 허용해야 한다. 길게 잡을수록 그 일이 생기지 않는다.
openssl req -x509 -newkey rsa:2048 -nodes -days 36500 -sha256 \
  -keyout "$work/key.pem" -out "$work/cert.pem" -config "$work/cert.cnf" 2>/dev/null

fingerprint="$(openssl x509 -in "$work/cert.pem" -noout -fingerprint -sha1 | sed 's/^.*=//; s/://g' | tr '[:lower:]' '[:upper:]')"

# security import가 읽을 수 있는 PKCS#12 형식은 openssl 종류마다 다르다.
#   OpenSSL 3 이상: 기본 암호화(AES-256, PBKDF2)를 macOS가 읽지 못해 MAC 검증 오류가 난다.
#                   PBE-SHA1-3DES 지정이나 -legacy가 필요하다.
#   LibreSSL(/usr/bin/openssl): 기본 형식을 읽는다.
# 그래서 형식을 차례로 시도해, macOS가 실제로 읽는 첫 형식을 쓴다.
import_pass="$(openssl rand -hex 16)"
make_p12() { # 인자: 출력 경로, 비밀번호, 형식 번호
  case "$3" in
    1) openssl pkcs12 -export -inkey "$work/key.pem" -in "$work/cert.pem" -out "$1" -passout "pass:$2" ;;
    2) openssl pkcs12 -export -inkey "$work/key.pem" -in "$work/cert.pem" -out "$1" -passout "pass:$2" \
         -certpbe PBE-SHA1-3DES -keypbe PBE-SHA1-3DES -macalg sha1 ;;
    3) openssl pkcs12 -export -legacy -inkey "$work/key.pem" -in "$work/cert.pem" -out "$1" -passout "pass:$2" ;;
  esac
}

fmt_ok=""
for fmt in 1 2 3; do
  if make_p12 "$work/probe.p12" "$import_pass" "$fmt" 2>/dev/null; then
    # 읽을 수 있는지는 별도의 임시 키체인에서 확인한다. 대상 키체인을 더럽히지 않기 위해서다.
    probe_kc="$work/probe.keychain-db"
    security create-keychain -p probe "$probe_kc" >/dev/null
    if security import "$work/probe.p12" -k "$probe_kc" -P "$import_pass" >/dev/null 2>&1; then
      fmt_ok="$fmt"
    fi
    security delete-keychain "$probe_kc" >/dev/null 2>&1 || true
    rm -f "$work/probe.p12"
    [ -n "$fmt_ok" ] && break
  fi
done
if [ -z "$fmt_ok" ]; then
  echo "오류: macOS가 읽을 수 있는 PKCS#12 파일을 만들지 못했습니다(openssl: $(openssl version))." >&2
  exit 1
fi

make_p12 "$work/identity.p12" "$import_pass" "$fmt_ok"
# 비밀번호가 잠깐 프로세스 목록에 보이지만, 이 실행에서만 쓰는 무작위 값이다.
security import "$work/identity.p12" -k "$keychain" -P "$import_pass" -T /usr/bin/codesign >/dev/null

if ! identity_hashes_in_keychain | grep -qx "$fingerprint"; then
  echo "오류: 키체인에 넣었지만 신원을 찾을 수 없습니다. 키체인 상태를 확인해 주세요: $keychain" >&2
  exit 1
fi

if [ -n "$backup" ]; then
  make_p12 "$backup" "$backup_pass" "$fmt_ok"
  chmod 600 "$backup"
fi

{
  echo "# Kiroku 서명 인증서의 SHA-1 지문. scripts/signing/create-identity.sh가 적는다."
  echo "# 이 인증서가 바뀌면 모든 사용자가 마이크 등의 권한을 다시 허용해야 한다(설계 문서 12.1)."
  echo "$fingerprint"
} > "$KIROKU_FINGERPRINT_FILE"

cat <<MSG
서명 신원을 만들었습니다.
  이름: $KIROKU_SIGNING_NAME
  지문: $fingerprint
  키체인: $keychain
  지문 파일: $KIROKU_FINGERPRINT_FILE (저장소에 커밋해 주세요)

자체 서명 인증서라 신뢰 설정은 필요 없고, 하지 않았습니다. security find-identity -v에는 나오지 않고
-v 없이 실행하면 CSSMERR_TP_NOT_TRUSTED와 함께 나오지만 codesign으로 서명할 수 있습니다.
MSG

if [ -n "$backup" ]; then
  echo
  echo "개인 키를 백업했습니다: $backup"
  echo "비밀번호와 함께 안전한 곳(비밀번호 관리자 등)에 보관해 주세요. 저장소에는 넣지 마세요."
else
  cat <<MSG

중요: 개인 키를 백업해 두세요. 이 키를 잃으면 인증서를 다시 만들어야 하고, 그러면 모든 사용자가
권한을 다시 허용해야 합니다. 백업은 다음 중 하나로 합니다.
  1. 키체인 접근 앱 > 로그인 > 내 인증서에서 "$KIROKU_SIGNING_NAME"을 우클릭 > 내보내기(.p12, 비밀번호 설정)
  2. 처음 만들 때 --backup <경로>를 주고 실행
다른 맥으로 옮기거나 복원하려면:
  security import <백업.p12> -k "$keychain" -T /usr/bin/codesign
MSG
fi
