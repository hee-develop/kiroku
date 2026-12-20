//! 커넥터 규약의 메시지와 결과 파일의 타입.
//!
//! 모든 파일 타입은 모르는 필드를 `extra`에 담아 다시 쓸 때 보존한다.

mod manifest;
mod message;
mod output;

pub use manifest::{AudioSpec, Capability, ConnectorManifest};
pub use message::{CheckItem, ErrorCode, Message, Request};
pub use output::{
    DiarSegment, DiarizationOutput, EmbeddingInput, EmbeddingOutput, EmbeddingSegment,
    EmbeddingVector, EmbeddingsFile, InputSegment, Segment, TranscriptionOutput, Word,
};

pub type Extra = serde_json::Map<String, serde_json::Value>;

/// 이 본체가 지원하는 규약 버전.
pub const PROTOCOL_VERSION: u32 = 1;

/// 결과 파일의 `schema` 값.
pub const OUTPUT_SCHEMA: u32 = 1;

/// 받는 쪽이 `hello`를 기다리는 시간(초).
pub const HELLO_TIMEOUT_SECS: u64 = 10;
