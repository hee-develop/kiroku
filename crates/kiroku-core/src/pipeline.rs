//! 회의 하나의 처리 진행(`core.md` 4장).

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use kiroku_protocol::{
    Capability, DiarizationOutput, EmbeddingInput, EmbeddingOutput, EmbeddingSegment,
    EmbeddingsFile, InputSegment, TranscriptionOutput,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::audio;
use crate::connector::{self, ConnectorError, JobSpec};
use crate::error::{Error, Result};
use crate::fsutil;
use crate::kiroku::Kiroku;
use crate::merge::{self, MergeReport};
use crate::model::{now, Meeting, Stage, StageState};
use crate::store::ANALYSIS_DIR;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessOptions {
    /// 이 단계와 그 결과를 쓰는 단계를 `pending`으로 되돌리고 다시 한다
    pub from: Option<Stage>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProgressEvent {
    pub meeting_id: String,
    pub meeting_dir: PathBuf,
    pub stage: Stage,
    pub state: StageState,
    pub fraction: Option<f64>,
    pub message: Option<String>,
}

pub type ProgressCallback<'a> = &'a (dyn Fn(ProgressEvent) + Send + Sync);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StageResult {
    pub state: StageState,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProcessReport {
    pub meeting_id: String,
    pub stages: BTreeMap<Stage, StageResult>,
    /// 사람의 수정이 있는 회의를 다시 결합했을 때만
    pub merge: Option<MergeReport>,
    /// 다시 결합하면서 옮겨 둔 이전 `transcript.json`
    pub archived_transcript: Option<PathBuf>,
}

/// 단계 이후의 단계 중 다시 돌려야 하는 것.
fn reset_set(from: Stage) -> &'static [Stage] {
    match from {
        Stage::Transcription => &[Stage::Transcription, Stage::Merge],
        Stage::Diarization => &[Stage::Diarization, Stage::Embedding, Stage::Merge],
        Stage::Embedding => &[Stage::Embedding],
        Stage::Merge => &[Stage::Merge],
    }
}

fn capability_of(stage: Stage) -> Option<Capability> {
    match stage {
        Stage::Transcription => Some(Capability::Transcription),
        Stage::Diarization => Some(Capability::Diarization),
        Stage::Embedding => Some(Capability::SpeakerEmbedding),
        Stage::Merge => None,
    }
}

fn analysis_name(stage: Stage) -> &'static str {
    match stage {
        Stage::Transcription => "transcription",
        Stage::Diarization => "diarization",
        Stage::Embedding => "embeddings",
        Stage::Merge => "merge",
    }
}

struct Ctx<'a> {
    dir: &'a Path,
    meeting: Meeting,
    track: String,
    audio_file: Option<PathBuf>,
    progress: ProgressCallback<'a>,
    converted: Mutex<HashMap<(u32, u16), PathBuf>>,
    convert_dir: PathBuf,
}

impl Ctx<'_> {
    fn emit(&self, stage: Stage, state: StageState, fraction: Option<f64>, message: Option<&str>) {
        (self.progress)(ProgressEvent {
            meeting_id: self.meeting.id.clone(),
            meeting_dir: self.dir.to_path_buf(),
            stage,
            state,
            fraction,
            message: message.map(str::to_string),
        });
    }
}

struct Outcome {
    state: StageState,
    error: Option<String>,
}

