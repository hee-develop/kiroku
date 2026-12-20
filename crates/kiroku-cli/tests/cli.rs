use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use kiroku_core::audio::flac_from_audio;
use kiroku_core::model::{ConnectorSetting, Settings};
use kiroku_core::paths::Paths;
use kiroku_core::testing::{install_fake_connector, write_wav};
use serde_json::{json, Value};

struct Env {
    tmp: tempfile::TempDir,
    paths: Paths,
    data: PathBuf,
}

impl Env {
    fn new() -> Env {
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
        let data = tmp.path().join("data");
        let mut s = Settings::with_data_root(data.clone());
        let set = |n: &str| {
            Some(ConnectorSetting {
                name: n.into(),
                config: json!({}),
            })
        };
        s.connectors.transcription = set("fake-tr");
        s.connectors.diarization = set("fake-di");
        s.connectors.speaker_embedding = set("fake-di");
        s.language = "ko".into();
        s.save(&paths).unwrap();
        Env { tmp, paths, data }
    }

    fn cmd(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_kiroku"))
            .args(args)
            .env("HOME", self.tmp.path())
            .env("KIROKU_APP_DIR", &self.paths.app_dir)
            .env("KIROKU_CACHE_DIR", &self.paths.cache_dir)
            .env("KIROKU_CONNECTORS_DIR", &self.paths.connectors_dir)
            .env("KIROKU_TRASH_DIR", self.paths.trash_dir.as_ref().unwrap())
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        let o = self.cmd(args);
        assert!(
            o.status.success(),
            "{args:?}\n{}\n{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8(o.stdout).unwrap()
    }

    fn fail(&self, args: &[&str]) -> String {
        let o = self.cmd(args);
        assert!(!o.status.success(), "{args:?} 는 실패해야 한다");
        String::from_utf8(o.stderr).unwrap()
    }

    fn flac_48k(&self, secs: u64) -> PathBuf {
        let wav = self.tmp.path().join("src.wav");
        write_wav(&wav, 48000, 1, 16, 48000 * secs);
        let flac = self.tmp.path().join("src.flac");
        flac_from_audio(&wav, &flac).unwrap();
        flac
    }
}

fn read(dir: &Path, name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(dir.join(name)).unwrap()).unwrap()
}

