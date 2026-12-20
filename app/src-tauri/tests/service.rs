mod common;

use std::time::Duration;

use chrono::{Local, TimeZone};
use common::*;
use kiroku_app_lib::input::SamplesBackend;
use kiroku_app_lib::platform::MicPermission;
use kiroku_app_lib::wire::SettingsPatch;
use kiroku_core::manage::ImportOptions;
use kiroku_core::testing::write_wav;
use serde_json::{json, Value};

fn patch(v: Value) -> SettingsPatch {
    serde_json::from_value(v).unwrap()
}

#[test]
fn record_process_and_read_matches_spec_shapes() {
    let env = Env::new();
    let state = env.service.start_recording().unwrap();
    assert_eq!(state.device_name, "합성 입력");
    assert_eq!(env.service.get_recording_state().unwrap().meeting_id, state.meeting_id);
    assert_eq!(env.service.start_recording().unwrap_err().code, "already_recording");
    let summary = env.service.stop_recording().unwrap();
    assert_eq!(summary.id, state.meeting_id);
    assert!(env.service.get_recording_state().is_none());
    assert_eq!(env.service.stop_recording().unwrap_err().code, "not_recording");

    assert_eq!(env.host.recording.lock().unwrap().as_slice(), &[true, false]);
    assert_eq!(env.host.shown.load(std::sync::atomic::Ordering::SeqCst), 1);
    let states = env.host.named("recording-state");
    assert_eq!(states.len(), 2);
    assert_eq!(keys(&states[0]), ["device_name", "language", "meeting_id", "started_at"]);
    assert_eq!(states[1], Value::Null);
    assert_eq!(env.host.named("recording-stopped"), vec![json!({ "meeting_id": state.meeting_id })]);
    let levels = env.host.named("recording-level");
    assert!(levels.len() >= 25, "3초 입력이면 입력 크기 알림이 30번쯤 와야 한다: {}", levels.len());
    assert_eq!(keys(&levels[0]), ["peak", "rms"]);
    let peak = levels[5]["peak"].as_f64().unwrap();
    assert!((0.4..=0.55).contains(&peak), "사인파 진폭 0.5: {peak}");

    env.wait_idle();
    let detail = j(&env.service.get_meeting(&state.meeting_id).unwrap());
    assert_eq!(keys(&detail), ["audio_path", "folder_path", "language", "provisional", "summary", "transcript"]);
    assert_eq!(detail["provisional"], false);
    assert_eq!(detail["language"], "ko");
    let audio = detail["audio_path"].as_str().unwrap();
    assert!(audio.ends_with("audio/mic.flac") && std::path::Path::new(audio).is_file());
    assert!(
        audio.starts_with(env.data_root().canonicalize().unwrap().to_str().unwrap())
            || audio.starts_with(env.data_root().to_str().unwrap())
    );

    let s = &detail["summary"];
    assert_eq!(
        keys(s),
        [
            "audio_state",
            "display_title",
            "duration_sec",
            "error",
            "id",
            "project",
            "speaker_names",
            "speakers_reviewed",
            "started_at",
            "status",
            "steps",
            "title",
            "utterance_count"
        ]
    );
    assert_eq!(s["status"], "ready");
    assert_eq!(s["audio_state"], "lossless");
    assert_eq!(s["title"], "");
    assert!(s["display_title"].as_str().unwrap().len() > 10);
    assert_eq!(s["project"], "미분류");
    assert_eq!(s["error"], Value::Null);
    assert!((s["duration_sec"].as_f64().unwrap() - 3.0).abs() < 0.05);
    assert!(chrono::DateTime::parse_from_rfc3339(s["started_at"].as_str().unwrap()).is_ok());
    assert_eq!(keys(&s["steps"]), ["diarization", "embedding", "merge", "transcription"]);
    assert_eq!(keys(&s["steps"]["merge"]), ["error", "fraction", "state"]);
    assert_eq!(s["steps"]["merge"]["state"], "done");
    assert_eq!(s["steps"]["transcription"]["error"], Value::Null);

    let t = &detail["transcript"];
    assert_eq!(keys(t), ["speakers", "utterances"]);
    let utterances = t["utterances"].as_array().unwrap();
    assert!(!utterances.is_empty());
    assert_eq!(
        keys(&utterances[0]),
        ["end", "id", "raw_text", "speaker", "speaker_confidence", "start", "text", "track"]
    );
    assert!(utterances[0]["speaker"].is_string());
    let speakers = t["speakers"].as_array().unwrap();
    assert_eq!(keys(&speakers[0]), ["id", "label", "link", "name", "person_id"]);
    assert_eq!(speakers[0]["name"], speakers[0]["label"]);
    assert_eq!(s["utterance_count"], utterances.len());

    let progress = env.host.named("processing-progress");
    assert!(!progress.is_empty());
    assert_eq!(keys(&progress[0]), ["fraction", "meeting_id", "state", "step"]);
    assert!(env.host.named("meeting-changed").iter().any(|p| p["meeting_id"] == state.meeting_id));

    let wf = j(&env.service.get_waveform(&state.meeting_id, "mic").unwrap().unwrap());
    assert_eq!(keys(&wf), ["duration_sec", "peaks", "peaks_per_sec"]);
    assert!(env.service.get_waveform(&state.meeting_id, "none").unwrap().is_none());
}

