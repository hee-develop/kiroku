# 현황

최종 수정일: 2026-12-23

첫 버전(설계 문서 12장의 1단계)의 코드가 모두 만들어졌고 자동 시험과 합성 음성으로 확인했다. 앱을 사람이 직접 띄워 쓰는 확인(마이크 녹음, 메뉴바, 재생)은 아직 하지 않았다.

## 1. 구성 요소

| 구성 요소 | 위치 | 확인한 것 |
|---|---|---|
| 규약 타입, 코어, 명령줄 도구 | `crates/` | `cargo test --workspace` 113개 통과(1시간 메모리 시험 1개는 따로 돌림), clippy 통과 |
| 전사 커넥터 | `connectors/whisper-cpp/` | `cargo test` 55개, 규약 시험(`tests/e2e.sh`) 통과 |
| 화자 커넥터 | `connectors/sherpa-onnx/` | 규약 시험(`test_connector.py`) 통과 |
| 화면 | `app/`(`src-tauri` 제외) | 타입 검사, `pnpm test` 47개, 빌드, 모의 자료 동작 시험(`pnpm e2e`) 46개(재생과 오류 화면은 WebKit에서도 돌린다. `KIROKU_BROWSER=webkit pnpm e2e`로 전체를 WebKit으로 돌릴 수 있다) |
| 앱 백엔드 | `app/src-tauri/` | `cargo test` 28개, clippy, 디버그 번들 생성. 개발용 폴더로 띄워 보는 확인은 2026-12-20의 변경 뒤에는 하지 않았다 |
| 서명과 설치 스크립트 | `scripts/signing/`, `app/scripts/build-*.sh`, `scripts/install-app.sh` | `shellcheck` 통과. 임시 키체인에서 신원 생성, 개발 빌드 두 번의 지정 요구 사항 비교, 릴리스 빌드, 설치까지 실행해 확인(1.2). 실제 로그인 키체인에서는 실행하지 않았다 |

끝까지 돌린 결과(코어의 명령줄 도구와 실제 커넥터 두 개, 합성 대화 136초): 약 22초에 발화 18개(정답 18개), 화자 5명(정답 6명)의 회의록이 나왔고, 수정 4종과 내보내기가 동작했다.

### 1.1 2026-12-20에 바꾼 것

사용자가 앱을 직접 띄워 본 뒤 낸 요구와 문제를 반영했다(설계 문서 13.1, 앱 명세 7.2와 7.7부터 7.10).

- 시작 안내: 처음 실행하면 마이크 권한이 필요한 이유를 알린 뒤 권한을 받고, 커넥터의 준비 상태를 표시한다. 그 뒤에는 녹음 버튼 아래의 알림으로 알린다.
- 전사 언어를 설정에서 빼고 녹음 버튼 아래에서 선택한다. 녹음 중에도 바꿀 수 있다.
- 설정에 "실행 후 곧바로 녹음 시작"을 넣었다(기본 꺼짐).
- 녹음 버튼과 종료 버튼을 키우고 설정 아이콘을 다시 그렸다.
- 재생 버튼을 누르면 화면이 하얗게 되던 문제를 수정했다. 웹뷰(WebKit)에서는 재생 중의 현재 시각이 읽을 때마다 달라지는데, 그 값을 화면 상태로 그대로 써서 다시 그리기가 끝없이 반복됐다. Playwright의 WebKit에서 재현했고, 같은 시험이 수정한 뒤 통과한다. 화면의 코드가 죽으면 빈 창 대신 안내를 표시하게 했다.
- 커넥터를 찾을 수 없을 때 설정에서 안내하고, 저장소의 커넥터를 커넥터 폴더에 놓는 `scripts/install-connectors.sh`를 만들었다.

### 1.2 2026-12-20에 바꾼 것(서명 신원 고정)

다시 빌드해도 마이크 권한을 다시 묻지 않게 하려는 작업이다(설계 문서 12.1의 1번부터 5번).

