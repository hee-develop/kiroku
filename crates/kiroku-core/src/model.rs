//! 저장 형식(`storage.md`)의 타입. 모르는 필드는 `extra`에 담아 보존한다.

use std::fmt;

use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub type Extra = serde_json::Map<String, Value>;
pub type Timestamp = DateTime<FixedOffset>;

pub const SCHEMA: u32 = 1;
pub const UNCATEGORIZED: &str = "미분류";

pub fn now() -> Timestamp {
    chrono::Local::now().fixed_offset()
}

fn schema() -> u32 {
    SCHEMA
}

fn default_language() -> String {
    "auto".into()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Transcription,
    Diarization,
    Embedding,
    Merge,
}

impl Stage {
    pub const ALL: [Stage; 4] = [
        Stage::Transcription,
        Stage::Diarization,
        Stage::Embedding,
        Stage::Merge,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Stage::Transcription => "transcription",
            Stage::Diarization => "diarization",
            Stage::Embedding => "embedding",
            Stage::Merge => "merge",
        }
    }

    pub fn label_ko(self) -> &'static str {
        match self {
            Stage::Transcription => "전사",
            Stage::Diarization => "화자 분리",
            Stage::Embedding => "화자 임베딩",
            Stage::Merge => "결합",
        }
    }

    pub fn parse(s: &str) -> Option<Stage> {
        Stage::ALL.into_iter().find(|st| st.as_str() == s)
    }

    /// 음원이 있어야 돌릴 수 있는 단계인지.
    pub fn needs_audio(self) -> bool {
        !matches!(self, Stage::Merge)
    }
}

impl fmt::Display for Stage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageState {
    #[default]
    Pending,
    Running,
    Done,
    Failed,
    Skipped,
}

impl StageState {
    pub fn as_str(self) -> &'static str {
        match self {
            StageState::Pending => "pending",
            StageState::Running => "running",
            StageState::Done => "done",
            StageState::Failed => "failed",
            StageState::Skipped => "skipped",
        }
    }

    pub fn parse(s: &str) -> Option<StageState> {
        [
            StageState::Pending,
            StageState::Running,
            StageState::Done,
            StageState::Failed,
            StageState::Skipped,
        ]
        .into_iter()
        .find(|st| st.as_str() == s)
    }
}

