//! 시험용 가짜 커넥터. 동작은 커넥터 폴더의 `fake.json`과 요청의 `config`를 합친 값이 정한다.
//!
//! 주요 키: `ready`, `ready_after_install`, `hello_delay_ms`, `hello_protocol`, `fail_times`,
//! `fail_code`, `fail_retryable`, `crash_times`, `delay_ms`, `hang`, `invalid`, `segments`,
//! `diar_segments`, `install_fail`, `garbage_stdout`.

use std::fs;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use kiroku_protocol::Request;
use serde_json::{json, Map, Value};

fn emit(v: &Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{v}");
    let _ = out.flush();
}

fn data_dir() -> PathBuf {
    std::env::var_os("KIROKU_CONNECTOR_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn static_config() -> Map<String, Value> {
    let dir = std::env::var_os("KIROKU_CONNECTOR_DIR")
        .map(PathBuf::from)
        .unwrap_or_default();
    fs::read(dir.join("fake.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

fn merged(config: &Value) -> Map<String, Value> {
    let mut m = static_config();
    if let Some(o) = config.as_object() {
        for (k, v) in o {
            m.insert(k.clone(), v.clone());
        }
    }
    m
}

fn get_f(cfg: &Map<String, Value>, key: &str) -> Option<f64> {
    cfg.get(key).and_then(Value::as_f64)
}

fn get_b(cfg: &Map<String, Value>, key: &str, default: bool) -> bool {
    cfg.get(key).and_then(Value::as_bool).unwrap_or(default)
}

fn bump(name: &str) -> u64 {
    let path = data_dir().join(format!("count-{name}"));
    let n = fs::read_to_string(&path)
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(0)
        + 1;
    let _ = fs::write(&path, n.to_string());
    n
}

fn wav_info(path: &str) -> (u32, u16, u64) {
    let b = fs::read(path).unwrap_or_default();
    if b.len() < 44 {
        return (0, 0, 0);
    }
    let ch = u16::from_le_bytes([b[22], b[23]]);
    let rate = u32::from_le_bytes([b[24], b[25], b[26], b[27]]);
    let mut pos = 12;
    while pos + 8 <= b.len() {
        let size = u32::from_le_bytes([b[pos + 4], b[pos + 5], b[pos + 6], b[pos + 7]]) as u64;
        if &b[pos..pos + 4] == b"data" {
            let bytes = size.min((b.len() - pos - 8) as u64);
            return (rate, ch, bytes / (u64::from(ch.max(1)) * 2));
        }
        pos += 8 + size as usize + (size as usize & 1);
    }
    (rate, ch, 0)
}

fn write_atomic(path: &str, value: &Value) {
    let p = Path::new(path);
    let tmp = p.with_extension("tmp");
    fs::write(&tmp, serde_json::to_vec(value).unwrap()).unwrap();
    fs::rename(&tmp, p).unwrap();
}

fn default_segments(duration: f64) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    let mut t = 0.0;
    while t + 1.0 < duration {
        out.push((t, (t + 5.5).min(duration)));
        t += 6.0;
    }
    out
}

fn transcription(cfg: &Map<String, Value>, duration: f64, options: &Value) -> Value {
    let separator = " ";
    let segments = if let Some(s) = cfg.get("segments") {
        s.clone()
    } else {
        let no_words = get_b(cfg, "no_words", false);
        let list: Vec<Value> = default_segments(duration)
            .into_iter()
            .enumerate()
            .map(|(k, (s, e))| {
                let n = 5usize;
                let step = (e - s) / n as f64;
                let words: Vec<Value> = (0..n)
                    .map(|i| {
                        json!({"text": format!("말{k}-{i}"), "start": s + step * i as f64, "end": s + step * (i as f64 + 0.9), "prob": 0.9})
                    })
                    .collect();
                let text = (0..n).map(|i| format!("말{k}-{i}")).collect::<Vec<_>>().join(separator);
                if no_words {
                    json!({"start": s, "end": e, "text": text})
                } else {
                    json!({"start": s, "end": e, "text": text, "words": words})
                }
            })
            .collect();
        Value::Array(list)
    };
    let terms = options
        .get("terms")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    json!({
        "schema": 1, "capability": "transcription",
        "model_id": cfg.get("model_id").and_then(Value::as_str).unwrap_or("fake/transcription"),
        "language": options.get("language").cloned().unwrap_or(json!("auto")),
        "duration_sec": duration, "word_separator": separator, "terms_used": terms,
        "segments": segments
    })
}

fn diarization(cfg: &Map<String, Value>, duration: f64, options: &Value) -> Value {
    let wanted = options
        .get("num_speakers")
        .and_then(Value::as_u64)
        .unwrap_or(3)
        .max(1);
    let segments = if let Some(s) = cfg.get("diar_segments") {
        s.clone()
    } else {
        Value::Array(
            default_segments(duration)
                .into_iter()
                .enumerate()
                .map(|(k, (s, e))| json!({"start": s, "end": e, "speaker": k as u64 % wanted}))
                .collect(),
        )
    };
    json!({
        "schema": 1, "capability": "diarization",
        "model_id": cfg.get("model_id").and_then(Value::as_str).unwrap_or("fake/diarization"),
        "num_speakers": wanted, "segments": segments
    })
}

fn embedding(cfg: &Map<String, Value>, input: &Value) -> Value {
    let vectors: Vec<Value> = input["segments"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|s| {
            let start = s["start"].as_f64().unwrap_or(0.0);
            let end = s["end"].as_f64().unwrap_or(0.0);
            if end - start < 0.5 {
                return json!({"id": s["id"], "vector": null, "reason": "too_short"});
            }
            let raw = [start.sin(), start.cos(), (start * 0.5).sin(), 0.25];
            let norm = raw.iter().map(|x| x * x).sum::<f64>().sqrt();
            json!({"id": s["id"], "vector": raw.iter().map(|x| x / norm).collect::<Vec<_>>(), "reason": null})
        })
        .collect();
    json!({
        "schema": 1, "capability": "speaker_embedding",
        "model_id": cfg.get("model_id").and_then(Value::as_str).unwrap_or("fake/embedding"),
        "dim": 4, "normalized": true, "vectors": vectors
    })
}

fn handle_job(
    id: &str,
    capability: &str,
    input: &Value,
    options: &Value,
    output_path: &str,
    config: &Value,
) {
    let cfg = merged(config);
    let audio_path = input["audio_path"].as_str().unwrap_or("");
    let (rate, ch, frames) = wav_info(audio_path);
    let duration = if rate > 0 {
        frames as f64 / f64::from(rate)
    } else {
        0.0
    };
    let log = json!({"capability": capability, "options": options, "config": config, "audio": {"sample_rate": rate, "channels": ch, "frames": frames}, "input": input});
    if let Ok(mut f) = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(data_dir().join("requests.jsonl"))
    {
        let _ = writeln!(f, "{log}");
    }
    emit(&json!({"type": "progress", "id": id, "fraction": 0.1, "message": "시작"}));

    let n = bump(&format!("job-{capability}"));
    if n <= get_f(&cfg, "crash_times").unwrap_or(0.0) as u64 {
        std::process::exit(3);
    }
    if n <= get_f(&cfg, "fail_times").unwrap_or(0.0) as u64 {
        emit(&json!({
            "type": "error", "id": id,
            "code": cfg.get("fail_code").and_then(Value::as_str).unwrap_or("runtime_failed"),
            "message": "시험용 실패",
            "retryable": get_b(&cfg, "fail_retryable", true)
        }));
        return;
    }
    if get_b(&cfg, "hang", false) {
        loop {
            std::thread::sleep(Duration::from_secs(3600));
        }
    }
    if let Some(ms) = get_f(&cfg, "delay_ms") {
        std::thread::sleep(Duration::from_millis(ms as u64));
    }
    if cfg.get("invalid").and_then(Value::as_str) == Some("garbage_stdout") {
        println!("이것은 규약 메시지가 아닙니다");
        return;
    }

    let mut out = match capability {
        "transcription" => transcription(&cfg, duration, options),
        "diarization" => diarization(&cfg, duration, options),
        _ => embedding(&cfg, input),
    };
    let invalid = cfg.get("invalid").and_then(Value::as_str).unwrap_or("none");
    match invalid {
        "bad_schema" => out["schema"] = json!(2),
        "wrong_capability" => out["capability"] = json!("diarization"),
        "no_model_id" => out["model_id"] = json!(""),
        "bad_words" => {
            if let Some(w) = out.pointer_mut("/segments/0/words/0/text") {
                *w = json!("어긋남");
            }
        }
        "unsorted" => {
            if let Some(a) = out["segments"].as_array_mut() {
                a.reverse();
            }
        }
        "missing_vector" => {
            if let Some(a) = out["vectors"].as_array_mut() {
                a.pop();
            }
        }
        _ => {}
    }
    match invalid {
        "missing_file" => {}
        "garbage_file" => fs::write(output_path, b"not json").unwrap(),
        _ => write_atomic(output_path, &out),
    }
    emit(&json!({"type": "progress", "id": id, "fraction": 1.0, "message": "완료"}));
    emit(
        &json!({"type": "result", "id": id, "output_path": output_path, "model_id": out["model_id"]}),
    );
}

fn handle_check(id: &str, config: &Value) {
    let cfg = merged(config);
    let installed = data_dir().join("installed").exists();
    let ready = if get_b(&cfg, "ready_after_install", false) {
        installed
    } else {
        get_b(&cfg, "ready", true)
    };
    emit(&json!({
        "type": "check_result", "id": id, "ready": ready,
        "model_id": if ready { json!("fake/model") } else { Value::Null },
        "items": [
            {"key": "runtime", "label": "런타임", "ok": true, "detail": "있음", "installable": false, "size_bytes": null, "source": null},
            {"key": "model", "label": "모델", "ok": ready, "detail": if ready { "있음" } else { "파일이 없습니다" }, "installable": true, "size_bytes": 1024, "source": "https://example.invalid/model.bin"}
        ],
        "limits": {"terms_max_tokens": 224}
    }));
}

fn handle_install(id: &str, config: &Value) {
    let cfg = merged(config);
    for i in 1..=3 {
        emit(
            &json!({"type": "progress", "id": id, "fraction": f64::from(i) / 3.0, "message": format!("다운로드 중 {i}/3")}),
        );
    }
    if get_b(&cfg, "install_fail", false) {
        emit(
            &json!({"type": "error", "id": id, "code": "runtime_failed", "message": "설치 실패", "retryable": false}),
        );
        return;
    }
    let _ = fs::write(data_dir().join("installed"), "1");
    emit(&json!({"type": "install_result", "id": id, "ok": true}));
}

fn main() {
    let cfg = static_config();
    if let Some(ms) = get_f(&cfg, "hello_delay_ms") {
        std::thread::sleep(Duration::from_millis(ms as u64));
    }
    let capabilities = cfg.get("capabilities").cloned().unwrap_or(json!([
        "transcription",
        "diarization",
        "speaker_embedding"
    ]));
    emit(&json!({
        "type": "hello",
        "protocol": get_f(&cfg, "hello_protocol").unwrap_or(1.0) as u32,
        "name": "fake", "version": "0.1.0", "capabilities": capabilities,
        "audio": {"container": "wav", "encoding": "pcm_s16le", "sample_rate": 16000, "channels": 1}
    }));
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<Request>(&line) {
            Ok(Request::Check { id, config }) => handle_check(&id, &config),
            Ok(Request::Install { id, config, .. }) => handle_install(&id, &config),
            Ok(Request::Job {
                id,
                capability,
                input,
                options,
                output_path,
                config,
            }) => {
                handle_job(
                    &id,
                    capability.as_str(),
                    &input,
                    &options,
                    &output_path,
                    &config,
                );
            }
            Ok(Request::Shutdown) => break,
            Err(_) => {
                let id = serde_json::from_str::<Value>(&line)
                    .ok()
                    .and_then(|v| v["id"].as_str().map(str::to_string));
                emit(
                    &json!({"type": "error", "id": id, "code": "unsupported", "message": "알 수 없는 요청입니다", "retryable": false}),
                );
            }
        }
    }
}