#[test]
fn edits_export_and_delete() {
    let env = Env::with_input(kiroku_app_lib::input::SamplesBackend::sine(16000, 1, 20.0));
    let id = env.record_and_process();
    let svc = &env.service;
    let first = svc.get_meeting(&id).unwrap().transcript.unwrap();
    let (u0, u1) = (first.utterances[0].id.clone(), first.utterances[1].id.clone());
    let speaker0 = first.utterances[0].speaker.clone().unwrap();

    let t = j(&svc.edit_utterance_text(&id, &u0, "고친 문장").unwrap());
    assert_eq!(t["utterances"][0]["text"], "고친 문장");
    assert_ne!(t["utterances"][0]["raw_text"], "고친 문장");

    let t = j(&svc.rename_speaker(&id, &speaker0, "김하나").unwrap());
    let named = t["speakers"].as_array().unwrap().iter().find(|s| s["id"] == speaker0.as_str()).unwrap().clone();
    assert_eq!(named["name"], "김하나");
    assert!(named["person_id"].is_string());
    assert_eq!(svc.list_people().iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["김하나"]);
    let t = j(&svc.rename_speaker(&id, &speaker0, "").unwrap());
    assert_eq!(
        t["speakers"].as_array().unwrap().iter().find(|s| s["id"] == speaker0.as_str()).unwrap()["name"],
        named["label"]
    );

    let t = j(&svc.edit_utterance_speaker(&id, &u1, None, Some("박둘")).unwrap());
    let new_id = t["utterances"][1]["speaker"].as_str().unwrap().to_string();
    let new_speaker = t["speakers"].as_array().unwrap().iter().find(|s| s["id"] == new_id.as_str()).unwrap().clone();
    assert_eq!(new_speaker["name"], "박둘");
    let t = j(&svc.edit_utterance_speaker(&id, &u1, Some(&speaker0), None).unwrap());
    assert_eq!(t["utterances"][1]["speaker"], speaker0.as_str());
    assert_eq!(svc.edit_utterance_speaker(&id, &u1, Some(&speaker0), Some("x")).unwrap_err().code, "invalid_input");
    assert_eq!(svc.edit_utterance_speaker(&id, &u1, None, None).unwrap_err().code, "invalid_input");

    let before = svc.get_meeting(&id).unwrap().transcript.unwrap().utterances.len();
    let text = svc.get_meeting(&id).unwrap().transcript.unwrap().utterances[2].text.clone();
    let at = text.chars().position(|c| c == ' ').unwrap() + 1;
    let u2 = svc.get_meeting(&id).unwrap().transcript.unwrap().utterances[2].id.clone();
    let t = svc.split_utterance(&id, &u2, at).unwrap();
    assert_eq!(t.utterances.len(), before + 1);

    let summary = svc.set_reviewed(&id, true).unwrap();
    assert!(summary.speakers_reviewed);
    assert!(!svc.set_reviewed(&id, false).unwrap().speakers_reviewed);

    let md = svc.export_text(&id, "md").unwrap();
    assert!(md.contains("고친 문장"));
    let txt = svc.export_text(&id, "txt").unwrap();
    assert!(txt.contains("고친 문장"));
    assert_eq!(svc.export_text(&id, "pdf").unwrap_err().code, "invalid_input");
    let name = svc.export_file_name(&id, "md").unwrap();
    assert!(name.ends_with(".md"));
    let target = env.tmp.path().join("out.md");
    svc.write_export(&id, "md", &target).unwrap();
    assert_eq!(std::fs::read_to_string(&target).unwrap(), md);

    let folder = svc.meeting_folder(&id).unwrap();
    assert!(folder.is_dir());
    let summary = svc.delete_audio(&id, false).unwrap();
    assert_eq!(summary.audio_state, "deleted");
    let detail = svc.get_meeting(&id).unwrap();
    assert!(detail.audio_path.is_none());
    assert!(detail.transcript.is_some());
    assert_eq!(svc.delete_audio(&id, false).unwrap_err().code, "invalid_state");

    svc.delete_meeting(&id).unwrap();
    assert!(!folder.exists());
    assert_eq!(svc.get_meeting(&id).unwrap_err().code, "not_found");
    assert!(svc.list_meetings(None, None, None).unwrap().is_empty());
}

