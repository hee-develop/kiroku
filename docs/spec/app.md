# 앱 명세

최종 수정일: 2026-12-20

Tauri 앱의 백엔드(Rust)와 프런트엔드(React)가 주고받는 약속, 그리고 화면이 하는 일을 정한다. 코어의 동작은 `core.md`, 파일 형식은 `storage.md`를 따른다.

## 1. 구성

```
app/
  package.json        화면의 의존성과 스크립트(pnpm)
  src/                프런트엔드(React, TypeScript, Vite)
  src-tauri/          백엔드(Rust, Tauri v2). kiroku-core를 경로 의존성으로 쓴다
```

- 화면은 백엔드를 `src/ipc/`의 한 인터페이스로만 호출한다. 그 인터페이스의 구현은 둘이다. 하나는 Tauri의 `invoke`와 `listen`을 쓰는 실제 구현이고, 하나는 메모리 안의 예시 자료로 동작하는 모의 구현이다. 환경 변수 `VITE_MOCK=1`이면 모의 구현을 쓴다. 모의 구현은 브라우저만으로 화면을 띄워 확인하는 데 쓴다.
- 개발 서버의 포트는 1420이고 빌드 결과는 `app/dist`다.
- 화면에 표시되는 문구는 한 모듈(`src/strings.ts`)에 모은다. 지금은 한국어만 둔다.

## 2. 창과 메뉴바

- 메인 창 하나와 메뉴바(트레이) 아이콘 하나가 있다.
- 메인 창을 닫으면 창만 숨고 앱은 메뉴바에 남는다. 앱 종료는 메뉴바 메뉴의 "종료"로 한다.
- 메뉴바 메뉴: 녹음 시작 또는 녹음 종료(상태에 따라), 창 열기, 종료. 녹음 중에는 아이콘이나 제목으로 녹음 중임을 표시한다.
- 앱은 한 번에 하나만 뜬다. 다시 실행하면 이미 떠 있는 앱의 메인 창을 연다.

## 3. 자료 형식

백엔드가 화면에 넘기는 자료다. 필드 이름은 JSON 그대로다.

```ts
type Step = "transcription" | "diarization" | "embedding" | "merge";
type StepState = "pending" | "running" | "done" | "failed" | "skipped";
type MeetingStatus = "recording" | "processing" | "ready" | "failed" | "unreadable";
type AudioState = "lossless" | "compressed" | "deleted";
type SpeakerLink = "unassigned" | "confirmed" | "auto" | "guess";
type MicPermission = "granted" | "denied" | "undetermined";

interface MeetingSummary {
  id: string;
  project: string;
  title: string;                 // 비어 있을 수 있다
  display_title: string;         // 제목이 비면 회의 폴더의 이름
  started_at: string;            // RFC 3339
  duration_sec: number | null;
  status: MeetingStatus;
  audio_state: AudioState;
  speakers_reviewed: boolean;
  utterance_count: number;
  speaker_names: string[];
  steps: Record<Step, { state: StepState; error: string | null; fraction: number | null }>;
  error: string | null;          // 읽을 수 없는 회의의 이유
}

interface Speaker {
  id: string;
  label: string;
  person_id: string | null;
  link: SpeakerLink;
  name: string;                  // 화면에 표시할 이름. 연결된 사람의 이름, 없으면 label
}

interface Utterance {
  id: string;
  track: string;
  start: number;
  end: number;
  speaker: string | null;        // 임시 보기에서는 null
  text: string;
  raw_text: string | null;
  speaker_confidence: number | null;
}

interface Transcript { speakers: Speaker[]; utterances: Utterance[]; }

interface MeetingDetail {
  summary: MeetingSummary;
  folder_path: string;
  language: string;
  audio_path: string | null;     // 재생할 파일의 절대 경로. 음원을 삭제했으면 null
  transcript: Transcript | null;
  provisional: boolean;          // true면 transcript는 결합 전의 전사 결과로 만든 임시 보기다(화자 없음, 수정 불가)
}

interface Waveform { peaks_per_sec: number; duration_sec: number; peaks: number[]; }
interface Person { id: string; name: string; }
interface Project { name: string; meeting_count: number; }
interface RecordingState { meeting_id: string; started_at: string; device_name: string; language: string; }
interface InputDevice { id: string; name: string; is_default: boolean; }

interface CheckItem {
  key: string; label: string; ok: boolean; detail: string;
  installable: boolean; size_bytes: number | null; source: string | null;
}
interface ConnectorStatus {
  capability: "transcription" | "diarization" | "speaker_embedding";
  name: string | null;           // 설정에 지정된 커넥터. 없으면 null
  found: boolean;                // 커넥터 폴더가 있는지
  ready: boolean;
  model_id: string | null;
  items: CheckItem[];
  error: string | null;
}

interface Settings {
  data_root: string;
  language: string;              // 마지막으로 선택한 전사 언어. 다음 녹음이 이 언어로 시작한다
  input_device: string | null;   // null이면 시스템 기본 입력
  last_project: string;
  record_on_launch: boolean;     // 앱을 실행하면 곧바로 녹음을 시작한다. 기본값 false
  onboarding_done: boolean;      // 첫 실행 안내를 마쳤는지. 기본값 false
}

interface CommandError { code: string; message: string; }  // message는 사람이 읽는 한국어
```

