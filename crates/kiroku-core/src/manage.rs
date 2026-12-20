//! 회의 만들기, 가져오기, 이름과 위치 바꾸기, 지우기, 수정 연산, 내보내기(`core.md` 7, 8, 9장).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::audio::{self, Waveform};
use crate::edit;
use crate::error::{Error, IoContext, Result};
use crate::export::{self, ExportFormat};
use crate::fsutil;
use crate::kiroku::Kiroku;
use crate::model::{
    now, AudioStateKind, Correction, CorrectionKind, Meeting, Timestamp, Track, Transcript,
    BY_BUTTON, BY_USER, UNCATEGORIZED,
};
use crate::store::{meeting_folder_name, unique_folder_name, AUDIO_DIR};
use kiroku_protocol::TranscriptionOutput;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CreateMeeting {
    /// 없으면 `미분류`
    pub project: Option<String>,
    pub title: String,
    /// 없으면 `auto`
    pub language: Option<String>,
    /// 없으면 지금
    pub started_at: Option<Timestamp>,
    pub device: Option<String>,
    pub sample_rate: u32,
    pub channels: u16,
    pub speaker_count_hint: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewMeeting {
    pub id: String,
    pub dir: PathBuf,
    /// 녹음기가 PCM을 쓸 WAV 경로(`audio/mic.recording.wav`)
    pub recording_path: PathBuf,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ImportOptions {
    pub project: Option<String>,
    /// 없으면 파일 이름(확장자 제외)
    pub title: Option<String>,
    pub language: Option<String>,
    /// 없으면 파일의 수정 시각에서 길이를 뺀 시각
    pub started_at: Option<Timestamp>,
    pub speaker_count_hint: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FinishReport {
    pub dir: PathBuf,
    pub duration_sec: f64,
    pub recovered: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StartupReport {
    /// 끊긴 녹음을 살린 회의
    pub recovered: Vec<PathBuf>,
    /// `running`으로 남은 단계를 `pending`으로 되돌린 회의
    pub reset_stages: Vec<PathBuf>,
    /// 처리 대기열에 넣을 회의 폴더(오래된 것부터). 방금 살린 회의도 들어 있다
    pub unfinished: Vec<PathBuf>,
    pub errors: Vec<String>,
}

/// `transcript.json`이 아직 없을 때 전사 결과의 세그먼트로 만든 임시 발화(화자 없음).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProvisionalUtterance {
    pub id: String,
    pub track: String,
    pub start: f64,
    pub end: f64,
    /// 항상 `None`
    pub speaker: Option<String>,
    pub text: String,
    pub raw_text: Option<String>,
    pub speaker_confidence: Option<f64>,
}

/// 읽기용으로 묶은 회의 한 건.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeetingView {
    pub dir: PathBuf,
    pub project: String,
    pub meeting: Meeting,
    pub transcript: Option<Transcript>,
    /// `transcript`가 없고 전사만 끝났을 때의 임시 보기
    pub provisional: Option<Vec<ProvisionalUtterance>>,
    /// 화자 id에서 화면에 보일 이름(연결된 사람의 이름, 없으면 `label`)
    pub speaker_names: BTreeMap<String, String>,
}

fn secs(s: f64) -> chrono::Duration {
    chrono::Duration::milliseconds((s * 1000.0).round() as i64)
}

fn copy_recursive(src: &Path, dest: &Path) -> std::io::Result<()> {
    if src.is_dir() {
        std::fs::create_dir_all(dest)?;
        for e in std::fs::read_dir(src)? {
            let e = e?;
            copy_recursive(&e.path(), &dest.join(e.file_name()))?;
        }
        Ok(())
    } else {
        std::fs::copy(src, dest).map(|_| ())
    }
}

impl Kiroku {
    fn trash_item(&self, path: &Path) -> Result<()> {
        match &self.paths.trash_dir {
            Some(trash) => {
                std::fs::create_dir_all(trash).ctx("휴지통 폴더를 만들지 못했습니다", trash)?;
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "item".into());
                let mut dest = trash.join(&name);
                if dest.exists() {
                    dest = trash.join(format!("{name}.{}", ulid::Ulid::new()));
                }
                if std::fs::rename(path, &dest).is_err() {
                    copy_recursive(path, &dest).ctx("휴지통으로 복사하지 못했습니다", path)?;
                    if path.is_dir() {
                        std::fs::remove_dir_all(path).ctx("원본을 삭제하지 못했습니다", path)?;
                    } else {
                        std::fs::remove_file(path).ctx("원본을 삭제하지 못했습니다", path)?;
                    }
                }
                Ok(())
            }
            None => trash::delete(path).map_err(|e| Error::Trash {
                path: path.to_path_buf(),
                message: e.to_string(),
            }),
        }
    }

    fn make_meeting_dir(
        &self,
        project: Option<&str>,
        started_at: &Timestamp,
        title: &str,
    ) -> Result<PathBuf> {
        let project_dir = self
            .store
            .ensure_project(project.unwrap_or(UNCATEGORIZED))?;
        let base = meeting_folder_name(started_at, title);
        loop {
            let name = unique_folder_name(&project_dir, &base, None);
            let dir = project_dir.join(name);
            match std::fs::create_dir(&dir) {
                Ok(()) => return Ok(dir),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => {
                    return Err(Error::io(
                        format!("회의 폴더를 만들지 못했습니다({})", dir.display()),
                        e,
                    ))
                }
            }
        }
    }

    /// 녹음용 회의를 만든다. 녹음기는 돌려받은 경로에 WAV를 쓴다.
    pub fn create_meeting(&self, req: CreateMeeting) -> Result<NewMeeting> {
        let started_at = req.started_at.unwrap_or_else(now);
        let language = req
            .language
            .unwrap_or_else(|| self.settings.language.clone());
        let dir = self.make_meeting_dir(req.project.as_deref(), &started_at, &req.title)?;
        let result = (|| -> Result<NewMeeting> {
            let audio_dir = dir.join(AUDIO_DIR);
            std::fs::create_dir_all(&audio_dir).ctx("폴더를 만들지 못했습니다", &audio_dir)?;
            let mut m = Meeting::new(
                &req.title,
                if language.is_empty() {
                    "auto"
                } else {
                    &language
                },
                started_at,
            );
            m.speaker_count_hint = req.speaker_count_hint;
            m.tracks.push(Track {
                id: "mic".into(),
                kind: "microphone".into(),
                file: Some("audio/mic.flac".into()),
                sample_rate: req.sample_rate,
                channels: req.channels,
                device: req.device.clone(),
                extra: Default::default(),
            });
            self.store.write_meeting(&dir, &m)?;
            Ok(NewMeeting {
                id: m.id,
                recording_path: audio_dir.join("mic.recording.wav"),
                dir: dir.clone(),
            })
        })();
        match result {
            Ok(n) => {
                self.refresh_meeting(&dir)?;
                Ok(n)
            }
            Err(e) => {
                let _ = std::fs::remove_dir_all(&dir);
                Err(e)
            }
        }
    }

    fn finish_inner(
        &self,
        dir: &Path,
        ended_at: Option<Timestamp>,
        recovered: bool,
    ) -> Result<FinishReport> {
        self.require_meeting_dir(dir)?;
        let meeting = self.store.read_meeting(dir)?;
        if meeting.ended_at.is_some() {
            return Err(Error::InvalidState("이미 녹음이 종료된 회의입니다".into()));
        }
        let mut tracks = meeting.tracks.clone();
        if tracks.is_empty() {
            tracks.push(Track {
                id: "mic".into(),
                kind: "microphone".into(),
                file: Some("audio/mic.flac".into()),
                sample_rate: 0,
                channels: 0,
                device: None,
                extra: Default::default(),
            });
        }
        let mut duration = 0.0f64;
        for t in &mut tracks {
            let wav = dir.join(AUDIO_DIR).join(format!("{}.recording.wav", t.id));
            let rel = t
                .file
                .clone()
                .unwrap_or_else(|| format!("audio/{}.flac", t.id));
            let flac = dir.join(&rel);
            let info = if wav.is_file() {
                let info = audio::recover_wav_to_flac(&wav, &flac)?;
                let written = audio::audio_info(&flac)?;
                if written.frames != info.frames {
                    let _ = std::fs::remove_file(&flac);
                    return Err(Error::Audio(format!(
                        "FLAC으로 변환한 길이가 원본과 다릅니다({} / {})",
                        written.frames, info.frames
                    )));
                }
                std::fs::remove_file(&wav).ctx("녹음 WAV 파일을 삭제하지 못했습니다", &wav)?;
                info
            } else if flac.is_file() {
                audio::audio_info(&flac)?
            } else {
                return Err(Error::NotFound(format!(
                    "녹음 파일이 없습니다: {}",
                    wav.display()
                )));
            };
            t.file = Some(rel);
            t.sample_rate = info.sample_rate;
            t.channels = info.channels;
            duration = duration.max(info.duration_sec);
        }
        let ended = ended_at.unwrap_or_else(|| {
            if recovered {
                meeting.started_at + secs(duration)
            } else {
                now()
            }
        });
        self.modify_meeting(dir, |m| {
            m.tracks = tracks;
            m.ended_at = Some(ended);
            m.duration_sec = Some(duration);
        })?;
        Ok(FinishReport {
            dir: dir.to_path_buf(),
            duration_sec: duration,
            recovered,
        })
    }

    /// 녹음 마무리: `.recording.wav`를 FLAC으로 바꾸고 `ended_at`, `duration_sec`, `tracks`를 채운다.
    pub fn finish_recording(
        &self,
        dir: &Path,
        ended_at: Option<Timestamp>,
    ) -> Result<FinishReport> {
        self.finish_inner(dir, ended_at, false)
    }

    /// 끊긴 녹음 살리기. 읽을 수 있는 데까지 살려 녹음 마무리를 한다. 종료 시각은 시작 시각에 길이를 더한 값이다.
    pub fn recover_recording(&self, dir: &Path) -> Result<FinishReport> {
        self.finish_inner(dir, None, true)
    }

    /// 앱이 시작할 때 부른다. 끊긴 녹음을 살리고 `running`으로 남은 단계를 `pending`으로 되돌린다.
    pub fn recover_on_startup(&self) -> Result<StartupReport> {
        let mut report = StartupReport::default();
        for dir in self.store.meeting_dirs()? {
            let Ok(meeting) = self.store.read_meeting(&dir) else {
                continue;
            };
            let has_wav = std::fs::read_dir(dir.join(AUDIO_DIR))
                .into_iter()
                .flatten()
                .flatten()
                .any(|e| e.file_name().to_string_lossy().ends_with(".recording.wav"));
            if meeting.ended_at.is_none() {
                if has_wav {
                    match self.recover_recording(&dir) {
                        Ok(_) => report.recovered.push(dir.clone()),
                        Err(e) => report.errors.push(format!("{}: {e}", dir.display())),
                    }
                }
                continue;
            }
            if crate::model::Stage::ALL
                .iter()
                .any(|s| meeting.processing.state(*s) == crate::model::StageState::Running)
            {
                let r = self.modify_meeting(&dir, |m| {
                    for s in crate::model::Stage::ALL {
                        let info = m.processing.get_mut(s);
                        if info.state == crate::model::StageState::Running {
                            info.state = crate::model::StageState::Pending;
                        }
                    }
                });
                match r {
                    Ok(()) => report.reset_stages.push(dir),
                    Err(e) => report.errors.push(format!("{}: {e}", dir.display())),
                }
            }
        }
        report.unfinished = self
            .unfinished_meetings()?
            .into_iter()
            .map(|s| s.path)
            .collect();
        Ok(report)
    }

    /// 기존 오디오 파일(WAV, FLAC)로 회의를 만든다. 처리는 하지 않는다.
    pub fn import_file(&self, src: &Path, opts: ImportOptions) -> Result<NewMeeting> {
        let info = audio::audio_info(src)?;
        let started_at = match opts.started_at {
            Some(t) => t,
            None => {
                let mtime = std::fs::metadata(src)
                    .and_then(|m| m.modified())
                    .ctx("파일 정보를 읽지 못했습니다", src)?;
                let mtime: chrono::DateTime<chrono::Local> = mtime.into();
                mtime.fixed_offset() - secs(info.duration_sec)
            }
        };
        let title = opts.title.clone().unwrap_or_else(|| {
            src.file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        });
        let language = opts
            .language
            .clone()
            .unwrap_or_else(|| self.settings.language.clone());
        let dir = self.make_meeting_dir(opts.project.as_deref(), &started_at, &title)?;
        let result = (|| -> Result<NewMeeting> {
            let dest = dir.join(AUDIO_DIR).join("mic.flac");
            if info.container == audio::Container::Flac {
                std::fs::create_dir_all(dest.parent().expect("부모"))
                    .ctx("폴더를 만들지 못했습니다", &dir)?;
                let tmp = fsutil::tmp_sibling(&dest);
                std::fs::copy(src, &tmp).ctx("파일을 복사하지 못했습니다", src)?;
                std::fs::rename(&tmp, &dest).ctx("파일 이름을 바꾸지 못했습니다", &dest)?;
            } else {
                audio::flac_from_audio(src, &dest)?;
            }
            let mut m = Meeting::new(
                &title,
                if language.is_empty() {
                    "auto"
                } else {
                    &language
                },
                started_at,
            );
            m.ended_at = Some(started_at + secs(info.duration_sec));
            m.duration_sec = Some(info.duration_sec);
            m.speaker_count_hint = opts.speaker_count_hint;
            m.tracks.push(Track {
                id: "mic".into(),
                kind: "microphone".into(),
                file: Some("audio/mic.flac".into()),
                sample_rate: info.sample_rate,
                channels: info.channels,
                device: None,
                extra: Default::default(),
            });
            self.store.write_meeting(&dir, &m)?;
            Ok(NewMeeting {
                id: m.id,
                recording_path: dest,
                dir: dir.clone(),
            })
        })();
        match result {
            Ok(n) => {
                self.refresh_meeting(&dir)?;
                Ok(n)
            }
            Err(e) => {
                let _ = std::fs::remove_dir_all(&dir);
                Err(e)
            }
        }
    }

    /// 제목과 프로젝트를 바꾸고 회의 폴더를 새 이름과 위치로 옮긴다. 새 폴더 경로를 돌려준다.
    pub fn set_title_and_project(
        &self,
        dir: &Path,
        title: Option<&str>,
        project: Option<&str>,
    ) -> Result<PathBuf> {
        self.require_meeting_dir(dir)?;
        let lock = self.lock_for(dir);
        let new_dir = {
            let _g = lock.lock().expect("회의 잠금");
            let mut meeting = self.store.read_meeting(dir)?;
            if let Some(t) = title {
                meeting.title = t.trim().to_string();
            }
            let current_project = self.store.project_name_of(dir);
            let project_dir = self
                .store
                .ensure_project(project.unwrap_or(&current_project))?;
            let name = unique_folder_name(
                &project_dir,
                &meeting_folder_name(&meeting.started_at, &meeting.title),
                Some(dir),
            );
            let new_dir = project_dir.join(name);
            self.store.write_meeting(dir, &meeting)?;
            if new_dir != dir {
                std::fs::rename(dir, &new_dir).ctx("회의 폴더를 옮기지 못했습니다", dir)?;
            }
            new_dir
        };
        if new_dir != dir {
            self.index.remove_path(dir)?;
        }
        self.refresh_meeting(&new_dir)?;
        Ok(new_dir)
    }

    /// 회의의 전사 언어를 바꾼다. 다음에 전사 단계가 돌 때 이 값을 쓴다.
    pub fn set_language(&self, dir: &Path, language: &str) -> Result<()> {
        let language = language.trim();
        if language.is_empty() {
            return Err(Error::InvalidInput("전사 언어가 비어 있습니다".into()));
        }
        self.require_meeting_dir(dir)?;
        self.modify_meeting(dir, |m| m.language = language.to_string())
    }

    pub fn set_speaker_count_hint(&self, dir: &Path, hint: Option<u32>) -> Result<()> {
        self.modify_meeting(dir, |m| m.speaker_count_hint = hint)
    }

    /// 음원 지우기. `audio/`의 파일을 휴지통으로 보내고 `audio.state`를 `deleted`로 바꾼다. `analysis/`는 건드리지 않는다.
    pub fn delete_audio(&self, dir: &Path) -> Result<()> {
        self.require_meeting_dir(dir)?;
        let meeting = self.store.read_meeting(dir)?;
        if meeting.ended_at.is_none() {
            return Err(Error::InvalidState(
                "녹음 중인 회의의 음원은 삭제할 수 없습니다".into(),
            ));
        }
        if meeting.audio.state == AudioStateKind::Deleted {
            return Err(Error::InvalidState("음원이 이미 삭제되었습니다".into()));
        }
        let audio_dir = dir.join(AUDIO_DIR);
        let files: Vec<PathBuf> = std::fs::read_dir(&audio_dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .collect();
        for f in files {
            self.trash_item(&f)?;
        }
        self.modify_meeting(dir, |m| {
            for t in &mut m.tracks {
                t.file = None;
            }
            m.audio.state = AudioStateKind::Deleted;
            m.audio.changed_at = Some(now());
        })
    }

    /// 회의 지우기. 폴더를 휴지통으로 보내고 색인에서 뺀다.
    pub fn delete_meeting(&self, dir: &Path) -> Result<()> {
        self.require_meeting_dir(dir)?;
        let lock = self.lock_for(dir);
        let _g = lock.lock().expect("회의 잠금");
        self.trash_item(dir)?;
        self.index.remove_path(dir)
    }

    /// 화자 확인함. `value`가 `false`면 취소다.
    pub fn set_review(&self, dir: &Path, value: bool) -> Result<()> {
        self.require_meeting_dir(dir)?;
        self.store.append_correction(
            dir,
            &Correction {
                at: now(),
                by: BY_BUTTON.into(),
                kind: CorrectionKind::Review { value },
            },
        )?;
        self.modify_meeting(dir, |m| {
            if value {
                m.review.speakers_reviewed = true;
                m.review.by = Some("button".into());
                m.review.at = Some(now());
            } else {
                m.review.speakers_reviewed = false;
                m.review.by = None;
                m.review.at = None;
            }
        })
    }

    fn apply_edit<R>(
        &self,
        dir: &Path,
        f: impl FnOnce(&mut Transcript) -> Result<(R, Vec<CorrectionKind>)>,
    ) -> Result<R> {
        self.require_meeting_dir(dir)?;
        let lock = self.lock_for(dir);
        let (result, marks_review) = {
            let _g = lock.lock().expect("회의 잠금");
            let mut t = self.store.read_transcript(dir)?;
            let (result, corrections) = f(&mut t)?;
            if corrections.is_empty() {
                return Ok(result);
            }
            self.store.write_transcript(dir, &t)?;
            let marks = corrections.iter().any(CorrectionKind::counts_as_review);
            for kind in corrections {
                self.store.append_correction(
                    dir,
                    &Correction {
                        at: now(),
                        by: BY_USER.into(),
                        kind,
                    },
                )?;
            }
            (result, marks)
        };
        if marks_review {
            self.modify_meeting(dir, |m| {
                if !m.review.speakers_reviewed {
                    m.review.speakers_reviewed = true;
                    m.review.by = Some("edit".into());
                    m.review.at = Some(now());
                }
            })?;
        } else {
            self.refresh_meeting(dir)?;
        }
        Ok(result)
    }

    /// 문장 고치기. 바뀐 것이 없으면 아무것도 쓰지 않는다.
    pub fn edit_text(&self, dir: &Path, utterance_id: &str, new_text: &str) -> Result<()> {
        self.apply_edit(dir, |t| {
            Ok((
                (),
                edit::edit_text(t, utterance_id, new_text)?
                    .into_iter()
                    .collect(),
            ))
        })
    }

    /// 문장의 화자 바꾸기.
    pub fn edit_speaker(&self, dir: &Path, utterance_id: &str, speaker_id: &str) -> Result<()> {
        self.apply_edit(dir, |t| {
            Ok((
                (),
                edit::edit_speaker(t, utterance_id, speaker_id)?
                    .into_iter()
                    .collect(),
            ))
        })
    }

    /// 새 화자 만들기. 만든 화자의 `id`를 돌려준다.
    pub fn create_speaker(&self, dir: &Path) -> Result<String> {
        self.apply_edit(dir, |t| {
            let (id, c) = edit::new_speaker(t);
            Ok((id, vec![c]))
        })
    }

    /// 화자 이름 바꾸기. 이름이 같은 사람이 있으면 그 사람에 연결하고 없으면 새로 만든다. 이름을 비우면 연결을 끊는다.
    pub fn rename_speaker(&self, dir: &Path, speaker_id: &str, name: &str) -> Result<()> {
        let name = name.trim();
        self.apply_edit(dir, |t| {
            if t.speaker(speaker_id).is_none() {
                return Err(Error::NotFound(format!(
                    "화자를 찾을 수 없습니다: {speaker_id}"
                )));
            }
            let person = if name.is_empty() {
                None
            } else {
                Some(self.store.person_for_name(name)?)
            };
            Ok((
                (),
                edit::link_speaker(t, speaker_id, person.as_ref())?
                    .into_iter()
                    .collect(),
            ))
        })
    }

    /// 문장 나누기. 새로 생긴 발화의 `id`를 돌려준다.
    pub fn split_utterance(
        &self,
        dir: &Path,
        utterance_id: &str,
        at_char: usize,
    ) -> Result<String> {
        self.apply_edit(dir, |t| {
            let track = t.utterance(utterance_id).map(|u| u.track.clone());
            let words: Option<TranscriptionOutput> = track.and_then(|tr| {
                fsutil::read_json(&self.store.analysis_path(dir, "transcription", &tr)).ok()
            });
            let c = edit::split_utterance(t, utterance_id, at_char, words.as_ref())?;
            let new_id = match &c {
                CorrectionKind::Split { new_ids, .. } => new_ids[1].clone(),
                _ => unreachable!("나누기는 항상 split을 낸다"),
            };
            Ok((new_id, vec![c]))
        })
    }

    pub fn export(&self, dir: &Path, format: ExportFormat) -> Result<String> {
        let view = self.meeting_view(dir)?;
        let transcript = view.transcript.ok_or_else(|| {
            Error::InvalidState("아직 회의록이 없습니다(처리가 완료되지 않았습니다)".into())
        })?;
        let folder = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let names = view.speaker_names.into_iter().collect();
        Ok(export::render(
            format,
            &view.meeting,
            &view.project,
            &folder,
            &transcript,
            &names,
        ))
    }

    pub fn meeting_view(&self, dir: &Path) -> Result<MeetingView> {
        self.require_meeting_dir(dir)?;
        let meeting = self.store.read_meeting(dir)?;
        let transcript = if self.store.has_transcript(dir) {
            Some(self.store.read_transcript(dir)?)
        } else {
            None
        };
        let speaker_names = transcript
            .iter()
            .flat_map(|t| &t.speakers)
            .map(|s| {
                let name = s
                    .person_id
                    .as_deref()
                    .and_then(|p| self.store.person(p))
                    .map_or_else(|| s.label.clone(), |p| p.name);
                (s.id.clone(), name)
            })
            .collect();
        let provisional = if transcript.is_none() {
            self.provisional_utterances(dir)?
        } else {
            None
        };
        Ok(MeetingView {
            dir: dir.to_path_buf(),
            project: self.store.project_name_of(dir),
            meeting,
            transcript,
            provisional,
            speaker_names,
        })
    }

    /// `transcript.json`이 없고 전사 단계가 끝났으면 전사 세그먼트를 발화처럼 돌려준다. 아니면 `None`.
    pub fn provisional_utterances(&self, dir: &Path) -> Result<Option<Vec<ProvisionalUtterance>>> {
        let meeting = self.store.read_meeting(dir)?;
        if self.store.has_transcript(dir)
            || meeting.processing.state(crate::model::Stage::Transcription)
                != crate::model::StageState::Done
        {
            return Ok(None);
        }
        let track = meeting
            .primary_track()
            .or_else(|| meeting.tracks.first())
            .map_or_else(|| "mic".to_string(), |t| t.id.clone());
        let Ok(tr) = fsutil::read_json::<TranscriptionOutput>(&self.store.analysis_path(
            dir,
            "transcription",
            &track,
        )) else {
            return Ok(None);
        };
        Ok(Some(
            tr.segments
                .iter()
                .enumerate()
                .map(|(i, s)| ProvisionalUtterance {
                    id: format!("p{:04}", i + 1),
                    track: track.clone(),
                    start: s.start,
                    end: s.end,
                    speaker: None,
                    text: s.text.clone(),
                    raw_text: Some(s.text.clone()),
                    speaker_confidence: None,
                })
                .collect(),
        ))
    }

    /// 새 이름으로 새 화자를 만들어 그 이름의 사람에 연결한 뒤 발화에 배정한다. 새 화자의 `id`를 돌려준다.
    pub fn edit_speaker_to_new(
        &self,
        dir: &Path,
        utterance_id: &str,
        name: &str,
    ) -> Result<String> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::InvalidInput("화자 이름이 비어 있습니다".into()));
        }
        self.apply_edit(dir, |t| {
            if t.utterance(utterance_id).is_none() {
                return Err(Error::NotFound(format!(
                    "발화를 찾을 수 없습니다: {utterance_id}"
                )));
            }
            let person = self.store.person_for_name(name)?;
            let (id, created) = edit::new_speaker(t);
            let mut kinds = vec![created];
            kinds.extend(edit::link_speaker(t, &id, Some(&person))?);
            kinds.extend(edit::edit_speaker(t, utterance_id, &id)?);
            Ok((id, kinds))
        })
    }

    /// 트랙을 정해 파형 요약을 읽는다. 없으면 `None`(만들지 않는다).
    pub fn read_waveform(&self, dir: &Path, track: &str) -> Result<Option<Waveform>> {
        self.require_meeting_dir(dir)?;
        Ok(fsutil::read_json(&self.store.analysis_path(dir, "waveform", track)).ok())
    }

    /// 파형 요약을 읽는다. 없으면 음원에서 만들어 저장한다(음원이 없으면 `None`).
    pub fn waveform(&self, dir: &Path) -> Result<Option<Waveform>> {
        let meeting = self.store.read_meeting(dir)?;
        let Some(track) = meeting.primary_track().or_else(|| meeting.tracks.first()) else {
            return Ok(None);
        };
        let path = self.store.analysis_path(dir, "waveform", &track.id);
        if let Ok(w) = fsutil::read_json::<Waveform>(&path) {
            return Ok(Some(w));
        }
        let Some(file) = track
            .file
            .as_ref()
            .map(|f| dir.join(f))
            .filter(|f| f.is_file())
        else {
            return Ok(None);
        };
        let w = audio::waveform(&file)?;
        fsutil::write_json(&path, &w)?;
        Ok(Some(w))
    }
}
