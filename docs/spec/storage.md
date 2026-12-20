# 저장 형식

최종 수정일: 2026-12-18 · 형식 버전: 1

회의록이 디스크에 저장되는 구조를 정한다. 배경은 `docs/design.md` 6장과 7장에 있다. 모든 JSON 파일은 UTF-8이고 최상위에 `"schema": 1`이 있다. 시각은 시간대가 붙은 RFC 3339 문자열이고, 오디오 안의 위치는 초 단위 실수다.

## 1. 위치

| 무엇 | 위치 |
|---|---|
| 저장 위치(회의록, 사람, 고유명사 목록) | 설정값. 기본값은 `~/Documents/Kiroku` |
| 설정 | `~/Library/Application Support/kiroku/settings.json` |
| 색인 | `~/Library/Application Support/kiroku/index.sqlite` |
| 커넥터 | `~/Library/Application Support/kiroku/connectors/<이름>/` |
| 커넥터 다운로드 데이터 | `~/Library/Application Support/kiroku/connector-data/<이름>/` |
| 임시 변환 파일 | `~/Library/Caches/kiroku/` |

환경 변수 `KIROKU_APP_DIR`가 있으면 `~/Library/Application Support/kiroku` 대신 그 폴더를, `KIROKU_CACHE_DIR`가 있으면 `~/Library/Caches/kiroku` 대신 그 폴더를 쓴다(테스트용).

## 2. 저장 위치의 구조

```
<저장 위치>/
  .kiroku/
    people/<사람 id>.json
    terms.json
  <프로젝트>/
    project.json
    <회의 폴더>/
      meeting.json
      transcript.json
      corrections.jsonl
      audio/
        mic.flac
        mic.recording.wav
      analysis/
        transcription.mic.json
        diarization.mic.json
        embeddings.mic.json
        waveform.mic.json
```

- **프로젝트**는 저장 위치 바로 아래의 폴더 중 이름이 `.`으로 시작하지 않는 것이다. 폴더 이름이 프로젝트 이름이다.
- **회의 폴더**는 프로젝트 폴더 바로 아래의 폴더 중 `meeting.json`이 들어 있는 것이다. 더 깊은 곳의 폴더는 회의로 보지 않는다.
- 프로젝트를 정하지 않은 회의는 `미분류` 프로젝트에 둔다. 이 폴더는 필요할 때 만든다.
- 회의 폴더의 이름은 `YYYY-MM-DD HHMM 제목`이다(시각은 `started_at`에 적힌 시간대 그대로의 시각). 제목은 100자 또는 200바이트에서 자른다. 제목이 비어 있으면 `YYYY-MM-DD HHMM`이다. 제목의 `/`, `:`, 제어 문자는 `-`로 바꾼다. 같은 이름이 이미 있으면 뒤에 ` (2)`, ` (3)`을 붙인다.
- 회의의 식별 기준은 폴더 이름이 아니라 `meeting.json`의 `id`다. 폴더를 옮기거나 이름을 바꿔도 같은 회의다.
- 앱에서 제목이나 프로젝트를 바꾸면 회의 폴더의 이름과 위치도 함께 바꾼다.

## 3. meeting.json

```json
{
  "schema": 1,
  "id": "01JFB3M4Q8Z7W2K5N9R6T0V1XY",
  "title": "주간 회의",
  "started_at": "2026-12-18T14:30:05+09:00",
  "ended_at": "2026-12-18T15:31:10+09:00",
  "duration_sec": 3665.2,
  "language": "ko",
  "tracks": [
    {"id": "mic", "kind": "microphone", "file": "audio/mic.flac", "sample_rate": 48000, "channels": 1, "device": "내장 마이크"}
  ],
  "audio": {"state": "lossless", "changed_at": "2026-12-18T15:31:12+09:00"},
  "processing": {
    "transcription": {"state": "done", "connector": "example", "model_id": "example/model-a", "attempts": 1, "error": null, "updated_at": "2026-12-18T15:36:40+09:00"},
    "diarization": {"state": "done", "connector": "example2", "model_id": "example2/seg+emb", "attempts": 1, "error": null, "updated_at": "2026-12-18T15:43:02+09:00"},
    "embedding": {"state": "done", "connector": "example2", "model_id": "example2/emb", "attempts": 1, "error": null, "updated_at": "2026-12-18T15:44:10+09:00"},
    "merge": {"state": "done", "connector": null, "model_id": null, "attempts": 1, "error": null, "updated_at": "2026-12-18T15:44:11+09:00"}
  },
  "speaker_count_hint": null,
  "review": {"speakers_reviewed": false, "by": null, "at": null},
  "exclude_external": false
}
```

