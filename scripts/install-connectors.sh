#!/usr/bin/env bash
# 저장소의 커넥터를 커넥터 폴더에 설치한다.
#
# 사용법: scripts/install-connectors.sh [대상 폴더]
#
# 대상 폴더는 앱이 커넥터를 찾는 규칙(코어의 Paths::from_env)과 같은 순서로 정한다.
#   1. 인자
#   2. 환경 변수 KIROKU_CONNECTORS_DIR
#   3. 환경 변수 KIROKU_APP_DIR 아래의 connectors
#   4. ~/Library/Application Support/kiroku/connectors
set -euo pipefail

if [ $# -gt 1 ]; then
  echo "사용법: install-connectors.sh [대상 폴더]" >&2
  exit 2
fi

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

if [ $# -eq 1 ] && [ -n "$1" ]; then
  dest="$1"
elif [ -n "${KIROKU_CONNECTORS_DIR:-}" ]; then
  dest="$KIROKU_CONNECTORS_DIR"
elif [ -n "${KIROKU_APP_DIR:-}" ]; then
  dest="$KIROKU_APP_DIR/connectors"
else
  dest="$HOME/Library/Application Support/kiroku/connectors"
fi

echo "커넥터를 설치할 폴더: $dest"
mkdir -p "$dest"

for dir in "$root"/connectors/*/; do
  name="$(basename "$dir")"
  if [ -f "$dir/install.sh" ]; then
    echo "== $name 설치 =="
    bash "$dir/install.sh" "$dest"
  fi
done

echo
echo "커넥터를 설치했습니다. 모델 등 나머지 항목은 앱의 설정에서 설치해 주세요."
