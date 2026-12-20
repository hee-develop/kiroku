mod common;

use std::path::{Path, PathBuf};
use std::time::Instant;

use common::*;
use kiroku_core::connector;
use kiroku_core::manage::ImportOptions;
use kiroku_core::model::{Stage, StageState};
use kiroku_core::pipeline::ProcessOptions;
use kiroku_core::Kiroku;
use serde_json::{json, Value};

fn imported(env: &Env, k: &Kiroku, secs: f64) -> PathBuf {
    let wav = env.wav("in.wav", 48000, 1, secs);
    k.import_file(
        &wav,
        ImportOptions {
            project: Some("시험".into()),
            ..Default::default()
        },
    )
    .unwrap()
    .dir
}

fn stage(dir: &Path, name: &str) -> Value {
    read(dir, "meeting.json")["processing"][name].clone()
}

#[test]
fn full_run_with_fake_connectors() {
    let env = Env::new();
    let k = env.open();
    let dir = imported(&env, &k, 20.0);
    let (report, events) = process(&k, &dir, None);

    for s in Stage::ALL {
        assert_eq!(report.stages[&s].state, StageState::Done, "{s}");
    }
    let m = read(&dir, "meeting.json");
    let tr = &m["processing"]["transcription"];
    assert_eq!(
        (
            tr["connector"].as_str(),
            tr["model_id"].as_str(),
            tr["attempts"].as_u64()
        ),
        (Some("fake-tr"), Some("fake/transcription"), Some(1))
    );
    assert_eq!(
        m["processing"]["diarization"]["model_id"],
        "fake/diarization"
    );
    assert_eq!(m["processing"]["embedding"]["state"], "done");
    assert_eq!(m["processing"]["merge"]["connector"], Value::Null);
    assert!(m["processing"]["merge"]["updated_at"].is_string());

    for f in [
        "transcription.mic.json",
        "diarization.mic.json",
        "embeddings.mic.json",
        "waveform.mic.json",
    ] {
        assert!(dir.join("analysis").join(f).is_file(), "{f}");
    }
    let emb = read(&dir, "analysis/embeddings.mic.json");
    assert_eq!(emb["segments"][0]["id"], "g0001");
    assert!(emb["segments"][0]["speaker"].is_u64());
    let wf = read(&dir, "analysis/waveform.mic.json");
    assert_eq!(wf["peaks_per_sec"], 50);
    assert_eq!(wf["peaks"].as_array().unwrap().len(), 1000);

    let t = read(&dir, "transcript.json");
    assert_eq!(t["utterances"].as_array().unwrap().len(), 4);
    assert_eq!(t["speakers"].as_array().unwrap().len(), 3);
    assert_eq!(t["utterances"][0]["id"], "u0001");
    assert_eq!(t["utterances"][0]["raw_text"], t["utterances"][0]["text"]);
    assert_eq!(t["utterances"][3]["speaker"], "s1");

    let reqs = env.requests("fake-tr");
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0]["audio"]["sample_rate"], 16000);
    assert_eq!(reqs[0]["audio"]["channels"], 1);
    assert_eq!(reqs[0]["audio"]["frames"], 320_000);
    assert_eq!(reqs[0]["options"]["language"], "ko");
    assert!(
        !env.paths.cache_dir.join(m["id"].as_str().unwrap()).exists(),
        "변환 파일은 처리가 끝나면 지운다"
    );

    for s in [
        Stage::Transcription,
        Stage::Diarization,
        Stage::Embedding,
        Stage::Merge,
    ] {
        assert!(
            events
                .iter()
                .any(|e| e.stage == s && e.state == StageState::Running),
            "{s} running"
        );
        assert!(
            events
                .iter()
                .any(|e| e.stage == s && e.state == StageState::Done),
            "{s} done"
        );
    }
    assert!(
        events
            .iter()
            .any(|e| e.stage == Stage::Transcription
                && e.fraction.is_some_and(|f| f > 0.0 && f < 1.0))
    );

    let list = k.list_meetings(&Default::default()).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].status, kiroku_core::index::MeetingStatus::Ready);
    assert_eq!(list[0].utterance_count, 4);
}