| 필드 | 뜻 |
|---|---|
| `id` | ULID. 만들 때 한 번 정하고 바꾸지 않는다 |
| `title` | 제목. 비어 있을 수 있다 |
| `ended_at`, `duration_sec` | 녹음이 끝나기 전에는 `null` |
| `language` | 전사에 넘기는 언어. `auto`일 수 있다 |
| `tracks[].id` | 트랙 이름. 파일 이름에 쓴다. 지금은 `mic` 하나다 |
| `tracks[].file` | 회의 폴더 기준 상대 경로. 음원을 삭제했으면 `null` |
| `audio.state` | `lossless`, `compressed`, `deleted` 중 하나 |
| `processing.<단계>.state` | `pending`, `running`, `done`, `failed`, `skipped` 중 하나 |
| `processing.<단계>.error` | 실패했을 때 사람이 읽는 이유. 아니면 `null` |
| `speaker_count_hint` | 사용자가 알려 준 화자 수. 없으면 `null` |
| `review.by` | `edit`(화자를 수정하거나 이름을 지정해서) 또는 `button`("화자 확인 완료"를 눌러서) |
| `exclude_external` | 이 회의의 내용을 외부로 보내지 않는다 |

단계는 `transcription`, `diarization`, `embedding`, `merge` 넷이다. 앱이 시작할 때 `running`으로 남아 있는 단계는 중단된 것이므로 `pending`으로 되돌린다.

## 4. transcript.json

회의록의 유일한 원본이다. `merge` 단계가 만들고, 그 뒤로는 사람의 수정만 이 파일을 바꾼다.

```json
{
  "schema": 1,
  "meeting_id": "01JFB3M4Q8Z7W2K5N9R6T0V1XY",
  "speakers": [
    {"id": "s1", "label": "화자 1", "person_id": null, "link": "unassigned"},
    {"id": "s2", "label": "화자 2", "person_id": "p_01JFB4A1B2C3D4E5F6G7H8J9K0", "link": "confirmed"}
  ],
  "utterances": [
    {"id": "u0001", "track": "mic", "start": 0.0, "end": 5.52, "speaker": "s1",
     "text": "이번 주 배포 일정은 목요일 오전으로 잡혀 있습니다.",
     "raw_text": "이번 주 배포 일정은 목요일 오전으로 잡혀 있습니다.",
     "speaker_confidence": 0.94}
  ]
}
```

| 필드 | 뜻 |
|---|---|
| `speakers[].id` | `s1`, `s2` ... 발화 목록에 처음 나오는 순서로 매긴다. 한 번 쓴 번호는 다시 쓰지 않는다 |
| `speakers[].label` | 사람에 연결되지 않았을 때 표시되는 이름. `화자 1`처럼 번호를 따른다 |
| `speakers[].person_id` | 연결된 사람. 없으면 `null` |
| `speakers[].link` | `unassigned`(연결 없음), `confirmed`(사람이 지정), `auto`(높은 확신으로 자동), `guess`(낮은 확신으로 자동). 첫 버전은 앞의 둘만 만든다 |
| `utterances[].id` | `u0001`처럼 `u`와 네 자리 이상의 번호. 한 번 쓴 번호는 다시 쓰지 않는다 |
| `utterances[].speaker` | `speakers`의 `id` |
| `utterances[].text` | 화면에 표시되는 현재 문장 |
| `utterances[].raw_text` | 기계가 출력한 문장. 바꾸지 않는다. 대응하는 원문이 없으면 `null`(6장의 나누기 참고) |
| `utterances[].speaker_confidence` | 0과 1 사이. 이 발화의 길이 중 배정된 화자의 화자 분리 구간이 덮은 비율. 계산할 수 없으면 `null` |

- `utterances`는 `start` 순서로 둔다. 같으면 `id` 순서다.
- 화면에 표시되는 화자 이름은 연결된 사람이 있으면 그 사람의 이름이고, 없으면 `label`이다.

## 5. corrections.jsonl

사람이 수정할 때마다 한 줄을 뒤에 추가한다. 이미 기록된 줄은 수정하거나 삭제하지 않는다. 파일은 첫 수정 때 만든다.

```json
{"at":"2026-12-18T16:02:11+09:00","kind":"text","utterance_id":"u0042","from":"배포는 목요일 오전으로 하조","to":"배포는 목요일 오전으로 하죠","by":"user"}
{"at":"2026-12-18T16:02:40+09:00","kind":"speaker","utterance_id":"u0042","from":"s2","to":"s1","start":312.48,"end":318.02,"by":"user"}
{"at":"2026-12-18T16:03:05+09:00","kind":"split","utterance_id":"u0043","at_char":14,"at_sec":322.9,"new_ids":["u0043","u0118"],"by":"user"}
{"at":"2026-12-18T16:03:30+09:00","kind":"speaker_link","speaker_id":"s1","from_person":null,"to_person":"p_01JFB4A1B2C3D4E5F6G7H8J9K0","by":"user"}
{"at":"2026-12-18T16:04:00+09:00","kind":"speaker_new","speaker_id":"s4","by":"user"}
{"at":"2026-12-18T16:05:00+09:00","kind":"review","value":true,"by":"button"}
```