`MeetingDetail.provisional`: `transcript.json`이 아직 없고 전사 단계만 끝났으면, 백엔드가 전사 결과의 세그먼트를 발화처럼 담아 `provisional: true`로 넘긴다. 전사도 끝나지 않았으면 `transcript`는 `null`이다.

자료를 채우는 규칙:

- 화자 분리만 실패한 회의는 코어가 화자 한 명으로 결합하므로 `status`는 `ready`, `provisional`은 `false`, `steps.diarization.state`는 `failed`로 온다. 화면은 회의록을 수정할 수 있는 상태로 표시하면서, 화자 분리에 실패했다는 안내와 다시 시도 버튼을 함께 표시한다.
- 읽을 수 없는 회의도 `started_at`을 채운다. 회의 폴더 이름의 앞부분(`YYYY-MM-DD HHMM`)에서 읽고, 읽을 수 없으면 폴더의 수정 시각을 쓴다. `display_title`은 폴더 이름이고 `id`는 폴더 경로에서 만든 고정된 값이다.
- `speaker_names`에는 발화에 실제로 쓰인 화자의 이름만 넣는다.
- 명령의 인자 이름은 이 문서에 적힌 그대로(snake_case)다.
- `MicPermission`: 운영체제가 아직 묻지 않았으면 `undetermined`, 사용자가 거절했거나 기기 정책으로 막혀 있으면 `denied`다. 마이크 권한이라는 개념이 없는 운영체제에서는 항상 `granted`다. 디버그 빌드에서 `KIROKU_DEBUG_INPUT_WAV`로 마이크를 대신할 때도 `granted`다.

## 4. 명령

화면이 백엔드를 호출하는 명령이다. 실패하면 `CommandError`로 거절한다.

