//! 화면 없이 서비스 계층을 돌려 본다. WAV 파일을 녹음 소스로 넣어 녹음, 종료, 처리까지 하고 회의록을 출력한다.
//!
//! 사용: `KIROKU_APP_DIR=... KIROKU_CONNECTORS_DIR=... cargo run --example record_wav -- <입력.wav> <저장 위치>`
//! 설정 파일(`settings.json`)의 저장 위치는 실행 인자의 폴더로 바꿔 메모리에서만 쓴다.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use kiroku_app_lib::host::Host;
use kiroku_app_lib::input::{Pace, SamplesBackend};
use kiroku_app_lib::service::Service;
use kiroku_core::connector::RunOptions;
use kiroku_core::paths::Paths;
use serde_json::Value;

struct PrintHost;

impl Host for PrintHost {
    fn emit(&self, event: &str, payload: Value) {
        if event != "recording-level" {
            eprintln!("[이벤트] {event} {payload}");
        }
    }
    fn show_main_window(&self) {
        eprintln!("[창] 메인 창 열기");
    }
    fn recording_changed(&self, recording: bool) {
        eprintln!("[메뉴바] 녹음 중={recording}");
    }
    fn storage_root_changed(&self, _: Option<&Path>, _: &Path) {}
}

fn main() {
    let mut args = std::env::args().skip(1);
    let wav = PathBuf::from(args.next().expect("입력 WAV 경로"));
    let root = PathBuf::from(args.next().expect("저장 위치"));
    let paths = Paths::from_env();
    let mut settings = kiroku_core::model::Settings::load(&paths).expect("설정을 읽지 못했습니다");
    settings.data_root = root;
    let patched = paths.app_dir.join("settings.json");
    assert!(
        std::env::var_os("KIROKU_APP_DIR").is_some(),
        "KIROKU_APP_DIR 없이 실행하면 사용자의 실제 설정을 건드립니다: {}",
        patched.display()
    );
    settings.save(&paths).expect("설정을 저장하지 못했습니다");
    let backend = SamplesBackend::from_wav(&wav, Pace::Instant).expect("WAV를 읽지 못했습니다");
    let service = Service::new(paths, RunOptions::default(), Arc::new(PrintHost), Arc::new(backend))
        .expect("서비스를 열지 못했습니다");
    let report = service.startup();
    eprintln!("시작: {report:?}");
    let state = service.start_recording().expect("녹음을 시작하지 못했습니다");
    eprintln!("녹음 시작: {}", state.meeting_id);
    let summary = service.stop_recording().expect("녹음을 종료하지 못했습니다");
    eprintln!("녹음 끝: 길이 {:?}초", summary.duration_sec);
    let began = Instant::now();
    while service.pending_jobs() > 0 {
        std::thread::sleep(Duration::from_millis(500));
    }
    eprintln!("처리 시간: {:.1}초", began.elapsed().as_secs_f64());
    let detail = service.get_meeting(&summary.id).expect("회의를 읽지 못했습니다");
    let json = serde_json::to_value(&detail).unwrap();
    println!("status={} provisional={}", json["summary"]["status"], json["provisional"]);
    println!("steps={}", json["summary"]["steps"]);
    let utterances = json["transcript"]["utterances"].as_array().cloned().unwrap_or_default();
    println!("발화 {}개, 화자 {}명", utterances.len(), json["transcript"]["speakers"].as_array().map_or(0, Vec::len));
    for u in utterances.iter().take(30) {
        println!(
            "[{:>6.1}-{:>6.1}] {}: {}",
            u["start"].as_f64().unwrap(),
            u["end"].as_f64().unwrap(),
            u["speaker"],
            u["text"]
        );
    }
    service.shutdown();
}
