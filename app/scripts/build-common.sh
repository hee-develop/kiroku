#!/usr/bin/env bash
# build-release.sh와 build-dev.sh가 함께 쓰는 함수. 직접 실행하지 않고 source로 불러온다.
# 서명 신원을 정하는 일은 ../../scripts/signing/common.sh가 맡는다.

_build_here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
app_dir="$(cd "$_build_here/.." && pwd)"
repo_root="$(cd "$app_dir/.." && pwd)"
# shellcheck source=../../scripts/signing/common.sh
source "$repo_root/scripts/signing/common.sh"

# 번들 경로. 인자: debug 또는 release. 파일 이름은 common.sh의 이름 규칙을 따른다.
bundle_path() {
  printf '%s\n' "$app_dir/src-tauri/target/$1/bundle/macos/$(product_name_for_profile "$1").app"
}

# 번들을 빌드한다. 인자: 프로필(debug|release), 서명 신원(지문 또는 "-"는 임시 서명)
# 신원은 환경 변수 APPLE_SIGNING_IDENTITY로 Tauri에 넘긴다.
# 지문(SHA-1)으로 넘기면 이름이 같은 인증서가 키체인에 둘 있어도 하나만 가리킨다.
# 공증용 환경 변수가 셸에 남아 있으면 Tauri가 공증을 시도하므로 지운다(공증은 이 스크립트의 범위가 아니다).
run_tauri_build() {
  local profile="$1" identity="$2" flags=() product
  product="$(product_name_for_profile "$profile")"
  [ "$profile" = "debug" ] && flags+=(--debug)
  # tauri.conf.json의 productName은 릴리스 이름이다. 릴리스가 아니면 이름만 덮어쓴다(식별자는 그대로).
  if [ "$product" != "$KIROKU_PRODUCT_NAME" ]; then
    flags+=(--config "{\"productName\":\"$product\"}")
  fi
  (
    cd "$app_dir" || exit 1
    unset APPLE_CERTIFICATE APPLE_CERTIFICATE_PASSWORD APPLE_ID APPLE_PASSWORD APPLE_TEAM_ID \
      APPLE_API_ISSUER APPLE_API_KEY APPLE_API_KEY_PATH
    # "-"는 임시 서명이다. 신원을 주지 않으면 Tauri는 번들에 서명하지 않아 링커가 붙인 서명만 남고,
    # 식별자가 app.kiroku.desktop이 아니며 entitlements도 빠진다. 그래서 "-"를 명시한다.
    export APPLE_SIGNING_IDENTITY="$identity"
    pnpm tauri build ${flags[@]+"${flags[@]}"} --bundles app
  )
}