- `scripts/signing/create-identity.sh`: 자체 서명 코드 서명 인증서 `Kiroku Self-Signed`(유효 기간 100년)를 만들어 키체인에 넣고 SHA-1 지문을 `scripts/signing/identity.sha1`에 적는다. 신원이 이미 있으면 만들지 않는다. 지문 파일은 있는데 키체인에 신원이 없으면 "백업한 개인 키를 복원하라"고 안내하며 실패한다(`--force-new`로만 새로 만든다). `--backup <경로>`로 개인 키를 .p12로 백업한다. 대상 키체인은 환경 변수 `KIROKU_SIGNING_KEYCHAIN`으로 바꾼다(기본은 로그인 키체인).
- `app/scripts/build-release.sh`: 지문 파일과 일치하는 신원이 없으면 빌드 전에 실패한다. 신원은 지문(SHA-1)으로 `APPLE_SIGNING_IDENTITY`에 넘긴다. 빌드 뒤 `codesign --verify --deep --strict`, 지정 요구 사항의 식별자와 leaf 지문, entitlements를 검사한다.
- `app/scripts/build-dev.sh`: 디버그 번들을 만든다. 고정 신원이 있으면 그것으로, 없으면 임시 서명으로 만들고 어느 쪽인지 출력한다.
- `scripts/install-app.sh`: 번들을 서명 검사 뒤 `/Applications/Kiroku.app`에 `ditto`로 설치하고 다시 검증한다. 대상 폴더는 인자나 `KIROKU_INSTALL_DIR`로 바꾼다. 실행 중이면 실패한다. 설치와 설치 뒤 검증을 모두 통과하면 빌드 폴더의 번들을 지운다(검증이 실패하면 남긴다. `--keep`으로 남길 수 있다).
- 번들 이름 규칙(2026-12-23): 릴리스 번들은 `Kiroku.app`, 디버그 번들은 `Kiroku-dev.app`이다. 이름은 `scripts/signing/common.sh`의 `product_name_for_profile`이 정하고 빌드 스크립트(`bundle_path`)와 설치 스크립트가 함께 쓴다. `tauri.conf.json`의 `productName`은 릴리스 이름(`Kiroku`)이고, 디버그 빌드만 `pnpm tauri build --config '{"productName":"Kiroku-dev"}'`로 덮어쓴다. 번들 식별자는 `app.kiroku.desktop`으로 같아서 지정 요구 사항이 같고 마이크 권한도 따로 묻지 않는다. `--debug`로 설치하면 `Kiroku-dev.app`이 되어 릴리스 앱과 나란히 설치된다.
- 공용 함수는 `scripts/signing/common.sh`와 `app/scripts/build-common.sh`에 있다.

확인한 사실(임시 키체인에서 실행):

- 자체 서명 인증서는 신뢰 설정 없이 `codesign`으로 서명할 수 있다. `security find-identity -p codesigning`에는 `CSSMERR_TP_NOT_TRUSTED`와 함께 나오고 `-v`에는 나오지 않는다. 그래서 스크립트는 `-v` 없이 찾고 `security add-trusted-cert`는 쓰지 않는다.
- 지정 요구 사항이 `identifier "app.kiroku.desktop" and certificate leaf = H"<인증서 SHA-1>"` 꼴로 나왔고, 소스를 바꿔 다시 빌드해 cdhash가 달라져도 같았다. 임시 서명은 `cdhash H"…"` 꼴이고 빌드마다 달랐다.
- 서명 신원을 주지 않으면 Tauri는 번들에 서명하지 않아 링커가 붙인 서명만 남는다. 그 번들은 식별자가 `kiroku_app`이고 entitlements가 없으며 `codesign --verify --deep --strict`가 실패한다. 지금까지 "임시 서명"이라 부른 번들이 사실은 이것이었다. `APPLE_SIGNING_IDENTITY=-`를 주면 식별자 `app.kiroku.desktop`, entitlements, hardened runtime이 붙은 임시 서명이 된다. 개발 빌드의 임시 서명 경로는 이 방식을 쓴다.
- hardened runtime(`flags=runtime`)과 지금의 `Entitlements.plist`(audio-input 하나)를 자체 서명에 그대로 써도 서명 검증과 entitlements 유지는 통과했다. 이 상태로 마이크가 실제로 동작하는지는 2장에 둔다.
- OpenSSL 3 이상(Homebrew의 4.1.0)이 기본으로 만드는 PKCS#12는 `security import`가 읽지 못한다(MAC 검증 오류). `-certpbe PBE-SHA1-3DES -keypbe PBE-SHA1-3DES -macalg sha1`이나 `-legacy`로 만들면 읽는다. 시스템 LibreSSL은 기본 형식을 읽는다. 스크립트는 형식을 차례로 시도한다.
- 같은 이름의 인증서가 키체인에 둘 있어도 지문으로 넘기면 지정한 인증서로 서명된다.
- `security export`는 키체인의 모든 신원을 내보내므로, 로그인 키체인에서 이 신원만 내보내는 스크립트는 만들지 않았다. 백업은 만들 때 `--backup`으로 하거나 키체인 접근 앱으로 한다.

