//! 화면이 쓰는 인자 이름(snake_case)과 오류 모양을 모의 런타임의 IPC로 확인한다.

mod common;

use common::*;
use kiroku_app_lib::register;
use serde_json::{json, Value};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{get_ipc_response, mock_builder, mock_context, noop_assets, INVOKE_KEY};
use tauri::webview::InvokeRequest;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

struct Harness {
    env: Env,
    webview: tauri::WebviewWindow<tauri::test::MockRuntime>,
    _app: tauri::App<tauri::test::MockRuntime>,
}

fn harness() -> Harness {
    harness_with(kiroku_app_lib::input::SamplesBackend::sine(16000, 1, 20.0))
}

fn harness_with(input: kiroku_app_lib::input::SamplesBackend) -> Harness {
    // 시험이 Finder나 시스템 설정을 실제로 열지 않게 한다.
    std::env::set_var("KIROKU_DEBUG_NO_OPEN", "1");
    let env = Env::with_input(input);
    let app = register(mock_builder()).build(mock_context(noop_assets())).unwrap();
    app.manage(env.service.clone());
    let webview = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default()).build().unwrap();
    Harness { env, webview, _app: app }
}

impl Harness {
    fn call(&self, cmd: &str, body: Value) -> Result<Value, Value> {
        let request = InvokeRequest {
            cmd: cmd.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: if cfg!(windows) { "http://tauri.localhost" } else { "tauri://localhost" }.parse().unwrap(),
            body: InvokeBody::Json(body),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        };
        get_ipc_response(&self.webview, request).map(|b| b.deserialize::<Value>().unwrap())
    }
}

#[test]
fn every_command_takes_snake_case_arguments_and_returns_spec_shapes() {
    let h = harness();
    assert_eq!(h.call("get_settings", json!({})).unwrap()["input_device"], Value::Null);
    let s = h.call("update_settings", json!({ "patch": { "input_device": "d", "language": "en" } })).unwrap();
    assert_eq!((s["input_device"].as_str(), s["language"].as_str()), (Some("d"), Some("en")));
    let s = h.call("update_settings", json!({ "patch": { "input_device": null, "language": "ko" } })).unwrap();
    assert_eq!(s["input_device"], Value::Null);
    assert_eq!(h.call("list_input_devices", json!({})).unwrap()[0]["is_default"], true);
    assert_eq!(h.call("get_recording_state", json!({})).unwrap(), Value::Null);

    let state = h.call("start_recording", json!({})).unwrap();
    assert_eq!(h.call("get_recording_state", json!({})).unwrap(), state);
    let err = h.call("start_recording", json!({})).unwrap_err();
    assert_eq!(err["code"], "already_recording");
    assert!(err["message"].as_str().unwrap().contains("녹음"));
    let id = h.call("stop_recording", json!({})).unwrap()["id"].as_str().unwrap().to_string();
    assert_eq!(id, state["meeting_id"]);
    h.env.wait_idle();

    assert_eq!(h.call("create_project", json!({ "name": "가" })).unwrap(), json!({ "name": "가", "meeting_count": 0 }));
    assert_eq!(h.call("create_project", json!({ "name": "가" })).unwrap_err()["code"], "already_exists");
    assert_eq!(h.call("list_projects", json!({})).unwrap().as_array().unwrap().len(), 2);
    let list =
        h.call("list_meetings", json!({ "project": "미분류", "from": "2000-01-01", "to": "2999-12-31" })).unwrap();
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(h.call("list_meetings", json!({})).unwrap().as_array().unwrap().len(), 1);

    let detail = h.call("get_meeting", json!({ "meeting_id": id })).unwrap();
    let u0 = detail["transcript"]["utterances"][0]["id"].as_str().unwrap().to_string();
    let speaker = detail["transcript"]["speakers"][0]["id"].as_str().unwrap().to_string();
    assert!(h.call("get_waveform", json!({ "meeting_id": id, "track": "mic" })).unwrap()["peaks"].is_array());
    assert_eq!(h.call("get_meeting", json!({ "meeting_id": "없음" })).unwrap_err()["code"], "not_found");

    let t = h.call("edit_utterance_text", json!({ "meeting_id": id, "utterance_id": u0, "text": "고침" })).unwrap();
    assert_eq!(t["utterances"][0]["text"], "고침");
    let t = h
        .call("edit_utterance_speaker", json!({ "meeting_id": id, "utterance_id": u0, "new_speaker_name": "새 사람" }))
        .unwrap();
    assert!(t["speakers"].as_array().unwrap().iter().any(|s| s["name"] == "새 사람"));
    let t = h
        .call("edit_utterance_speaker", json!({ "meeting_id": id, "utterance_id": u0, "speaker_id": speaker }))
        .unwrap();
    assert_eq!(t["utterances"][0]["speaker"], speaker.as_str());
    let t = h.call("rename_speaker", json!({ "meeting_id": id, "speaker_id": speaker, "name": "이름" })).unwrap();
    assert_eq!(t["speakers"][0]["name"], "이름");
    let text = t["utterances"][1]["text"].as_str().unwrap().to_string();
    let u1 = t["utterances"][1]["id"].as_str().unwrap().to_string();
    let at = text.chars().position(|c| c == ' ').unwrap() + 1;
    let t = h.call("split_utterance", json!({ "meeting_id": id, "utterance_id": u1, "at_char": at })).unwrap();
    assert_eq!(t["utterances"].as_array().unwrap().len(), 5);
    assert_eq!(h.call("set_reviewed", json!({ "meeting_id": id, "value": true })).unwrap()["speakers_reviewed"], true);
    assert_eq!(h.call("list_people", json!({})).unwrap().as_array().unwrap().len(), 2);

    let s = h.call("set_meeting_info", json!({ "meeting_id": id, "title": "제목", "project": "가" })).unwrap();
    assert_eq!((s["title"].as_str(), s["project"].as_str()), (Some("제목"), Some("가")));
    let s = h.call("set_meeting_info", json!({ "meeting_id": id, "title": "제목2" })).unwrap();
    assert_eq!(s["project"], "가");

    assert_eq!(h.call("set_terms", json!({ "terms": ["가나"] })).unwrap(), json!(["가나"]));
    assert_eq!(h.call("set_terms", json!({ "project": "가", "terms": ["다라"] })).unwrap(), json!(["다라"]));
    assert_eq!(h.call("get_terms", json!({})).unwrap(), json!(["가나"]));
    assert_eq!(h.call("get_terms", json!({ "project": "가" })).unwrap(), json!(["다라"]));

    assert!(h
        .call("export_text", json!({ "meeting_id": id, "format": "md" }))
        .unwrap()
        .as_str()
        .unwrap()
        .contains("고침"));
    assert_eq!(h.call("export_text", json!({ "meeting_id": id, "format": "x" })).unwrap_err()["code"], "invalid_input");

    let checks = h.call("check_connectors", json!({})).unwrap();
    assert_eq!(checks.as_array().unwrap().len(), 3);
    h.call("install_connector_items", json!({ "name": "fake-tr", "keys": ["model"] })).unwrap();

    let s = h.call("retry_processing", json!({ "meeting_id": id, "from_step": "merge" })).unwrap();
    assert!(s["steps"].is_object());
    h.env.wait_idle();
    let s = h.call("delete_audio", json!({ "meeting_id": id, "delete_voice_samples": false })).unwrap();
    assert_eq!(s["audio_state"], "deleted");
    assert_eq!(h.call("delete_meeting", json!({ "meeting_id": id })).unwrap(), Value::Null);
    assert_eq!(h.call("get_meeting", json!({ "meeting_id": id })).unwrap_err()["code"], "not_found");
}

