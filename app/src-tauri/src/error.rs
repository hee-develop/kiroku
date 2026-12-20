//! 화면으로 넘기는 오류. `code`는 화면이 가르는 값이고 `message`는 사람이 읽는 한국어다.

use kiroku_core::{Error, ErrorKind};
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommandError {
    pub code: String,
    pub message: String,
}

pub type CommandResult<T> = std::result::Result<T, CommandError>;

impl CommandError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        CommandError { code: code.to_string(), message: message.into() }
    }

    pub fn invalid_input(message: impl Into<String>) -> Self {
        Self::new("invalid_input", message)
    }

    pub fn invalid_state(message: impl Into<String>) -> Self {
        Self::new("invalid_state", message)
    }
}

impl std::fmt::Display for CommandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for CommandError {}

fn code_of(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::Io => "io",
        ErrorKind::Format => "format",
        ErrorKind::NotFound => "not_found",
        ErrorKind::AlreadyExists => "already_exists",
        ErrorKind::InvalidInput => "invalid_input",
        ErrorKind::InvalidState => "invalid_state",
        ErrorKind::AudioDeleted => "audio_deleted",
        ErrorKind::Connector => "connector",
        ErrorKind::Audio => "audio",
        ErrorKind::Index => "index",
        ErrorKind::Trash => "trash",
    }
}

impl From<Error> for CommandError {
    fn from(e: Error) -> Self {
        CommandError::new(code_of(e.kind()), e.to_string())
    }
}

impl From<kiroku_core::connector::ConnectorError> for CommandError {
    fn from(e: kiroku_core::connector::ConnectorError) -> Self {
        CommandError::new("connector", e.to_string())
    }
}