#[test]
fn already_done_stages_are_not_run_again_and_from_resets_dependents() {
    let env = Env::new();
    let k = env.open();
    let dir = imported(&env, &k, 20.0);
    process(&k, &dir, None);
    process(&k, &dir, None);
    assert_eq!(env.requests("fake-tr").len(), 1);
    assert_eq!(env.requests("fake-di").len(), 2);

    process(&k, &dir, Some(Stage::Diarization));
    assert_eq!(env.requests("fake-tr").len(), 1);
    assert_eq!(env.requests("fake-di").len(), 4);

    process(&k, &dir, Some(Stage::Transcription));
    assert_eq!(env.requests("fake-tr").len(), 2);
    assert_eq!(env.requests("fake-di").len(), 4);
    assert_eq!(stage(&dir, "merge")["state"], "done");
}

#[test]
fn audio_deleted_meetings_only_rerun_merge() {
    let env = Env::new();
    let k = env.open();
    let dir = imported(&env, &k, 20.0);
    process(&k, &dir, None);
    k.delete_audio(&dir).unwrap();
    for from in [Stage::Transcription, Stage::Diarization, Stage::Embedding] {
        let err = k
            .process(&dir, ProcessOptions { from: Some(from) }, &|_| {})
            .unwrap_err();
        assert_eq!(err.kind(), kiroku_core::ErrorKind::AudioDeleted, "{from}");
    }
    assert_eq!(
        read(&dir, "meeting.json")["processing"]["transcription"]["state"],
        "done"
    );
    let (report, _) = process(&k, &dir, Some(Stage::Merge));
    assert_eq!(report.stages[&Stage::Merge].state, StageState::Done);
    assert_eq!(env.requests("fake-tr").len(), 1);
}

#[test]
fn retryable_failure_is_retried_once() {
    let env = Env::new();
    env.fake_json("fake-tr", json!({"fail_times": 1}));
    let k = env.open();
    let dir = imported(&env, &k, 20.0);
    process(&k, &dir, None);
    let s = stage(&dir, "transcription");
    assert_eq!(
        (s["state"].as_str(), s["attempts"].as_u64()),
        (Some("done"), Some(2))
    );
}

#[test]
fn crash_is_retried_once() {
    let env = Env::new();
    env.fake_json("fake-tr", json!({"crash_times": 1}));
    let k = env.open();
    let dir = imported(&env, &k, 20.0);
    process(&k, &dir, None);
    let s = stage(&dir, "transcription");
    assert_eq!(
        (s["state"].as_str(), s["attempts"].as_u64()),
        (Some("done"), Some(2))
    );
}

#[test]
fn second_failure_marks_stage_failed_and_keeps_merge_pending() {
    let env = Env::new();
    env.fake_json("fake-tr", json!({"fail_times": 5}));
    let k = env.open();
    let dir = imported(&env, &k, 20.0);
    let (report, _) = process(&k, &dir, None);
    let s = stage(&dir, "transcription");
    assert_eq!(
        (s["state"].as_str(), s["attempts"].as_u64()),
        (Some("failed"), Some(2))
    );
    assert!(s["error"].as_str().unwrap().contains("시험용 실패"));
    assert_eq!(report.stages[&Stage::Merge].state, StageState::Pending);
    assert_eq!(stage(&dir, "merge")["state"], "pending");
    assert!(!dir.join("transcript.json").exists());
    assert_eq!(
        stage(&dir, "diarization")["state"],
        "done",
        "다른 단계는 그대로 간다"
    );
    let item = &k.list_meetings(&Default::default()).unwrap()[0];
    assert_eq!(item.status, kiroku_core::index::MeetingStatus::Failed);
    assert!(item.error.as_deref().unwrap().contains("시험용 실패"));

    env.fake_json("fake-tr", json!({}));
    let (report, _) = process(&k, &dir, None);
    assert_eq!(report.stages[&Stage::Transcription].state, StageState::Done);
    assert_eq!(report.stages[&Stage::Merge].state, StageState::Done);
    assert_eq!(
        env.requests("fake-di").len(),
        2,
        "done이던 화자분리는 다시 돌리지 않는다(임베딩만 한 번 더)"
    );
}

