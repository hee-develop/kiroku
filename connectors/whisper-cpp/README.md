# kiroku 전사 커넥터: whisper.cpp

설치돼 있는 `whisper-cli`(whisper.cpp)를 호출해 kiroku 커넥터 규약(`docs/spec/connector-protocol.md`, 규약 버전 1)의 `transcription` 기능을 구현하는 독립 실행 프로그램이다. 저장소 루트 작업 공간에 속하지 않는 별도 Rust 패키지다.

## 설치

```sh
./install.sh <대상 폴더>
```

release 로 빌드한 뒤 `<대상 폴더>/whisper-cpp/` 에 `connector.json` 과 `bin/kiroku-connector-whisper-cpp` 를 놓는다.

## config

모두 선택이다.

| 키 | 뜻 | 기본값 |
|---|---|---|
| `binary_path` | `whisper-cli` 의 경로. 주면 이 경로만 본다 | `PATH`, `/opt/homebrew/bin`, `/usr/local/bin`, `$KIROKU_CONNECTOR_DATA_DIR/runtime/` 순서로 찾는다 |
| `model` | 모델 이름(`large-v3`, `large-v3-turbo`, `medium`, `small`, `base`, `tiny` 등). 영문자, 숫자, `.`, `-`, `_` 만 쓴다 | `large-v3` |
| `model_path` | 모델 파일의 절대 경로. 있으면 `model` 보다 우선한다 | `$KIROKU_CONNECTOR_DATA_DIR/models/ggml-<model>.bin` |
| `threads` | 스레드 수(1 이상의 정수) | 런타임 기본값 |

`model_id` 는 `whisper.cpp/<모델 파일 이름에서 확장자를 뺀 것>`(예: `whisper.cpp/ggml-large-v3`)이다.

## 준비 점검(check)

점검은 네트워크를 쓰지 않고 아무것도 만들지 않는다. 항목은 다음과 같다.

| 항목 | 통과 조건 |
|---|---|
| `runtime` | 실행 파일을 찾았고 `--version`, `--help` 가 동작하며 help 에 `-ojf`, `--prompt`, `-mc` 가 모두 있다. 자동 설치는 아직 없다(`installable: false`). 없으면 `detail` 에 설치 방법을 적는다 |
| `model` | 모델 파일이 있다. 없으면 `installable: true`(`model_path` 를 줬으면 `false`)이고 `source` 는 Hugging Face 의 `ggml-<model>.bin`, `size_bytes` 는 large-v3, large-v3-turbo, medium, small, base 만 안다 |
| `config` | config 값이 잘못됐을 때만 나타난다 |

`limits.terms_max_tokens` 는 224 다.

## install

`model` 키만 지원한다. `$KIROKU_CONNECTOR_DATA_DIR/models/ggml-<model>.bin.part` 로 받다가 끝나면 이름을 바꾼다. 받다가 끊긴 `.part` 는 HTTP Range 로 이어받고, 서버가 Range 를 무시하면 처음부터 받는다. 진행률은 `progress` 로 알린다. 이미 파일이 있으면 받지 않는다. `model_path` 를 지정한 설정은 내려받을 수 없다(`invalid_input`).

## job (transcription)

- 호출 옵션: `-l <언어> -mc <N> -bs 5 -bo 5 -ojf -pp`(+ `-t`, `--prompt`, `--carry-initial-prompt`). 언어는 `options.language`, 없으면 `auto`. `terms` 가 없으면 `-mc 0` 이다.
- `terms` 가 있으면 `--prompt` 와 `--carry-initial-prompt` 를 주고 `-mc` 를 `프롬프트 토큰 수 + 1` 로 둔다. whisper.cpp 는 `-mc 0` 이면 `--prompt` 를 통째로 무시하고, `--carry-initial-prompt` 와 `-mc N` 이면 앞 `N - 1` 토큰 한도 안에서 목록을 매 구간 앞에 붙이고 남는 한도(`N - 목록 토큰 - 1`)만 앞 구간의 받아 적은 글로 채운다. 그래서 `토큰 수 + 1` 이면 앞 글은 넘어가지 않는다. 토큰 수는 무음 1초짜리 파일로 런타임을 한 번 돌려(약 1초) 경고 줄의 숫자에서 얻는다.
- 쓸 낱말은 토큰 수를 한글 1자 2토큰, 그 밖의 글자 1자 0.5토큰, 낱말 사이 1토큰으로 보수적으로 추정해 223 을 넘기지 않는 앞쪽 낱말로 고른다. 실제 토큰 수가 223 을 넘으면 줄여서 다시 잰다. 런타임에 `--carry-initial-prompt` 가 없으면 고유명사를 쓰지 않는다(`terms_used` 0). 쓴 개수는 `terms_used`, 런타임이 프롬프트 길이 경고를 내면 stderr 로그에 남긴다.
- `words` 는 토큰 시각에서 만든다. 공백으로 시작하는 토큰이 새 단어이고 문장 부호는 앞 단어에 붙는다. `words` 를 공백으로 이은 글이 세그먼트 `text` 와 다르면 그 세그먼트는 `words` 키를 뺀다.
- 단어 시각: 런타임에 `--dtw` 와 `-nfa` 옵션이 있고 모델이 아래 표의 하나이면 `-nfa -dtw <값>` 을 줘서 DTW 토큰 시각을 쓴다. 단어의 `start` 는 첫 토큰의 DTW 시각, `end` 는 다음 단어의 `start`(세그먼트의 마지막 단어는 세그먼트 끝)다. 모델 파일 이름(`ggml-<이름>[-q5_0 등 양자화 꼬리].bin`)과 파일 머리의 차원(어휘 수, 인코더 폭, 디코더 층 수)이 모두 맞을 때만 켠다. 하나라도 다르거나 모르는 모델이면 런타임 기본 토큰 시각을 쓴다. 세그먼트 안의 토큰 하나라도 DTW 시각이 없으면 그 세그먼트만 기본 토큰 시각을 쓴다. whisper-cli 는 flash attention 이 켜져 있으면 `--dtw` 를 조용히 끄므로 `-nfa` 가 필수이고, 처리 시간이 약 28% 늘어난다.

