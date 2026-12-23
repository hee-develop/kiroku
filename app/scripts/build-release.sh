#!/usr/bin/env bash
# 릴리스 번들을 고정된 서명 신원으로 빌드한다(설계 문서 12.1).
#
# 사용: app/scripts/build-release.sh
# 저장소의 지문 파일(scripts/signing/identity.sha1)과 일치하는 신원이 키체인에 없으면 빌드 전에 실패한다.
# 빌드가 끝나면 번들의 지정 요구 사항에 든 leaf 인증서 지문이 지문 파일과 같은지 검사한다.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=build-common.sh
source "$here/build-common.sh"

fingerprint="$(require_pinned_identity)"
echo "릴리스 빌드: 서명 신원 $KIROKU_SIGNING_NAME ($fingerprint)"

run_tauri_build release "$fingerprint"

app="$(bundle_path release)"
verify_bundle_identity "$app" "$fingerprint"
echo "릴리스 번들: $app"