## 2. 아직 확인하지 않은 것

사람이 앱을 띄워야 확인되는 것이다.

- 마이크 권한 창과 실제 마이크 녹음, 녹음 중 입력 음량 표시
- 시작 안내의 "마이크 권한 허용"을 눌렀을 때 운영체제의 권한 창이 뜨고 결과가 화면에 반영되는지, 거절한 뒤 "시스템 설정 열기"가 마이크 권한 화면을 여는지(권한을 처음 상태로 되돌리려면 `tccutil reset Microphone app.kiroku.desktop`)
- 메뉴바에서 권한 없이 녹음을 시작했을 때 창이 열리고 시작 안내가 뜨는지
- "실행 후 곧바로 녹음 시작"을 켜고 앱을 다시 실행했을 때 녹음이 시작되는지
- 서명 신원을 고정한 앱을 `/Applications`에 설치하고 마이크 권한을 허용한 뒤, 다시 빌드해 덮어쓴 앱이 권한을 다시 묻지 않는지. 2026-12-23에 사용자가 실제 인증서(지문은 `scripts/signing/identity.sha1`)로 설치해 써 보고 권한 창이 다시 뜨지 않는 것 같다고 했다. 횟수와 절차를 정해 확인한 것은 아니다
- 자체 서명에 hardened runtime을 켠 상태로 마이크 녹음이 실제로 되는지
- 설정의 "커넥터 폴더 열기"
- 녹음을 끝냈을 때 창이 앞으로 나오고 프로젝트와 제목을 묻는지
- 메뉴바 아이콘과 메뉴(녹음 시작과 종료의 전환, 녹음 중 표시), 창을 닫으면 숨기만 하는지
- 재생(저장 위치의 음원을 웹뷰가 읽는 경로)과 파형을 눌러 이동하기. 하얀 화면 문제는 Playwright의 WebKit과 모의 자료로만 확인했고 실제 앱에서는 아직 확인하지 않았다
- 설정의 폴더 선택, 파일로 저장, Markdown 복사, Finder에서 보기
- OS의 휴지통으로 보내기(시험은 모두 임시 폴더로 대신했다)

실제 회의 녹음이 있어야 확인되는 것이다.

- 20분 넘는 녹음에서 같은 문장이 반복되는 전사 오류가 얼마나 나오는지
- 1시간 회의의 실제 처리 시간
- 단어별 시각 방식이 긴 녹음에서도 안정적인지
- 화자 구분의 정확도(지금까지는 합성 음성으로만 쟀다)

## 3. 개발용 환경

저장소의 `.local/`은 추적하지 않는 작업 폴더다. 없으면 아래 순서로 다시 만든다.

1. 커넥터 설치: `connectors/whisper-cpp/install.sh .local/dev/app/connectors`, `connectors/sherpa-onnx/install.sh .local/dev/app/connectors`
2. `.local/dev/env.sh`에 `KIROKU_APP_DIR`(`.local/dev/app`), `KIROKU_CACHE_DIR`, `KIROKU_CONNECTORS_DIR`(`.local/dev/app/connectors`), `KIROKU_TRASH_DIR`를 절대 경로로 적는다.
3. `.local/dev/app/settings.json`을 `docs/spec/storage.md` 10장의 형식으로 만들고, `data_root`를 `.local/dev/data`의 절대 경로로, 전사 커넥터의 `config.model_path`를 보유한 모델 파일의 경로로 적는다(없으면 비워 두고 4번에서 받는다).
4. `source .local/dev/env.sh` 뒤 `cargo run -p kiroku-cli -- connectors check`로 빠진 것을 보고, `connectors install <이름>`으로 받는다. 화자 커넥터의 런타임과 모델을 처음 받는 데 약 9분이 걸렸다.

쓰는 법:

- 명령줄로 끝까지: `source .local/dev/env.sh` 뒤 `cargo run -p kiroku-cli -- import <오디오 파일> --project 시험`
- 앱 띄우기: `app/scripts/dev-local.sh`(사용자의 실제 폴더 대신 `.local/dev`를 쓴다)
- 마이크 없이 화면 확인: `KIROKU_DEBUG_INPUT_WAV=<wav 경로> app/scripts/dev-local.sh`(디버그 빌드에서만 동작한다)
- 화면만 모의 자료로: `app/`에서 `pnpm dev:mock`

서명 신원과 설치(설계 문서 12.1):

