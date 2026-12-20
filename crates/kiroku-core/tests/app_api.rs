mod common;

use std::path::PathBuf;

use common::*;
use kiroku_core::index::{ListFilter, MeetingStatus};
use kiroku_core::manage::{CreateMeeting, ImportOptions};
use kiroku_core::model::{Settings, Stage, StageState};
use kiroku_core::{ErrorKind, Kiroku};
use serde_json::{json, Value};

fn processed(env: &Env, k: &Kiroku, title: &str) -> PathBuf {
    let wav = env.wav("in.wav", 48000, 1, 20.0);
    let dir = k
        .import_file(
            &wav,
            ImportOptions {
                project: Some("시험".into()),
                title: Some(title.into()),
                ..Default::default()
            },
        )
        .unwrap()
        .dir;
    process(k, &dir, None);
    dir
}

#[test]
fn kiroku_handle_can_be_shared_across_threads() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Kiroku>();
    let env = Env::new();
    let k = std::sync::Arc::new(env.open());
    let dir = {
        let wav = env.wav("in.wav", 48000, 1, 20.0);
        k.import_file(&wav, ImportOptions::default()).unwrap().dir
    };
    let k2 = k.clone();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen2 = seen.clone();
    std::thread::spawn(move || {
        k2.process(&dir, Default::default(), &move |e| {
            seen2
                .lock()
                .unwrap()
                .push((e.meeting_id, e.stage, e.state, e.fraction))
        })
        .unwrap();
    })
    .join()
    .unwrap();
    let seen = seen.lock().unwrap();
    assert!(seen.iter().all(|e| e.0.len() == 26));
    assert!(seen
        .iter()
        .any(|e| e.1 == Stage::Merge && e.2 == StageState::Done));
}

#[test]
fn settings_carry_input_device_and_unknown_fields() {
    let env = Env::new();
    let mut s = Settings::load(&env.paths).unwrap();
    assert_eq!(s.input_device, None);
    s.input_device = Some("내장 마이크".into());
    s.save(&env.paths).unwrap();
    let mut v: Value =
        serde_json::from_slice(&std::fs::read(env.paths.settings_file()).unwrap()).unwrap();
    assert_eq!(v["input_device"], "내장 마이크");
    v["future"] = json!(1);
    std::fs::write(env.paths.settings_file(), serde_json::to_vec(&v).unwrap()).unwrap();
    let s = Settings::load(&env.paths).unwrap();
    assert_eq!(s.input_device.as_deref(), Some("내장 마이크"));
    s.save(&env.paths).unwrap();
    let v: Value =
        serde_json::from_slice(&std::fs::read(env.paths.settings_file()).unwrap()).unwrap();
    assert_eq!(v["future"], 1);
    std::fs::write(
        env.paths.settings_file(),
        br#"{"schema":1,"data_root":"/x"}"#,
    )
    .unwrap();
    let loaded = Settings::load(&env.paths).unwrap();
    assert_eq!(
        (loaded.input_device, loaded.transcription_terms),
        (None, false)
    );
}

#[test]
fn launch_and_onboarding_flags_default_to_false_and_round_trip() {
    let env = Env::new();
    // 두 필드가 없는 옛 파일도 읽힌다
    std::fs::write(
        env.paths.settings_file(),
        br#"{"schema":1,"data_root":"/x","future":{"a":1}}"#,
    )
    .unwrap();
    let mut s = Settings::load(&env.paths).unwrap();
    assert_eq!((s.record_on_launch, s.onboarding_done), (false, false));
    s.record_on_launch = true;
    s.onboarding_done = true;
    s.save(&env.paths).unwrap();
    let v: Value =
        serde_json::from_slice(&std::fs::read(env.paths.settings_file()).unwrap()).unwrap();
    assert_eq!(
        (&v["record_on_launch"], &v["onboarding_done"]),
        (&json!(true), &json!(true))
    );
    assert_eq!(v["future"]["a"], 1);
    let s = Settings::load(&env.paths).unwrap();
    assert_eq!((s.record_on_launch, s.onboarding_done), (true, true));
}

