#!/usr/bin/env bash
# 빌드한 번들을 설치 위치로 옮기고 서명을 다시 검증한다(설계 문서 12.1의 5번).
#
# 사용법: scripts/install-app.sh [--debug] [--keep] [설치할 폴더]
#   기본은 릴리스 번들을 /Applications/Kiroku.app으로 설치한다.
#   --debug            디버그 번들을 Kiroku-dev.app으로 설치한다(릴리스와 나란히 설치된다).
#   --keep             설치한 뒤에도 빌드 폴더의 번들을 지우지 않는다.
#   설치할 폴더         인자 또는 환경 변수 KIROKU_INSTALL_DIR로 바꾼다(기본 /Applications).
#
# 설치와 설치 뒤 서명 검증을 모두 통과하면 빌드 폴더의 번들을 지운다(같은 앱이 여러 개로 보이지 않게).
# 검증이 실패하면 지우지 않는다.
# 앱이 실행 중이면 덮어쓰지 않고 실패한다. 서명과 확장 속성을 지키려고 ditto로 복사한다.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=scripts/signing/common.sh
source "$root/scripts/signing/common.sh"

profile="release"
keep=0
dest_dir="${KIROKU_INSTALL_DIR:-/Applications}"
while [ $# -gt 0 ]; do
  case "$1" in
    --debug) profile="debug"; shift ;;
    --keep) keep=1; shift ;;
    -h | --help) sed -n '2,14p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'; exit 0 ;;
    -*) echo "알 수 없는 인자: $1" >&2; exit 2 ;;
    *) dest_dir="$1"; shift ;;
  esac
done

name="$(product_name_for_profile "$profile")"
src="$root/app/src-tauri/target/$profile/bundle/macos/$name.app"
dest="$dest_dir/$name.app"

if [ ! -d "$src" ]; then
  echo "오류: 빌드한 번들이 없습니다: $src" >&2
  if [ "$profile" = "release" ]; then
    echo "      먼저 app/scripts/build-release.sh를 실행해 주세요." >&2
  else
    echo "      먼저 app/scripts/build-dev.sh를 실행해 주세요." >&2
  fi
  exit 1
fi

# 설치할 번들이 고정 신원으로 서명됐는지 설치 전에 확인한다(아래 검사). 그러면 잘못 서명된 번들이 기존 앱을 덮어쓰지 못한다.
# 릴리스는 지문 파일과 달라도 설치하지 않는다. 디버그는 임시 서명이면 알리고 설치한다.
expected="$(expected_fingerprint)"
adhoc=0
if [ "$profile" = "debug" ] && ! codesign -d -r- "$src" 2>&1 | grep -q 'certificate leaf'; then
  adhoc=1
  echo "알림: 이 디버그 번들은 임시 서명입니다. 설치하고 다시 빌드해 덮어쓰면 권한을 다시 묻습니다."
elif [ -z "$expected" ]; then
  echo "오류: 지문 파일이 없어 번들의 서명 신원을 검증할 수 없습니다: $KIROKU_FINGERPRINT_FILE" >&2
  exit 1
fi

if [ "$adhoc" -eq 0 ]; then
  echo "설치할 번들의 서명을 검사합니다: $src"
  verify_bundle_identity "$src" "$expected"
fi

# 실행 중이면 덮어쓰지 않는다. 번들 안의 실행 파일 경로로 찾는다.
exe_dir="$dest/Contents/MacOS"
if [ -d "$exe_dir" ] && pgrep -f "$exe_dir/" >/dev/null 2>&1; then
  echo "오류: ${name}이 실행 중입니다. 앱을 종료한 뒤 다시 실행해 주세요: $dest" >&2
  exit 1
fi

mkdir -p "$dest_dir"
tmp="$dest_dir/.$name.app.installing.$$"
cleanup() { rm -rf "$tmp"; }
trap cleanup EXIT

# 임시 이름으로 복사한 뒤 바꿔 넣는다. 복사가 중간에 실패해도 기존 앱이 남는다.
ditto --rsrc --extattr "$src" "$tmp"
rm -rf "$dest"
mv "$tmp" "$dest"
trap - EXIT

echo "설치했습니다: $dest"
if [ "$adhoc" -eq 1 ]; then
  codesign --verify --deep --strict --verbose=2 "$dest"
  echo "지정 요구 사항: $(designated_requirement "$dest")"
else
  verify_bundle_identity "$dest" "$expected"
fi
echo "서명 검증을 통과했습니다."

# 설치와 검증을 모두 통과한 뒤에만 원본을 지운다. 위에서 실패하면 set -e로 여기까지 오지 않는다.
if [ "$keep" -eq 1 ]; then
  echo "빌드 폴더의 번들을 남겼습니다(--keep): $src"
else
  rm -rf "$src"
  echo "빌드 폴더의 번들을 지웠습니다: $src"
fi
