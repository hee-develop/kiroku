//! 앱이 하는 일 전부. Tauri에 의존하지 않으며 명령은 이 계층을 얇게 부른다.
//! 코어는 동기 API이므로 오래 걸리는 메서드는 부르는 쪽이 블로킹 스레드에서 돌린다.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

use kiroku_core::connector::RunOptions;
use kiroku_core::export::ExportFormat;
use kiroku_core::index::{ListFilter, MeetingStatus};
use kiroku_core::manage::{CreateMeeting, MeetingView};
use kiroku_core::model::{now, Settings as CoreSettings, Stage};
use kiroku_core::paths::Paths;
use kiroku_core::watch::WatchHandle;
use kiroku_core::Kiroku;
use serde_json::json;

use crate::error::{CommandError, CommandResult};
use crate::host::{emit, Host};
use crate::input::InputBackend;
use crate::platform::MicPermission;
use crate::queue::{locked, ProcessingQueue};
use crate::recorder::{Level, Recorder};
use crate::wire::{self, SettingsPatch};

struct ActiveRecording {
    state: wire::RecordingState,
    dir: PathBuf,
    core: Arc<Kiroku>,
    recorder: Recorder,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StartupReport {
    pub recovered: usize,
    pub queued: usize,
    pub errors: Vec<String>,
}

pub struct Service {
    host: Arc<dyn Host>,
    backend: Arc<dyn InputBackend>,
    paths: Paths,
    options: RunOptions,
    core: RwLock<Arc<Kiroku>>,
    settings: RwLock<CoreSettings>,
    recording: Mutex<Option<ActiveRecording>>,
    queue: ProcessingQueue,
    watch: Mutex<Option<WatchHandle>>,
}

fn rlock<T>(l: &RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    l.read().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn wlock<T>(l: &RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    l.write().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn parse_format(format: &str) -> CommandResult<ExportFormat> {
    ExportFormat::parse(format)
        .ok_or_else(|| CommandError::invalid_input(format!("내보내기 형식을 알 수 없습니다: {format}")))
}

fn parse_step(step: &str) -> CommandResult<Stage> {
    Stage::parse(step).ok_or_else(|| CommandError::invalid_input(format!("처리 단계를 알 수 없습니다: {step}")))
}

impl Service {
    pub fn new(
        paths: Paths,
        options: RunOptions,
        host: Arc<dyn Host>,
        backend: Arc<dyn InputBackend>,
    ) -> CommandResult<Arc<Service>> {
        let settings = CoreSettings::load(&paths)?;
        let core = Kiroku::open_with(paths.clone(), settings.clone(), options.clone())?;
        Ok(Arc::new(Service {
            queue: ProcessingQueue::new(Arc::clone(&host)),
            host,
            backend,
            paths,
            options,
            core: RwLock::new(Arc::new(core)),
            settings: RwLock::new(settings),
            recording: Mutex::new(None),
            watch: Mutex::new(None),
        }))
    }

    pub fn core(&self) -> Arc<Kiroku> {
        Arc::clone(&rlock(&self.core))
    }

    pub fn data_root(&self) -> PathBuf {
        rlock(&self.settings).data_root.clone()
    }

    /// 앱이 시작할 때 한 번 부른다. 색인을 새로 맞추고, 끊긴 녹음을 살리고, 끝나지 않은 회의를 대기열에 넣고, 감시를 켠다.
    pub fn startup(self: &Arc<Self>) -> StartupReport {
        let core = self.core();
        self.host.storage_root_changed(None, &self.data_root());
        let mut report = StartupReport::default();
        if let Err(e) = core.reindex() {
            report.errors.push(format!("색인을 다시 만들지 못했습니다: {e}"));
        }
        match core.recover_on_startup() {
            Ok(r) => {
                report.recovered = r.recovered.len();
                report.errors.extend(r.errors);
                for dir in r.unfinished {
                    match core.read_meeting(&dir) {
                        Ok(m) => {
                            if self.queue.enqueue(Arc::clone(&core), m.id, None) {
                                report.queued += 1;
                            }
                        }
                        Err(e) => report.errors.push(format!("{}: {e}", dir.display())),
                    }
                }
            }
            Err(e) => report.errors.push(format!("끊긴 녹음을 찾지 못했습니다: {e}")),
        }
        if let Err(e) = self.restart_watcher() {
            report.errors.push(e.message);
        }
        emit(&*self.host, "meetings-changed", &serde_json::Value::Null);
        report
    }

    fn restart_watcher(&self) -> CommandResult<()> {
        let core = self.core();
        let known: HashMap<PathBuf, String> = core
            .list_meetings(&ListFilter::default())?
            .into_iter()
            .filter(|s| s.status != MeetingStatus::Unreadable)
            .filter_map(|s| s.id.map(|id| (s.path, id)))
            .collect();
        let known = Mutex::new(known);
        let host = Arc::clone(&self.host);
        let reader = Arc::clone(&core);
        let handle = core.start_watching(move |dirs| {
            let mut structural = false;
            let mut known = locked(&known);
            for dir in dirs {
                match reader.read_meeting(&dir) {
                    Ok(m) => {
                        if known.insert(dir.clone(), m.id.clone()).as_deref() != Some(m.id.as_str()) {
                            structural = true;
                        }
                        host.emit("meeting-changed", json!({ "meeting_id": m.id }));
                    }
                    Err(_) => {
                        if known.remove(&dir).is_some() || dir.exists() {
                            structural = true;
                        }
                    }
                }
            }
            if structural {
                host.emit("meetings-changed", serde_json::Value::Null);
            }
        })?;
        *locked(&self.watch) = Some(handle);
        Ok(())
    }

    pub fn shutdown(&self) {
        if locked(&self.recording).is_some() {
            if let Err(e) = self.stop_recording() {
                eprintln!("종료 중 녹음을 마무리하지 못했습니다: {e}");
            }
        }
        *locked(&self.watch) = None;
    }

    pub fn get_settings(&self) -> wire::Settings {
        wire::settings(&rlock(&self.settings))
    }

    pub fn update_settings(&self, patch: SettingsPatch) -> CommandResult<wire::Settings> {
        let mut next = rlock(&self.settings).clone();
        let old_root = next.data_root.clone();
        if let Some(v) = patch.language {
            if v.trim().is_empty() {
                return Err(CommandError::invalid_input("전사 언어가 비어 있습니다."));
            }
            next.language = v;
        }
        if let Some(v) = patch.input_device {
            next.input_device = v.filter(|s| !s.is_empty());
        }
        if let Some(v) = patch.last_project {
            next.last_project = v;
        }
        if let Some(v) = patch.record_on_launch {
            next.record_on_launch = v;
        }
        if let Some(v) = patch.onboarding_done {
            next.onboarding_done = v;
        }
        let new_root = patch.data_root.map(PathBuf::from).filter(|p| *p != old_root);
        if let Some(root) = &new_root {
            if !root.is_absolute() {
                return Err(CommandError::invalid_input("저장 위치는 절대 경로여야 합니다."));
            }
            if locked(&self.recording).is_some() {
                return Err(CommandError::invalid_state("녹음 중에는 저장 위치를 바꿀 수 없습니다."));
            }
            std::fs::create_dir_all(root).map_err(|e| {
                CommandError::new("io", format!("저장 위치를 만들지 못했습니다({}): {e}", root.display()))
            })?;
            next.data_root = root.clone();
        }
        if new_root.is_some() {
            let core = Arc::new(Kiroku::open_with(self.paths.clone(), next.clone(), self.options.clone())?);
            core.reindex()?;
            next.save(&self.paths)?;
            *locked(&self.watch) = None;
            *wlock(&self.core) = core;
            *wlock(&self.settings) = next.clone();
            self.restart_watcher()?;
            self.host.storage_root_changed(Some(&old_root), &next.data_root);
            emit(&*self.host, "meetings-changed", &serde_json::Value::Null);
        } else {
            next.save(&self.paths)?;
            *wlock(&self.settings) = next.clone();
        }
        Ok(wire::settings(&next))
    }

    pub fn list_input_devices(&self) -> CommandResult<Vec<wire::InputDevice>> {
        self.backend.list_devices().map_err(|e| CommandError::new("input_device", e.0))
    }

    pub fn get_recording_state(&self) -> Option<wire::RecordingState> {
        locked(&self.recording).as_ref().map(|a| a.state.clone())
    }

    pub fn get_mic_permission(&self) -> MicPermission {
        self.backend.permission()
    }

    /// 아직 묻지 않았으면 운영체제의 권한 창이 닫힐 때까지 기다린다. 블로킹 스레드에서 호출한다.
    pub fn request_mic_permission(&self) -> MicPermission {
        self.backend.request_permission()
    }

    pub fn start_recording(&self) -> CommandResult<wire::RecordingState> {
        let mut slot = locked(&self.recording);
        if slot.is_some() {
            return Err(CommandError::new("already_recording", "이미 녹음 중입니다."));
        }
        // 권한이 없으면 입력 장치를 열지 않는다(운영체제가 안내 없이 권한 창을 띄우지 않게 한다).
        if self.backend.permission() != MicPermission::Granted {
            return Err(CommandError::new(
                "mic_permission",
                "마이크 권한이 필요합니다. 마이크 사용을 허용한 뒤 다시 시도해 주세요.",
            ));
        }
        let core = self.core();
        let settings = rlock(&self.settings).clone();
        let session =
            self.backend.open(settings.input_device.as_deref()).map_err(|e| CommandError::new("input_device", e.0))?;
        let format = session.format();
        let started_at = now();
        let created = core.create_meeting(CreateMeeting {
            project: Some(settings.last_project.clone()),
            title: String::new(),
            language: Some(settings.language.clone()),
            started_at: Some(started_at),
            device: Some(format.device_name.clone()),
            sample_rate: format.sample_rate,
            channels: format.channels,
            speaker_count_hint: None,
        })?;
        let host = Arc::clone(&self.host);
        let recorder = match Recorder::start(session, &created.recording_path, move |l: Level| {
            host.emit("recording-level", json!({ "rms": l.rms, "peak": l.peak }));
        }) {
            Ok(r) => r,
            Err(e) => {
                let _ = std::fs::remove_dir_all(&created.dir);
                let _ = core.refresh_meeting(&created.dir);
                return Err(CommandError::new("input_device", e.0));
            }
        };
        let state = wire::RecordingState {
            meeting_id: created.id,
            started_at: wire::rfc3339(&started_at),
            device_name: format.device_name,
            language: settings.language.clone(),
        };
        *slot = Some(ActiveRecording { state: state.clone(), dir: created.dir, core, recorder });
        drop(slot);
        self.host.recording_changed(true);
        emit(&*self.host, "recording-state", &Some(&state));
        emit(&*self.host, "meetings-changed", &serde_json::Value::Null);
        Ok(state)
    }

    /// 녹음 중인 회의의 전사 언어를 바꾸고 `Settings.language`도 같은 값으로 맞춘다.
    pub fn set_recording_language(&self, language: &str) -> CommandResult<wire::RecordingState> {
        let language = language.trim();
        if language.is_empty() {
            return Err(CommandError::invalid_input("전사 언어가 비어 있습니다."));
        }
        let mut slot = locked(&self.recording);
        let active = slot.as_mut().ok_or_else(|| CommandError::invalid_state("녹음 중이 아닙니다."))?;
        active.core.set_language(&active.dir, language)?;
        let mut next = rlock(&self.settings).clone();
        if next.language != language {
            next.language = language.to_string();
            next.save(&self.paths)?;
            *wlock(&self.settings) = next;
        }
        active.state.language = language.to_string();
        let state = active.state.clone();
        drop(slot);
        emit(&*self.host, "recording-state", &Some(&state));
        Ok(state)
    }

    /// 커넥터 폴더. 없으면 만든다.
    pub fn connectors_folder(&self) -> CommandResult<PathBuf> {
        let dir = self.paths.connectors_dir.clone();
        std::fs::create_dir_all(&dir)
            .map_err(|e| CommandError::new("io", format!("커넥터 폴더를 만들지 못했습니다({}): {e}", dir.display())))?;
        Ok(dir)
    }

    /// 화면의 버튼이든 메뉴바든 이 메서드로 끝낸다.
    pub fn stop_recording(&self) -> CommandResult<wire::MeetingSummary> {
        let active =
            locked(&self.recording).take().ok_or_else(|| CommandError::new("not_recording", "녹음 중이 아닙니다."))?;
        let ActiveRecording { state, dir, core, recorder } = active;
        let written = recorder.stop();
        if let Err(e) = &written {
            eprintln!("녹음 파일을 마무리하는 중 오류: {e}");
        }
        let finished = core.finish_recording(&dir, None);
        self.host.recording_changed(false);
        emit(&*self.host, "recording-state", &None::<wire::RecordingState>);
        finished?;
        let id = state.meeting_id;
        self.queue.enqueue(Arc::clone(&core), id.clone(), None);
        self.host.show_main_window();
        emit(&*self.host, "recording-stopped", &json!({ "meeting_id": id }));
        emit(&*self.host, "meetings-changed", &serde_json::Value::Null);
        self.summary_of(&core, &id)
    }

    fn summary_of(&self, core: &Kiroku, id: &str) -> CommandResult<wire::MeetingSummary> {
        let s = core
            .meeting_by_id(id)?
            .ok_or_else(|| CommandError::new("not_found", format!("회의를 찾을 수 없습니다: {id}")))?;
        Ok(wire::summary(&s, self.queue.live(id).as_ref()))
    }

    fn dir_of(&self, core: &Kiroku, id: &str) -> CommandResult<PathBuf> {
        Ok(core.meeting_dir_by_id(id)?)
    }

    fn changed(&self, id: &str) {
        self.host.emit("meeting-changed", json!({ "meeting_id": id }));
    }

    pub fn list_projects(&self) -> CommandResult<Vec<wire::Project>> {
        Ok(self
            .core()
            .list_projects()?
            .into_iter()
            .map(|p| wire::Project { name: p.name, meeting_count: p.meetings })
            .collect())
    }

    pub fn create_project(&self, name: &str) -> CommandResult<wire::Project> {
        let p = self.core().create_project(name.trim())?;
        Ok(wire::Project { name: p.name, meeting_count: p.meetings })
    }

    pub fn list_meetings(
        &self,
        project: Option<&str>,
        from: Option<&str>,
        to: Option<&str>,
    ) -> CommandResult<Vec<wire::MeetingSummary>> {
        let core = self.core();
        Ok(core
            .list_meetings_by_local_dates(project, from, to)?
            .iter()
            .map(|s| wire::summary(s, s.id.as_deref().and_then(|id| self.queue.live(id)).as_ref()))
            .collect())
    }

    pub fn get_meeting(&self, id: &str) -> CommandResult<wire::MeetingDetail> {
        let core = self.core();
        let summary = self.summary_of(&core, id)?;
        let dir = self.dir_of(&core, id)?;
        if summary.status == "unreadable" {
            return Ok(wire::unreadable_detail(&dir, summary));
        }
        let view: MeetingView = core.meeting_view(&dir)?;
        Ok(wire::detail(&view, summary))
    }

    pub fn get_waveform(&self, id: &str, track: &str) -> CommandResult<Option<wire::Waveform>> {
        let core = self.core();
        let dir = self.dir_of(&core, id)?;
        if let Some(w) = core.read_waveform(&dir, track)? {
            return Ok(Some(wire::waveform(w)));
        }
        let meeting = core.read_meeting(&dir)?;
        let is_primary = meeting.primary_track().or_else(|| meeting.tracks.first()).is_some_and(|t| t.id == track);
        if !is_primary {
            return Ok(None);
        }
        Ok(core.waveform(&dir)?.map(wire::waveform))
    }

    pub fn set_meeting_info(
        &self,
        id: &str,
        title: Option<&str>,
        project: Option<&str>,
    ) -> CommandResult<wire::MeetingSummary> {
        let core = self.core();
        let dir = self.dir_of(&core, id)?;
        core.set_title_and_project(&dir, title, project)?;
        if let Some(p) = project {
            let mut next = rlock(&self.settings).clone();
            if next.last_project != p {
                next.last_project = p.to_string();
                next.save(&self.paths)?;
                *wlock(&self.settings) = next;
            }
        }
        self.changed(id);
        emit(&*self.host, "meetings-changed", &serde_json::Value::Null);
        self.summary_of(&core, id)
    }

    pub fn retry_processing(&self, id: &str, from_step: Option<&str>) -> CommandResult<wire::MeetingSummary> {
        let core = self.core();
        let from = from_step.map(parse_step).transpose()?;
        let summary = self.summary_of(&core, id)?;
        if matches!(summary.status, "unreadable" | "recording") {
            return Err(CommandError::invalid_state("이 회의는 다시 처리할 수 없는 상태입니다."));
        }
        if !self.queue.enqueue(Arc::clone(&core), id.to_string(), from) {
            return Err(CommandError::invalid_state("이미 처리 중이거나 대기 중인 회의입니다."));
        }
        self.summary_of(&core, id)
    }

    fn transcript_of(&self, core: &Kiroku, id: &str) -> CommandResult<(PathBuf, wire::Transcript)> {
        let dir = self.dir_of(core, id)?;
        let view = core.meeting_view(&dir)?;
        let t = view
            .transcript
            .as_ref()
            .ok_or_else(|| CommandError::invalid_state("아직 회의록이 없어 수정할 수 없습니다."))?;
        Ok((dir, wire::transcript(t, &view.speaker_names)))
    }

    fn edited(&self, core: &Kiroku, id: &str) -> CommandResult<wire::Transcript> {
        let (_, t) = self.transcript_of(core, id)?;
        self.changed(id);
        Ok(t)
    }

    pub fn edit_utterance_text(&self, id: &str, utterance_id: &str, text: &str) -> CommandResult<wire::Transcript> {
        let core = self.core();
        let dir = self.dir_of(&core, id)?;
        core.edit_text(&dir, utterance_id, text)?;
        self.edited(&core, id)
    }

    pub fn edit_utterance_speaker(
        &self,
        id: &str,
        utterance_id: &str,
        speaker_id: Option<&str>,
        new_speaker_name: Option<&str>,
    ) -> CommandResult<wire::Transcript> {
        let core = self.core();
        let dir = self.dir_of(&core, id)?;
        match (speaker_id, new_speaker_name) {
            (Some(s), None) => core.edit_speaker(&dir, utterance_id, s)?,
            (None, Some(name)) => {
                core.edit_speaker_to_new(&dir, utterance_id, name)?;
            }
            _ => {
                return Err(CommandError::invalid_input(
                    "화자는 speaker_id와 new_speaker_name 중 하나만 지정해야 합니다.",
                ))
            }
        }
        self.edited(&core, id)
    }

    pub fn rename_speaker(&self, id: &str, speaker_id: &str, name: &str) -> CommandResult<wire::Transcript> {
        let core = self.core();
        let dir = self.dir_of(&core, id)?;
        core.rename_speaker(&dir, speaker_id, name)?;
        self.edited(&core, id)
    }

    pub fn split_utterance(&self, id: &str, utterance_id: &str, at_char: usize) -> CommandResult<wire::Transcript> {
        let core = self.core();
        let dir = self.dir_of(&core, id)?;
        core.split_utterance(&dir, utterance_id, at_char)?;
        self.edited(&core, id)
    }

    pub fn set_reviewed(&self, id: &str, value: bool) -> CommandResult<wire::MeetingSummary> {
        let core = self.core();
        let dir = self.dir_of(&core, id)?;
        core.set_review(&dir, value)?;
        self.changed(id);
        self.summary_of(&core, id)
    }

    pub fn list_people(&self) -> Vec<wire::Person> {
        self.core().list_people().into_iter().map(|p| wire::Person { id: p.id, name: p.name }).collect()
    }

    pub fn get_terms(&self, project: Option<&str>) -> Vec<String> {
        self.core().get_terms(project)
    }

    pub fn set_terms(&self, project: Option<&str>, terms: &[String]) -> CommandResult<Vec<String>> {
        Ok(self.core().set_terms(project, terms)?)
    }

    pub fn export_text(&self, id: &str, format: &str) -> CommandResult<String> {
        let core = self.core();
        let dir = self.dir_of(&core, id)?;
        Ok(core.export(&dir, parse_format(format)?)?)
    }

    pub fn export_file_name(&self, id: &str, format: &str) -> CommandResult<String> {
        let core = self.core();
        let dir = self.dir_of(&core, id)?;
        let folder = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "회의록".into());
        Ok(format!("{folder}.{}", parse_format(format)?.extension()))
    }

    pub fn write_export(&self, id: &str, format: &str, path: &Path) -> CommandResult<()> {
        let text = self.export_text(id, format)?;
        std::fs::write(path, text)
            .map_err(|e| CommandError::new("io", format!("파일로 저장하지 못했습니다({}): {e}", path.display())))
    }

    pub fn meeting_folder(&self, id: &str) -> CommandResult<PathBuf> {
        let core = self.core();
        self.dir_of(&core, id)
    }

    pub fn delete_audio(&self, id: &str, _delete_voice_samples: bool) -> CommandResult<wire::MeetingSummary> {
        let core = self.core();
        let dir = self.dir_of(&core, id)?;
        core.delete_audio(&dir)?;
        self.changed(id);
        self.summary_of(&core, id)
    }

    pub fn delete_meeting(&self, id: &str) -> CommandResult<()> {
        let core = self.core();
        let dir = self.dir_of(&core, id)?;
        core.delete_meeting(&dir)?;
        emit(&*self.host, "meetings-changed", &serde_json::Value::Null);
        Ok(())
    }

    pub fn check_connectors(&self) -> Vec<wire::ConnectorStatus> {
        let core = self.core();
        core.check_configured().iter().map(|c| wire::connector_status(&core, c)).collect()
    }

    pub fn install_connector_items(&self, name: &str, keys: &[String]) -> CommandResult<()> {
        let core = self.core();
        let event = |key: &str, fraction: Option<f64>, message: &str, done: bool, error: Option<&str>| {
            self.host.emit(
                "connector-install",
                json!({ "name": name, "key": key, "fraction": fraction, "message": message, "done": done, "error": error }),
            );
        };
        let result = core.install_connector(name, keys, &|p| {
            for key in keys {
                event(key, p.fraction, p.message.as_deref().unwrap_or(""), false, None);
            }
        });
        let error = result.as_ref().err().map(ToString::to_string);
        for key in keys {
            event(key, if error.is_none() { Some(1.0) } else { None }, "", true, error.as_deref());
        }
        result.map_err(CommandError::from)
    }

    pub fn pending_jobs(&self) -> usize {
        self.queue.pending_count()
    }
}
