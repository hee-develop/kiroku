use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::model::Stage;

pub type Result<T> = std::result::Result<T, Error>;

/// 앱이 오류를 가르는 데 쓰는 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    Io,
    Format,
    NotFound,
    AlreadyExists,
    InvalidInput,
    InvalidState,
    AudioDeleted,
    Connector,
    Audio,
    Index,
    Trash,
}

/// 앱으로 넘기기 쉬운 오류 표현.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorInfo {
    pub kind: ErrorKind,
    pub message: String,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{context}: {source}")]
    Io {
        context: String,
        #[source]
        source: std::io::Error,
    },
    #[error("형식이 맞지 않는다({}): {message}", path.display())]
    Format { path: PathBuf, message: String },
    #[error("찾을 수 없다: {0}")]
    NotFound(String),
    #[error("이미 있다: {0}")]
    AlreadyExists(String),
    #[error("{0}")]
    InvalidInput(String),
    #[error("{0}")]
    InvalidState(String),
    #[error("음원이 지워진 회의라 {stage} 단계를 다시 할 수 없다")]
    AudioDeleted { stage: Stage },
    #[error(transparent)]
    Connector(#[from] crate::connector::ConnectorError),
    #[error("오디오 오류: {0}")]
    Audio(String),
    #[error("색인 오류: {0}")]
    Index(#[from] rusqlite::Error),
    #[error("휴지통으로 보내지 못했다({}): {message}", path.display())]
    Trash { path: PathBuf, message: String },
}

impl Error {
    pub fn kind(&self) -> ErrorKind {
        match self {
            Error::Io { .. } => ErrorKind::Io,
            Error::Format { .. } => ErrorKind::Format,
            Error::NotFound(_) => ErrorKind::NotFound,
            Error::AlreadyExists(_) => ErrorKind::AlreadyExists,
            Error::InvalidInput(_) => ErrorKind::InvalidInput,
            Error::InvalidState(_) => ErrorKind::InvalidState,
            Error::AudioDeleted { .. } => ErrorKind::AudioDeleted,
            Error::Connector(_) => ErrorKind::Connector,
            Error::Audio(_) => ErrorKind::Audio,
            Error::Index(_) => ErrorKind::Index,
            Error::Trash { .. } => ErrorKind::Trash,
        }
    }

    pub fn info(&self) -> ErrorInfo {
        ErrorInfo {
            kind: self.kind(),
            message: self.to_string(),
        }
    }

    pub fn io(context: impl Into<String>, source: std::io::Error) -> Self {
        Error::Io {
            context: context.into(),
            source,
        }
    }
}

pub(crate) trait IoContext<T> {
    fn ctx(self, what: &str, path: &std::path::Path) -> Result<T>;
}

impl<T> IoContext<T> for std::io::Result<T> {
    fn ctx(self, what: &str, path: &std::path::Path) -> Result<T> {
        self.map_err(|e| Error::io(format!("{what}({})", path.display()), e))
    }
}
