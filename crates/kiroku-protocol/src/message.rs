use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{AudioSpec, Capability, Extra};

/// 본체가 커넥터에 보내는 요청.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Request {
    Check {
        id: String,
        #[serde(default)]
        config: Value,
    },
    Install {
        id: String,
        keys: Vec<String>,
        #[serde(default)]
        config: Value,
    },
    Job {
        id: String,
        capability: Capability,
        input: Value,
        #[serde(default)]
        options: Value,
        output_path: String,
        #[serde(default)]
        config: Value,
    },
    Shutdown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    NotReady,
    InvalidInput,
    Unsupported,
    RuntimeFailed,
    Internal,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckItem {
    pub key: String,
    pub label: String,
    pub ok: bool,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub installable: bool,
    #[serde(default)]
    pub size_bytes: Option<u64>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// 커넥터가 본체에 보내는 메시지.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Message {
    Hello {
        protocol: u32,
        name: String,
        version: String,
        #[serde(default)]
        capabilities: Vec<String>,
        #[serde(default)]
        audio: Option<AudioSpec>,
    },
    CheckResult {
        id: String,
        ready: bool,
        #[serde(default)]
        model_id: Option<String>,
        #[serde(default)]
        items: Vec<CheckItem>,
        #[serde(default)]
        limits: Extra,
    },
    InstallResult {
        id: String,
        ok: bool,
    },
    Result {
        id: String,
        output_path: String,
        #[serde(default)]
        model_id: Option<String>,
    },
    Progress {
        id: String,
        #[serde(default)]
        fraction: Option<f64>,
        #[serde(default)]
        message: Option<String>,
    },
    Error {
        #[serde(default)]
        id: Option<String>,
        code: ErrorCode,
        message: String,
        #[serde(default)]
        retryable: bool,
    },
    /// 모르는 `type`의 메시지. 무시한다.
    #[serde(other)]
    Unknown,
}

impl Message {
    pub fn request_id(&self) -> Option<&str> {
        match self {
            Message::CheckResult { id, .. }
            | Message::InstallResult { id, .. }
            | Message::Result { id, .. }
            | Message::Progress { id, .. } => Some(id),
            Message::Error { id, .. } => id.as_deref(),
            Message::Hello { .. } | Message::Unknown => None,
        }
    }
}