impl fmt::Display for StageState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct StageInfo {
    #[serde(default)]
    pub state: StageState,
    #[serde(default)]
    pub connector: Option<String>,
    #[serde(default)]
    pub model_id: Option<String>,
    #[serde(default)]
    pub attempts: u32,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub updated_at: Option<Timestamp>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Processing {
    #[serde(default)]
    pub transcription: StageInfo,
    #[serde(default)]
    pub diarization: StageInfo,
    #[serde(default)]
    pub embedding: StageInfo,
    #[serde(default)]
    pub merge: StageInfo,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Processing {
    pub fn get(&self, stage: Stage) -> &StageInfo {
        match stage {
            Stage::Transcription => &self.transcription,
            Stage::Diarization => &self.diarization,
            Stage::Embedding => &self.embedding,
            Stage::Merge => &self.merge,
        }
    }

    pub fn get_mut(&mut self, stage: Stage) -> &mut StageInfo {
        match stage {
            Stage::Transcription => &mut self.transcription,
            Stage::Diarization => &mut self.diarization,
            Stage::Embedding => &mut self.embedding,
            Stage::Merge => &mut self.merge,
        }
    }

    pub fn state(&self, stage: Stage) -> StageState {
        self.get(stage).state
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub id: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub sample_rate: u32,
    #[serde(default)]
    pub channels: u16,
    #[serde(default)]
    pub device: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioStateKind {
    #[default]
    Lossless,
    Compressed,
    Deleted,
}

impl AudioStateKind {
    pub fn as_str(self) -> &'static str {
        match self {
            AudioStateKind::Lossless => "lossless",
            AudioStateKind::Compressed => "compressed",
            AudioStateKind::Deleted => "deleted",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [Self::Lossless, Self::Compressed, Self::Deleted]
            .into_iter()
            .find(|k| k.as_str() == s)
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct AudioState {
    #[serde(default)]
    pub state: AudioStateKind,
    #[serde(default)]
    pub changed_at: Option<Timestamp>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Review {
    #[serde(default)]
    pub speakers_reviewed: bool,
    #[serde(default)]
    pub by: Option<String>,
    #[serde(default)]
    pub at: Option<Timestamp>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// `meeting.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Meeting {
    #[serde(default = "schema")]
    pub schema: u32,
    pub id: String,
    #[serde(default)]
    pub title: String,
    pub started_at: Timestamp,
    #[serde(default)]
    pub ended_at: Option<Timestamp>,
    #[serde(default)]
    pub duration_sec: Option<f64>,
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(default)]
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub audio: AudioState,
    #[serde(default)]
    pub processing: Processing,
    #[serde(default)]
    pub speaker_count_hint: Option<u32>,
    #[serde(default)]
    pub review: Review,
    #[serde(default)]
    pub exclude_external: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Meeting {
    pub fn new(title: &str, language: &str, started_at: Timestamp) -> Meeting {
        Meeting {
            schema: SCHEMA,
            id: ulid::Ulid::new().to_string(),
            title: title.to_string(),
            started_at,
            ended_at: None,
            duration_sec: None,
            language: language.to_string(),
            tracks: Vec::new(),
            audio: AudioState {
                state: AudioStateKind::Lossless,
                changed_at: Some(now()),
                extra: Extra::new(),
            },
            processing: Processing::default(),
            speaker_count_hint: None,
            review: Review::default(),
            exclude_external: false,
            extra: Extra::new(),
        }
    }

    /// 음원이 있는 첫 트랙.
    pub fn primary_track(&self) -> Option<&Track> {
        self.tracks.iter().find(|t| t.file.is_some())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpeakerLink {
    #[default]
    Unassigned,
    Confirmed,
    Auto,
    Guess,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Speaker {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub person_id: Option<String>,
    #[serde(default)]
    pub link: SpeakerLink,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Speaker {
    pub fn numbered(n: usize) -> Speaker {
        Speaker {
            id: format!("s{n}"),
            label: format!("화자 {n}"),
            person_id: None,
            link: SpeakerLink::Unassigned,
            extra: Extra::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Utterance {
    pub id: String,
    #[serde(default)]
    pub track: String,
    pub start: f64,
    pub end: f64,
    pub speaker: String,
    pub text: String,
    #[serde(default)]
    pub raw_text: Option<String>,
    #[serde(default)]
    pub speaker_confidence: Option<f64>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// `transcript.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Transcript {
    #[serde(default = "schema")]
    pub schema: u32,
    pub meeting_id: String,
    #[serde(default)]
    pub speakers: Vec<Speaker>,
    #[serde(default)]
    pub utterances: Vec<Utterance>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Transcript {
    pub fn speaker(&self, id: &str) -> Option<&Speaker> {
        self.speakers.iter().find(|s| s.id == id)
    }

    pub fn utterance(&self, id: &str) -> Option<&Utterance> {
        self.utterances.iter().find(|u| u.id == id)
    }
}

pub const BY_USER: &str = "user";
pub const BY_SUGGESTION: &str = "suggestion";
pub const BY_BUTTON: &str = "button";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CorrectionKind {
    Text {
        utterance_id: String,
        from: String,
        to: String,
    },
    Speaker {
        utterance_id: String,
        from: String,
        to: String,
        start: f64,
        end: f64,
    },
    Split {
        utterance_id: String,
        at_char: usize,
        at_sec: f64,
        new_ids: Vec<String>,
    },
    SpeakerLink {
        speaker_id: String,
        from_person: Option<String>,
        to_person: Option<String>,
    },
    SpeakerNew {
        speaker_id: String,
    },
    Review {
        value: bool,
    },
}

impl CorrectionKind {
    /// 이 수정이 화자를 검토한 것으로 보는 종류인지.
    pub fn counts_as_review(&self) -> bool {
        match self {
            CorrectionKind::Speaker { .. } | CorrectionKind::SpeakerLink { .. } => true,
            CorrectionKind::Review { value } => *value,
            _ => false,
        }
    }
}

/// `corrections.jsonl`의 한 줄.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Correction {
    pub at: Timestamp,
    pub by: String,
    #[serde(flatten)]
    pub kind: CorrectionKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Person {
    #[serde(default = "schema")]
    pub schema: u32,
    pub id: String,
    pub name: String,
    pub created_at: Timestamp,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Terms {
    #[serde(default = "schema")]
    pub schema: u32,
    #[serde(default)]
    pub terms: Vec<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for Terms {
    fn default() -> Self {
        Terms {
            schema: SCHEMA,
            terms: Vec::new(),
            extra: Extra::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConnectorSetting {
    pub name: String,
    #[serde(default = "empty_object")]
    pub config: Value,
}

fn empty_object() -> Value {
    Value::Object(Extra::new())
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ConnectorSettings {
    #[serde(default)]
    pub transcription: Option<ConnectorSetting>,
    #[serde(default)]
    pub diarization: Option<ConnectorSetting>,
    #[serde(default)]
    pub speaker_embedding: Option<ConnectorSetting>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl ConnectorSettings {
    pub fn for_capability(&self, cap: kiroku_protocol::Capability) -> Option<&ConnectorSetting> {
        use kiroku_protocol::Capability::*;
        match cap {
            Transcription => self.transcription.as_ref(),
            Diarization => self.diarization.as_ref(),
            SpeakerEmbedding => self.speaker_embedding.as_ref(),
        }
    }
}

/// `settings.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default = "schema")]
    pub schema: u32,
    pub data_root: std::path::PathBuf,
    #[serde(default = "default_ui_language")]
    pub language: String,
    /// 녹음에 쓸 입력 장치. `None`이면 시스템 기본 입력
    #[serde(default)]
    pub input_device: Option<String>,
    /// `true`일 때만 전사 작업에 고유명사 목록을 넘긴다
    #[serde(default)]
    pub transcription_terms: bool,
    #[serde(default = "default_last_project")]
    pub last_project: String,
    #[serde(default)]
    pub connectors: ConnectorSettings,
    /// 앱을 실행하면 곧바로 녹음을 시작한다
    #[serde(default)]
    pub record_on_launch: bool,
    /// 첫 실행 안내를 마쳤는지
    #[serde(default)]
    pub onboarding_done: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

fn default_ui_language() -> String {
    "ko".into()
}

fn default_last_project() -> String {
    UNCATEGORIZED.into()
}

impl Settings {
    /// 파일이 없을 때의 기본값. `data_root`는 `~/Documents/Kiroku`다.
    pub fn defaults() -> Settings {
        let home = std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        Settings::with_data_root(home.join("Documents/Kiroku"))
    }

    pub fn with_data_root(data_root: std::path::PathBuf) -> Settings {
        let setting = |name: &str| {
            Some(ConnectorSetting {
                name: name.to_string(),
                config: empty_object(),
            })
        };
        Settings {
            schema: SCHEMA,
            data_root,
            language: default_ui_language(),
            input_device: None,
            transcription_terms: false,
            last_project: default_last_project(),
            connectors: ConnectorSettings {
                transcription: setting("whisper-cpp"),
                diarization: setting("sherpa-onnx"),
                speaker_embedding: setting("sherpa-onnx"),
                extra: Extra::new(),
            },
            record_on_launch: false,
            onboarding_done: false,
            extra: Extra::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn meeting_round_trip_keeps_unknown_fields() {
        let src = json!({
            "schema": 1, "id": "01JFB3M4Q8Z7W2K5N9R6T0V1XY", "title": "주간 회의",
            "started_at": "2026-12-18T14:30:05+09:00", "ended_at": null, "duration_sec": null,
            "language": "ko",
            "tracks": [{"id":"mic","kind":"microphone","file":"audio/mic.flac","sample_rate":48000,"channels":1,"device":"내장","gain":2}],
            "audio": {"state":"lossless","changed_at":"2026-12-18T15:31:12+09:00","note":"n"},
            "processing": {"transcription": {"state":"done","connector":"c","model_id":"m","attempts":1,"error":null,"updated_at":"2026-12-18T15:36:40+09:00","extra_stage":true}, "future_stage": {"state":"pending"}},
            "speaker_count_hint": null,
            "review": {"speakers_reviewed": false, "by": null, "at": null, "r": 1},
            "exclude_external": false,
            "from_the_future": {"nested": [1,2,3]}
        });
        let m: Meeting = serde_json::from_value(src.clone()).unwrap();
        let back = serde_json::to_value(&m).unwrap();
        for path in [
            "/from_the_future/nested/2",
            "/tracks/0/gain",
            "/audio/note",
            "/processing/future_stage/state",
            "/processing/transcription/extra_stage",
            "/review/r",
        ] {
            assert_eq!(src.pointer(path), back.pointer(path), "{path}");
        }
        assert_eq!(back["ended_at"], Value::Null);
    }

    #[test]
    fn transcript_round_trip_keeps_unknown_fields() {
        let src = json!({
            "schema":1,"meeting_id":"m","extra_top":1,
            "speakers":[{"id":"s1","label":"화자 1","person_id":null,"link":"unassigned","color":"red"}],
            "utterances":[{"id":"u0001","track":"mic","start":0.0,"end":1.5,"speaker":"s1","text":"a","raw_text":"a","speaker_confidence":null,"flag":true}]
        });
        let t: Transcript = serde_json::from_value(src.clone()).unwrap();
        assert_eq!(serde_json::to_value(&t).unwrap(), src);
    }

    #[test]
    fn correction_lines_match_spec() {
        let line = r#"{"at":"2026-12-18T16:02:40+09:00","kind":"speaker","utterance_id":"u0042","from":"s2","to":"s1","start":312.48,"end":318.02,"by":"user"}"#;
        let c: Correction = serde_json::from_str(line).unwrap();
        assert!(c.kind.counts_as_review());
        let v = serde_json::to_value(&c).unwrap();
        assert_eq!(v["kind"], "speaker");
        assert_eq!(v["by"], "user");
        let line =
            r#"{"at":"2026-12-18T16:05:00+09:00","kind":"review","value":true,"by":"button"}"#;
        let c: Correction = serde_json::from_str(line).unwrap();
        assert_eq!(c.kind, CorrectionKind::Review { value: true });
    }
}
