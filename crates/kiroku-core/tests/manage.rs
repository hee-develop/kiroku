mod common;

use std::path::{Path, PathBuf};

use chrono::TimeZone;
use common::*;
use kiroku_core::audio::audio_info;
use kiroku_core::export::ExportFormat;
use kiroku_core::manage::{CreateMeeting, ImportOptions};
use kiroku_core::model::Timestamp;
use kiroku_core::testing::write_wav;
use kiroku_core::{ErrorKind, Kiroku};
use serde_json::{json, Value};

fn ts(h: u32, m: u32) -> Timestamp {
    chrono::FixedOffset::east_opt(9 * 3600)
        .unwrap()
        .with_ymd_and_hms(2026, 12, 18, h, m, 5)
        .unwrap()
}

fn processed(env: &Env, k: &Kiroku) -> PathBuf {
    let wav = env.wav("in.wav", 48000, 1, 20.0);
    let dir = k
        .import_file(
            &wav,
            ImportOptions {
                project: Some("시험".into()),
                title: Some("주간 회의".into()),
                ..Default::default()
            },
        )
        .unwrap()
        .dir;
    process(k, &dir, None);
    dir
}

fn bytes(dir: &Path, name: &str) -> Vec<u8> {
    std::fs::read(dir.join(name)).unwrap_or_default()
}