#[test]
fn project_and_title_changes_move_the_folder() {
    let env = Env::new();
    let id = env.record_and_process();
    let svc = &env.service;
    assert_eq!(svc.create_project("가").unwrap().meeting_count, 0);
    assert_eq!(svc.create_project("가").unwrap_err().code, "already_exists");
    let s = svc.set_meeting_info(&id, Some("주간 회의"), Some("가")).unwrap();
    assert_eq!((s.title.as_str(), s.project.as_str(), s.display_title.as_str()), ("주간 회의", "가", "주간 회의"));
    assert_eq!(svc.get_settings().last_project, "가");
    assert!(svc.meeting_folder(&id).unwrap().starts_with(env.data_root().join("가")));
    let projects = svc.list_projects().unwrap();
    assert_eq!(projects.iter().find(|p| p.name == "가").unwrap().meeting_count, 1);
    assert_eq!(svc.list_meetings(Some("가"), None, None).unwrap().len(), 1);
    assert_eq!(svc.list_meetings(Some("미분류"), None, None).unwrap().len(), 0);
    assert!(env.host.named("meetings-changed").len() >= 2);
    assert_eq!(svc.set_meeting_info(&id, None, Some("a/b")).unwrap_err().code, "invalid_input");
    // 새 녹음은 마지막에 쓴 프로젝트에 만들어진다
    let next = env.record();
    assert_eq!(svc.list_meetings(Some("가"), None, None).unwrap().iter().filter(|m| m.id == next).count(), 1);
    env.wait_idle();
}

#[test]
fn provisional_view_while_diarization_runs_then_final() {
    let env = Env::new();
    env.fake_json("fake-di", json!({ "delay_ms": 4000 }));
    let id = env.record();
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    let provisional = loop {
        let d = env.service.get_meeting(&id).unwrap();
        if d.provisional {
            break d;
        }
        assert!(std::time::Instant::now() < deadline, "임시 보기가 나타나지 않았다");
        std::thread::sleep(Duration::from_millis(50));
    };
    let t = j(&provisional.transcript.unwrap());
    assert_eq!(t["speakers"], json!([]));
    let u = &t["utterances"][0];
    assert_eq!(u["speaker"], Value::Null);
    assert!(u["text"].as_str().unwrap().contains("말0-0"));
    assert_eq!(provisional.summary.status, "processing");
    assert!(env.service.edit_utterance_text(&id, "p0001", "x").is_err());
    env.wait_idle();
    let done = env.service.get_meeting(&id).unwrap();
    assert!(!done.provisional);
    assert_eq!(done.summary.status, "ready");
}

#[test]
fn diarization_failure_still_gives_editable_ready_meeting() {
    let env = Env::new();
    env.fake_json("fake-di", json!({ "fail_times": 99, "fail_retryable": false }));
    let id = env.record_and_process();
    let d = j(&env.service.get_meeting(&id).unwrap());
    assert_eq!(d["summary"]["status"], "ready");
    assert_eq!(d["provisional"], false);
    assert_eq!(d["summary"]["steps"]["diarization"]["state"], "failed");
    assert!(d["summary"]["steps"]["diarization"]["error"].is_string());
    assert_eq!(d["transcript"]["speakers"].as_array().unwrap().len(), 1);
    let u0 = d["transcript"]["utterances"][0]["id"].as_str().unwrap();
    env.service.edit_utterance_text(&id, u0, "고침").unwrap();
    // 다시 시도: 고친 뒤 화자분리부터 다시 돌리면 이번에는 성공한다
    env.fake_json("fake-di", json!({}));
    let s = env.service.retry_processing(&id, Some("diarization")).unwrap();
    assert!(matches!(s.status, "processing" | "ready"));
    assert_eq!(env.service.retry_processing(&id, Some("nope")).unwrap_err().code, "invalid_input");
    env.wait_idle();
    let after = env.service.get_meeting(&id).unwrap();
    assert_eq!(after.summary.steps["diarization"].state, "done");
}

