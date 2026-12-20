#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use kiroku_core::connector::RunOptions;
use kiroku_core::model::{ConnectorSetting, Settings};
use kiroku_core::paths::Paths;
use kiroku_core::pipeline::{ProcessOptions, ProcessReport, ProgressEvent};
use kiroku_core::testing::{install_fake_connector, write_wav};
use kiroku_core::Kiroku;
use serde_json::{json, Value};

pub struct Env {
    pub tmp: tempfile::TempDir,
    pub paths: Paths,
    pub settings: Settings,
    pub opts: RunOptions,
}

impl Env {
    /// 가짜 커넥터 둘(`fake-tr`: 전사, `fake-di`: 화자분리와 화자 임베딩)을 설치하고 설정에 넣는다.
    pub fn new() -> Env {
        let tmp = tempfile::tempdir().unwrap();
        let paths = Paths::under(tmp.path());
        install_fake_connector(
            &paths.connectors_dir,
            "fake-tr",
            &["transcription"],
            16000,
            1,
        );
        install_fake_connector(
            &paths.connectors_dir,
            "fake-di",
            &["diarization", "speaker_embedding"],
            16000,
            1,
        );
        let mut settings = Settings::with_data_root(tmp.path().join("data"));
        let set = |n: &str| {
            Some(ConnectorSetting {
                name: n.into(),
                config: json!({}),
            })
        };
        settings.connectors.transcription = set("fake-tr");
        settings.connectors.diarization = set("fake-di");
        settings.connectors.speaker_embedding = set("fake-di");
        settings.language = "ko".into();
        let opts = RunOptions {
            hello_timeout: Duration::from_secs(5),
            job_timeout_min: Duration::from_secs(30),
            job_timeout_factor: 0.0,
            check_timeout: Duration::from_secs(10),
            install_idle_timeout: Duration::from_secs(10),
            shutdown_grace: Duration::from_secs(2),
        };
        Env {
            tmp,
            paths,
            settings,
            opts,
        }
    }

    pub fn open(&self) -> Kiroku {
        Kiroku::open_with(self.paths.clone(), self.settings.clone(), self.opts.clone()).unwrap()
    }

    pub fn data_root(&self) -> &Path {
        &self.settings.data_root
    }

    pub fn fake_json(&self, connector: &str, v: Value) {
        std::fs::write(
            self.paths.connectors_dir.join(connector).join("fake.json"),
            serde_json::to_vec(&v).unwrap(),
        )
        .unwrap();
    }

    pub fn requests(&self, connector: &str) -> Vec<Value> {
        std::fs::read_to_string(
            self.paths
                .connector_data_dir(connector)
                .join("requests.jsonl"),
        )
        .unwrap_or_default()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
    }

    pub fn wav(&self, name: &str, rate: u32, channels: u16, secs: f64) -> PathBuf {
        let p = self.tmp.path().join(name);
        write_wav(&p, rate, channels, 16, (f64::from(rate) * secs) as u64);
        p
    }
}

pub fn process(
    k: &Kiroku,
    dir: &Path,
    from: Option<kiroku_core::model::Stage>,
) -> (ProcessReport, Vec<ProgressEvent>) {
    let events = std::sync::Mutex::new(Vec::new());
    let report = k
        .process(dir, ProcessOptions { from }, &|e| {
            events.lock().unwrap().push(e)
        })
        .unwrap();
    (report, events.into_inner().unwrap())
}

pub fn read(dir: &Path, name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(dir.join(name)).unwrap()).unwrap()
}
