#!/bin/sh
set -eu

if [ $# -ne 1 ]; then
  echo "사용법: install.sh <대상 폴더>" >&2
  exit 2
fi

here=$(cd "$(dirname "$0")" && pwd)
target="$1/sherpa-onnx"

mkdir -p "$target"
for file in connector.json launcher.py worker.py common.py README.md; do
  cp "$here/$file" "$target/$file"
done
echo "설치했습니다: $target"