#[test]
fn transcription_failure_is_not_retried_automatically_but_can_be_retried() {
    let env = Env::new();
    env.fake_json("fake-tr", json!({ "fail_times": 99, "fail_retryable": false }));
    let id = env.record_and_process();
    let d = env.service.get_meeting(&id).unwrap();
    assert_eq!(d.summary.status, "failed");
    assert!(d.summary.error.is_some());
    assert!(d.transcript.is_none());
    env.fake_json("fake-tr", json!({}));
    env.service.retry_processing(&id, None).unwrap();
    env.wait_idle();
    assert_eq!(env.service.get_meeting(&id).unwrap().summary.status, "ready");
}

#[test]
fn unreadable_meeting_has_stable_id_and_folder_started_at() {
    let env = Env::new();
    let dir = env.data_root().join("미분류").join("2026-12-18 1430 깨진 회의");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("meeting.json"), "{ 깨짐").unwrap();
    env.service.core().reindex().unwrap();
    let list = env.service.list_meetings(None, None, None).unwrap();
    let m = list.iter().find(|m| m.status == "unreadable").unwrap().clone();
    assert_eq!(m.display_title, "2026-12-18 1430 깨진 회의");
    assert!(m.error.is_some());
    let expected = Local.with_ymd_and_hms(2026, 12, 18, 14, 30, 0).unwrap();
    assert_eq!(chrono::DateTime::parse_from_rfc3339(&m.started_at).unwrap(), expected);
    env.service.core().reindex().unwrap();
    let again = env.service.list_meetings(None, None, None).unwrap();
    assert_eq!(again.iter().find(|x| x.status == "unreadable").unwrap().id, m.id);
    let d = j(&env.service.get_meeting(&m.id).unwrap());
    assert_eq!(d["summary"]["status"], "unreadable");
    assert_eq!(d["transcript"], Value::Null);
    assert_eq!(d["audio_path"], Value::Null);
    assert_eq!(d["provisional"], false);
    assert!(d["folder_path"].as_str().unwrap().ends_with("2026-12-18 1430 깨진 회의"));
    assert_eq!(keys(&d["summary"]["steps"]), ["diarization", "embedding", "merge", "transcription"]);
    assert_eq!(env.service.retry_processing(&m.id, None).unwrap_err().code, "invalid_state");
}

#[test]
fn list_filters_by_local_date_inclusive() {
    let env = Env::new();
    let core = env.service.core();
    let wav = env.tmp.path().join("in.wav");
    write_wav(&wav, 16000, 1, 16, 16000 * 2);
    let at = |d: u32, h: u32, m: u32, s: u32| Local.with_ymd_and_hms(2026, 12, d, h, m, s).unwrap().fixed_offset();
    for (title, started) in
        [("a", at(16, 23, 59, 59)), ("b", at(17, 0, 0, 0)), ("c", at(17, 23, 59, 59)), ("d", at(18, 0, 0, 0))]
    {
        core.import_file(
            &wav,
            ImportOptions { title: Some(title.into()), started_at: Some(started), ..Default::default() },
        )
        .unwrap();
    }
    let titles = |from: Option<&str>, to: Option<&str>| -> Vec<String> {
        env.service.list_meetings(None, from, to).unwrap().into_iter().map(|m| m.title).collect()
    };
    assert_eq!(titles(None, None), ["d", "c", "b", "a"]);
    assert_eq!(titles(Some("2026-12-17"), Some("2026-12-17")), ["c", "b"]);
    assert_eq!(titles(Some("2026-12-17"), None), ["d", "c", "b"]);
    assert_eq!(titles(None, Some("2026-12-16")), ["a"]);
    assert_eq!(env.service.list_meetings(None, Some("12/17"), None).unwrap_err().code, "invalid_input");
}

#[test]
fn terms_global_and_per_project() {
    let env = Env::new();
    let svc = &env.service;
    assert!(svc.get_terms(None).is_empty());
    let saved = svc.set_terms(None, &[" 키로쿠 ".into(), "".into(), "키로쿠".into(), "스펙".into()]).unwrap();
    assert_eq!(saved, ["키로쿠", "스펙"]);
    assert_eq!(svc.get_terms(None), ["키로쿠", "스펙"]);
    svc.create_project("가").unwrap();
    assert!(svc.get_terms(Some("가")).is_empty());
    svc.set_terms(Some("가"), &["전용".into()]).unwrap();
    assert_eq!(svc.get_terms(Some("가")), ["전용"]);
    assert_eq!(svc.get_terms(None), ["키로쿠", "스펙"]);
}

