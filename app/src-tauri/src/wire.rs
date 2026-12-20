//! 화면에 넘기는 자료(`app.md` 3장). 필드 이름과 null 처리는 명세 그대로다.

use std::collections::BTreeMap;
use std::path::Path;

use kiroku_core::audio::Waveform as CoreWaveform;
use kiroku_core::index::{MeetingStatus as CoreStatus, MeetingSummary as CoreSummary};
use kiroku_core::manage::MeetingView;
use kiroku_core::model::{
    AudioStateKind, Settings as CoreSettings, Speaker as CoreSpeaker, SpeakerLink as CoreLink, Stage, StageState,
    Timestamp, Transcript as CoreTranscript,
};
use kiroku_core::{ConfiguredCheck, Kiroku};
use serde::{Deserialize, Deserializer, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StepInfo {
    pub state: &'static str,
    pub error: Option<String>,
    pub fraction: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MeetingSummary {
    pub id: String,
    pub project: String,
    pub title: String,
    pub display_title: String,
    pub started_at: String,
    pub duration_sec: Option<f64>,
    pub status: &'static str,
    pub audio_state: &'static str,
    pub speakers_reviewed: bool,
    pub utterance_count: u32,
    pub speaker_names: Vec<String>,
    pub steps: BTreeMap<&'static str, StepInfo>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Speaker {
    pub id: String,
    pub label: String,
    pub person_id: Option<String>,
    pub link: &'static str,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Utterance {
    pub id: String,
    pub track: String,
    pub start: f64,
    pub end: f64,
    pub speaker: Option<String>,
    pub text: String,
    pub raw_text: Option<String>,
    pub speaker_confidence: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Transcript {
    pub speakers: Vec<Speaker>,
    pub utterances: Vec<Utterance>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MeetingDetail {
    pub summary: MeetingSummary,
    pub folder_path: String,
    pub language: String,
    pub audio_path: Option<String>,
    pub transcript: Option<Transcript>,
    pub provisional: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Waveform {
    pub peaks_per_sec: u32,
    pub duration_sec: f64,
    pub peaks: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Person {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Project {
    pub name: String,
    pub meeting_count: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RecordingState {
    pub meeting_id: String,
    pub started_at: String,
    pub device_name: String,
    pub language: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InputDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CheckItem {
    pub key: String,
    pub label: String,
    pub ok: bool,
    pub detail: String,
    pub installable: bool,
    pub size_bytes: Option<u64>,
    pub source: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ConnectorStatus {
    pub capability: &'static str,
    pub name: Option<String>,
    pub found: bool,
    pub ready: bool,
    pub model_id: Option<String>,
    pub items: Vec<CheckItem>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Settings {
    pub data_root: String,
    pub language: String,
    pub input_device: Option<String>,
    pub last_project: String,
    pub record_on_launch: bool,
    pub onboarding_done: bool,
}

/// `Partial<Settings>`. `input_device`는 `null`을 보내면 시스템 기본으로 되돌리는 뜻이라 값이 없는 것과 구별한다.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct SettingsPatch {
    pub data_root: Option<String>,
    pub language: Option<String>,
    #[serde(default, deserialize_with = "present_or_null")]
    pub input_device: Option<Option<String>>,
    pub last_project: Option<String>,
    pub record_on_launch: Option<bool>,
    pub onboarding_done: Option<bool>,
}

fn present_or_null<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(d).map(Some)
}

pub fn step_name(s: Stage) -> &'static str {
    s.as_str()
}

fn state_name(s: StageState) -> &'static str {
    s.as_str()
}

fn status_name(s: CoreStatus) -> &'static str {
    s.as_str()
}

fn audio_name(s: Option<AudioStateKind>) -> &'static str {
    s.unwrap_or_default().as_str()
}

fn link_name(l: CoreLink) -> &'static str {
    match l {
        CoreLink::Unassigned => "unassigned",
        CoreLink::Confirmed => "confirmed",
        CoreLink::Auto => "auto",
        CoreLink::Guess => "guess",
    }
}

pub fn rfc3339(t: &Timestamp) -> String {
    t.to_rfc3339()
}

/// 지금 돌고 있는 단계들의 진행률. 전사와 화자분리는 함께 돌 수 있다.
pub type Live = BTreeMap<Stage, Option<f64>>;

pub fn summary(s: &CoreSummary, live: Option<&Live>) -> MeetingSummary {
    let steps = Stage::ALL
        .into_iter()
        .map(|stage| {
            let state = s.stages.as_ref().and_then(|m| m.get(&stage).copied()).unwrap_or_default();
            let fraction = live.filter(|_| state == StageState::Running).and_then(|l| l.get(&stage).copied().flatten());
            let info = StepInfo { state: state_name(state), error: s.stage_errors.get(&stage).cloned(), fraction };
            (step_name(stage), info)
        })
        .collect();
    MeetingSummary {
        id: s.id.clone().unwrap_or_default(),
        project: s.project.clone(),
        title: s.title.clone(),
        display_title: s.display_title.clone(),
        started_at: s.started_at.as_ref().map(rfc3339).unwrap_or_default(),
        duration_sec: s.duration_sec,
        status: status_name(s.status),
        audio_state: audio_name(s.audio_state),
        speakers_reviewed: s.reviewed,
        utterance_count: s.utterance_count,
        speaker_names: s.speakers.clone(),
        steps,
        error: s.error.clone(),
    }
}

fn speaker(s: &CoreSpeaker, names: &BTreeMap<String, String>) -> Speaker {
    Speaker {
        id: s.id.clone(),
        label: s.label.clone(),
        person_id: s.person_id.clone(),
        link: link_name(s.link),
        name: names.get(&s.id).cloned().unwrap_or_else(|| s.label.clone()),
    }
}

pub fn transcript(t: &CoreTranscript, names: &BTreeMap<String, String>) -> Transcript {
    Transcript {
        speakers: t.speakers.iter().map(|s| speaker(s, names)).collect(),
        utterances: t
            .utterances
            .iter()
            .map(|u| Utterance {
                id: u.id.clone(),
                track: u.track.clone(),
                start: u.start,
                end: u.end,
                speaker: Some(u.speaker.clone()),
                text: u.text.clone(),
                raw_text: u.raw_text.clone(),
                speaker_confidence: u.speaker_confidence,
            })
            .collect(),
    }
}

pub fn audio_path(dir: &Path, meeting: &kiroku_core::model::Meeting) -> Option<String> {
    if meeting.audio.state == AudioStateKind::Deleted {
        return None;
    }
    let file = meeting.primary_track()?.file.as_ref()?;
    let path = dir.join(file);
    path.is_file().then(|| path.to_string_lossy().into_owned())
}

pub fn detail(view: &MeetingView, summary: MeetingSummary) -> MeetingDetail {
    let (transcript, provisional) = match (&view.transcript, &view.provisional) {
        (Some(t), _) => (Some(self::transcript(t, &view.speaker_names)), false),
        (None, Some(p)) => (
            Some(Transcript {
                speakers: Vec::new(),
                utterances: p
                    .iter()
                    .map(|u| Utterance {
                        id: u.id.clone(),
                        track: u.track.clone(),
                        start: u.start,
                        end: u.end,
                        speaker: None,
                        text: u.text.clone(),
                        raw_text: u.raw_text.clone(),
                        speaker_confidence: u.speaker_confidence,
                    })
                    .collect(),
            }),
            true,
        ),
        (None, None) => (None, false),
    };
    MeetingDetail {
        summary,
        folder_path: view.dir.to_string_lossy().into_owned(),
        language: view.meeting.language.clone(),
        audio_path: audio_path(&view.dir, &view.meeting),
        transcript,
        provisional,
    }
}

pub fn unreadable_detail(dir: &Path, summary: MeetingSummary) -> MeetingDetail {
    MeetingDetail {
        summary,
        folder_path: dir.to_string_lossy().into_owned(),
        language: String::new(),
        audio_path: None,
        transcript: None,
        provisional: false,
    }
}

pub fn waveform(w: CoreWaveform) -> Waveform {
    Waveform { peaks_per_sec: w.peaks_per_sec, duration_sec: w.duration_sec, peaks: w.peaks }
}

pub fn settings(s: &CoreSettings) -> Settings {
    Settings {
        data_root: s.data_root.to_string_lossy().into_owned(),
        language: s.language.clone(),
        input_device: s.input_device.clone(),
        last_project: s.last_project.clone(),
        record_on_launch: s.record_on_launch,
        onboarding_done: s.onboarding_done,
    }
}

pub fn connector_status(core: &Kiroku, c: &ConfiguredCheck) -> ConnectorStatus {
    let found = c.connector.as_deref().is_some_and(|name| kiroku_core::connector::find(core.paths(), name).is_ok());
    let items = c
        .report
        .as_ref()
        .map(|r| {
            r.items
                .iter()
                .map(|i| CheckItem {
                    key: i.key.clone(),
                    label: i.label.clone(),
                    ok: i.ok,
                    detail: i.detail.clone(),
                    installable: i.installable,
                    size_bytes: i.size_bytes,
                    source: i.source.clone(),
                })
                .collect()
        })
        .unwrap_or_default();
    ConnectorStatus {
        capability: c.capability.as_str(),
        name: c.connector.clone(),
        found,
        ready: c.report.as_ref().is_some_and(|r| r.ready),
        model_id: c.report.as_ref().and_then(|r| r.model_id.clone()),
        items,
        error: c.error.clone(),
    }
}