| 명령 | 인자 | 결과 | 동작 |
|---|---|---|---|
| `get_settings` | 없음 | `Settings` | |
| `update_settings` | `{ patch: Partial<Settings> }` | `Settings` | `data_root`를 바꾸면 색인을 다시 만들고 감시 대상을 바꾼다. 기존 자료는 옮기지 않는다 |
| `list_input_devices` | 없음 | `InputDevice[]` | |
| `get_recording_state` | 없음 | `RecordingState \| null` | |
| `get_mic_permission` | 없음 | `MicPermission` | 지금의 마이크 권한 상태. 권한 창을 띄우지 않는다 |
| `request_mic_permission` | 없음 | `MicPermission` | `undetermined`면 운영체제의 권한 창을 띄우고 사용자가 답할 때까지 기다려 그 결과를 돌려준다. 그 밖에는 지금 상태를 그대로 돌려준다 |
| `open_mic_settings` | 없음 | 없음 | 시스템 설정의 마이크 권한 화면을 연다 |
| `start_recording` | 없음 | `RecordingState` | 회의를 만들고 `Settings.language`의 언어로 녹음을 시작한다. 이미 녹음 중이면 오류. 마이크 권한이 `granted`가 아니면 회의를 만들지 않고 오류(`code`는 `mic_permission`) |
| `set_recording_language` | `{ language }` | `RecordingState` | 녹음 중인 회의의 전사 언어를 바꾸고 `Settings.language`도 같은 값으로 바꾼 뒤 `recording-state`를 보낸다. 녹음 중이 아니면 오류(`code`는 `invalid_state`). 빈 값이면 오류(`invalid_input`) |
| `stop_recording` | 없음 | `MeetingSummary` | 녹음을 마무리하고 처리를 예약한다 |
| `list_projects` | 없음 | `Project[]` | |
| `create_project` | `{ name }` | `Project` | 같은 이름이 이미 있으면 오류(`code`는 `already_exists`) |
| `list_meetings` | `{ project?: string, from?: string, to?: string }` | `MeetingSummary[]` | `from`, `to`는 `YYYY-MM-DD`(현지 날짜, 양 끝 포함). 최신순 |
| `get_meeting` | `{ meeting_id }` | `MeetingDetail` | |
| `get_waveform` | `{ meeting_id, track }` | `Waveform \| null` | |
| `set_meeting_info` | `{ meeting_id, title?: string, project?: string }` | `MeetingSummary` | 회의 폴더도 옮긴다. `project`를 주면 `last_project`도 바꾼다 |
| `retry_processing` | `{ meeting_id, from_step?: Step }` | `MeetingSummary` | `from_step`이 없으면 끝나지 않은 단계부터 |
| `edit_utterance_text` | `{ meeting_id, utterance_id, text }` | `Transcript` | |
| `edit_utterance_speaker` | `{ meeting_id, utterance_id, speaker_id?: string, new_speaker_name?: string }` | `Transcript` | 둘 중 하나만 준다. `new_speaker_name`이면 새 화자를 만들고 그 이름의 사람에 연결한 뒤 배정한다 |
| `rename_speaker` | `{ meeting_id, speaker_id, name }` | `Transcript` | 빈 이름이면 연결을 끊는다 |
| `split_utterance` | `{ meeting_id, utterance_id, at_char }` | `Transcript` | |
| `set_reviewed` | `{ meeting_id, value: boolean }` | `MeetingSummary` | |
| `list_people` | 없음 | `Person[]` | 이름순 |
| `get_terms` | `{ project?: string }` | `string[]` | `project`가 없으면 전체 공통 목록 |
| `set_terms` | `{ project?: string, terms: string[] }` | `string[]` | |
| `export_text` | `{ meeting_id, format: "md" \| "txt" }` | `string` | 내보낸 글 |
| `copy_export` | `{ meeting_id, format }` | 없음 | 클립보드에 넣는다 |
| `save_export` | `{ meeting_id, format }` | `string \| null` | 저장 대화상자를 띄워 파일로 쓴다. 쓴 경로, 취소하면 null |
| `reveal_meeting` | `{ meeting_id }` | 없음 | 회의 폴더를 Finder에서 연다 |
| `delete_audio` | `{ meeting_id, delete_voice_samples: boolean }` | `MeetingSummary` | 첫 버전에는 성문 샘플이 없으므로 둘째 인자는 받기만 한다 |
| `delete_meeting` | `{ meeting_id }` | 없음 | |
| `check_connectors` | 없음 | `ConnectorStatus[]` | 기능 셋에 대해 하나씩 |
| `install_connector_items` | `{ name, keys: string[] }` | 없음 | 끝날 때까지 기다린다. 진행은 이벤트로 알린다 |
| `reveal_connectors_folder` | 없음 | 없음 | 커넥터 폴더(`storage.md` 1장)가 없으면 만들고 Finder에서 연다 |

## 5. 이벤트

백엔드가 화면에 보내는 이벤트다.

| 이벤트 | 내용 | 언제 |
|---|---|---|
| `recording-state` | `RecordingState \| null` | 녹음이 시작되거나 끝났을 때, 녹음 중에 전사 언어가 바뀌었을 때 |
| `mic-permission-needed` | 없음 | 메뉴바에서 녹음을 시작하려 했는데 마이크 권한이 `granted`가 아닐 때. 백엔드는 메인 창을 열어 앞에 표시하고 이 이벤트를 보낸다(오류 창은 띄우지 않는다). 화면은 시작 안내(7.8)를 띄운다 |
| `recording-level` | `{ rms: number, peak: number }` (0에서 1) | 녹음 중 1초에 10번쯤 |
| `recording-stopped` | `{ meeting_id }` | 녹음이 끝났을 때. 화면의 버튼으로 끝냈든 메뉴바에서 끝냈든 항상 보낸다. 화면은 이 이벤트를 받았을 때만 프로젝트와 제목을 묻는다 |
| `meeting-changed` | `{ meeting_id }` | 회의의 파일이 바뀌었을 때(앱이 바꿨든 밖에서 바꿨든) |
| `meetings-changed` | 없음 | 회의가 생기거나 없어지거나 옮겨졌을 때 |
| `processing-progress` | `{ meeting_id, step: Step, state: StepState, fraction: number \| null }` | 처리 단계가 진행될 때 |
| `connector-install` | `{ name, key, fraction: number \| null, message: string, done: boolean, error: string \| null }` | 설치가 진행될 때 |