#[test]
fn connector_check_and_install() {
    let env = Env::build(kiroku_app_lib::input::SamplesBackend::sine(16000, 1, 1.0), |s, _| {
        s.connectors.speaker_embedding =
            Some(kiroku_core::model::ConnectorSetting { name: "missing".into(), config: json!({}) });
    });
    env.fake_json("fake-tr", json!({ "ready_after_install": true }));
    let status = env.service.check_connectors();
    assert_eq!(
        status.iter().map(|c| c.capability).collect::<Vec<_>>(),
        ["transcription", "diarization", "speaker_embedding"]
    );
    let tr = j(&status[0]);
    assert_eq!(keys(&tr), ["capability", "error", "found", "items", "model_id", "name", "ready"]);
    assert_eq!(
        (tr["name"].as_str(), tr["found"].as_bool(), tr["ready"].as_bool()),
        (Some("fake-tr"), Some(true), Some(false))
    );
    let model = tr["items"].as_array().unwrap().iter().find(|i| i["key"] == "model").unwrap().clone();
    assert_eq!(keys(&model), ["detail", "installable", "key", "label", "ok", "size_bytes", "source"]);
    assert_eq!((model["installable"].as_bool(), model["size_bytes"].as_u64()), (Some(true), Some(1024)));
    assert!(status[1].ready && status[1].found);
    assert!(!status[2].found && !status[2].ready && status[2].error.is_some());

    env.service.install_connector_items("fake-tr", &["model".into()]).unwrap();
    let events = env.host.named("connector-install");
    assert!(events.iter().any(|e| e["done"] == false && e["fraction"].is_number()));
    let last = events.last().unwrap();
    assert_eq!(
        (last["name"].as_str(), last["key"].as_str(), last["done"].as_bool()),
        (Some("fake-tr"), Some("model"), Some(true))
    );
    assert_eq!(last["error"], Value::Null);
    assert!(env.service.check_connectors()[0].ready);

    env.fake_json("fake-tr", json!({ "ready_after_install": true, "install_fail": true }));
    let _ = std::fs::remove_file(env.paths.connector_data_dir("fake-tr").join("installed"));
    let err = env.service.install_connector_items("fake-tr", &["model".into()]).unwrap_err();
    assert_eq!(err.code, "connector");
    assert!(env.host.named("connector-install").last().unwrap()["error"].is_string());
}

#[test]
fn startup_recovers_interrupted_recording_and_queues_unfinished() {
    let env = Env::new();
    // 녹음 중에 앱이 죽은 것을 흉내 낸다: 회의와 WAV 조각만 남기고 서비스를 새로 연다.
    let core = env.service.core();
    let created = core
        .create_meeting(kiroku_core::manage::CreateMeeting {
            title: "끊긴 녹음".into(),
            sample_rate: 16000,
            channels: 1,
            ..Default::default()
        })
        .unwrap();
    write_wav(&created.recording_path, 16000, 1, 16, 16000 * 3);
    // 끝났지만 처리하지 않은 회의
    let wav = env.tmp.path().join("in.wav");
    write_wav(&wav, 16000, 1, 16, 16000 * 3);
    let imported =
        core.import_file(&wav, ImportOptions { title: Some("처리 전".into()), ..Default::default() }).unwrap();
    drop(core);

    let host = std::sync::Arc::new(TestHost::default());
    let service = kiroku_app_lib::service::Service::new(
        env.paths.clone(),
        fast_options(),
        host.clone(),
        std::sync::Arc::new(kiroku_app_lib::input::SamplesBackend::sine(16000, 1, 1.0)),
    )
    .unwrap();
    let report = service.startup();
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(report.recovered, 1);
    assert_eq!(report.queued, 2);
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while service.pending_jobs() > 0 {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(50));
    }
    let list = service.list_meetings(None, None, None).unwrap();
    assert_eq!(list.len(), 2);
    assert!(
        list.iter().all(|m| m.status == "ready"),
        "{:?}",
        list.iter().map(|m| (&m.title, m.status)).collect::<Vec<_>>()
    );
    assert!(list.iter().any(|m| m.id == created.id));
    assert!(list.iter().any(|m| m.id == imported.id));
    assert_eq!(host.roots.lock().unwrap().len(), 1);
}