#[test]
fn local_date_filter_is_inclusive_on_both_ends() {
    use chrono::TimeZone;
    let env = Env::new();
    let k = env.open();
    let local = |d: u32, h: u32, m: u32| {
        chrono::Local
            .with_ymd_and_hms(2026, 12, d, h, m, 0)
            .unwrap()
            .fixed_offset()
    };
    for (d, h, m) in [
        (17, 23, 59),
        (18, 0, 0),
        (18, 12, 0),
        (19, 23, 59),
        (20, 0, 0),
    ] {
        let n = k
            .create_meeting(CreateMeeting {
                title: format!("{d}일 {h}시"),
                started_at: Some(local(d, h, m)),
                sample_rate: 1,
                channels: 1,
                ..Default::default()
            })
            .unwrap();
        assert!(n.dir.is_dir());
    }
    let titles = |from: Option<&str>, to: Option<&str>| -> Vec<String> {
        k.list_meetings_by_local_dates(None, from, to)
            .unwrap()
            .into_iter()
            .map(|s| s.title)
            .collect()
    };
    assert_eq!(
        titles(Some("2026-12-18"), Some("2026-12-19")),
        vec!["19일 23시", "18일 12시", "18일 0시"]
    );
    assert_eq!(titles(Some("2026-12-20"), None), vec!["20일 0시"]);
    assert_eq!(titles(None, Some("2026-12-17")), vec!["17일 23시"]);
    assert_eq!(titles(None, None).len(), 5);
    assert_eq!(
        k.list_meetings_by_local_dates(None, Some("12/18"), None)
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidInput
    );
    assert_eq!(
        k.list_meetings(&ListFilter::from_local_dates(Some("없는 프로젝트"), None, None).unwrap())
            .unwrap()
            .len(),
        0
    );
}

#[test]
fn unreadable_meetings_get_stable_id_started_at_and_title() {
    let env = Env::new();
    let k = env.open();
    let proj = env.data_root().join("시험");
    let named = proj.join("2026-12-18 1430 깨진 회의");
    let odd = proj.join("이름이 이상한 폴더");
    for d in [&named, &odd] {
        std::fs::create_dir_all(d).unwrap();
        std::fs::write(d.join("meeting.json"), "{ nope").unwrap();
    }
    k.reindex().unwrap();
    let find = |k: &Kiroku, path: &PathBuf| {
        k.list_meetings(&Default::default())
            .unwrap()
            .into_iter()
            .find(|s| &s.path == path)
            .unwrap()
    };
    let a = find(&k, &named);
    assert_eq!(a.status, MeetingStatus::Unreadable);
    assert_eq!(a.display_title, "2026-12-18 1430 깨진 회의");
    assert_eq!(a.title, a.display_title);
    assert_eq!(
        a.started_at.unwrap().format("%Y-%m-%d %H:%M").to_string(),
        "2026-12-18 14:30"
    );
    assert!(a.error.is_some());
    let b = find(&k, &odd);
    let age = chrono::Local::now().fixed_offset() - b.started_at.unwrap();
    assert!(age.num_seconds().abs() < 120, "폴더 수정 시각");
    assert_ne!(a.id, b.id);

    k.reindex().unwrap();
    let k2 = env.open();
    assert_eq!(find(&k2, &named).id, a.id, "다시 만들어도 같은 id");
    assert_eq!(
        k2.meeting_dir_by_id(a.id.as_deref().unwrap()).unwrap(),
        named
    );
}

#[test]
fn summary_has_display_title_speaker_names_and_stage_errors() {
    let env = Env::new();
    env.fake_json(
        "fake-di",
        json!({"fail_times": 9, "fail_code": "runtime_failed"}),
    );
    let k = env.open();
    let dir = processed(&env, &k, "");
    let s = k.list_meetings(&Default::default()).unwrap().remove(0);
    assert_eq!(s.title, "");
    assert_eq!(s.display_title, dir.file_name().unwrap().to_string_lossy());
    assert_eq!(s.status, MeetingStatus::Ready);
    assert_eq!(
        s.stages.as_ref().unwrap()[&Stage::Diarization],
        StageState::Failed
    );
    assert!(s.stage_errors[&Stage::Diarization].contains("시험용 실패"));
    assert!(s.error.as_deref().unwrap().contains("시험용 실패"));
    assert_eq!(s.speakers, vec!["화자 1"], "화자분리만 실패하면 화자 한 명");

    env.fake_json("fake-di", json!({}));
    let dir2 = processed(&env, &k, "제목 있음");
    k.rename_speaker(&dir2, "s1", "김민수").unwrap();
    k.edit_speaker(&dir2, "u0001", "s2").unwrap();
    let s = k
        .list_meetings(&Default::default())
        .unwrap()
        .into_iter()
        .find(|s| s.path == dir2)
        .unwrap();
    assert_eq!(s.display_title, "제목 있음");
    assert_eq!(s.speakers, vec!["김민수", "화자 2", "화자 3"]);
}