| `kind` | 뜻 | 검토 완료로 보는가 |
|---|---|---|
| `text` | 문장을 수정했다 | 아니다 |
| `speaker` | 발화의 화자를 바꿨다. 그때의 발화 구간을 `start`, `end`에 함께 적는다 | 그렇다 |
| `split` | 발화를 둘로 나눴다 | 아니다 |
| `speaker_link` | 화자를 사람에 연결하거나 연결을 바꿨다(화자 이름 변경) | 그렇다 |
| `speaker_new` | 회의에 없던 화자를 새로 만들었다 | 아니다 |
| `review` | "화자 확인 완료"를 눌렀거나 취소했다 | `value`를 따른다 |

`by`는 `user`(사람이 직접), `suggestion`(제안을 수락), `button` 중 하나다. "그렇다"인 줄이 추가되면 `meeting.json`의 `review`를 `speakers_reviewed: true`, `by: "edit"`로 바꾼다. 이미 `true`면 그대로 둔다.

## 6. 수정 연산

수정은 `transcript.json`을 바꾸고 `corrections.jsonl`에 한 줄을 추가하는 일을 함께 한다.

| 연산 | `transcript.json`의 변화 |
|---|---|
| 문장 수정 | 발화의 `text`를 바꾼다. `raw_text`는 그대로다. 앞뒤 공백을 제거한 결과가 비면 거부한다 |
| 문장의 화자 변경 | 발화의 `speaker`를 다른 `speakers[].id`로 바꾼다. `speaker_confidence`는 `null`로 바꾼다 |
| 새 화자 만들기 | `speakers`에 다음 번호의 화자를 추가한다. 문장의 화자를 회의에 없던 사람으로 바꿀 때 먼저 한다 |
| 화자 이름 변경 | 화자를 사람에 연결한다. 이름이 같은 사람이 있으면 그 사람에, 없으면 사람을 새로 만들어 연결한다. `link`는 `confirmed`가 된다. 이름을 비우면 연결을 해제하고 `link`는 `unassigned`가 된다 |
| 문장 나누기 | 아래 규칙을 따른다 |
| 화자 확인 완료 | `meeting.json`의 `review`를 바꾼다 |

문장 나누기의 규칙:

1. 나눌 위치는 `text`의 글자 위치 `at_char`다(유니코드 스칼라 값 기준, 0보다 크고 길이보다 작다). 앞부분과 뒷부분의 앞뒤 공백을 제거한 뒤 둘 중 하나라도 비면 거부한다.
2. 나누는 시각 `at_sec`는 이렇게 정한다. `text`가 `raw_text`와 같고 그 발화 구간의 단어별 시간이 `analysis/transcription.<트랙>.json`에 있으면, 뒷부분의 첫 단어가 시작하는 시각이다. 그렇지 않으면 `start + (end - start) × (앞부분 글자 수 ÷ (앞부분 글자 수 + 뒷부분 글자 수))`다(글자 수는 앞뒤 공백을 제거한 뒤에 센다). 결과는 `start`보다 크고 `end`보다 작아야 하고, 벗어나면 가운데 시각을 쓴다.
3. 앞부분은 원래 발화의 `id`를 그대로 쓰고 `end`가 `at_sec`가 된다. 뒷부분은 사용되지 않은 다음 번호의 `id`를 부여받고 `start`가 `at_sec`가 된다. 화자는 둘 다 원래 화자다.
4. `raw_text`는 `text`가 `raw_text`와 같았으면 같은 위치에서 나누고, 달랐으면 두 발화 모두 `null`로 둔다.
5. `speaker_confidence`는 두 발화 모두 `null`로 둔다.

## 7. analysis 폴더

기계의 결과다. 사람의 수정으로 바꾸지 않는다.

| 파일 | 내용 |
|---|---|
| `transcription.<트랙>.json` | 전사 커넥터의 출력 그대로(`connector-protocol.md` 4.1) |
| `diarization.<트랙>.json` | 화자 분리 커넥터의 출력 그대로(4.2) |
| `embeddings.<트랙>.json` | 화자 임베딩 커넥터의 출력에 `segments`를 더한 것. `segments`는 요청에 넣은 구간 목록(`id`, `start`, `end`, 화자 분리의 `speaker`)이다 |
| `waveform.<트랙>.json` | 파형 요약 |

