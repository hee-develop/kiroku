use serde_json::{json, Value};
use std::io::Write;

pub const PROTOCOL: u64 = 1;
pub const NAME: &str = "whisper-cpp";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone)]
pub struct Failure {
    pub code: &'static str,
    pub message: String,
    pub retryable: bool,
}

impl Failure {
    pub fn new(code: &'static str, message: impl Into<String>, retryable: bool) -> Self {
        Failure { code, message: message.into(), retryable }
    }
    pub fn not_ready(message: impl Into<String>) -> Self {
        Self::new("not_ready", message, false)
    }
    pub fn invalid_input(message: impl Into<String>) -> Self {
        Self::new("invalid_input", message, false)
    }
    pub fn runtime_failed(message: impl Into<String>, retryable: bool) -> Self {
        Self::new("runtime_failed", message, retryable)
    }
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new("internal", message, false)
    }
}

pub fn emit(value: &Value) {
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let _ = writeln!(out, "{value}");
    let _ = out.flush();
}

pub fn hello() -> Value {
    json!({
        "type": "hello",
        "protocol": PROTOCOL,
        "name": NAME,
        "version": VERSION,
        "capabilities": ["transcription"],
        "audio": {"container": "wav", "encoding": "pcm_s16le", "sample_rate": 16000, "channels": 1},
    })
}

pub fn progress(id: &Value, fraction: Option<f64>, message: &str) -> Value {
    json!({"type": "progress", "id": id, "fraction": fraction, "message": message})
}

pub fn error(id: &Value, failure: &Failure) -> Value {
    json!({
        "type": "error",
        "id": id,
        "code": failure.code,
        "message": failure.message,
        "retryable": failure.retryable,
    })
}

pub fn log(message: &str) {
    eprintln!("[whisper-cpp] {message}");
}