#[test]
fn failed_meeting_is_not_requeued_at_startup() {
    let env = Env::new();
    env.fake_json("fake-tr", json!({ "fail_times": 99, "fail_retryable": false }));
    let id = env.record_and_process();
    assert_eq!(env.service.get_meeting(&id).unwrap().summary.status, "failed");
    let service = kiroku_app_lib::service::Service::new(
        env.paths.clone(),
        fast_options(),
        std::sync::Arc::new(TestHost::default()),
        std::sync::Arc::new(kiroku_app_lib::input::SamplesBackend::sine(16000, 1, 1.0)),
    )
    .unwrap();
    assert_eq!(service.startup().queued, 0);
}

#[test]
fn settings_patch_semantics() {
    let env = Env::new();
    let svc = &env.service;
    let s = j(&svc.get_settings());
    assert_eq!(
        keys(&s),
        ["data_root", "input_device", "language", "last_project", "onboarding_done", "record_on_launch"]
    );
    assert_eq!((s["record_on_launch"].as_bool(), s["onboarding_done"].as_bool()), (Some(false), Some(false)));
    assert_eq!(s["input_device"], Value::Null);
    let s = j(&svc.update_settings(patch(json!({ "input_device": "dev1", "language": "en" }))).unwrap());
    assert_eq!((s["input_device"].as_str(), s["language"].as_str()), (Some("dev1"), Some("en")));
    let s = j(&svc.update_settings(patch(json!({ "language": "ko" }))).unwrap());
    assert_eq!(s["input_device"], "dev1");
    let s = j(&svc.update_settings(patch(json!({ "input_device": null }))).unwrap());
    assert_eq!(s["input_device"], Value::Null);
    assert_eq!(svc.update_settings(patch(json!({ "language": " " }))).unwrap_err().code, "invalid_input");
    assert_eq!(svc.update_settings(patch(json!({ "data_root": "상대/경로" }))).unwrap_err().code, "invalid_input");
    let s = j(&svc.update_settings(patch(json!({ "record_on_launch": true, "onboarding_done": true }))).unwrap());
    assert_eq!((s["record_on_launch"].as_bool(), s["onboarding_done"].as_bool()), (Some(true), Some(true)));
    assert_eq!(s["language"], "ko");
    let on_disk: Value = serde_json::from_slice(&std::fs::read(env.paths.settings_file()).unwrap()).unwrap();
    assert_eq!((on_disk["record_on_launch"].as_bool(), on_disk["onboarding_done"].as_bool()), (Some(true), Some(true)));
    assert_eq!(on_disk["language"], "ko");
    assert!(on_disk["connectors"]["transcription"]["name"] == "fake-tr");
    assert_eq!(svc.list_input_devices().unwrap().len(), 1);
}

#[test]
fn changing_data_root_switches_listing_and_scope() {
    let env = Env::new();
    let id = env.record_and_process();
    assert_eq!(env.service.list_meetings(None, None, None).unwrap().len(), 1);
    let new_root = env.tmp.path().join("other");
    let s = env.service.update_settings(patch(json!({ "data_root": new_root.to_str().unwrap() }))).unwrap();
    assert_eq!(s.data_root, new_root.to_str().unwrap());
    assert!(env.service.list_meetings(None, None, None).unwrap().is_empty());
    assert_eq!(env.service.get_meeting(&id).unwrap_err().code, "not_found");
    assert!(env.data_root().join("미분류").is_dir(), "기존 자료는 옮기지 않는다");
    let roots = env.host.roots.lock().unwrap().clone();
    assert_eq!(roots.last().unwrap(), &(Some(env.data_root()), new_root.clone()));
    let again = env.record_and_process();
    assert!(env.service.meeting_folder(&again).unwrap().starts_with(&new_root));
    // 설정 파일에도 남아 다음 실행에서 이어진다
    let on_disk: Value = serde_json::from_slice(&std::fs::read(env.paths.settings_file()).unwrap()).unwrap();
    assert_eq!(on_disk["data_root"], new_root.to_str().unwrap());
}

#[test]
fn data_root_cannot_change_while_recording() {
    let env = Env::new();
    env.service.start_recording().unwrap();
    let err = env
        .service
        .update_settings(patch(json!({ "data_root": env.tmp.path().join("x").to_str().unwrap() })))
        .unwrap_err();
    assert_eq!(err.code, "invalid_state");
    env.service.stop_recording().unwrap();
    env.wait_idle();
}

