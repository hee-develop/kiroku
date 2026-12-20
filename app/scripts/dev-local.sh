#!/usr/bin/env bash
# 개발용 폴더로 앱을 띄운다. 사용자의 실제 폴더(~/Documents/Kiroku 등)는 건드리지 않는다.
#
# 사용: scripts/dev-local.sh [tauri dev에 넘길 인자]
# 마이크 대신 WAV를 녹음 소스로 쓰려면 KIROKU_DEBUG_INPUT_WAV=<경로>를 주고 실행한다(디버그 빌드에서만 동작).
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
app_dir="$(cd "$here/.." && pwd)"
env_file="$app_dir/../.local/dev/env.sh"

if [[ ! -f "$env_file" ]]; then
  echo "개발용 환경 파일이 없습니다: $env_file" >&2
  echo "사용자의 실제 폴더를 쓰지 않기 위해 실행을 멈춥니다." >&2
  exit 1
fi

# shellcheck disable=SC1090
source "$env_file"

if [[ -z "${KIROKU_APP_DIR:-}" ]]; then
  echo "env.sh에 KIROKU_APP_DIR가 설정되어 있지 않습니다. 실행을 멈춥니다." >&2
  exit 1
fi

echo "개발용 폴더로 실행합니다: KIROKU_APP_DIR=$KIROKU_APP_DIR"
cd "$app_dir"
exec pnpm tauri dev "$@"