## 6. 백엔드가 하는 일

- **녹음**: 입력 장치가 주는 샘플레이트와 채널 그대로 `audio/mic.recording.wav`에 쓴다. 1초에 한 번 이상 디스크에 기록(flush)한다. 녹음 중에는 맥이 절전 모드로 들어가지 않게 한다.
- **종료**: 코어의 "녹음 마무리"를 부르고 처리 대기열에 넣는다. 메인 창을 열어 앞으로 표시하고 `recording-stopped`를 보낸다.
- **처리 대기열**: 회의를 한 번에 하나씩 처리한다. 앱이 시작할 때 끝나지 않은 회의(끊긴 녹음 포함)를 찾아 대기열에 넣는다.
- **감시**: 코어의 파일 변경 감시를 켜고, 변경을 `meeting-changed`와 `meetings-changed`로 알린다.
- **재생**: 화면이 `audio_path`를 웹뷰가 읽을 수 있는 주소로 바꿔 재생한다. 저장 위치의 파일만 읽을 수 있게 범위를 제한한다.
- **권한**: 마이크 사용 설명을 앱 정보에 넣는다. 마이크 권한을 읽고 요청하는 일은 운영체제에 묶인 모듈에 두고, 입력 장치를 여는 쪽(시험에서는 가짜 입력)이 권한 상태를 답하게 해서 시험에서 바꿔 끼울 수 있게 한다. 녹음을 시작할 때 권한이 `granted`가 아니면 입력 장치를 열지 않는다(운영체제가 안내 없이 권한 창을 띄우는 일이 없게 한다).
- **전사 언어**: 회의의 전사 언어는 녹음을 시작할 때 `Settings.language`로 정하고, 녹음 중에는 `set_recording_language`로 바꿀 수 있다. 전사는 녹음이 끝난 뒤에 시작하므로 끝내기 전에 바꾼 언어가 쓰인다.

## 7. 화면

### 7.1 배치

세 칸이다. 왼쪽은 프로젝트, 가운데는 회의 목록, 오른쪽은 회의 보기다. 설정은 별도 화면(또는 모달)이다. 라이트 모드와 다크 모드를 시스템 설정에 맞춘다.

### 7.2 왼쪽: 프로젝트와 녹음

- "전체"와 프로젝트 목록(이름, 회의 수). 선택하면 가운데 목록이 해당 프로젝트로 필터링된다.
- 맨 위에 녹음 버튼. 이 칸에서 가장 눈에 띄는 크기(높이 44px 안팎)로 둔다. 녹음 중에는 경과 시간, 입력 음량 표시, 종료 버튼을 표시한다. 종료 버튼도 같은 크기다.
- 녹음 버튼 바로 아래에 전사 언어를 선택하는 칸을 둔다. 녹음 전에는 `Settings.language`를 표시하고 바꾸면 `update_settings`를 호출한다. 녹음 중에는 `RecordingState.language`를 표시하고 바꾸면 `set_recording_language`를 호출한다.
- 그 아래에 준비 알림을 둔다. 마이크 권한이 `granted`가 아니면 "마이크 권한이 필요합니다"를 표시하고 누르면 시작 안내(7.8)를 띄운다. 준비되지 않은 커넥터가 있으면 "커넥터 준비가 필요합니다"를 표시하고 누르면 설정을 연다. 둘 다 문제없으면 아무것도 표시하지 않는다.
- 녹음 버튼을 눌렀는데 `start_recording`이 `mic_permission`으로 거절되면 오류 알림 대신 시작 안내(7.8)를 띄운다.
- 맨 아래에 설정으로 가는 버튼. 커넥터가 준비되지 않았으면 여기에 알림 표시를 붙인다.

### 7.3 가운데: 회의 목록

- 날짜별로 묶어 최신순으로 표시한다. 각 행마다 제목, 시작 시각, 길이, 화자 이름, 상태 표시(녹음 중, 처리 중과 진행률, 실패, 읽을 수 없음), 음원 삭제 여부를 표시한다.
- 상단에 날짜 범위 필터(시작일, 종료일).
- 회의가 없으면 녹음을 시작하라는 안내를 표시한다.

### 7.4 오른쪽: 회의 보기

