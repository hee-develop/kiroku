# 커넥터 규약

최종 수정일: 2026-12-18 · 규약 버전: 1

본체와 커넥터가 주고받는 형식을 정한다. 설계의 배경은 `docs/design.md` 4장과 5장에 있다. 이 문서만 보고 커넥터를 만들 수 있어야 한다.

## 1. 커넥터의 모양

커넥터는 폴더 하나다. 폴더 안에 선언 파일 `connector.json`과 실행에 필요한 파일이 있다.

```json
{
  "name": "example",
  "version": "0.1.0",
  "protocol": 1,
  "capabilities": ["transcription"],
  "command": ["bin/example-connector"],
  "audio": { "container": "wav", "encoding": "pcm_s16le", "sample_rate": 16000, "channels": 1 }
}
```

| 필드 | 뜻 |
|---|---|
| `name` | 커넥터 이름. 영문 소문자, 숫자, 하이픈 |
| `version` | 커넥터 버전 |
| `protocol` | 따르는 규약 버전. 본체가 지원하지 않는 버전이면 본체는 커넥터를 쓰지 않는다 |
| `capabilities` | 구현한 기능. `transcription`, `diarization`, `speaker_embedding` 중 하나 이상 |
| `command` | 실행 명령과 인자. 첫 항목에 `/`가 들어 있고 절대 경로가 아니면 커넥터 폴더 기준 상대 경로로 본다. `/`가 없으면 `PATH`에서 찾는다 |
| `audio` | 커넥터가 받는 오디오 형식. 본체가 원본을 이 형식의 파일로 변환해 넘긴다. 규약 1에서 `container`는 `wav`, `encoding`은 `pcm_s16le`만 쓴다 |

본체는 커넥터를 띄울 때 작업 폴더를 커넥터 폴더로 두고, 환경 변수 두 개를 전달한다.

| 환경 변수 | 뜻 |
|---|---|
| `KIROKU_CONNECTOR_DIR` | 커넥터 폴더의 절대 경로 |
| `KIROKU_CONNECTOR_DATA_DIR` | 커넥터가 모델과 런타임을 다운로드해 저장할 수 있는 쓰기 가능한 폴더의 절대 경로. 본체가 만들어 둔다 |

## 2. 통신

- 본체가 커넥터를 자식 프로세스로 띄운다. 표준 입력으로 요청을 보내고 표준 출력으로 응답을 받는다.
- 한 줄에 JSON 객체 하나를 쓴다(JSON Lines). 인코딩은 UTF-8이고 줄 끝은 `\n`이다. 한 메시지 안에 줄바꿈을 넣지 않는다.
- 표준 출력에는 규약 메시지만 쓴다. 로그는 표준 오류로 출력한다. 본체는 표준 오류를 로그 파일에 남긴다.
- 커넥터는 뜨자마자 `hello`를 한 번 쓴다. 그 뒤 본체가 요청을 하나씩 보내고, 커넥터는 받은 순서대로 하나씩 처리한다. 한 요청이 끝나기 전에 다음 요청을 보내지 않는다.
- `shutdown`을 받거나 표준 입력이 닫히면 커넥터는 종료한다.
- 알 수 없는 필드는 무시한다. 알 수 없는 `type`의 요청에는 `error`(`code`는 `unsupported`)로 응답한다.
- 시간은 모두 초 단위 실수이고 오디오 파일의 시작이 0이다. 경로는 모두 절대 경로다.

## 3. 메시지

요청에는 `id`(문자열)가 있고, 그 요청에 대한 모든 응답은 같은 `id`를 포함한다.

### 3.1 hello (커넥터 → 본체)

```json
{"type":"hello","protocol":1,"name":"example","version":"0.1.0","capabilities":["transcription"],"audio":{"container":"wav","encoding":"pcm_s16le","sample_rate":16000,"channels":1}}
```

### 3.2 check (준비 점검)

요청:

```json
{"type":"check","id":"1","config":{}}
```

응답:

```json
{"type":"check_result","id":"1","ready":false,"model_id":null,
 "items":[
   {"key":"runtime","label":"전사 런타임","ok":true,"detail":"1.9.4, /opt/homebrew/bin/whisper-cli","installable":false,"size_bytes":null,"source":null},
   {"key":"model","label":"전사 모델","ok":false,"detail":"파일이 없습니다","installable":true,"size_bytes":3095033483,"source":"https://example.com/model.bin"}
 ],
 "limits":{"terms_max_tokens":224}}
```

| 필드 | 뜻 |
|---|---|
| `ready` | 모든 항목이 갖춰져 작업을 받을 수 있으면 `true` |
| `model_id` | 지금 설정으로 쓰게 될 모델의 식별자. 준비되지 않았으면 `null`일 수 있다 |
| `items[].key` | 항목 이름. `install` 요청에서 이 이름으로 가리킨다 |
| `items[].label`, `detail` | 사람이 읽는 이름과 상태 설명 |
| `items[].ok` | 이 항목이 갖춰졌는지 |
| `items[].installable` | 갖춰지지 않았을 때 커넥터가 자동으로 설치할 수 있는지 |
| `items[].size_bytes`, `source` | 자동 설치 시 다운로드하는 크기와 출처. 알 수 없으면 `null` |
| `limits` | 커넥터가 알려 주는 한도. 없으면 `{}`. `terms_max_tokens`는 고유명사 목록으로 받을 수 있는 대략의 토큰 수 |

점검은 부작용이 없어야 한다. 아무것도 다운로드하거나 생성하지 않는다.

### 3.3 install (설치)

요청:

```json
{"type":"install","id":"2","keys":["model"],"config":{}}
```

진행 중에는 `progress`를 0번 이상 보내고, 끝나면 결과를 보낸다.

```json
{"type":"install_result","id":"2","ok":true}
```

설치는 `KIROKU_CONNECTOR_DATA_DIR` 안에만 한다. 다운로드 도중 끊긴 파일은 완성된 파일과 구분되는 이름으로 두고, 완료된 뒤에 이름을 바꾼다. 실패하면 `error`로 응답한다.

### 3.4 job (작업)

요청:

```json
{"type":"job","id":"3","capability":"transcription","input":{"audio_path":"/abs/in.wav"},"options":{},"output_path":"/abs/out.json","config":{}}
```

진행 중에는 `progress`를 0번 이상 보내고, 끝나면 결과를 보낸다.

```json
{"type":"result","id":"3","output_path":"/abs/out.json","model_id":"example/model-a"}
```

- 결과는 `output_path`에 JSON 파일로 쓴다. 임시 이름으로 쓴 뒤 이름을 바꿔서, 쓰다 만 파일이 `output_path`에 남지 않게 한다.
- 입력 파일을 수정하거나 삭제하지 않는다.
- 준비되지 않은 상태에서 작업을 받으면 `error`(`code`는 `not_ready`)로 응답한다.

### 3.5 progress, error, shutdown

```json
{"type":"progress","id":"3","fraction":0.42,"message":"전사 중"}
{"type":"error","id":"3","code":"runtime_failed","message":"런타임이 0이 아닌 코드로 종료되었습니다","retryable":true}
{"type":"shutdown"}
```

- `fraction`은 0과 1 사이이고, 알 수 없으면 `null`이다.
- `error.code`는 `not_ready`, `invalid_input`, `unsupported`, `runtime_failed`, `internal` 중 하나다.
- `retryable`은 같은 요청을 재시도하면 성공할 수 있는지 여부다.

### 3.6 config

`config`는 본체가 설정에서 읽어 그대로 넘기는 객체다. 내용은 커넥터가 정한다. 커넥터는 `config`에 없는 값에 기본값을 쓴다.

## 4. 기능별 입력과 출력

출력 파일에는 공통으로 `schema`(1), `capability`, `model_id`가 있다. `model_id`는 결과를 만든 모델을 가리키는 문자열이고, 같은 모델이면 항상 같은 값이어야 한다.

### 4.1 transcription (전사)

입력: `{"audio_path": "..."}`

옵션:

| 필드 | 뜻 |
|---|---|
| `language` | 언어 코드(`ko`, `en` 등) 또는 `auto`. 없으면 `auto` |
| `terms` | 고유명사 목록(문자열 배열). 앞에 있을수록 우선한다. 한도를 넘는 뒷부분은 커넥터가 버린다. 없으면 빈 배열 |

출력:

```json
{
  "schema": 1,
  "capability": "transcription",
  "model_id": "example/model-a",
  "language": "ko",
  "duration_sec": 136.0,
  "word_separator": " ",
  "terms_used": 12,
  "segments": [
    {
      "start": 0.0,
      "end": 5.52,
      "text": "이번 주 배포 일정은 목요일 오전으로 잡혀 있습니다.",
      "words": [
        {"text": "이번", "start": 0.0, "end": 0.32, "prob": 0.97},
        {"text": "주", "start": 0.4, "end": 0.48, "prob": 0.99}
      ]
    }
  ]
}
```

- `segments`는 시작 시각 순서다. `text`는 앞뒤 공백이 없고 비어 있지 않다.
- `words`는 선택이다. 단어별 시간을 줄 수 없으면 키를 넣지 않는다.
- `words`를 줄 때는 `words`의 `text`를 `word_separator`로 이어 붙인 것이 그 세그먼트의 `text`와 같아야 한다. 문장 부호는 앞 단어에 붙인다.
- `prob`은 0과 1 사이의 확신도이고, 알 수 없으면 생략한다.
- `terms_used`는 받은 `terms` 중 실제로 쓴 개수다.
- 소리가 없는 구간을 지어내 적지 않는다. 같은 문장이 반복되는 출력을 알아챌 수 있으면 걸러 낸다.

### 4.2 diarization (화자 분리)

입력: `{"audio_path": "..."}`

옵션:

| 필드 | 뜻 |
|---|---|
| `num_speakers` | 정확한 화자 수. 있으면 `min_speakers`, `max_speakers`보다 우선한다 |
| `min_speakers`, `max_speakers` | 화자 수 범위. 지원하지 않는 커넥터는 무시한다 |

출력:

```json
{
  "schema": 1,
  "capability": "diarization",
  "model_id": "example/segmentation-a+embedding-b",
  "num_speakers": 3,
  "segments": [
    {"start": 0.0, "end": 5.8, "speaker": 0},
    {"start": 6.2, "end": 13.6, "speaker": 1}
  ]
}
```

- `speaker`는 0부터 시작하는 정수이고, 같은 사람으로 본 구간은 같은 값이다. 이 번호는 이 파일 안에서만 뜻이 있다.
- `segments`는 시작 시각 순서다. 동시에 말한 구간은 서로 시간이 겹치는 세그먼트로 나타낸다.

### 4.3 speaker_embedding (화자 임베딩)

입력:

```json
{"audio_path": "...", "segments": [{"id": "g0001", "start": 0.0, "end": 5.8}]}
```

출력:

```json
{
  "schema": 1,
  "capability": "speaker_embedding",
  "model_id": "example/embedding-b",
  "dim": 192,
  "normalized": true,
  "vectors": [
    {"id": "g0001", "vector": [0.0123, -0.0456], "reason": null},
    {"id": "g0002", "vector": null, "reason": "too_short"}
  ]
}
```

- 입력의 모든 `id`가 출력에 한 번씩 있어야 한다.
- 벡터를 생성할 수 없는 구간은 `vector`를 `null`로 두고 `reason`에 이유를 적는다(`too_short`, `silent` 등).
- `normalized`가 `true`면 벡터의 길이는 1이다.
- 같은 `model_id`의 벡터끼리만 비교할 수 있다.

## 5. 본체가 지키는 것

- 작업마다 커넥터를 새로 띄우고, 결과를 받으면 `shutdown`을 보낸다.
- 작업의 제한 시간은 10분과 오디오 길이의 3배 중 긴 쪽이다. 넘기면 프로세스를 죽이고 실패로 본다.
- `retryable`이 `true`인 오류, 제한 시간 초과, 프로세스 이상 종료는 자동으로 한 번 다시 시도한다.
- 결과 파일을 읽어 이 문서의 형식에 맞는지 검사하고, 맞지 않으면 실패로 본다.