1. 신원 만들기(한 번만): `scripts/signing/create-identity.sh --backup <백업.p12>` 뒤 `scripts/signing/identity.sha1`을 커밋한다. 이미 있으면 아무것도 만들지 않는다.
2. 릴리스 빌드: `app/scripts/build-release.sh`. 개발 빌드(디버그 번들): `app/scripts/build-dev.sh`.
3. 설치: `scripts/install-app.sh`(디버그 번들은 `--debug`, 설치하면 `Kiroku-dev.app`). 앱을 종료한 뒤 실행한다. 대상 폴더는 인자나 `KIROKU_INSTALL_DIR`로 바꾼다. 설치와 검증을 통과하면 빌드 폴더의 번들을 지우므로 같은 앱이 여러 개로 보이지 않는다. 남기려면 `--keep`을 준다.
4. `app/scripts/dev-local.sh`(`tauri dev`)가 띄우는 실행 파일은 번들이 아니어서 이 서명을 쓰지 않는다. 권한이 유지되는지는 설치한 앱에서 확인한다.

## 4. 다음에 할 일

1. 앱을 직접 띄워 2장의 항목을 확인하고, 발견된 문제를 수정한다.
2. 실제 폴더에서 쓰려면 `scripts/install-connectors.sh`로 커넥터를 `~/Library/Application Support/kiroku/connectors/`에 놓고, 앱의 설정에서 나머지 항목(모델 등)을 설치한다. 앱 안에서 커넥터 자체를 받아 설치하는 것은 공개 준비 단계의 일이다.
3. 실제 회의를 몇 번 녹음해 2장의 후반부 항목을 확인한다. 반복되는 전사 오류가 재현되면 그 구간만 다시 전사하는 처리를 넣는다(설계 문서 14.1).
4. 서명 신원을 만들고(3장), 릴리스 번들을 `/Applications`에 설치해 마이크 권한이 다시 빌드한 뒤에도 유지되는지 확인한다(스크립트는 만들었고 설계 문서 12.1의 1번부터 5번 구현은 끝났다. 남은 것은 2장의 사람이 하는 확인이다). 번들 식별자는 `app.kiroku.desktop`으로 확정했다.
5. README를 쓴다.
6. 2단계(목소리 기억과 화자 구분 개선)로 간다.

## 5. 정해야 하거나 손봐야 하는 것

- 설정의 입력 장치를 열 수 없을 때 지금은 시스템 기본 입력으로 녹음한다. 오류로 거절하는 쪽이 나은지 정한다.
- 코어의 `Kiroku`가 설정을 연 시점에 고정한다. 앱은 저장 위치가 바뀔 때만 새로 열고, 다른 설정은 따로 들고 있다. 코어에 설정을 바꾸는 함수를 넣으면 이중 관리가 없어진다.
- 한 번 쓴 저장 위치로 되돌리면 앱을 다시 시작해야 재생된다(Tauri의 asset 범위는 뺀 경로를 다시 허용하지 못한다).
- 처리 단계의 오류 문구에 운영체제의 영어 메시지가 섞일 수 있다.
- 명령줄 도구와 앱이 같은 회의를 동시에 수정하면 보호되지 않는다.
- 코어의 공개 API에 짧은 문서 주석이 달려 있다. 줄일지 정한다.
- 화자 커넥터가 쓰는 임베딩 모델은 중국어 자료로 학습된 것이다. 한국어 화자에서 다른 모델과 견줘 본다.
- 개발 빌드(`build-dev.sh`)는 고정 신원이 없으면 임시 서명으로 만들고, 그 번들은 다시 빌드할 때마다 권한을 다시 묻는다. 신원을 만든 뒤에는 해당하지 않는다. 자체 서명 앱은 브라우저로 받으면 Gatekeeper가 막으므로, 배포 방식은 공개 준비 단계에서 정한다(설계 문서 12.1의 7번).
- 빌드만 하고 설치하지 않은 번들은 빌드 폴더에 남는다(`Kiroku.app` 또는 `Kiroku-dev.app`). 그동안은 Spotlight에 잡힌다. 설치하면 지워진다(`--keep` 제외).
- 개발 번들(`Kiroku-dev.app`)도 창 제목은 `tauri.conf.json`의 `Kiroku` 그대로다(구분하려면 개발 빌드의 `--config`에 창 제목을 더하는 방법이 있다).

## 6. 문서

- 설계: `docs/design.md`(결정과 가정은 13장)
- 명세: `docs/spec/connector-protocol.md`, `storage.md`, `core.md`, `app.md`