#[test]
fn speaker_names_only_include_speakers_with_utterances() {
    let env = Env::new();
    let k = env.open();
    let dir = processed(&env, &k, "회의");
    k.create_speaker(&dir).unwrap();
    let s = k.list_meetings(&Default::default()).unwrap().remove(0);
    assert_eq!(s.speakers.len(), 3);
}

#[test]
fn provisional_view_from_transcription_only() {
    let env = Env::new();
    let k = env.open();
    let dir = processed(&env, &k, "회의");
    assert!(
        k.provisional_utterances(&dir).unwrap().is_none(),
        "transcript가 있으면 임시 보기가 아니다"
    );
    assert!(k.meeting_view(&dir).unwrap().provisional.is_none());

    std::fs::remove_file(dir.join("transcript.json")).unwrap();
    k.modify_meeting(&dir, |m| m.processing.merge.state = StageState::Pending)
        .unwrap();
    let p = k.provisional_utterances(&dir).unwrap().unwrap();
    assert_eq!(p.len(), 4);
    assert_eq!(
        (p[0].id.as_str(), p[0].speaker.clone(), p[0].start, p[0].end),
        ("p0001", None, 0.0, 5.5)
    );
    assert_eq!(p[0].text, "말0-0 말0-1 말0-2 말0-3 말0-4");
    assert_eq!(p[0].raw_text.as_deref(), Some(p[0].text.as_str()));
    let v = k.meeting_view(&dir).unwrap();
    assert!(v.transcript.is_none() && v.provisional.is_some());

    k.modify_meeting(&dir, |m| {
        m.processing.transcription.state = StageState::Running
    })
    .unwrap();
    assert!(
        k.provisional_utterances(&dir).unwrap().is_none(),
        "전사가 끝나지 않았으면 없다"
    );
}

