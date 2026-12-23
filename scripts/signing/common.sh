#!/usr/bin/env bash
# 서명 스크립트들이 함께 쓰는 공용 함수. 직접 실행하지 않고 source로 불러온다.
#
# 쓰는 환경 변수
#   KIROKU_SIGNING_KEYCHAIN  신원을 찾고 만들 키체인. 기본은 로그인 키체인이다(시험용으로만 바꾼다).
#
# 설계 문서 12.1을 따른다. 서명 신원은 이름이 아니라 SHA-1 지문으로 고정한다.
# 이름이 같은 인증서가 키체인에 둘 있어도 지문은 하나만 가리키기 때문이다.

# 이 파일은 source로 불러 쓰므로 set -euo pipefail은 부르는 쪽에서 건다.

KIROKU_SIGNING_NAME="Kiroku Self-Signed"
KIROKU_BUNDLE_ID="app.kiroku.desktop"

# 번들 이름 규칙(한 곳에서 정한다. 빌드 스크립트와 설치 스크립트가 함께 쓴다).
# 릴리스는 제품 이름 그대로 Kiroku, 릴리스가 아닌 번들(디버그)은 Kiroku-dev다.
# 이름만 다르고 번들 식별자는 같다. 식별자가 같아야 지정 요구 사항이 같아 마이크 권한이 따로 묻지 않는다.
KIROKU_PRODUCT_NAME="Kiroku"
KIROKU_DEV_PRODUCT_NAME="Kiroku-dev"

_signing_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
KIROKU_FINGERPRINT_FILE="$_signing_dir/identity.sha1"

# 프로필(debug|release)에 맞는 제품 이름. 번들 파일 이름은 여기에 .app을 붙인다.
product_name_for_profile() {
  case "$1" in
    release) printf '%s\n' "$KIROKU_PRODUCT_NAME" ;;
    *) printf '%s\n' "$KIROKU_DEV_PRODUCT_NAME" ;;
  esac
}

# 대상 키체인의 경로. 환경 변수가 없으면 로그인 키체인이다.
signing_keychain() {
  if [ -n "${KIROKU_SIGNING_KEYCHAIN:-}" ]; then
    printf '%s\n' "$KIROKU_SIGNING_KEYCHAIN"
  else
    printf '%s\n' "$HOME/Library/Keychains/login.keychain-db"
  fi
}

# 저장소에 적힌 지문(대문자 40자리). 파일이 없으면 아무것도 내지 않는다.
# '#'로 시작하는 줄과 빈 줄은 무시한다.
expected_fingerprint() {
  [ -f "$KIROKU_FINGERPRINT_FILE" ] || return 0
  grep -v '^[[:space:]]*#' "$KIROKU_FINGERPRINT_FILE" | grep -v '^[[:space:]]*$' | head -n 1 \
    | tr -d '[:space:]' | tr '[:lower:]' '[:upper:]'
}

# 대상 키체인에서 이름이 정확히 일치하는 코드 서명 신원의 지문을 한 줄에 하나씩 낸다.
# -v를 쓰지 않는다. 자체 서명 인증서는 신뢰 설정이 없어서 -v에는 나오지 않는다.
identity_hashes_in_keychain() {
  security find-identity -p codesigning "$(signing_keychain)" 2>/dev/null \
    | sed -n 's/^[[:space:]]*[0-9]*) \([0-9A-F]\{40\}\) "\(.*\)".*$/\1 \2/p' \
    | while read -r hash name; do
        if [ "$name" = "$KIROKU_SIGNING_NAME" ]; then
          printf '%s\n' "$hash"
        fi
      done
}

# codesign과 Tauri는 키체인 검색 목록에서 신원을 찾는다.
# 지문이 검색 목록에서 보이는지 확인한다(로그인 키체인이면 늘 보인다).
identity_visible_to_codesign() {
  local hash="$1"
  security find-identity -p codesigning 2>/dev/null | grep -q "$hash"
}

