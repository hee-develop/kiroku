#!/usr/bin/env bash
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cargo build --release --manifest-path "$here/Cargo.toml" >&2
exec python3 -I "$here/tests/e2e.py" "$@"