#[test]
fn non_retryable_failure_is_not_retried() {
    let env = Env::new();
    env.fake_json(
        "fake-tr",
        json!({"fail_times": 1, "fail_retryable": false, "fail_code": "invalid_input"}),
    );
    let k = env.open();
    let dir = imported(&env, &k, 20.0);
    process(&k, &dir, None);
    let s = stage(&dir, "transcription");
    assert_eq!(
        (s["state"].as_str(), s["attempts"].as_u64()),
        (Some("failed"), Some(1))
    );
    assert_eq!(env.requests("fake-tr").len(), 1);
}

#[test]
fn job_timeout_kills_and_retries() {
    let mut env = Env::new();
    env.fake_json("fake-tr", json!({"hang": true}));
    env.opts.job_timeout_min = std::time::Duration::from_millis(800);
    let k = env.open();
    let dir = imported(&env, &k, 20.0);
    let began = Instant::now();
    process(&k, &dir, None);
    let s = stage(&dir, "transcription");
    assert_eq!(
        (s["state"].as_str(), s["attempts"].as_u64()),
        (Some("failed"), Some(2))
    );
    assert!(s["error"].as_str().unwrap().contains("제한 시간"), "{s}");
    assert!(began.elapsed().as_millis() >= 1600);
    assert!(began.elapsed().as_secs() < 20);
}

#[test]
fn timeout_scales_with_audio_length() {
    let opts = kiroku_core::connector::RunOptions::default();
    assert_eq!(opts.job_timeout(60.0).as_secs(), 600);
    assert_eq!(opts.job_timeout(3600.0).as_secs(), 10800);
}

#[test]
fn invalid_results_fail_without_retry() {
    for invalid in [
        "bad_schema",
        "wrong_capability",
        "no_model_id",
        "bad_words",
        "unsorted",
        "missing_file",
        "garbage_file",
        "garbage_stdout",
    ] {
        let env = Env::new();
        env.fake_json("fake-tr", json!({"invalid": invalid}));
        let k = env.open();
        let dir = imported(&env, &k, 20.0);
        process(&k, &dir, None);
        let s = stage(&dir, "transcription");
        assert_eq!(s["state"], "failed", "{invalid}");
        assert_eq!(s["attempts"], 1, "{invalid}");
        assert!(
            !dir.join("analysis/transcription.mic.json").exists(),
            "{invalid}"
        );
        assert_eq!(stage(&dir, "merge")["state"], "pending", "{invalid}");
    }
}

#[test]
fn invalid_diarization_and_embedding_results_are_rejected() {
    let env = Env::new();
    env.fake_json("fake-di", json!({"invalid": "bad_schema"}));
    let k = env.open();
    let dir = imported(&env, &k, 20.0);
    process(&k, &dir, None);
    assert_eq!(stage(&dir, "diarization")["state"], "failed");
    assert_eq!(stage(&dir, "embedding")["state"], "skipped");
    assert_eq!(
        stage(&dir, "merge")["state"],
        "done",
        "화자분리가 실패해도 결합은 한다"
    );
    let t = read(&dir, "transcript.json");
    assert_eq!(t["speakers"].as_array().unwrap().len(), 1);
    assert_eq!(t["utterances"][0]["speaker_confidence"], Value::Null);

    let env = Env::new();
    env.fake_json("fake-di", json!({"invalid": "missing_vector"}));
    let k = env.open();
    let dir = imported(&env, &k, 20.0);
    process(&k, &dir, None);
    assert_eq!(stage(&dir, "diarization")["state"], "done");
    let e = stage(&dir, "embedding");
    assert_eq!(
        (e["state"].as_str(), e["attempts"].as_u64()),
        (Some("failed"), Some(1))
    );
    assert!(e["error"].as_str().unwrap().contains("규약"));
    assert_eq!(
        stage(&dir, "merge")["state"],
        "done",
        "임베딩이 실패해도 결합은 끝나 있다"
    );
}