#[test]
fn queue_runs_one_meeting_at_a_time_in_order() {
    let env = Env::new();
    env.fake_json("fake-tr", json!({ "delay_ms": 600 }));
    let a = env.record();
    let b = env.record();
    assert!(env.service.pending_jobs() >= 1);
    env.wait_idle();
    let order: Vec<(String, String, String)> = env
        .host
        .named("processing-progress")
        .iter()
        .filter(|p| p["step"] == "transcription" && p["state"] == "running")
        .map(|p| (p["meeting_id"].as_str().unwrap().to_string(), String::new(), String::new()))
        .collect();
    let first_b = order.iter().position(|o| o.0 == b).unwrap();
    let last_a = order.iter().rposition(|o| o.0 == a).unwrap();
    assert!(last_a < first_b, "첫 회의의 진행이 모두 끝난 뒤에 다음 회의가 시작돼야 한다");
}

#[test]
fn watcher_reports_external_changes() {
    let env = Env::new();
    let id = env.record_and_process();
    env.service.startup();
    env.host.clear();
    let dir = env.service.meeting_folder(&id).unwrap();
    // 밖에서 제목을 고친다
    let mut meeting: Value = serde_json::from_slice(&std::fs::read(dir.join("meeting.json")).unwrap()).unwrap();
    meeting["title"] = json!("밖에서 고침");
    std::fs::write(dir.join("meeting.json"), serde_json::to_vec_pretty(&meeting).unwrap()).unwrap();
    let changed = env.host.wait_for("meeting-changed", 1);
    assert_eq!(changed[0], json!({ "meeting_id": id }));
    assert_eq!(env.service.list_meetings(None, None, None).unwrap()[0].title, "밖에서 고침");
    // 밖에서 폴더를 옮기면 목록 변경을 알린다
    env.host.clear();
    let moved = dir.parent().unwrap().join("옮김");
    std::fs::rename(&dir, &moved).unwrap();
    env.host.wait_for("meetings-changed", 1);
    env.service.shutdown();
}

#[test]
fn shutdown_finishes_a_running_recording() {
    let env = Env::new();
    let state = env.service.start_recording().unwrap();
    env.service.shutdown();
    assert!(env.service.get_recording_state().is_none());
    assert_eq!(env.host.named("recording-stopped").len(), 1);
    env.wait_idle();
    assert_eq!(env.service.get_meeting(&state.meeting_id).unwrap().summary.status, "ready");
}

#[test]
fn failing_input_device_leaves_no_meeting_behind() {
    struct Broken;
    impl kiroku_app_lib::input::InputBackend for Broken {
        fn list_devices(&self) -> Result<Vec<kiroku_app_lib::wire::InputDevice>, kiroku_app_lib::input::InputError> {
            Ok(vec![])
        }
        fn open(
            &self,
            _: Option<&str>,
        ) -> Result<Box<dyn kiroku_app_lib::input::InputSession>, kiroku_app_lib::input::InputError> {
            Err(kiroku_app_lib::input::InputError("사용할 수 있는 입력 장치가 없습니다.".into()))
        }
        fn permission(&self) -> MicPermission {
            MicPermission::Granted
        }
        fn request_permission(&self) -> MicPermission {
            MicPermission::Granted
        }
    }
    let env = Env::new();
    let service = kiroku_app_lib::service::Service::new(
        env.paths.clone(),
        fast_options(),
        std::sync::Arc::new(TestHost::default()),
        std::sync::Arc::new(Broken),
    )
    .unwrap();
    let err = service.start_recording().unwrap_err();
    assert_eq!(err.code, "input_device");
    assert!(err.message.contains("입력 장치"));
    assert!(service.list_meetings(None, None, None).unwrap().is_empty());
}