#[test]
fn meeting_folder_names_collide_and_sanitize() {
    let env = Env::new();
    let k = env.open();
    let mk = |title: &str| {
        k.create_meeting(CreateMeeting {
            title: title.into(),
            started_at: Some(ts(14, 30)),
            sample_rate: 48000,
            channels: 1,
            ..Default::default()
        })
        .unwrap()
        .dir
    };
    let a = mk("주간 회의");
    let b = mk("주간 회의");
    let c = mk("주간 회의");
    let d = mk("a/b:c");
    let e = mk("");
    let name = |p: &Path| p.file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(name(&a), "2026-12-18 1430 주간 회의");
    assert_eq!(name(&b), "2026-12-18 1430 주간 회의 (2)");
    assert_eq!(name(&c), "2026-12-18 1430 주간 회의 (3)");
    assert_eq!(name(&d), "2026-12-18 1430 a-b-c");
    assert_eq!(name(&e), "2026-12-18 1430");
    assert_eq!(a.parent().unwrap().file_name().unwrap(), "미분류");
    let ids: std::collections::HashSet<_> = [&a, &b, &c]
        .iter()
        .map(|p| read(p, "meeting.json")["id"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(ids.len(), 3);
    assert!(k
        .create_meeting(CreateMeeting {
            project: Some("a/b".into()),
            sample_rate: 1,
            channels: 1,
            ..Default::default()
        })
        .is_err());
}

#[test]
fn create_meeting_matches_storage_spec() {
    let env = Env::new();
    let k = env.open();
    let n = k
        .create_meeting(CreateMeeting {
            project: Some("시험".into()),
            title: "녹음".into(),
            device: Some("내장 마이크".into()),
            sample_rate: 48000,
            channels: 1,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(n.recording_path, n.dir.join("audio/mic.recording.wav"));
    assert!(n.dir.join("audio").is_dir());
    let m = read(&n.dir, "meeting.json");
    assert_eq!(m["schema"], 1);
    assert_eq!(m["ended_at"], Value::Null);
    assert_eq!(m["duration_sec"], Value::Null);
    assert_eq!(m["audio"]["state"], "lossless");
    assert_eq!(m["tracks"][0]["device"], "내장 마이크");
    assert_eq!(m["language"], "ko");
    assert_eq!(m["processing"]["merge"]["state"], "pending");
    assert_eq!(
        k.list_meetings(&Default::default()).unwrap()[0].status,
        kiroku_core::index::MeetingStatus::Recording
    );
}

#[test]
fn finish_recording_converts_to_flac() {
    let env = Env::new();
    let k = env.open();
    let n = k
        .create_meeting(CreateMeeting {
            title: "녹음".into(),
            started_at: Some(ts(9, 0)),
            sample_rate: 44100,
            channels: 2,
            ..Default::default()
        })
        .unwrap();
    write_wav(&n.recording_path, 44100, 2, 16, 44100 * 3);
    let r = k.finish_recording(&n.dir, Some(ts(9, 5))).unwrap();
    assert!((r.duration_sec - 3.0).abs() < 1e-9);
    assert!(!n.recording_path.exists());
    let info = audio_info(&n.dir.join("audio/mic.flac")).unwrap();
    assert_eq!(
        (
            info.sample_rate,
            info.channels,
            info.bits_per_sample,
            info.frames
        ),
        (44100, 2, 16, 44100 * 3)
    );
    let m = read(&n.dir, "meeting.json");
    assert_eq!(m["duration_sec"], 3.0);
    assert!(m["ended_at"]
        .as_str()
        .unwrap()
        .starts_with("2026-12-18T09:05:05"));
    assert_eq!(m["tracks"][0]["sample_rate"], 44100);
    assert_eq!(m["tracks"][0]["channels"], 2);
    assert!(k.finish_recording(&n.dir, None).is_err());
}

#[test]
fn interrupted_recording_is_recovered_on_startup() {
    let env = Env::new();
    let k = env.open();
    let n = k
        .create_meeting(CreateMeeting {
            title: "끊김".into(),
            started_at: Some(ts(9, 0)),
            sample_rate: 16000,
            channels: 1,
            ..Default::default()
        })
        .unwrap();
    write_wav(&n.recording_path, 16000, 1, 16, 16000 * 4);
    let full = std::fs::read(&n.recording_path).unwrap();
    std::fs::write(&n.recording_path, &full[..full.len() - 1001]).unwrap();
    let mut head = std::fs::read(&n.recording_path).unwrap();
    head[40..44].copy_from_slice(&0u32.to_le_bytes());
    std::fs::write(&n.recording_path, head).unwrap();

    let stuck = k
        .create_meeting(CreateMeeting {
            title: "처리 중 끊김".into(),
            started_at: Some(ts(10, 0)),
            sample_rate: 16000,
            channels: 1,
            ..Default::default()
        })
        .unwrap();
    write_wav(&stuck.recording_path, 16000, 1, 16, 1600);
    k.finish_recording(&stuck.dir, None).unwrap();
    k.modify_meeting(&stuck.dir, |m| {
        m.processing.transcription.state = kiroku_core::model::StageState::Running
    })
    .unwrap();

    let report = k.recover_on_startup().unwrap();
    assert_eq!(report.recovered, vec![n.dir.clone()]);
    assert_eq!(report.reset_stages, vec![stuck.dir.clone()]);
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    let m = read(&n.dir, "meeting.json");
    let frames = (16000 * 4 * 2 - 1001) / 2;
    assert_eq!(
        audio_info(&n.dir.join("audio/mic.flac")).unwrap().frames,
        frames as u64
    );
    assert!((m["duration_sec"].as_f64().unwrap() - frames as f64 / 16000.0).abs() < 1e-9);
    assert!(m["ended_at"]
        .as_str()
        .unwrap()
        .starts_with("2026-12-18T09:00:0"));
    assert!(!n.recording_path.exists());
    assert_eq!(
        read(&stuck.dir, "meeting.json")["processing"]["transcription"]["state"],
        "pending"
    );
    assert!(k.recover_on_startup().unwrap().recovered.is_empty());
}

#[test]
fn import_wav_and_flac() {
    let env = Env::new();
    let k = env.open();
    let wav = env.wav("a.wav", 48000, 1, 3.0);
    let n = k
        .import_file(
            &wav,
            ImportOptions {
                started_at: Some(ts(14, 30)),
                language: Some("en".into()),
                ..Default::default()
            },
        )
        .unwrap();
    let m = read(&n.dir, "meeting.json");
    assert_eq!(m["title"], "a");
    assert_eq!(m["language"], "en");
    assert_eq!(m["duration_sec"], 3.0);
    assert_eq!(m["tracks"][0]["file"], "audio/mic.flac");
    assert_eq!(m["tracks"][0]["sample_rate"], 48000);
    assert_eq!(n.dir.parent().unwrap().file_name().unwrap(), "미분류");
    assert!(m["ended_at"]
        .as_str()
        .unwrap()
        .starts_with("2026-12-18T14:30:08"));

    let flac = n.dir.join("audio/mic.flac");
    let n2 = k
        .import_file(
            &flac,
            ImportOptions {
                title: Some("다시".into()),
                ..Default::default()
            },
        )
        .unwrap();
    let m2 = read(&n2.dir, "meeting.json");
    assert_eq!(m2["duration_sec"], 3.0);
    let started = chrono::DateTime::parse_from_rfc3339(m2["started_at"].as_str().unwrap()).unwrap();
    let ended = chrono::DateTime::parse_from_rfc3339(m2["ended_at"].as_str().unwrap()).unwrap();
    assert_eq!((ended - started).num_milliseconds(), 3000);
    let age = chrono::Local::now().fixed_offset() - ended;
    assert!(
        age.num_seconds().abs() < 120,
        "수정 시각에서 길이를 뺀 시작 시각"
    );

    let bad = env.tmp.path().join("x.txt");
    std::fs::write(&bad, "not audio").unwrap();
    assert_eq!(
        k.import_file(&bad, ImportOptions::default())
            .unwrap_err()
            .kind(),
        ErrorKind::Audio
    );
    assert_eq!(
        k.list_meetings(&Default::default()).unwrap().len(),
        2,
        "실패한 가져오기는 폴더를 남기지 않는다"
    );
}

#[test]
fn retitle_and_move_renames_folder() {
    let env = Env::new();
    let k = env.open();
    let dir = processed(&env, &k);
    let name = |p: &Path| p.file_name().unwrap().to_string_lossy().into_owned();
    let first = name(&dir);
    let moved = k
        .set_title_and_project(&dir, Some("분기 계획/1:2"), Some("기획"))
        .unwrap();
    assert!(!dir.exists());
    assert_eq!(moved.parent().unwrap().file_name().unwrap(), "기획");
    assert!(name(&moved).ends_with(" 분기 계획-1-2"));
    assert_ne!(name(&moved), first);
    assert_eq!(read(&moved, "meeting.json")["title"], "분기 계획/1:2");
    let list = k.list_meetings(&Default::default()).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(
        (
            list[0].path.clone(),
            list[0].project.as_str(),
            list[0].title.as_str()
        ),
        (moved.clone(), "기획", "분기 계획/1:2")
    );
    assert!(k
        .list_projects()
        .unwrap()
        .iter()
        .any(|p| p.name == "기획" && p.meetings == 1));

    let same = k.set_title_and_project(&moved, None, None).unwrap();
    assert_eq!(same, moved);
    assert!(k.set_title_and_project(&moved, None, Some("a/b")).is_err());
    assert!(moved.is_dir());
}

#[test]
fn delete_audio_trashes_files_and_keeps_analysis() {
    let env = Env::new();
    let k = env.open();
    let dir = processed(&env, &k);
    k.delete_audio(&dir).unwrap();
    assert!(!dir.join("audio/mic.flac").exists());
    assert!(env
        .paths
        .trash_dir
        .as_ref()
        .unwrap()
        .join("mic.flac")
        .is_file());
    assert!(dir.join("analysis/transcription.mic.json").is_file());
    assert!(dir.join("analysis/waveform.mic.json").is_file());
    let m = read(&dir, "meeting.json");
    assert_eq!(m["audio"]["state"], "deleted");
    assert_eq!(m["tracks"][0]["file"], Value::Null);
    assert!(m["audio"]["changed_at"].is_string());
    assert_eq!(
        k.delete_audio(&dir).unwrap_err().kind(),
        ErrorKind::InvalidState
    );
    k.edit_text(&dir, "u0001", "음원이 없어도 고칠 수 있다")
        .unwrap();
    k.split_utterance(&dir, "u0002", 4).unwrap();
    assert!(k.waveform(&dir).unwrap().is_some());
}

#[test]
fn delete_meeting_trashes_folder_and_index_row() {
    let env = Env::new();
    let k = env.open();
    let dir = processed(&env, &k);
    k.delete_meeting(&dir).unwrap();
    assert!(!dir.exists());
    assert!(env
        .paths
        .trash_dir
        .as_ref()
        .unwrap()
        .join(dir.file_name().unwrap())
        .join("meeting.json")
        .is_file());
    assert!(k.list_meetings(&Default::default()).unwrap().is_empty());
    assert_eq!(
        k.delete_meeting(&dir).unwrap_err().kind(),
        ErrorKind::NotFound
    );
}

fn corrections(dir: &Path) -> Vec<Value> {
    String::from_utf8(bytes(dir, "corrections.jsonl"))
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

#[test]
fn edit_operations_update_files_and_review() {
    let env = Env::new();
    let k = env.open();
    let dir = processed(&env, &k);
    assert!(!dir.join("corrections.jsonl").exists());
    assert_eq!(
        read(&dir, "meeting.json")["review"]["speakers_reviewed"],
        false
    );

    k.edit_text(&dir, "u0001", " 고친 문장 ").unwrap();
    let t = read(&dir, "transcript.json");
    assert_eq!(t["utterances"][0]["text"], "고친 문장");
    assert_ne!(t["utterances"][0]["raw_text"], "고친 문장");
    let c = corrections(&dir);
    assert_eq!(c.len(), 1);
    assert_eq!(
        (
            c[0]["kind"].as_str(),
            c[0]["utterance_id"].as_str(),
            c[0]["to"].as_str(),
            c[0]["by"].as_str()
        ),
        (Some("text"), Some("u0001"), Some("고친 문장"), Some("user"))
    );
    assert!(c[0]["at"].is_string() && c[0]["from"].is_string());
    assert_eq!(
        read(&dir, "meeting.json")["review"]["speakers_reviewed"],
        false,
        "문장 수정은 검토로 보지 않는다"
    );

    k.edit_speaker(&dir, "u0001", "s2").unwrap();
    let t = read(&dir, "transcript.json");
    assert_eq!(t["utterances"][0]["speaker"], "s2");
    assert_eq!(t["utterances"][0]["speaker_confidence"], Value::Null);
    let c = corrections(&dir);
    assert_eq!(
        (
            c[1]["kind"].as_str(),
            c[1]["from"].as_str(),
            c[1]["to"].as_str()
        ),
        (Some("speaker"), Some("s1"), Some("s2"))
    );
    assert!(c[1]["start"].is_f64() && c[1]["end"].is_f64());
    let m = read(&dir, "meeting.json");
    assert_eq!(m["review"]["speakers_reviewed"], true);
    assert_eq!(m["review"]["by"], "edit");
    assert!(m["review"]["at"].is_string());

    k.rename_speaker(&dir, "s3", "김민수").unwrap();
    let t = read(&dir, "transcript.json");
    let pid = t["speakers"][2]["person_id"].as_str().unwrap().to_string();
    assert_eq!(t["speakers"][2]["link"], "confirmed");
    assert_eq!(t["speakers"][2]["label"], "화자 3");
    let person: Value = serde_json::from_slice(
        &std::fs::read(
            env.data_root()
                .join(".kiroku/people")
                .join(format!("{pid}.json")),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(person["name"], "김민수");
    k.rename_speaker(&dir, "s1", "김민수").unwrap();
    assert_eq!(
        read(&dir, "transcript.json")["speakers"][0]["person_id"],
        pid.as_str(),
        "같은 이름이면 같은 사람"
    );
    assert_eq!(
        std::fs::read_dir(env.data_root().join(".kiroku/people"))
            .unwrap()
            .count(),
        1
    );
    let last = corrections(&dir).pop().unwrap();
    assert_eq!(
        (
            last["kind"].as_str(),
            last["speaker_id"].as_str(),
            last["from_person"].clone()
        ),
        (Some("speaker_link"), Some("s1"), Value::Null)
    );
    assert_eq!(last["to_person"], pid.as_str());
    k.rename_speaker(&dir, "s1", "  ").unwrap();
    let t = read(&dir, "transcript.json");
    assert_eq!(
        (
            t["speakers"][0]["link"].as_str(),
            t["speakers"][0]["person_id"].clone()
        ),
        (Some("unassigned"), Value::Null)
    );

    let s = k.create_speaker(&dir).unwrap();
    assert_eq!(s, "s4");
    assert_eq!(corrections(&dir).pop().unwrap()["kind"], "speaker_new");
    assert_eq!(
        read(&dir, "transcript.json")["speakers"][3]["label"],
        "화자 4"
    );

    let new_id = k.split_utterance(&dir, "u0002", 5).unwrap();
    assert_eq!(new_id, "u0005");
    let t = read(&dir, "transcript.json");
    let sp = corrections(&dir).pop().unwrap();
    assert_eq!(
        (
            sp["kind"].as_str(),
            sp["utterance_id"].as_str(),
            sp["at_char"].as_u64()
        ),
        (Some("split"), Some("u0002"), Some(5))
    );
    assert_eq!(sp["new_ids"], json!(["u0002", "u0005"]));
    let at = sp["at_sec"].as_f64().unwrap();
    let u: Vec<&Value> = t["utterances"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|u| u["id"] == "u0002" || u["id"] == "u0005")
        .collect();
    assert_eq!(u[0]["end"].as_f64().unwrap(), at);
    assert_eq!(u[1]["start"].as_f64().unwrap(), at);
    assert_eq!(u[0]["text"], "말1-0");
    assert_eq!(u[1]["text"], "말1-1 말1-2 말1-3 말1-4");
    assert_eq!(u[1]["start"], 7.1, "단어 시간으로 나눈다");
    assert_eq!(u[1]["raw_text"], "말1-1 말1-2 말1-3 말1-4");
}

#[test]
fn rejected_edits_change_nothing() {
    let env = Env::new();
    let k = env.open();
    let dir = processed(&env, &k);
    k.edit_text(&dir, "u0001", "고침").unwrap();
    let before = (
        bytes(&dir, "transcript.json"),
        bytes(&dir, "corrections.jsonl"),
        bytes(&dir, "meeting.json"),
    );
    for r in [
        k.edit_text(&dir, "u0001", "   "),
        k.edit_text(&dir, "u9999", "x"),
        k.edit_speaker(&dir, "u0001", "s99"),
        k.edit_speaker(&dir, "u9999", "s1"),
        k.rename_speaker(&dir, "s99", "누구"),
        k.split_utterance(&dir, "u0001", 0).map(|_| ()),
        k.split_utterance(&dir, "u0001", 500).map(|_| ()),
        k.split_utterance(&dir, "u9999", 2).map(|_| ()),
    ] {
        assert!(r.is_err());
    }
    let after = (
        bytes(&dir, "transcript.json"),
        bytes(&dir, "corrections.jsonl"),
        bytes(&dir, "meeting.json"),
    );
    assert_eq!(before, after);
    assert!(
        !env.data_root().join(".kiroku/people").exists()
            || std::fs::read_dir(env.data_root().join(".kiroku/people"))
                .unwrap()
                .count()
                == 0,
        "거부된 이름 바꾸기가 사람을 만들면 안 된다"
    );
}

#[test]
fn review_button_sets_and_clears() {
    let env = Env::new();
    let k = env.open();
    let dir = processed(&env, &k);
    k.set_review(&dir, true).unwrap();
    let m = read(&dir, "meeting.json");
    assert_eq!(
        (
            m["review"]["speakers_reviewed"].as_bool(),
            m["review"]["by"].as_str()
        ),
        (Some(true), Some("button"))
    );
    assert!(m["review"]["at"].is_string());
    assert!(k.list_meetings(&Default::default()).unwrap()[0].reviewed);
    let c = corrections(&dir);
    assert_eq!(
        (
            c[0]["kind"].as_str(),
            c[0]["value"].as_bool(),
            c[0]["by"].as_str()
        ),
        (Some("review"), Some(true), Some("button"))
    );
    k.set_review(&dir, false).unwrap();
    let m = read(&dir, "meeting.json");
    assert_eq!(
        (
            m["review"]["speakers_reviewed"].as_bool(),
            m["review"]["by"].clone(),
            m["review"]["at"].clone()
        ),
        (Some(false), Value::Null, Value::Null)
    );
    assert_eq!(corrections(&dir)[1]["value"], false);
}

#[test]
fn unknown_fields_survive_every_rewrite() {
    let env = Env::new();
    let k = env.open();
    let dir = processed(&env, &k);
    let patch = |name: &str, f: &dyn Fn(&mut Value)| {
        let mut v = read(&dir, name);
        f(&mut v);
        std::fs::write(dir.join(name), serde_json::to_vec_pretty(&v).unwrap()).unwrap();
    };
    patch("meeting.json", &|v| {
        v["future_top"] = json!({"a": [1, 2]});
        v["tracks"][0]["gain"] = json!(3);
        v["processing"]["merge"]["note"] = json!("n");
        v["review"]["x"] = json!(true);
    });
    patch("transcript.json", &|v| {
        v["future_top"] = json!(7);
        v["speakers"][0]["color"] = json!("red");
        v["utterances"][0]["flag"] = json!("f");
    });
    k.edit_text(&dir, "u0001", "수정").unwrap();
    k.edit_speaker(&dir, "u0001", "s2").unwrap();
    k.set_review(&dir, true).unwrap();
    process(&k, &dir, Some(kiroku_core::model::Stage::Merge));
    k.rename_speaker(&dir, "s1", "가나").unwrap();
    k.split_utterance(&dir, "u0003", 3).unwrap();
    let m = read(&dir, "meeting.json");
    assert_eq!(m["future_top"], json!({"a": [1, 2]}));
    assert_eq!(m["tracks"][0]["gain"], 3);
    assert_eq!(m["processing"]["merge"]["note"], "n");
    assert_eq!(m["review"]["x"], true);
    let t = read(&dir, "transcript.json");
    assert_eq!(t["future_top"], 7);
    assert_eq!(
        t["speakers"][0]["color"],
        Value::Null,
        "다시 결합하면 발화와 화자는 새로 만들어지고 최상위의 모르는 필드만 이어진다"
    );
    k.edit_text(&dir, "u0002", "또 수정").unwrap();
    patch("transcript.json", &|v| {
        v["utterances"][0]["flag"] = json!("f")
    });
    k.edit_text(&dir, "u0002", "다시 수정").unwrap();
    assert_eq!(read(&dir, "transcript.json")["utterances"][0]["flag"], "f");
}

#[test]
fn export_through_core() {
    let env = Env::new();
    let k = env.open();
    let dir = processed(&env, &k);
    k.rename_speaker(&dir, "s1", "김민수").unwrap();
    let md = k.export(&dir, ExportFormat::Markdown).unwrap();
    assert!(md.starts_with("# 주간 회의\n\n- 일시: "));
    assert!(md.contains("- 프로젝트: 시험\n- 참석자: 김민수, 화자 2, 화자 3\n\n## 회의록\n\n**김민수** `00:00:00`\n말0-0 말0-1"));
    let txt = k.export(&dir, ExportFormat::Text).unwrap();
    assert!(txt.contains("[00:00:06] 화자 2: 말1-0"));
    let m = k
        .create_meeting(CreateMeeting {
            sample_rate: 1,
            channels: 1,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        k.export(&m.dir, ExportFormat::Text).unwrap_err().kind(),
        ErrorKind::InvalidState
    );
}

#[test]
fn corrupt_meeting_is_unreadable_but_others_work() {
    let env = Env::new();
    let k = env.open();
    let dir = processed(&env, &k);
    let broken = env.data_root().join("시험/깨진 회의");
    std::fs::create_dir_all(&broken).unwrap();
    std::fs::write(broken.join("meeting.json"), "{ not json").unwrap();
    k.reindex().unwrap();
    let list = k.list_meetings(&Default::default()).unwrap();
    assert_eq!(list.len(), 2);
    let bad = list.iter().find(|m| m.path == broken).unwrap();
    assert_eq!(bad.status, kiroku_core::index::MeetingStatus::Unreadable);
    assert!(bad.error.is_some());
    assert_eq!(
        list.iter().find(|m| m.path == dir).unwrap().status,
        kiroku_core::index::MeetingStatus::Ready
    );
    assert_eq!(
        k.read_meeting(&broken).unwrap_err().kind(),
        ErrorKind::Format
    );
}