# 빌드 전에 확인한다. 통과하면 지문을 표준 출력에 내고, 실패하면 이유를 알리고 1을 돌려준다.
require_pinned_identity() {
  local expected found
  expected="$(expected_fingerprint)"
  if [ -z "$expected" ]; then
    echo "오류: 저장소에 서명 신원의 지문 파일이 없습니다: $KIROKU_FINGERPRINT_FILE" >&2
    echo "      처음이라면 scripts/signing/create-identity.sh로 서명 신원을 만들어 주세요." >&2
    return 1
  fi
  if ! printf '%s' "$expected" | grep -Eq '^[0-9A-F]{40}$'; then
    echo "오류: 지문 파일의 형식이 올바르지 않습니다(SHA-1 16진수 40자리): $KIROKU_FINGERPRINT_FILE" >&2
    return 1
  fi
  found="$(identity_hashes_in_keychain || true)"
  if ! printf '%s\n' "$found" | grep -qx "$expected"; then
    echo "오류: 키체인에 고정된 서명 신원이 없습니다." >&2
    echo "      기대하는 지문: $expected" >&2
    if [ -n "$found" ]; then
      echo "      키체인에 있는 같은 이름의 신원(다른 인증서입니다. 이것으로 서명하면 사용자가 권한을 다시 허용해야 합니다):" >&2
      printf '%s\n' "$found" | sed 's/^/        /' >&2
    fi
    echo "      개인 키를 백업해 두었다면 복원해 주세요: security import <백업.p12> -k \"$(signing_keychain)\" -T /usr/bin/codesign" >&2
    echo "      인증서를 다시 만들면 모든 사용자가 권한을 다시 허용해야 하므로 만들지 않습니다." >&2
    return 1
  fi
  if ! identity_visible_to_codesign "$expected"; then
    echo "오류: 신원은 키체인 \"$(signing_keychain)\"에 있지만 키체인 검색 목록에 없어 codesign이 찾지 못합니다." >&2
    echo "      시험용 키체인이라면 security list-keychains -d user -s ...로 검색 목록에 넣어 주세요." >&2
    return 1
  fi
  printf '%s\n' "$expected"
}

# 번들의 지정 요구 사항 문자열을 낸다. 명시된 요구 사항이 없으면 codesign이 "# "를 붙여 보여 주는데 그것도 걷어 낸다.
designated_requirement() {
  codesign -d -r- "$1" 2>&1 | sed -n 's/^#\{0,1\} \{0,1\}designated => //p'
}

# 서명한 번들을 검사한다. 인자: 번들 경로, 기대하는 leaf 인증서 지문(대문자).
# 서명 구조, 지정 요구 사항의 식별자와 leaf 지문, entitlements를 확인하고 지정 요구 사항을 출력한다.
verify_bundle_identity() {
  local app="$1" expected="$2" requirement leaf ents
  if [ ! -d "$app" ]; then
    echo "오류: 번들이 없습니다: $app" >&2
    return 1
  fi
  if ! codesign --verify --deep --strict --verbose=2 "$app"; then
    echo "오류: 서명 검증에 실패했습니다: $app" >&2
    return 1
  fi
  requirement="$(designated_requirement "$app")"
  echo "지정 요구 사항: $requirement"
  if ! printf '%s' "$requirement" | grep -q "identifier \"$KIROKU_BUNDLE_ID\""; then
    echo "오류: 지정 요구 사항에 식별자 $KIROKU_BUNDLE_ID가 없습니다." >&2
    return 1
  fi
  leaf="$(printf '%s' "$requirement" | sed -n 's/.*certificate leaf = H"\([0-9a-fA-F]*\)".*/\1/p' | tr '[:lower:]' '[:upper:]')"
  if [ "$leaf" != "$expected" ]; then
    echo "오류: 지정 요구 사항의 leaf 인증서 지문이 고정된 지문과 다릅니다." >&2
    echo "      기대: $expected" >&2
    echo "      실제: ${leaf:-(없음. 임시 서명이면 cdhash 꼴입니다)}" >&2
    return 1
  fi
  ents="$(codesign -d --entitlements - "$app" 2>&1 || true)"
  if ! printf '%s' "$ents" | grep -q 'com.apple.security.device.audio-input'; then
    echo "오류: 서명 뒤 entitlements에 audio-input이 없습니다." >&2
    return 1
  fi
  echo "entitlements 유지 확인: com.apple.security.device.audio-input"
}