fn corrections(dir: &Path) -> Vec<Value> {
    std::fs::read_to_string(dir.join("corrections.jsonl"))
        .unwrap_or_default()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

#[test]
fn end_to_end_with_fake_connectors() {
    let env = Env::new();
    let check = env.ok(&["connectors", "check"]);
    assert_eq!(check.matches("준비됨").count(), 3, "{check}");

    let flac = env.flac_48k(30);
    let out = env.ok(&[
        "import",
        flac.to_str().unwrap(),
        "--project",
        "시험",
        "--title",
        "주간 회의",
    ]);
    let dir = PathBuf::from(out.lines().next().unwrap());
    assert!(dir.starts_with(env.data.join("시험")), "{out}");
    assert!(out.contains("결합: 완료"));

    for f in [
        "meeting.json",
        "transcript.json",
        "audio/mic.flac",
        "analysis/transcription.mic.json",
        "analysis/diarization.mic.json",
        "analysis/embeddings.mic.json",
        "analysis/waveform.mic.json",
    ] {
        assert!(dir.join(f).is_file(), "{f}");
    }
    let m = read(&dir, "meeting.json");
    assert_eq!(m["tracks"][0]["sample_rate"], 48000);
    assert_eq!(m["duration_sec"], 30.0);
    for s in ["transcription", "diarization", "embedding", "merge"] {
        assert_eq!(m["processing"][s]["state"], "done", "{s}");
    }
    assert_eq!(
        read(&dir, "analysis/waveform.mic.json")["peaks"]
            .as_array()
            .unwrap()
            .len(),
        1500
    );
    assert!(!dir.join("corrections.jsonl").exists());
    let t = read(&dir, "transcript.json");
    assert_eq!(t["utterances"].as_array().unwrap().len(), 5);
    assert_eq!(t["utterances"][0]["id"], "u0001");

    let list = env.ok(&["list"]);
    assert!(
        list.contains("주간 회의") && list.contains("발화 5") && list.contains("완료"),
        "{list}"
    );
    let json: Value =
        serde_json::from_str(&env.ok(&["--json", "list", "--project", "시험"])).unwrap();
    assert_eq!(json.as_array().unwrap().len(), 1);
    assert_eq!(json[0]["status"], "ready");
    assert_eq!(json[0]["display_title"], "주간 회의");
    assert!(env
        .ok(&["list", "--project", "없음"])
        .contains("회의가 없습니다"));
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    assert!(env
        .ok(&["list", "--from", &today, "--to", &today])
        .contains("주간 회의"));
    assert!(env
        .ok(&["list", "--to", "2000-01-01"])
        .contains("회의가 없습니다"));
    env.fail(&["list", "--from", "어제"]);

    let show = env.ok(&["show", dir.to_str().unwrap()]);
    assert!(
        show.contains("제목: 주간 회의")
            && show.contains("전사: 완료")
            && show.contains("u0001 s1 (화자 1): 말0-0"),
        "{show}"
    );
    let sj: Value =
        serde_json::from_str(&env.ok(&["--json", "show", dir.to_str().unwrap()])).unwrap();
    assert_eq!(
        sj["view"]["transcript"]["utterances"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
    let id = m["id"].as_str().unwrap();
    assert!(
        env.ok(&["show", id]).contains("제목: 주간 회의"),
        "id로도 찾는다"
    );

    let md = env.ok(&["export", dir.to_str().unwrap(), "--format", "md"]);
    assert!(
        md.starts_with("# 주간 회의\n\n- 일시: ")
            && md.contains("## 회의록\n\n**화자 1** `00:00:00`\n말0-0 말0-1 말0-2 말0-3 말0-4\n"),
        "{md}"
    );
    let txt = env.ok(&["export", dir.to_str().unwrap(), "--format", "txt"]);
    assert!(txt.starts_with("주간 회의\n") && txt.contains("[00:00:06] 화자 2: 말1-0"));
    env.fail(&["export", dir.to_str().unwrap(), "--format", "pdf"]);

    let d = dir.to_str().unwrap();
    env.ok(&["edit", "text", d, "u0001", "고친 문장"]);
    assert_eq!(
        read(&dir, "transcript.json")["utterances"][0]["text"],
        "고친 문장"
    );
    assert_eq!(
        read(&dir, "meeting.json")["review"]["speakers_reviewed"],
        false
    );
    env.ok(&["edit", "speaker", d, "u0001", "s2"]);
    assert_eq!(
        read(&dir, "transcript.json")["utterances"][0]["speaker"],
        "s2"
    );
    assert_eq!(read(&dir, "meeting.json")["review"]["by"], "edit");
    env.ok(&["edit", "rename-speaker", d, "s1", "김민수"]);
    assert!(env
        .ok(&["export", d, "--format", "txt"])
        .contains("김민수: 말3-0"));
    assert!(env.ok(&["list"]).contains("완료"));
    let split = env.ok(&["edit", "split", d, "u0002", "5"]);
    assert!(split.contains("새 발화: u0006"), "{split}");
    env.ok(&["edit", "review", d]);
    let m = read(&dir, "meeting.json");
    assert_eq!(
        (
            m["review"]["speakers_reviewed"].as_bool(),
            m["review"]["by"].as_str()
        ),
        (Some(true), Some("button"))
    );
    env.ok(&["edit", "review", d, "--unset"]);
    assert_eq!(
        read(&dir, "meeting.json")["review"]["speakers_reviewed"],
        false
    );
    let kinds: Vec<String> = corrections(&dir)
        .iter()
        .map(|c| c["kind"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        kinds,
        [
            "text",
            "speaker",
            "speaker_link",
            "split",
            "review",
            "review"
        ]
    );
    assert_eq!(corrections(&dir)[4]["value"], true);
    assert_eq!(corrections(&dir)[5]["value"], false);

    let before = std::fs::read(dir.join("transcript.json")).unwrap();
    let err = env.fail(&["edit", "text", d, "u9999", "x"]);
    assert!(err.contains("오류") && err.contains("u9999"), "{err}");
    env.fail(&["edit", "split", d, "u0001", "0"]);
    env.fail(&["edit", "speaker", d, "u0001", "s99"]);
    assert_eq!(before, std::fs::read(dir.join("transcript.json")).unwrap());
    assert_eq!(corrections(&dir).len(), 6);

    let again = env.ok(&["process", d, "--from", "merge"]);
    assert!(
        again.contains("다시 적용하지 못한 수정: 문장 0건, 화자 0건"),
        "{again}"
    );
    assert!(dir.join("analysis/prev").is_dir());
    assert_eq!(
        read(&dir, "transcript.json")["utterances"][0]["text"],
        "고친 문장"
    );

    env.ok(&["delete-audio", d]);
    assert!(!dir.join("audio/mic.flac").exists());
    assert!(env
        .paths
        .trash_dir
        .as_ref()
        .unwrap()
        .join("mic.flac")
        .is_file());
    assert_eq!(read(&dir, "meeting.json")["audio"]["state"], "deleted");
    assert!(dir.join("analysis/transcription.mic.json").is_file());
    env.fail(&["delete-audio", d]);
    env.fail(&["process", d, "--from", "transcription"]);
    assert!(env.ok(&["show", d]).contains("음원: deleted"));

    let r = env.ok(&["reindex"]);
    assert!(r.contains("회의 1개"), "{r}");
    env.ok(&["delete", d]);
    assert!(!dir.exists());
    assert!(env
        .paths
        .trash_dir
        .as_ref()
        .unwrap()
        .join(dir.file_name().unwrap())
        .join("meeting.json")
        .is_file());
    assert!(env.ok(&["list"]).contains("회의가 없습니다"));
    env.fail(&["show", d]);
}

#[test]
fn import_without_processing_and_bad_input() {
    let env = Env::new();
    let flac = env.flac_48k(5);
    let out = env.ok(&["import", flac.to_str().unwrap(), "--no-process"]);
    let dir = PathBuf::from(out.trim());
    assert_eq!(dir.parent().unwrap().file_name().unwrap(), "미분류");
    assert_eq!(
        read(&dir, "meeting.json")["processing"]["transcription"]["state"],
        "pending"
    );
    assert!(!dir.join("transcript.json").exists());
    assert!(env.ok(&["list"]).contains("처리 중"));
    let out = env.ok(&["process", dir.to_str().unwrap()]);
    assert!(out.contains("전사: 완료"));
    let json: Value = serde_json::from_str(&env.ok(&[
        "--json",
        "process",
        dir.to_str().unwrap(),
        "--from",
        "merge",
    ]))
    .unwrap();
    assert_eq!(json["stages"]["merge"]["state"], "done");

    let bad = env.tmp.path().join("x.txt");
    std::fs::write(&bad, "x").unwrap();
    assert!(env
        .fail(&["import", bad.to_str().unwrap()])
        .contains("오류"));
    env.fail(&["process", dir.to_str().unwrap(), "--from", "없는단계"]);
    env.fail(&["import", "/없는/파일.wav"]);
}

#[test]
fn failed_stage_gives_nonzero_exit_but_prints_the_folder() {
    let env = Env::new();
    std::fs::write(
        env.paths.connectors_dir.join("fake-tr/fake.json"),
        br#"{"fail_times": 9}"#,
    )
    .unwrap();
    let flac = env.flac_48k(10);
    let o = env.cmd(&["import", flac.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(2));
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(
        out.contains("전사: 실패") && out.contains("결합: 대기"),
        "{out}"
    );
    assert!(PathBuf::from(out.lines().next().unwrap())
        .join("meeting.json")
        .is_file());
}

#[test]
fn connectors_check_reports_not_ready_and_install_fixes_it() {
    let env = Env::new();
    let mut s = Settings::load(&env.paths).unwrap();
    s.connectors.transcription = Some(ConnectorSetting {
        name: "fake-tr".into(),
        config: json!({"ready_after_install": true}),
    });
    s.save(&env.paths).unwrap();
    let o = env.cmd(&["connectors", "check"]);
    assert_eq!(o.status.code(), Some(1));
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(
        out.contains("준비 안 됨") && out.contains("설치 가능"),
        "{out}"
    );
    let out = env.ok(&["connectors", "install", "fake-tr"]);
    assert!(out.contains("설치했습니다: model"), "{out}");
    assert!(env.ok(&["connectors", "check"]).contains("준비됨"));
    assert!(env
        .ok(&["connectors", "install", "fake-tr"])
        .contains("설치할 항목이 없습니다"));
    env.fail(&["connectors", "install", "없는커넥터", "--key", "x"]);
}