impl Kiroku {
    /// 회의 하나의 남은 단계를 진행한다. 이미 `done`인 단계는 다시 돌리지 않는다.
    pub fn process(
        &self,
        dir: &Path,
        opts: ProcessOptions,
        progress: ProgressCallback<'_>,
    ) -> Result<ProcessReport> {
        self.require_meeting_dir(dir)?;
        let meeting = self.store.read_meeting(dir)?;
        if meeting.ended_at.is_none() {
            return Err(Error::InvalidState(
                "녹음이 종료되지 않은 회의는 처리할 수 없습니다".into(),
            ));
        }
        let audio_deleted = meeting.audio.state == crate::model::AudioStateKind::Deleted;
        if let Some(from) = opts.from {
            if audio_deleted && from.needs_audio() {
                return Err(Error::AudioDeleted { stage: from });
            }
        }
        let reset: &[Stage] = opts.from.map_or(&[], reset_set);
        self.modify_meeting(dir, |m| {
            for stage in Stage::ALL {
                let info = m.processing.get_mut(stage);
                if reset.contains(&stage) {
                    *info = crate::model::StageInfo {
                        extra: std::mem::take(&mut info.extra),
                        ..Default::default()
                    };
                } else if info.state == StageState::Running {
                    info.state = StageState::Pending;
                }
            }
        })?;
        let meeting = self.store.read_meeting(dir)?;

        let track = meeting
            .primary_track()
            .map(|t| t.id.clone())
            .or_else(|| meeting.tracks.first().map(|t| t.id.clone()))
            .unwrap_or_else(|| "mic".into());
        let audio_file = meeting
            .primary_track()
            .and_then(|t| t.file.as_ref())
            .map(|f| dir.join(f))
            .filter(|p| p.is_file() && !audio_deleted);
        let ctx = Ctx {
            dir,
            convert_dir: self.paths.convert_dir(&meeting.id),
            meeting,
            track,
            audio_file,
            progress,
            converted: Mutex::new(HashMap::new()),
        };

        if let Some(file) = &ctx.audio_file {
            let wf = self.store.analysis_path(dir, "waveform", &ctx.track);
            if !wf.is_file() {
                if let Ok(w) = audio::waveform(file) {
                    let _ = fsutil::write_json(&wf, &w);
                }
            }
        }

        let result = self.run_stages(&ctx);
        let _ = std::fs::remove_dir_all(&ctx.convert_dir);
        let _ = self.refresh_meeting(dir);
        result
    }

    fn state_of(&self, ctx: &Ctx<'_>, stage: Stage) -> Result<StageState> {
        Ok(self.store.read_meeting(ctx.dir)?.processing.state(stage))
    }

    fn run_stages(&self, ctx: &Ctx<'_>) -> Result<ProcessReport> {
        let todo =
            |stage: Stage| -> Result<bool> { Ok(self.state_of(ctx, stage)? != StageState::Done) };
        let mut report = ProcessReport {
            meeting_id: ctx.meeting.id.clone(),
            stages: BTreeMap::new(),
            merge: None,
            archived_transcript: None,
        };

        let run_tr = todo(Stage::Transcription)?;
        let run_di = todo(Stage::Diarization)?;
        let (tr_out, di_out) = std::thread::scope(|s| {
            let t =
                run_tr.then(|| s.spawn(|| self.run_capability_stage(ctx, Stage::Transcription)));
            let d = run_di.then(|| s.spawn(|| self.run_capability_stage(ctx, Stage::Diarization)));
            let join = |h: Option<std::thread::ScopedJoinHandle<'_, Outcome>>| {
                h.map(|h| h.join().expect("단계 스레드"))
            };
            (join(t), join(d))
        });
        for (stage, out) in [(Stage::Transcription, tr_out), (Stage::Diarization, di_out)] {
            if let Some(o) = out {
                report.stages.insert(
                    stage,
                    StageResult {
                        state: o.state,
                        error: o.error,
                    },
                );
            }
        }

        let meeting = self.store.read_meeting(ctx.dir)?;
        let p = &meeting.processing;
        let tr_state = p.state(Stage::Transcription);
        let di_state = p.state(Stage::Diarization);

        if tr_state == StageState::Done
            && matches!(
                di_state,
                StageState::Done | StageState::Failed | StageState::Skipped
            )
            && p.state(Stage::Merge) != StageState::Done
        {
            let outcome = self.run_merge(ctx, di_state == StageState::Done, &mut report);
            report.stages.insert(
                Stage::Merge,
                StageResult {
                    state: outcome.state,
                    error: outcome.error,
                },
            );
        }

        if p.state(Stage::Embedding) != StageState::Done {
            let out = if di_state == StageState::Done {
                self.run_capability_stage(ctx, Stage::Embedding)
            } else {
                let reason = "화자 분리가 완료되지 않아 건너뛰었습니다".to_string();
                self.set_stage(
                    ctx,
                    Stage::Embedding,
                    StageState::Skipped,
                    None,
                    None,
                    0,
                    Some(&reason),
                )?;
                Outcome {
                    state: StageState::Skipped,
                    error: Some(reason),
                }
            };
            report.stages.insert(
                Stage::Embedding,
                StageResult {
                    state: out.state,
                    error: out.error,
                },
            );
        }