임베딩을 요청하는 구간은 화자 분리의 세그먼트 전체이고, `id`는 시작 시각 순서로 `g0001`부터 매긴다.

파형 요약:

```json
{"schema": 1, "peaks_per_sec": 50, "duration_sec": 136.0, "peaks": [0, 12, 87, 255]}
```

`peaks`는 1초를 `peaks_per_sec`개로 나눈 칸마다, 그 칸에서 절댓값이 가장 큰 샘플을 0에서 255 사이의 정수로 바꾼 값이다(255가 최대 진폭). 여러 채널이면 채널 중 가장 큰 값을 쓴다.

## 8. 음원

- 녹음 중에는 `audio/<트랙>.recording.wav`에 PCM으로 쓴다. 녹음이 끝나면 `audio/<트랙>.flac`으로 변환하고 `.recording.wav`를 삭제한다.
- 앱이 시작할 때 `.recording.wav`가 남아 있는 회의는 녹음 중에 끊긴 것이다. 파일을 읽을 수 있는 데까지 복구해 `.flac`으로 변환하고, `ended_at`과 `duration_sec`을 채운 뒤 처리를 시작한다.
- 샘플의 샘플레이트, 채널 수, 비트 깊이는 장치가 준 그대로 둔다.
- 음원을 삭제하면 `audio/` 안의 파일을 OS의 휴지통으로 보내고, `tracks[].file`을 `null`로, `audio.state`를 `deleted`로 바꾼다. `analysis/`는 건드리지 않는다.

## 9. 사람과 고유명사 목록

`.kiroku/people/<id>.json`:

```json
{"schema": 1, "id": "p_01JFB4A1B2C3D4E5F6G7H8J9K0", "name": "김민수", "created_at": "2026-12-18T16:03:30+09:00"}
```

사람의 `id`는 `p_`와 ULID다. 이름은 앞뒤 공백을 제거한 뒤 비교하고, 같은 이름의 사람을 중복 생성하지 않는다.

`.kiroku/terms.json`과 `<프로젝트>/project.json`:

```json
{"schema": 1, "terms": ["Kiroku", "분기 계획"]}
```

고유명사 목록은 프로젝트의 `terms`, 사람들의 `name`(이름 순), 전체 공통 `terms`의 순서로 이어 붙이고, 앞뒤 공백을 제거한 뒤 빈 항목과 중복 항목을 제외한다. 이 목록은 전사 뒤의 고유명사 교정에 쓴다. 설정의 `transcription_terms`가 `true`일 때만 전사에도 넘긴다.

## 10. settings.json

```json
{
  "schema": 1,
  "data_root": "/Users/me/Documents/Kiroku",
  "language": "ko",
  "last_project": "미분류",
  "input_device": null,
  "transcription_terms": false,
  "record_on_launch": false,
  "onboarding_done": false,
  "connectors": {
    "transcription": {"name": "whisper-cpp", "config": {}},
    "diarization": {"name": "sherpa-onnx", "config": {}},
    "speaker_embedding": {"name": "sherpa-onnx", "config": {}}
  }
}
```

`language`는 마지막으로 선택한 전사 언어이며 다음 녹음이 이 언어로 시작한다(녹음 화면에서 바꾸면 이 값도 바뀐다). `input_device`는 녹음에 쓸 입력 장치이고 `null`이면 시스템 기본 입력이다. `record_on_launch`는 앱을 실행하면 곧바로 녹음을 시작할지이고, `onboarding_done`은 첫 실행 안내를 마쳤는지이며, 둘 다 기본값은 `false`다. 두 필드가 없는 옛 파일도 읽을 수 있고 없으면 `false`로 본다. `transcription_terms`는 고유명사 목록을 전사에도 넘길지 여부이며 기본값은 `false`다. 기능마다 쓸 커넥터의 이름과 그 커넥터에 넘길 `config`를 적는다. 기능에 커넥터가 설정되어 있지 않으면 그 기능의 단계는 `skipped`가 된다. 파일이 없으면 위 예시에서 `data_root`만 `~/Documents/Kiroku`의 절대 경로로 바꾼 값을 기본값으로 쓴다.

## 11. 쓰기 규칙

- JSON 파일은 같은 폴더에 임시 이름으로 쓴 뒤 이름을 바꿔서 덮어쓴다. 쓰다 만 파일이 남지 않게 한다.
- `corrections.jsonl`은 뒤에 붙여 쓰기만 한다.
- 사람이 `meeting.json`이나 `transcript.json`을 직접 수정할 수 있다. 읽을 때 형식이 맞지 않으면 그 회의만 "읽을 수 없음"으로 표시하고 다른 회의는 정상으로 다룬다.
- 알 수 없는 필드는 읽고 다시 쓸 때 그대로 보존한다.