| 모델 이름 | `--dtw` 값 |
|---|---|
| tiny, tiny.en, base, base.en, small, small.en, medium, medium.en | 이름과 같다 |
| large-v1, large-v2, large-v3 | large.v1, large.v2, large.v3 |
| large-v3-turbo | large.v3.turbo |

- 빈 세그먼트와 `[BLANK_AUDIO]` 는 버리고, 같은 문장이 연달아 3번 이상 반복되면 첫 번째만 남긴다.
- 입력 오디오는 16kHz 모노 16비트 PCM WAV 여야 한다(아니면 `invalid_input`).
- 런타임이 만든 임시 파일은 끝나면 지운다. 결과는 임시 이름으로 쓴 뒤 이름을 바꿔 `output_path` 에 놓는다.

오류 코드: 준비 안 됨 `not_ready`, 입력 오류 `invalid_input`, 모르는 요청이나 기능 `unsupported`, 런타임 실패 `runtime_failed`(재시도 가능), 그 밖의 `internal`.

## 지원하는 런타임 조건

- 실행 파일 이름은 `whisper-cli`. 개발과 시험은 whisper.cpp 1.9.4(Homebrew)에서 했다.
- 필요한 옵션: `-ojf`, `--prompt`, `-mc`. 선택 옵션: `--carry-initial-prompt`(고유명사), `--dtw`, `-nfa`(단어 시각). 버전 숫자로는 거르지 않고 옵션 유무로만 판단한다.
- 진행률은 `-pp` 가 stderr 로 내는 `progress = NN%` 줄에서 읽는다. 이 출력 형식이 바뀌면 진행률이 `0` 과 `1` 만 나온다.
- 운영체제는 Unix 계열(macOS)만 확인했다. Windows 는 지원하지 않는다.
- 모델 내려받기는 시스템 인증서 저장소를 쓰는 HTTPS 로 한다.

## 개발과 시험

```sh
cargo build --release
cargo test
cargo clippy --all-targets -- -D warnings
tests/e2e.sh --audio <16kHz 모노 WAV 경로> --model <ggml 모델 파일의 절대 경로> [--names-audio <WAV>] [--truth <JSON>]
```

`tests/e2e.sh` 는 실제 프로세스를 띄워 `hello`, `check`, `job`, 실패 경로, `install`(tiny 모델 약 75MB 를 받으며 중간에 끊고 이어받기를 확인), `install.sh` 로 만든 설치본 실행까지 확인한다. 음성은 136초 분량의 한국어 대화를 기준으로 세그먼트 수, 길이, "배포 일정" 포함 여부를 검사하므로 다른 음성에는 해당 검사가 맞지 않는다. `--names-audio` 는 Zephyrix, Quillbase, Noctivane, Kiroku, Heka 를 한글 발음으로 여러 번 말하는 음성으로, 주면 `terms` 를 준 전사에서 표기가 목록을 따르는지(30초 이후 포함)를 본다. `--truth` 는 발화 경계 `[시작, 끝, 목소리]` 목록 JSON 으로, 주면 각 발화의 첫 단어 시작이 정답과 0.4초 이내인지 본다. 옵션: `--whisper-cli <경로>`, `--skip-install`, `--skip-install-sh`.