헤더:
- 제목(클릭해 수정), 프로젝트(선택해 변경), 일시, 길이, 상태.
- 메뉴: Markdown 복사, 텍스트 복사, 파일로 저장, Finder에서 보기, 다시 처리, 음원 삭제, 회의 삭제.

화자:
- 화자마다 색상이 있는 화자 배지. 클릭하면 이름을 수정한다(등록된 사람의 이름을 제안으로 표시한다).
- "화자 확인 완료" 버튼. 검토 완료 상태면 그 사실과 취소 버튼을 표시한다.

파형과 재생:
- 파형 요약을 그리고, 그 아래나 위에 발화 구간을 화자 색으로 칠한다. 재생 위치를 선으로 표시하고, 클릭하면 해당 위치로 이동한다.
- 재생과 일시정지, 재생 속도(1, 1.25, 1.5, 2배), 현재 시각과 전체 길이. 스페이스 키로 재생과 일시정지.
- 음원을 삭제한 회의는 파형만 표시하고 재생 버튼을 비활성화하며, 음원이 삭제되었다고 안내한다.

발화 목록:
- 발화마다 시작 시각, 화자 배지, 문장. 연속된 같은 화자의 발화는 화자 배지를 한 번만 표시한다. 발화가 수천 개여도 느려지지 않게 화면에 보이는 부분만 그린다.
- 재생 중인 발화를 강조하고, 재생을 따라 목록이 움직인다. 사용자가 직접 스크롤하면 따라가기를 멈추고 "현재 위치로" 버튼을 표시한다.
- 발화의 시각을 누르면 그 위치부터 재생한다.
- 문장을 클릭하면 그 자리에서 수정한다. Enter로 저장, Esc로 취소. `raw_text`와 다른 문장에는 수정됨 표시를 한다.
- 수정 중에 Cmd+Enter를 누르면 커서 위치에서 발화를 둘로 나눈다(수정 중이던 내용은 먼저 저장한다).
- 화자 배지를 클릭하면 화자를 변경하는 목록이 뜬다. 이 회의의 화자들, 사람 이름으로 찾기, 새 이름 입력.
- `speaker_confidence`가 0.5보다 낮은 발화는 화자 배지를 흐리게 표시한다.
- 임시 보기(`provisional`)에서는 화자 없이 문장만 표시하고 수정할 수 없으며, 화자 분리 중이라고 안내한다.

상태별:
- 처리 중: 단계별 상태와 진행률을 표시한다.
- 실패: 이유와 "다시 시도" 버튼을 표시한다. 화자 분리만 실패했으면 회의록은 표시하고, 실패 사실과 다시 시도 버튼을 안내한다.
- 읽을 수 없음: 이유와 "Finder에서 보기" 버튼을 표시한다.

### 7.5 녹음을 끝냈을 때

`recording-stopped`를 받으면 프로젝트(기존 목록에서 선택하거나 새로 생성, 기본값은 마지막으로 사용한 프로젝트)와 제목(기본값은 빈칸)을 묻는 대화상자를 띄운다. "저장"은 `set_meeting_info`를 호출하고, "나중에"나 닫기는 아무것도 하지 않는다. 대화상자와 관계없이 처리는 이미 시작돼 있다.

### 7.6 삭제 확인

- 음원 삭제: 잃는 것(재생, 더 나은 모델로 다시 전사하거나 화자를 다시 나누는 일)을 알리고 확인받는다. 화자를 검토하지 않은 회의면 들으면서 확인할 수 없게 된다고 따로 경고한다.
- 회의 삭제: 회의 폴더 전체가 휴지통으로 이동한다고 알리고 확인받는다.

### 7.7 설정