#[test]
fn mic_permission_and_language_commands_are_registered_and_shaped() {
    use kiroku_app_lib::input::SamplesBackend;
    use kiroku_app_lib::platform::MicPermission;
    let input = SamplesBackend::sine(16000, 1, 20.0).with_permission(MicPermission::Undetermined);
    let h = harness_with(input.clone());

    let s = h.call("get_settings", json!({})).unwrap();
    assert_eq!((s["record_on_launch"].as_bool(), s["onboarding_done"].as_bool()), (Some(false), Some(false)));
    let s =
        h.call("update_settings", json!({ "patch": { "record_on_launch": true, "onboarding_done": true } })).unwrap();
    assert_eq!((s["record_on_launch"].as_bool(), s["onboarding_done"].as_bool()), (Some(true), Some(true)));

    assert_eq!(h.call("get_mic_permission", json!({})).unwrap(), "undetermined");
    // 가짜 입력은 권한 창을 띄우지 않고 지금 상태를 돌려준다
    assert_eq!(h.call("request_mic_permission", json!({})).unwrap(), "undetermined");
    assert_eq!(h.call("open_mic_settings", json!({})).unwrap(), Value::Null);
    let err = h.call("start_recording", json!({})).unwrap_err();
    assert_eq!(err["code"], "mic_permission");
    assert!(err["message"].as_str().unwrap().contains("마이크"));
    input.set_permission(MicPermission::Denied);
    assert_eq!(h.call("get_mic_permission", json!({})).unwrap(), "denied");
    assert_eq!(h.call("start_recording", json!({})).unwrap_err()["code"], "mic_permission");
    input.set_permission(MicPermission::Granted);
    assert_eq!(h.call("get_mic_permission", json!({})).unwrap(), "granted");

    assert_eq!(h.call("set_recording_language", json!({ "language": "en" })).unwrap_err()["code"], "invalid_state");
    let state = h.call("start_recording", json!({})).unwrap();
    assert_eq!(state["language"], "ko");
    assert_eq!(h.call("set_recording_language", json!({ "language": "" })).unwrap_err()["code"], "invalid_input");
    let next = h.call("set_recording_language", json!({ "language": "en" })).unwrap();
    assert_eq!((next["language"].as_str(), next["meeting_id"].as_str()), (Some("en"), state["meeting_id"].as_str()));
    assert_eq!(h.call("get_recording_state", json!({})).unwrap(), next);
    assert_eq!(h.call("get_settings", json!({})).unwrap()["language"], "en");
    h.call("stop_recording", json!({})).unwrap();
    h.env.wait_idle();

    std::fs::remove_dir_all(&h.env.paths.connectors_dir).unwrap();
    assert_eq!(h.call("reveal_connectors_folder", json!({})).unwrap(), Value::Null);
    assert!(h.env.paths.connectors_dir.is_dir());
}