#[test]
fn stages_without_connectors_are_skipped_with_a_reason() {
    let mut env = Env::new();
    env.settings.connectors.diarization = None;
    env.settings.connectors.speaker_embedding = None;
    let k = env.open();
    let dir = imported(&env, &k, 20.0);
    let (report, _) = process(&k, &dir, None);
    assert_eq!(
        report.stages[&Stage::Diarization].state,
        StageState::Skipped
    );
    assert!(stage(&dir, "diarization")["error"]
        .as_str()
        .unwrap()
        .contains("커넥터"));
    assert_eq!(stage(&dir, "embedding")["state"], "skipped");
    assert_eq!(stage(&dir, "merge")["state"], "done");
    assert_eq!(
        read(&dir, "transcript.json")["speakers"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let mut env = Env::new();
    env.settings.connectors.transcription = None;
    let k = env.open();
    let dir = imported(&env, &k, 20.0);
    process(&k, &dir, None);
    assert_eq!(stage(&dir, "transcription")["state"], "failed");
    assert_eq!(stage(&dir, "merge")["state"], "pending");
}

#[test]
fn not_installed_or_not_ready_connectors_are_skipped() {
    let mut env = Env::new();
    env.settings.connectors.diarization = Some(kiroku_core::model::ConnectorSetting {
        name: "absent".into(),
        config: json!({}),
    });
    env.settings.connectors.speaker_embedding = Some(kiroku_core::model::ConnectorSetting {
        name: "fake-di".into(),
        config: json!({"ready": false}),
    });
    let k = env.open();
    let dir = imported(&env, &k, 20.0);
    process(&k, &dir, None);
    let d = stage(&dir, "diarization");
    assert_eq!(d["state"], "skipped");
    assert_eq!(d["connector"], "absent");
    assert!(d["error"].as_str().unwrap().contains("설치"));
    assert_eq!(stage(&dir, "embedding")["state"], "skipped");
    assert_eq!(stage(&dir, "merge")["state"], "done");

    let mut env = Env::new();
    env.settings.connectors.transcription = Some(kiroku_core::model::ConnectorSetting {
        name: "fake-tr".into(),
        config: json!({"ready": false}),
    });
    let k = env.open();
    let dir = imported(&env, &k, 20.0);
    process(&k, &dir, None);
    let t = stage(&dir, "transcription");
    assert_eq!(t["state"], "failed");
    assert!(t["error"].as_str().unwrap().contains("준비되지 않았습니다"));
    assert!(
        env.requests("fake-tr").is_empty(),
        "준비되지 않았으면 작업을 보내지 않는다"
    );
}

#[test]
fn skipped_stage_runs_once_connector_is_ready() {
    let mut env = Env::new();
    env.settings.connectors.diarization = Some(kiroku_core::model::ConnectorSetting {
        name: "fake-di".into(),
        config: json!({"ready_after_install": true}),
    });
    env.settings.connectors.speaker_embedding = env.settings.connectors.diarization.clone();
    let k = env.open();
    let dir = imported(&env, &k, 20.0);
    process(&k, &dir, None);
    assert_eq!(stage(&dir, "diarization")["state"], "skipped");

    let progress = std::sync::Mutex::new(0);
    k.install_connector("fake-di", &["model".to_string()], &|_| {
        *progress.lock().unwrap() += 1
    })
    .unwrap();
    assert_eq!(*progress.lock().unwrap(), 3);
    let (report, _) = process(&k, &dir, Some(Stage::Merge));
    assert_eq!(report.stages[&Stage::Diarization].state, StageState::Done);
    assert_eq!(
        read(&dir, "transcript.json")["speakers"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
}

#[test]
fn check_and_install_through_core() {
    let env = Env::new();
    let k = env.open();
    let r = k
        .check_connector("fake-tr", &json!({"ready_after_install": true}))
        .unwrap();
    assert!(!r.ready);
    assert!(r
        .items
        .iter()
        .any(|i| i.key == "model" && !i.ok && i.installable));
    assert_eq!(r.limits["terms_max_tokens"], 224);
    k.install_connector("fake-tr", &["model".into()], &|_| {})
        .unwrap();
    assert!(
        k.check_connector("fake-tr", &json!({"ready_after_install": true}))
            .unwrap()
            .ready
    );

    env.fake_json("fake-di", json!({}));
    let all = k.check_configured();
    assert_eq!(all.len(), 3);
    assert!(all
        .iter()
        .all(|c| c.report.as_ref().is_some_and(|r| r.ready)));

    let err = k.check_connector("nope", &json!({})).unwrap_err();
    assert_eq!(err.kind, connector::ConnectorErrorKind::NotInstalled);
}

#[test]
fn install_failure_is_reported() {
    let env = Env::new();
    let k = env.open();
    env.fake_json("fake-tr", json!({"install_fail": true}));
    let err = k.install_connector("fake-tr", &[], &|_| {}).unwrap_err();
    assert_eq!(err.kind, connector::ConnectorErrorKind::Reported);
}

#[test]
fn hello_problems_fail_the_stage() {
    let mut env = Env::new();
    env.fake_json("fake-tr", json!({"hello_protocol": 2}));
    let k = env.open();
    let dir = imported(&env, &k, 20.0);
    process(&k, &dir, None);
    let t = stage(&dir, "transcription");
    assert_eq!(t["state"], "failed");

    env.fake_json("fake-tr", json!({"hello_delay_ms": 3000}));
    env.opts.hello_timeout = std::time::Duration::from_millis(400);
    let k = env.open();
    let err = connector::check(k.paths(), k.run_options(), "fake-tr", &json!({})).unwrap_err();
    assert_eq!(err.kind, connector::ConnectorErrorKind::HelloTimeout);
    let err = {
        env.fake_json("fake-tr", json!({"hello_protocol": 2}));
        connector::check(k.paths(), k.run_options(), "fake-tr", &json!({})).unwrap_err()
    };
    assert_eq!(err.kind, connector::ConnectorErrorKind::ProtocolMismatch);
}

#[test]
fn options_reach_the_connector() {
    let mut env = Env::new();
    env.settings.transcription_terms = true;
    let k = env.open();
    k.store().ensure_project("시험").unwrap();
    k.store()
        .write_project_terms(
            "시험",
            &kiroku_core::model::Terms {
                terms: vec!["베타".into()],
                ..Default::default()
            },
        )
        .unwrap();
    k.store().person_for_name("김민수").unwrap();
    let dir = imported(&env, &k, 20.0);
    k.set_speaker_count_hint(&dir, Some(2)).unwrap();
    process(&k, &dir, None);
    let tr = &env.requests("fake-tr")[0];
    assert_eq!(tr["options"]["terms"], json!(["베타", "김민수"]));
    let di = env.requests("fake-di");
    let diar = di
        .iter()
        .find(|r| r["capability"] == "diarization")
        .unwrap();
    assert_eq!(diar["options"]["num_speakers"], 2);
    let t = read(&dir, "transcript.json");
    assert_eq!(t["speakers"].as_array().unwrap().len(), 2);
}

#[test]
fn changed_meeting_language_reaches_transcription_and_keeps_unknown_fields() {
    let env = Env::new();
    let k = env.open();
    let dir = imported(&env, &k, 10.0);
    let path = dir.join("meeting.json");
    let mut m = read(&dir, "meeting.json");
    m["from_the_future"] = json!({"n": 1});
    std::fs::write(&path, serde_json::to_vec(&m).unwrap()).unwrap();
    k.set_language(&dir, " en ").unwrap();
    let m = read(&dir, "meeting.json");
    assert_eq!(
        (m["language"].as_str(), m["from_the_future"]["n"].as_i64()),
        (Some("en"), Some(1))
    );
    assert!(!dir.join("meeting.json.tmp").exists());
    process(&k, &dir, None);
    assert_eq!(env.requests("fake-tr")[0]["options"]["language"], "en");
    assert_eq!(
        k.set_language(&dir, "  ").unwrap_err().kind(),
        kiroku_core::ErrorKind::InvalidInput
    );
}

#[test]
fn terms_are_not_sent_to_transcription_by_default() {
    let env = Env::new();
    assert!(!env.settings.transcription_terms);
    let k = env.open();
    k.store().person_for_name("김민수").unwrap();
    k.set_terms(None, &["베타".to_string()]).unwrap();
    assert_eq!(
        k.store().terms_for_transcription("시험"),
        vec!["김민수", "베타"],
        "목록을 만드는 함수는 그대로"
    );
    let dir = imported(&env, &k, 20.0);
    process(&k, &dir, None);
    assert_eq!(env.requests("fake-tr")[0]["options"]["terms"], json!([]));
}

#[test]
fn connectors_with_different_formats_each_get_their_own_conversion() {
    let env = Env::new();
    kiroku_core::testing::install_fake_connector(
        &env.paths.connectors_dir,
        "fake-di",
        &["diarization", "speaker_embedding"],
        8000,
        1,
    );
    let k = env.open();
    let dir = imported(&env, &k, 20.0);
    process(&k, &dir, None);
    assert_eq!(env.requests("fake-tr")[0]["audio"]["sample_rate"], 16000);
    assert_eq!(env.requests("fake-di")[0]["audio"]["sample_rate"], 8000);
}

#[test]
fn remerge_keeps_human_corrections() {
    let env = Env::new();
    let k = env.open();
    let dir = imported(&env, &k, 20.0);
    process(&k, &dir, None);
    k.edit_text(&dir, "u0001", "고친 문장입니다").unwrap();
    k.rename_speaker(&dir, "s1", "김민수").unwrap();
    k.edit_speaker(&dir, "u0002", "s1").unwrap();
    k.edit_text(&dir, "u0003", "곧 사라질 수정").unwrap();
    k.split_utterance(&dir, "u0004", 5).unwrap();

    let (report, _) = process(&k, &dir, Some(Stage::Merge));
    let mr = report.merge.expect("수정이 있으면 이음 결과를 돌려준다");
    assert_eq!((mr.unapplied_text, mr.unapplied_speaker), (0, 0));
    let archived = report.archived_transcript.unwrap();
    assert!(archived.starts_with(dir.join("analysis/prev")));
    assert!(archived
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("transcript."));
    assert!(archived.is_file());

    let t = read(&dir, "transcript.json");
    let u = t["utterances"].as_array().unwrap();
    assert_eq!(u.len(), 4, "나누기는 다시 적용하지 않는다");
    assert_eq!(u[0]["text"], "고친 문장입니다");
    assert_eq!(u[2]["text"], "곧 사라질 수정");
    assert_eq!(u[0]["speaker"], "s1");
    assert_eq!(u[1]["speaker"], "s1");
    assert_eq!(t["speakers"][0]["link"], "confirmed");
    assert!(t["speakers"][0]["person_id"]
        .as_str()
        .unwrap()
        .starts_with("p_"));
    assert_eq!(k.meeting_view(&dir).unwrap().speaker_names["s1"], "김민수");
}

#[test]
fn remerge_without_corrections_does_not_archive() {
    let env = Env::new();
    let k = env.open();
    let dir = imported(&env, &k, 20.0);
    process(&k, &dir, None);
    let (report, _) = process(&k, &dir, Some(Stage::Merge));
    assert!(report.merge.is_none() && report.archived_transcript.is_none());
    assert!(!dir.join("analysis/prev").exists());
}

#[test]
fn processing_a_meeting_that_is_still_recording_is_refused() {
    let env = Env::new();
    let k = env.open();
    let m = k
        .create_meeting(kiroku_core::manage::CreateMeeting {
            title: "녹음".into(),
            sample_rate: 48000,
            channels: 1,
            ..Default::default()
        })
        .unwrap();
    let err = k
        .process(&m.dir, ProcessOptions::default(), &|_| {})
        .unwrap_err();
    assert_eq!(err.kind(), kiroku_core::ErrorKind::InvalidState);
}