- 저장 위치(표시, 폴더 선택), 입력 장치, "실행 후 곧바로 녹음 시작"(`record_on_launch`, 기본 꺼짐). 전사 언어는 설정에 두지 않고 녹음 칸(7.2)에서 선택한다. 폴더 선택은 화면이 Tauri의 대화상자 플러그인으로 폴더를 선택한 뒤 `update_settings`를 호출한다. 백엔드는 이 플러그인을 등록하고 권한을 열어 둔다.
- 고유명사 목록: 전체 공통과 프로젝트별. 한 줄에 하나씩 적는다. 첫 버전의 화면에는 이 항목을 표시하지 않는다(고유명사 교정이 들어가는 단계에서 표시한다). `get_terms`, `set_terms` 명령은 그대로 둔다.
- 커넥터: 기능마다 상태와 점검 항목을 표시하고, 설치할 수 있는 항목에는 크기와 출처를 표시하며 설치 버튼과 진행률을 둔다. 다운로드하기 전에 무엇을 어디서 얼마나 받는지 보여 주고 확인받는다.
- 커넥터를 찾을 수 없는 기능(`found`가 `false`)에는 그 기능에 커넥터가 필요하다는 것, 커넥터 폴더에 설정에 적힌 이름의 커넥터가 있어야 한다는 것, 저장소의 `scripts/install-connectors.sh`로 설치할 수 있다는 것을 알리고 "커넥터 폴더 열기"(`reveal_connectors_folder`) 버튼을 둔다. 커넥터의 이름은 `ConnectorStatus.name`에서 가져오고 글에 특정 커넥터의 이름을 박아 두지 않는다.

### 7.8 시작 안내

처음 실행했을 때, 그리고 녹음에 필요한 것이 빠졌을 때 띄우는 대화상자다.

언제 띄우나:
- 화면이 뜬 뒤 `Settings.onboarding_done`이 `false`일 때(첫 실행)
- 화면이 뜬 뒤 마이크 권한이 `undetermined`일 때
- `start_recording`이 `mic_permission`으로 거절됐을 때, `mic-permission-needed`를 받았을 때, 왼쪽 칸의 마이크 알림을 눌렀을 때

무엇을 표시하나:
- 앱이 하는 일 한두 문장(회의를 녹음하고, 끝나면 회의록을 만든다).
- 마이크 권한: 왜 필요한지와 지금 상태. `undetermined`면 "마이크 권한 허용" 버튼(`request_mic_permission`)을 둔다. 운영체제의 권한 창은 이 버튼을 눌렀을 때만 뜬다. `denied`면 시스템 설정에서 켜야 한다고 알리고 "시스템 설정 열기"(`open_mic_settings`)를 둔다. `granted`면 허용됐다고 표시한다. 창이 다시 앞으로 나오면 권한 상태를 다시 읽는다.
- 커넥터: 전사와 화자 분리는 커넥터가 맡는다고 알린다. 전사 커넥터가 준비되지 않으면 녹음은 저장되지만 회의록은 커넥터를 준비한 뒤 "다시 처리"해야 만들어지고, 화자 분리 커넥터가 준비되지 않으면 회의록은 만들어지되 모든 발화가 한 화자로 묶인다(`core.md` 4장)는 것도 알린다. 기능 셋의 상태(준비됨, 설치할 항목이 있음, 찾을 수 없음)를 표시하고, 준비되지 않은 것이 있으면 "설정에서 준비하기"(대화상자를 닫고 설정을 연다)를 둔다.
- "시작하기"로 닫는다. 빠진 것이 있어도 닫을 수 있다. 닫을 때 `onboarding_done`이 `false`였으면 `update_settings`로 `true`로 바꾼다.

### 7.9 실행 후 곧바로 녹음 시작

`Settings.record_on_launch`가 켜져 있으면 화면이 앱 실행 뒤 처음 뜰 때 한 번 `start_recording`을 호출한다. 조건은 `onboarding_done`이 `true`이고, 마이크 권한이 `granted`이고, 녹음 중이 아닌 것이다. 조건이 맞지 않으면 시작하지 않는다(권한이 없으면 7.8의 안내나 7.2의 알림이 표시된다). 화면을 다시 불러오거나 숨겼던 창을 다시 열 때는 시작하지 않는다(같은 실행 안에서 한 번만). 실패하면 오류 알림을 표시한다. 전사 언어는 `Settings.language`이고, 녹음 중에 7.2의 칸에서 바꿀 수 있다.

### 7.10 화면이 죽었을 때

화면의 코드가 오류로 멈추면 빈 창 대신 오류가 났다는 안내와 오류 내용, "다시 불러오기" 버튼을 표시한다. 녹음과 처리는 백엔드에서 하므로 화면이 죽어도 이어진다는 것을 함께 알린다.

재생 위치처럼 읽을 때마다 값이 달라질 수 있는 것은 화면이 직접 읽지 않고, 재생기가 알림을 보낼 때 한 번 읽어 둔 값을 쓴다(웹뷰에 따라 재생 중의 현재 시각이 읽을 때마다 달라져, 그 값을 그대로 화면 상태로 쓰면 다시 그리기가 끝없이 반복된다).