        let meeting = self.store.read_meeting(ctx.dir)?;
        for stage in Stage::ALL {
            let info = meeting.processing.get(stage);
            report.stages.entry(stage).or_insert(StageResult {
                state: info.state,
                error: info.error.clone(),
            });
        }
        Ok(report)
    }

    #[allow(clippy::too_many_arguments)]
    fn set_stage(
        &self,
        ctx: &Ctx<'_>,
        stage: Stage,
        state: StageState,
        connector: Option<&str>,
        model_id: Option<&str>,
        attempts: u32,
        error: Option<&str>,
    ) -> Result<()> {
        self.modify_meeting(ctx.dir, |m| {
            let info = m.processing.get_mut(stage);
            info.state = state;
            info.connector = connector.map(str::to_string);
            info.model_id = model_id.map(str::to_string);
            info.attempts = attempts;
            info.error = error.map(str::to_string);
            info.updated_at = Some(now());
        })?;
        ctx.emit(stage, state, None, error);
        Ok(())
    }

    fn converted_audio(
        &self,
        ctx: &Ctx<'_>,
        rate: u32,
        channels: u16,
        stage: Stage,
    ) -> Result<PathBuf> {
        let src = ctx
            .audio_file
            .as_ref()
            .ok_or_else(|| Error::InvalidState("음원 파일이 없습니다".into()))?;
        let mut cache = ctx.converted.lock().expect("변환 표");
        if let Some(p) = cache.get(&(rate, channels)) {
            return Ok(p.clone());
        }
        let dest = ctx
            .convert_dir
            .join(format!("{}.{rate}.{channels}ch.wav", ctx.track));
        let mut last = -1.0;
        let mut report = |f: f64| {
            if f - last >= 0.02 {
                last = f;
                ctx.emit(
                    stage,
                    StageState::Running,
                    Some(f * 0.1),
                    Some("오디오 변환 중"),
                );
            }
        };
        audio::to_connector_wav(src, &dest, rate, channels, Some(&mut report))?;
        cache.insert((rate, channels), dest.clone());
        Ok(dest)
    }

    fn run_capability_stage(&self, ctx: &Ctx<'_>, stage: Stage) -> Outcome {
        let cap = capability_of(stage).expect("커넥터 단계");
        let setting = self.settings.connectors.for_capability(cap);
        let name = setting.map(|s| s.name.clone());
        let not_ready = |reason: String, connector: Option<&str>| {
            let state = if stage == Stage::Transcription {
                StageState::Failed
            } else {
                StageState::Skipped
            };
            let _ = self.set_stage(ctx, stage, state, connector, None, 0, Some(&reason));
            Outcome {
                state,
                error: Some(reason),
            }
        };
        let Some(setting) = setting else {
            return not_ready(format!("{} 기능에 설정된 커넥터가 없습니다", cap.label_ko()), None);
        };
        let name = name.expect("있음");
        let _ = self.set_stage(ctx, stage, StageState::Running, Some(&name), None, 0, None);

        let manifest = match connector::find(&self.paths, &name) {
            Ok(c) if c.manifest.supports(cap) => c.manifest,
            Ok(_) => {
                return not_ready(
                    format!("{name} 커넥터는 {} 기능을 지원하지 않습니다", cap.label_ko()),
                    Some(&name),
                )
            }
            Err(e) => return not_ready(e.message, Some(&name)),
        };
        match connector::check(&self.paths, &self.options, &name, &setting.config) {
            Ok(r) if r.ready => {}
            Ok(r) => {
                return not_ready(
                    format!("{name} 커넥터가 준비되지 않았습니다: {}", r.not_ready_reason()),
                    Some(&name),
                )
            }
            Err(e) => {
                return not_ready(
                    format!("{name} 커넥터를 점검하지 못했습니다: {}", e.message),
                    Some(&name),
                )
            }
        }

        let fail = |error: &ConnectorError, attempts: u32| {
            let msg = error.to_string();
            let _ = self.set_stage(
                ctx,
                stage,
                StageState::Failed,
                Some(&name),
                None,
                attempts,
                Some(&msg),
            );
            Outcome {
                state: StageState::Failed,
                error: Some(msg),
            }
        };
        let fail_msg = |msg: String| {
            let _ = self.set_stage(
                ctx,
                stage,
                StageState::Failed,
                Some(&name),
                None,
                0,
                Some(&msg),
            );
            Outcome {
                state: StageState::Failed,
                error: Some(msg),
            }
        };

        let audio_path = match self.converted_audio(
            ctx,
            manifest.audio.sample_rate,
            manifest.audio.channels,
            stage,
        ) {
            Ok(p) => p,
            Err(e) => return fail_msg(format!("오디오를 변환하지 못했습니다: {e}")),
        };
        let duration = ctx.meeting.duration_sec.unwrap_or(0.0);

        let mut embed_segments: Vec<InputSegment> = Vec::new();
        let mut embed_speakers: Vec<u32> = Vec::new();
        let (input, options) = match stage {
            Stage::Transcription => (
                json!({"audio_path": audio_path}),
                json!({
                    "language": ctx.meeting.language,
                    "terms": if self.settings.transcription_terms { self.store.terms_for_transcription(&self.store.project_name_of(ctx.dir)) } else { Vec::new() },
                }),
            ),
            Stage::Diarization => {
                let mut o = serde_json::Map::new();
                if let Some(n) = ctx.meeting.speaker_count_hint {
                    o.insert("num_speakers".into(), json!(n));
                }
                (json!({"audio_path": audio_path}), Value::Object(o))
            }
            _ => {
                let path = self.store.analysis_path(ctx.dir, "diarization", &ctx.track);
                let diar: DiarizationOutput = match fsutil::read_json(&path) {
                    Ok(d) => d,
                    Err(e) => return fail_msg(format!("화자 분리 결과를 읽지 못했습니다: {e}")),
                };
                let mut segs: Vec<_> = diar.segments.iter().collect();
                segs.sort_by(|a, b| a.start.total_cmp(&b.start));
                for (i, s) in segs.iter().enumerate() {
                    embed_segments.push(InputSegment {
                        id: format!("g{:04}", i + 1),
                        start: s.start,
                        end: s.end,
                    });
                    embed_speakers.push(s.speaker);
                }
                if embed_segments.is_empty() {
                    let reason = "화자 분리 구간이 없어 건너뛰었습니다".to_string();
                    let _ = self.set_stage(
                        ctx,
                        stage,
                        StageState::Skipped,
                        Some(&name),
                        None,
                        0,
                        Some(&reason),
                    );
                    return Outcome {
                        state: StageState::Skipped,
                        error: Some(reason),
                    };
                }
                let input = EmbeddingInput {
                    audio_path: audio_path.to_string_lossy().into_owned(),
                    segments: embed_segments.clone(),
                };
                (serde_json::to_value(input).expect("직렬화"), json!({}))
            }
        };

        let spec = JobSpec {
            capability: cap,
            input,
            options,
            output_path: ctx.convert_dir.join("out").join(format!(
                "{}.{}.json",
                analysis_name(stage),
                ctx.track
            )),
            config: setting.config.clone(),
            audio_duration_sec: duration,
        };
        let segs_for_check = embed_segments.clone();
        let validate = move |path: &Path| -> std::result::Result<(), String> {
            let bytes = std::fs::read(path).map_err(|e| format!("파일을 읽지 못했습니다: {e}"))?;
            match cap {
                Capability::Transcription => serde_json::from_slice::<TranscriptionOutput>(&bytes)
                    .map_err(|e| e.to_string())?
                    .validate(),
                Capability::Diarization => serde_json::from_slice::<DiarizationOutput>(&bytes)
                    .map_err(|e| e.to_string())?
                    .validate(),
                Capability::SpeakerEmbedding => serde_json::from_slice::<EmbeddingOutput>(&bytes)
                    .map_err(|e| e.to_string())?
                    .validate(&segs_for_check),
            }
        };
        let mut on_progress = |fraction: Option<f64>, message: Option<&str>| {
            ctx.emit(
                stage,
                StageState::Running,
                fraction.map(|f| 0.1 + f * 0.9),
                message,
            );
        };
        let outcome = match connector::run_job(
            &self.paths,
            &self.options,
            &name,
            &spec,
            &validate,
            &mut on_progress,
        ) {
            Ok(o) => o,
            Err(f) => return fail(&f.error, f.attempts),
        };

        let finish = || -> Result<String> {
            let bytes = std::fs::read(&spec.output_path)
                .map_err(|e| Error::io("결과 파일을 읽지 못했습니다", e))?;
            let model_id = serde_json::from_slice::<Value>(&bytes)
                .ok()
                .and_then(|v| v["model_id"].as_str().map(str::to_string))
                .or(outcome.model_id.clone())
                .unwrap_or_default();
            let dest = self
                .store
                .analysis_path(ctx.dir, analysis_name(stage), &ctx.track);
            if stage == Stage::Embedding {
                let out: EmbeddingOutput =
                    serde_json::from_slice(&bytes).map_err(|e| Error::Format {
                        path: spec.output_path.clone(),
                        message: e.to_string(),
                    })?;
                let segments = embed_segments
                    .iter()
                    .zip(&embed_speakers)
                    .map(|(s, sp)| EmbeddingSegment {
                        id: s.id.clone(),
                        start: s.start,
                        end: s.end,
                        speaker: *sp,
                    })
                    .collect();
                fsutil::write_json(&dest, &EmbeddingsFile::new(out, segments))?;
            } else {
                fsutil::write_atomic(&dest, &bytes)?;
            }
            Ok(model_id)
        };
        match finish() {
            Ok(model_id) => {
                let _ = self.set_stage(
                    ctx,
                    stage,
                    StageState::Done,
                    Some(&name),
                    Some(&model_id),
                    outcome.attempts,
                    None,
                );
                ctx.emit(stage, StageState::Done, Some(1.0), None);
                Outcome {
                    state: StageState::Done,
                    error: None,
                }
            }
            Err(e) => {
                let msg = format!("결과를 저장하지 못했습니다: {e}");
                let _ = self.set_stage(
                    ctx,
                    stage,
                    StageState::Failed,
                    Some(&name),
                    None,
                    outcome.attempts,
                    Some(&msg),
                );
                Outcome {
                    state: StageState::Failed,
                    error: Some(msg),
                }
            }
        }
    }

    fn run_merge(
        &self,
        ctx: &Ctx<'_>,
        with_diarization: bool,
        report: &mut ProcessReport,
    ) -> Outcome {
        let _ = self.set_stage(ctx, Stage::Merge, StageState::Running, None, None, 1, None);
        let run = || -> Result<(MergeReport, Option<PathBuf>, bool)> {
            let tr: TranscriptionOutput = fsutil::read_json(&self.store.analysis_path(
                ctx.dir,
                "transcription",
                &ctx.track,
            ))?;
            let di: Option<DiarizationOutput> = if with_diarization {
                fsutil::read_json(&self.store.analysis_path(ctx.dir, "diarization", &ctx.track))
                    .ok()
            } else {
                None
            };
            let mut new = merge::merge_transcript(&ctx.meeting.id, &ctx.track, &tr, di.as_ref());
            let lock = self.lock_for(ctx.dir);
            let _guard = lock.lock().expect("회의 잠금");
            let mut merge_report = MergeReport::default();
            let mut archived = None;
            let mut reconnected = false;
            if let Ok(prev) = self.store.read_transcript(ctx.dir) {
                new.extra = prev.extra;
            }
            if self.store.has_corrections(ctx.dir) && self.store.has_transcript(ctx.dir) {
                let prev = self.store.read_transcript(ctx.dir).ok();
                if let Some(prev) = prev {
                    let corrections = self.store.read_corrections(ctx.dir)?;
                    let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%S%.3fZ").to_string();
                    let dest = ctx
                        .dir
                        .join(ANALYSIS_DIR)
                        .join("prev")
                        .join(format!("transcript.{stamp}.json"));
                    if let Some(parent) = dest.parent() {
                        std::fs::create_dir_all(parent)
                            .map_err(|e| Error::io("폴더를 만들지 못했습니다", e))?;
                    }
                    std::fs::rename(self.store.transcript_path(ctx.dir), &dest)
                        .map_err(|e| Error::io("이전 transcript.json을 옮기지 못했습니다", e))?;
                    archived = Some(dest);
                    merge_report = merge::reconnect(&mut new, &prev, &corrections);
                    reconnected = true;
                }
            }
            self.store.write_transcript(ctx.dir, &new)?;
            Ok((merge_report, archived, reconnected))
        };
        match run() {
            Ok((mr, archived, reconnected)) => {
                if reconnected {
                    report.merge = Some(mr);
                }
                report.archived_transcript = archived;
                let _ = self.set_stage(ctx, Stage::Merge, StageState::Done, None, None, 1, None);
                Outcome {
                    state: StageState::Done,
                    error: None,
                }
            }
            Err(e) => {
                let msg = e.to_string();
                let _ = self.set_stage(
                    ctx,
                    Stage::Merge,
                    StageState::Failed,
                    None,
                    None,
                    1,
                    Some(&msg),
                );
                Outcome {
                    state: StageState::Failed,
                    error: Some(msg),
                }
            }
        }
    }
}
