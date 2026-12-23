#!/usr/bin/env bash
# 디버그 번들을 만든다. 고정된 서명 신원이 있으면 그것으로, 없으면 임시(ad-hoc) 서명으로 만든다.
#
# 사용: app/scripts/build-dev.sh
# 어느 쪽으로 서명했는지 출력한다. 임시 서명 번들은 다시 빌드할 때마다 macOS가 권한을 다시 묻는다.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=build-common.sh
source "$here/build-common.sh"

app="$(bundle_path debug)"

if fingerprint="$(require_pinned_identity 2>/dev/null)"; then
  echo "개발 빌드: 고정된 서명 신원으로 서명합니다: $KIROKU_SIGNING_NAME ($fingerprint)"
  run_tauri_build debug "$fingerprint"
  verify_bundle_identity "$app" "$fingerprint"
  echo "서명 방식: 고정 신원(빌드가 바뀌어도 지정 요구 사항이 같습니다)"
else
  echo "개발 빌드: 고정된 서명 신원이 없어 임시(ad-hoc) 서명으로 만듭니다."
  echo "  이 번들은 다시 빌드할 때마다 마이크 권한을 다시 묻습니다. 신원은 scripts/signing/create-identity.sh로 만듭니다."
  run_tauri_build debug "-"
  codesign --verify --deep --strict --verbose=2 "$app"
  echo "지정 요구 사항: $(designated_requirement "$app")"
  echo "서명 방식: 임시(ad-hoc) 서명"
fi
echo "디버그 번들: $app"
