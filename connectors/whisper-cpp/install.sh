#!/usr/bin/env bash
set -euo pipefail

if [ $# -ne 1 ]; then
  echo "사용법: install.sh <대상 폴더>" >&2
  exit 2
fi

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
mkdir -p "$1"
dest="$(cd "$1" && pwd)/whisper-cpp"
target="${CARGO_TARGET_DIR:-$here/target}"

cargo build --release --manifest-path "$here/Cargo.toml" --target-dir "$target"

mkdir -p "$dest/bin"
cp "$here/connector.json" "$dest/connector.json"
cp "$target/release/kiroku-connector-whisper-cpp" "$dest/bin/kiroku-connector-whisper-cpp"
chmod +x "$dest/bin/kiroku-connector-whisper-cpp"
echo "설치했습니다: $dest"