#[test]
fn old_settings_file_without_new_fields_loads_with_defaults() {
    let env = Env::new();
    // 두 필드가 없는 옛 파일을 서비스가 새로 열면서 읽는다
    std::fs::write(
        env.paths.settings_file(),
        serde_json::to_vec(&json!({ "schema": 1, "data_root": env.data_root(), "future": 1 })).unwrap(),
    )
    .unwrap();
    let svc = kiroku_app_lib::service::Service::new(
        env.paths.clone(),
        fast_options(),
        std::sync::Arc::new(TestHost::default()),
        std::sync::Arc::new(SamplesBackend::sine(16000, 1, 1.0)),
    )
    .unwrap();
    let s = j(&svc.get_settings());
    assert_eq!((s["record_on_launch"].as_bool(), s["onboarding_done"].as_bool()), (Some(false), Some(false)));
    assert_eq!(s["language"], "ko");
    svc.update_settings(patch(json!({ "onboarding_done": true }))).unwrap();
    let on_disk: Value = serde_json::from_slice(&std::fs::read(env.paths.settings_file()).unwrap()).unwrap();
    assert_eq!(on_disk["future"], 1);
    assert_eq!(on_disk["onboarding_done"], true);
}

#[test]
fn recording_is_refused_without_mic_permission_and_leaves_nothing() {
    for denied in [MicPermission::Denied, MicPermission::Undetermined] {
        let input = SamplesBackend::sine(16000, 1, 3.0).with_permission(denied);
        let env = Env::with_input(input.clone());
        assert_eq!(env.service.get_mic_permission(), denied);
        let err = env.service.start_recording().unwrap_err();
        assert_eq!(err.code, "mic_permission");
        assert!(err.message.contains("마이크"));
        assert!(env.service.get_recording_state().is_none());
        assert!(env.service.list_meetings(None, None, None).unwrap().is_empty());
        let folders: Vec<_> = walk(&env.data_root()).into_iter().filter(|p| p.ends_with("meeting.json")).collect();
        assert!(folders.is_empty(), "회의 폴더가 생겼다: {folders:?}");
        assert!(env.host.named("recording-state").is_empty());
        assert!(env.host.recording.lock().unwrap().is_empty());
        // 허용된 뒤에는 녹음할 수 있다
        input.set_permission(MicPermission::Granted);
        env.service.start_recording().unwrap();
        env.service.stop_recording().unwrap();
        env.wait_idle();
    }
}

fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                out.extend(walk(&p));
            } else {
                out.push(p);
            }
        }
    }
    out
}

#[test]
fn recording_language_starts_from_settings_and_can_change_while_recording() {
    let env = Env::new();
    let svc = &env.service;
    svc.update_settings(patch(json!({ "language": "en" }))).unwrap();
    let state = svc.start_recording().unwrap();
    assert_eq!(state.language, "en");
    assert_eq!(svc.get_recording_state().unwrap().language, "en");

    assert_eq!(svc.set_recording_language("  ").unwrap_err().code, "invalid_input");
    env.host.clear();
    let next = svc.set_recording_language(" ja ").unwrap();
    assert_eq!(next.language, "ja");
    assert_eq!(next.meeting_id, state.meeting_id);
    assert_eq!(svc.get_recording_state().unwrap(), next);
    assert_eq!(svc.get_settings().language, "ja");
    let on_disk: Value = serde_json::from_slice(&std::fs::read(env.paths.settings_file()).unwrap()).unwrap();
    assert_eq!(on_disk["language"], "ja");
    let events = env.host.named("recording-state");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["language"], "ja");
    assert_eq!(events[0]["meeting_id"], state.meeting_id.as_str());

    // 끝낸 뒤 전사 요청이 바뀐 언어를 쓴다
    let id = svc.stop_recording().unwrap().id;
    env.wait_idle();
    assert_eq!(svc.get_meeting(&id).unwrap().language, "ja");
    let requests = std::fs::read_to_string(env.paths.connector_data_dir("fake-tr").join("requests.jsonl")).unwrap();
    let first: Value = serde_json::from_str(requests.lines().next().unwrap()).unwrap();
    assert_eq!(first["capability"], "transcription");
    assert_eq!(first["options"]["language"], "ja");

    // 녹음 중이 아니면 거절하고 설정은 그대로다
    let err = svc.set_recording_language("ko").unwrap_err();
    assert_eq!(err.code, "invalid_state");
    assert_eq!(svc.get_settings().language, "ja");
    // 다음 녹음은 마지막으로 선택한 언어로 시작한다
    assert_eq!(svc.start_recording().unwrap().language, "ja");
    svc.stop_recording().unwrap();
    env.wait_idle();
}

#[test]
fn connectors_folder_is_created_on_demand() {
    let env = Env::new();
    std::fs::remove_dir_all(&env.paths.connectors_dir).unwrap();
    let dir = env.service.connectors_folder().unwrap();
    assert_eq!(dir, env.paths.connectors_dir);
    assert!(dir.is_dir());
}
