# 현황

최종 수정일: 2026-12-20

첫 버전(설계 문서 12장의 1단계)의 코드가 모두 만들어졌고 자동 시험과 합성 음성으로 확인했다. 앱을 사람이 직접 띄워 쓰는 확인(마이크 녹음, 메뉴바, 재생)은 아직 하지 않았다.

## 1. 구성 요소

| 구성 요소 | 위치 | 확인한 것 |
|---|---|---|
| 규약 타입, 코어, 명령줄 도구 | `crates/` | `cargo test --workspace` 111개 통과(1시간 메모리 시험 1개는 따로 돌림), clippy 통과 |
| 전사 커넥터 | `connectors/whisper-cpp/` | `cargo test` 55개, 규약 시험(`tests/e2e.sh`) 통과 |
| 화자 커넥터 | `connectors/sherpa-onnx/` | 규약 시험(`test_connector.py`) 통과 |
| 화면 | `app/`(`src-tauri` 제외) | 타입 검사, `pnpm test` 40개, 빌드, 모의 자료 동작 시험(`pnpm e2e`) 23개 |
| 앱 백엔드 | `app/src-tauri/` | `cargo test` 23개, clippy, 디버그 번들 생성, 개발용 폴더로 띄워 8초간 정상 실행 |

끝까지 돌린 결과(코어의 명령줄 도구와 실제 커넥터 두 개, 합성 대화 136초): 약 22초에 발화 18개(정답 18개), 화자 5명(정답 6명)의 회의록이 나왔고, 수정 4종과 내보내기가 동작했다.

## 2. 아직 확인하지 않은 것

사람이 앱을 띄워야 확인되는 것이다.

- 마이크 권한 창과 실제 마이크 녹음, 녹음 중 입력 음량 표시
- 녹음을 끝냈을 때 창이 앞으로 나오고 프로젝트와 제목을 묻는지
- 메뉴바 아이콘과 메뉴(녹음 시작과 종료의 전환, 녹음 중 표시), 창을 닫으면 숨기만 하는지
- 재생(저장 위치의 음원을 웹뷰가 읽는 경로)과 파형을 눌러 이동하기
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

## 4. 다음에 할 일

1. 앱을 직접 띄워 2장의 항목을 확인하고, 발견된 문제를 수정한다.
2. 실제 폴더에서 쓰기 위한 설치 절차를 만든다. 지금은 커넥터를 `~/Library/Application Support/kiroku/connectors/`에 놓는 스크립트가 없다.
3. 실제 회의를 몇 번 녹음해 2장의 후반부 항목을 확인한다. 반복되는 전사 오류가 재현되면 그 구간만 다시 전사하는 처리를 넣는다(설계 문서 14.1).
4. README를 쓴다.
5. 2단계(목소리 기억과 화자 구분 개선)로 간다.

## 5. 정해야 하거나 손봐야 하는 것

- 설정의 입력 장치를 열 수 없을 때 지금은 시스템 기본 입력으로 녹음한다. 오류로 거절하는 쪽이 나은지 정한다.
- 코어의 `Kiroku`가 설정을 연 시점에 고정한다. 앱은 저장 위치가 바뀔 때만 새로 열고, 다른 설정은 따로 들고 있다. 코어에 설정을 바꾸는 함수를 넣으면 이중 관리가 없어진다.
- 한 번 쓴 저장 위치로 되돌리면 앱을 다시 시작해야 재생된다(Tauri의 asset 범위는 뺀 경로를 다시 허용하지 못한다).
- 처리 단계의 오류 문구에 운영체제의 영어 메시지가 섞일 수 있다.
- 명령줄 도구와 앱이 같은 회의를 동시에 수정하면 보호되지 않는다.
- 코어의 공개 API에 짧은 문서 주석이 달려 있다. 줄일지 정한다.
- 화자 커넥터가 쓰는 임베딩 모델은 중국어 자료로 학습된 것이다. 한국어 화자에서 다른 모델과 견줘 본다.
- 번들 식별자는 `app.kiroku.desktop`으로 임시로 정했다. 공개 전에 확정한다.

## 6. 문서

- 설계: `docs/design.md`(결정과 가정은 13장)
- 명세: `docs/spec/connector-protocol.md`, `storage.md`, `core.md`, `app.md`
