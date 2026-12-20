#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, Instant};

use kiroku_app_lib::host::Host;
use kiroku_app_lib::input::{InputBackend, SamplesBackend};
use kiroku_app_lib::service::Service;
use kiroku_core::connector::RunOptions;
use kiroku_core::model::{ConnectorSetting, Settings};
use kiroku_core::paths::Paths;
use kiroku_core::testing::install_fake_connector;
use serde_json::{json, Value};

#[derive(Default)]
pub struct TestHost {
    pub events: Mutex<Vec<(String, Value)>>,
    pub shown: AtomicUsize,
    pub recording: Mutex<Vec<bool>>,
    pub roots: Mutex<Vec<(Option<PathBuf>, PathBuf)>>,
}

impl Host for TestHost {
    fn emit(&self, event: &str, payload: Value) {
        self.events.lock().unwrap().push((event.to_string(), payload));
    }
    fn show_main_window(&self) {
        self.shown.fetch_add(1, Ordering::SeqCst);
    }
    fn recording_changed(&self, recording: bool) {
        self.recording.lock().unwrap().push(recording);
    }
    fn storage_root_changed(&self, old: Option<&Path>, new: &Path) {
        self.roots.lock().unwrap().push((old.map(Path::to_path_buf), new.to_path_buf()));
    }
}

impl TestHost {
    pub fn named(&self, name: &str) -> Vec<Value> {
        self.events.lock().unwrap().iter().filter(|(n, _)| n == name).map(|(_, p)| p.clone()).collect()
    }

    /// 이름이 같은 이벤트가 `count`개 이상 쌓이기를 기다린다.
    pub fn wait_for(&self, name: &str, count: usize) -> Vec<Value> {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let found = self.named(name);
            if found.len() >= count {
                return found;
            }
            assert!(Instant::now() < deadline, "이벤트를 기다리다 시간이 지났다: {name}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    pub fn clear(&self) {
        self.events.lock().unwrap().clear();
    }
}

/// 합성 입력 시험은 가짜 커넥터를 이 크레이트의 target 폴더에 빌드해 쓴다.
fn point_fake_connector_build_here() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let exe = std::env::current_exe().unwrap();
        let profile_dir =
            exe.ancestors().find(|p| p.file_name().is_some_and(|n| n == "debug" || n == "release")).unwrap();
        std::env::set_var("CARGO_TARGET_DIR", profile_dir.parent().unwrap());
    });
}

pub fn fast_options() -> RunOptions {
    RunOptions {
        hello_timeout: Duration::from_secs(5),
        job_timeout_min: Duration::from_secs(30),
        job_timeout_factor: 0.0,
        check_timeout: Duration::from_secs(10),
        install_idle_timeout: Duration::from_secs(10),
        shutdown_grace: Duration::from_secs(2),
    }
}

pub struct Env {
    pub tmp: tempfile::TempDir,
    pub paths: Paths,
    pub settings: Settings,
    pub host: Arc<TestHost>,
    pub service: Arc<Service>,
}

impl Env {
    /// 가짜 커넥터 둘(`fake-tr`, `fake-di`)과 3초짜리 합성 입력(16kHz 모노)으로 서비스를 연다.
    pub fn new() -> Env {
        Env::build(SamplesBackend::sine(16000, 1, 3.0), |_, _| {})
    }

    pub fn with_input(input: SamplesBackend) -> Env {
        Env::build(input, |_, _| {})
    }

    /// `prepare`는 서비스를 열기 전에 설정과 커넥터 폴더를 손볼 기회다.
    pub fn build(input: SamplesBackend, prepare: impl FnOnce(&mut Settings, &Paths)) -> Env {
        point_fake_connector_build_here();
        let tmp = tempfile::tempdir().unwrap();
        let paths = Paths::under(tmp.path());
        install_fake_connector(&paths.connectors_dir, "fake-tr", &["transcription"], 16000, 1);
        install_fake_connector(&paths.connectors_dir, "fake-di", &["diarization", "speaker_embedding"], 16000, 1);
        let mut settings = Settings::with_data_root(tmp.path().join("data"));
        let set = |n: &str| Some(ConnectorSetting { name: n.into(), config: json!({}) });
        settings.connectors.transcription = set("fake-tr");
        settings.connectors.diarization = set("fake-di");
        settings.connectors.speaker_embedding = set("fake-di");
        settings.language = "ko".into();
        prepare(&mut settings, &paths);
        settings.save(&paths).unwrap();
        let host = Arc::new(TestHost::default());
        let backend: Arc<dyn InputBackend> = Arc::new(input);
        let service = Service::new(paths.clone(), fast_options(), host.clone(), backend).unwrap();
        Env { tmp, paths, settings, host, service }
    }

    pub fn fake_json(&self, connector: &str, v: Value) {
        std::fs::write(self.paths.connectors_dir.join(connector).join("fake.json"), serde_json::to_vec(&v).unwrap())
            .unwrap();
    }

    pub fn data_root(&self) -> PathBuf {
        self.tmp.path().join("data")
    }

    /// 녹음 시작 → 종료. 회의 id를 돌려준다. 처리는 이미 대기열에 들어가 있다.
    pub fn record(&self) -> String {
        self.service.start_recording().unwrap();
        self.service.stop_recording().unwrap().id
    }

    /// 처리 대기열이 빌 때까지 기다린다.
    pub fn wait_idle(&self) {
        let deadline = Instant::now() + Duration::from_secs(90);
        while self.service.pending_jobs() > 0 {
            assert!(Instant::now() < deadline, "처리가 끝나기를 기다리다 시간이 지났다");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    pub fn record_and_process(&self) -> String {
        let id = self.record();
        self.wait_idle();
        id
    }
}

pub fn keys(v: &Value) -> Vec<String> {
    let mut k: Vec<String> = v.as_object().unwrap().keys().cloned().collect();
    k.sort();
    k
}

pub fn j<T: serde::Serialize>(v: &T) -> Value {
    serde_json::to_value(v).unwrap()
}
