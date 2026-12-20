use serde::{Deserialize, Serialize};

use crate::Extra;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    Transcription,
    Diarization,
    SpeakerEmbedding,
}

impl Capability {
    pub const ALL: [Capability; 3] = [
        Capability::Transcription,
        Capability::Diarization,
        Capability::SpeakerEmbedding,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Capability::Transcription => "transcription",
            Capability::Diarization => "diarization",
            Capability::SpeakerEmbedding => "speaker_embedding",
        }
    }

    pub fn label_ko(self) -> &'static str {
        match self {
            Capability::Transcription => "전사",
            Capability::Diarization => "화자 분리",
            Capability::SpeakerEmbedding => "화자 임베딩",
        }
    }
}

impl std::fmt::Display for Capability {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioSpec {
    pub container: String,
    pub encoding: String,
    pub sample_rate: u32,
    pub channels: u16,
    #[serde(flatten)]
    pub extra: Extra,
}

impl AudioSpec {
    pub fn wav_s16(sample_rate: u32, channels: u16) -> Self {
        AudioSpec {
            container: "wav".into(),
            encoding: "pcm_s16le".into(),
            sample_rate,
            channels,
            extra: Extra::new(),
        }
    }

    /// 규약 1이 허용하는 형식인지.
    pub fn is_supported(&self) -> bool {
        self.container == "wav"
            && self.encoding == "pcm_s16le"
            && self.sample_rate > 0
            && self.channels > 0
    }
}

/// `connector.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConnectorManifest {
    pub name: String,
    pub version: String,
    pub protocol: u32,
    /// 모르는 기능 이름도 그대로 담는다.
    pub capabilities: Vec<String>,
    pub command: Vec<String>,
    pub audio: AudioSpec,
    #[serde(flatten)]
    pub extra: Extra,
}

impl ConnectorManifest {
    pub fn supports(&self, capability: Capability) -> bool {
        self.capabilities.iter().any(|c| c == capability.as_str())
    }

    /// 이름이 영문 소문자, 숫자, 하이픈으로만 이뤄졌는지.
    pub fn is_valid_name(name: &str) -> bool {
        !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    }
}
