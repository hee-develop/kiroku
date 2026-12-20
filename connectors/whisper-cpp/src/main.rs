use kiroku_whisper_cpp::{check, install, job, protocol};
use protocol::{emit, error, Failure};
use serde_json::{json, Value};
use std::io::BufRead;
use std::path::PathBuf;

fn main() {
    let data_dir = std::env::var_os("KIROKU_CONNECTOR_DATA_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    emit(&protocol::hello());

    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let request: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                emit(&error(&Value::Null, &Failure::new("internal", format!("요청을 읽을 수 없습니다: {e}"), false)));
                continue;
            }
        };
        let id = request.get("id").cloned().unwrap_or(Value::Null);
        match request["type"].as_str() {
            Some("shutdown") => break,
            Some("check") => {
                let eval = check::evaluate(request.get("config"), data_dir.as_deref());
                let mut report = eval.report();
                report["type"] = json!("check_result");
                report["id"] = id;
                emit(&report);
            }
            Some("install") => {
                let mut send = |fraction: Option<f64>, message: &str| emit(&protocol::progress(&id, fraction, message));
                match install::run(&request, data_dir.as_deref(), &mut send) {
                    Ok(()) => emit(&json!({"type": "install_result", "id": id, "ok": true})),
                    Err(f) => emit(&error(&id, &f)),
                }
            }
            Some("job") => {
                let mut send = |fraction: Option<f64>, message: &str| emit(&protocol::progress(&id, fraction, message));
                match job::run(&request, data_dir.as_deref(), &mut send) {
                    Ok(outcome) => emit(&job::result_json(&id, &outcome)),
                    Err(f) => emit(&error(&id, &f)),
                }
            }
            other => {
                let name = other.unwrap_or("(없음)");
                emit(&error(&id, &Failure::new("unsupported", format!("지원하지 않는 요청입니다: {name}"), false)));
            }
        }
    }
}