#[test]
fn people_terms_projects_and_lookup() {
    let env = Env::new();
    let k = env.open();
    k.store().person_for_name("하나").unwrap();
    k.store().person_for_name("가나").unwrap();
    assert_eq!(
        k.list_people()
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>(),
        vec!["가나", "하나"]
    );

    assert!(k.get_terms(None).is_empty());
    let saved = k
        .set_terms(
            None,
            &[" 베타 ".into(), "".into(), "베타".into(), "Kiroku".into()],
        )
        .unwrap();
    assert_eq!(saved, vec!["베타", "Kiroku"]);
    assert_eq!(k.get_terms(None), saved);
    k.set_terms(Some("시험"), &["프로젝트 용어".into()])
        .unwrap();
    assert_eq!(k.get_terms(Some("시험")), vec!["프로젝트 용어"]);
    assert_eq!(k.get_terms(None), saved, "전체 공통 목록은 그대로");
    assert!(env.data_root().join("시험/project.json").is_file());

    let p = k.create_project("새 프로젝트").unwrap();
    assert_eq!((p.name.as_str(), p.meetings), ("새 프로젝트", 0));
    assert!(k
        .list_projects()
        .unwrap()
        .iter()
        .any(|x| x.name == "새 프로젝트"));
    assert_eq!(
        k.create_project("새 프로젝트").unwrap_err().kind(),
        ErrorKind::AlreadyExists
    );
    assert_eq!(
        k.create_project("a/b").unwrap_err().kind(),
        ErrorKind::InvalidInput
    );

    let dir = processed(&env, &k, "회의");
    let id = read(&dir, "meeting.json")["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(k.meeting_dir_by_id(&id).unwrap(), dir);
    let moved = k
        .set_title_and_project(&dir, Some("바뀜"), Some("새 프로젝트"))
        .unwrap();
    assert_eq!(k.meeting_dir_by_id(&id).unwrap(), moved);
    assert_eq!(
        k.meeting_dir_by_id("없는-id").unwrap_err().kind(),
        ErrorKind::NotFound
    );
}

#[test]
fn waveform_by_track() {
    let env = Env::new();
    let k = env.open();
    let dir = processed(&env, &k, "회의");
    let w = k.read_waveform(&dir, "mic").unwrap().unwrap();
    assert_eq!((w.peaks_per_sec, w.peaks.len()), (50, 1000));
    assert!(k.read_waveform(&dir, "없는트랙").unwrap().is_none());
}

#[test]
fn new_speaker_with_name_in_one_edit() {
    let env = Env::new();
    let k = env.open();
    let dir = processed(&env, &k, "회의");
    let id = k.edit_speaker_to_new(&dir, "u0002", " 박지영 ").unwrap();
    assert_eq!(id, "s4");
    let t = read(&dir, "transcript.json");
    assert_eq!(t["speakers"][3]["label"], "화자 4");
    assert_eq!(t["speakers"][3]["link"], "confirmed");
    assert!(t["speakers"][3]["person_id"]
        .as_str()
        .unwrap()
        .starts_with("p_"));
    assert_eq!(t["utterances"][1]["speaker"], "s4");
    assert_eq!(k.meeting_view(&dir).unwrap().speaker_names["s4"], "박지영");
    let log: Vec<Value> = std::fs::read_to_string(dir.join("corrections.jsonl"))
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(
        log.iter()
            .map(|c| c["kind"].as_str().unwrap())
            .collect::<Vec<_>>(),
        vec!["speaker_new", "speaker_link", "speaker"]
    );
    assert_eq!(
        read(&dir, "meeting.json")["review"]["speakers_reviewed"],
        true
    );
    assert_eq!(k.list_people().len(), 1);

    let before = std::fs::read(dir.join("transcript.json")).unwrap();
    assert!(k.edit_speaker_to_new(&dir, "u9999", "누구").is_err());
    assert!(k.edit_speaker_to_new(&dir, "u0001", "  ").is_err());
    assert_eq!(std::fs::read(dir.join("transcript.json")).unwrap(), before);
    assert_eq!(k.list_people().len(), 1, "거부되면 사람을 만들지 않는다");
    let again = k.edit_speaker_to_new(&dir, "u0003", "박지영").unwrap();
    assert_eq!(again, "s5");
    assert_eq!(k.list_people().len(), 1, "같은 이름이면 같은 사람");
}

#[test]
fn startup_finds_interrupted_recordings_and_unfinished_meetings() {
    let env = Env::new();
    let k = env.open();
    let done = processed(&env, &k, "끝남");

    let cut = k
        .create_meeting(CreateMeeting {
            title: "끊김".into(),
            sample_rate: 16000,
            channels: 1,
            ..Default::default()
        })
        .unwrap();
    kiroku_core::testing::write_wav(&cut.recording_path, 16000, 1, 16, 16000);
    let live = k
        .create_meeting(CreateMeeting {
            title: "녹음 중".into(),
            sample_rate: 16000,
            channels: 1,
            ..Default::default()
        })
        .unwrap();

    let pending = env.wav("p.wav", 16000, 1, 3.0);
    let waiting = k
        .import_file(
            &pending,
            ImportOptions {
                title: Some("대기".into()),
                ..Default::default()
            },
        )
        .unwrap()
        .dir;
    let running = k
        .import_file(
            &pending,
            ImportOptions {
                title: Some("중단".into()),
                ..Default::default()
            },
        )
        .unwrap()
        .dir;
    k.modify_meeting(&running, |m| {
        m.processing.transcription.state = StageState::Running
    })
    .unwrap();
    let failed = k
        .import_file(
            &pending,
            ImportOptions {
                title: Some("실패".into()),
                ..Default::default()
            },
        )
        .unwrap()
        .dir;
    k.modify_meeting(&failed, |m| {
        m.processing.transcription.state = StageState::Failed
    })
    .unwrap();

    let r = k.recover_on_startup().unwrap();
    assert_eq!(r.recovered, vec![cut.dir.clone()]);
    assert_eq!(r.reset_stages, vec![running.clone()]);
    assert!(r.errors.is_empty());
    for d in [&cut.dir, &waiting, &running] {
        assert!(r.unfinished.contains(d), "{}", d.display());
    }
    for d in [&done, &live.dir, &failed] {
        assert!(!r.unfinished.contains(d), "{}", d.display());
    }
    assert_eq!(
        read(&running, "meeting.json")["processing"]["transcription"]["state"],
        "pending"
    );
}
