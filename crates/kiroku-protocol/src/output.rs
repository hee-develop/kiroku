use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::{Capability, Extra, OUTPUT_SCHEMA};

fn default_separator() -> String {
    " ".to_string()
}

fn check_common(
    schema: u32,
    capability: Capability,
    expected: Capability,
    model_id: &str,
) -> Result<(), String> {
    if schema != OUTPUT_SCHEMA {
        return Err(format!("schema 값이 {OUTPUT_SCHEMA}이 아닙니다({schema})"));
    }
    if capability != expected {
        return Err(format!("capability가 기대값({expected})과 다릅니다: {capability}"));
    }
    if model_id.trim().is_empty() {
        return Err("model_id가 비어 있습니다".into());
    }
    Ok(())
}

fn check_span(start: f64, end: f64, what: &str) -> Result<(), String> {
    if !start.is_finite() || !end.is_finite() || start < 0.0 || end < start {
        return Err(format!("{what}의 시간이 올바르지 않습니다({start}, {end})"));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub text: String,
    pub start: f64,
    pub end: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prob: Option<f64>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    pub start: f64,
    pub end: f64,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<Vec<Word>>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Segment {
    /// 단어가 하나라도 있을 때만 단어 목록을 돌려준다.
    pub fn words(&self) -> Option<&[Word]> {
        self.words.as_deref().filter(|w| !w.is_empty())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TranscriptionOutput {
    pub schema: u32,
    pub capability: Capability,
    pub model_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_sec: Option<f64>,
    #[serde(default = "default_separator")]
    pub word_separator: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terms_used: Option<u32>,
    pub segments: Vec<Segment>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl TranscriptionOutput {
    pub fn validate(&self) -> Result<(), String> {
        check_common(
            self.schema,
            self.capability,
            Capability::Transcription,
            &self.model_id,
        )?;
        let mut prev_start = f64::NEG_INFINITY;
        for (i, seg) in self.segments.iter().enumerate() {
            let what = format!("segments[{i}]");
            check_span(seg.start, seg.end, &what)?;
            if seg.start < prev_start {
                return Err(format!("{what}의 시작 시각이 순서대로 정렬되어 있지 않습니다"));
            }
            prev_start = seg.start;
            if seg.text.is_empty() || seg.text.trim() != seg.text {
                return Err(format!("{what}의 text가 비어 있거나 앞뒤에 공백이 있습니다"));
            }
            if let Some(words) = seg.words() {
                let mut texts = Vec::with_capacity(words.len());
                for (j, w) in words.iter().enumerate() {
                    check_span(w.start, w.end, &format!("{what}.words[{j}]"))?;
                    if let Some(p) = w.prob {
                        if !(0.0..=1.0).contains(&p) {
                            return Err(format!("{what}.words[{j}]의 prob가 0과 1 사이가 아닙니다"));
                        }
                    }
                    texts.push(w.text.as_str());
                }
                if texts.join(&self.word_separator) != seg.text {
                    return Err(format!("{what}의 words를 이어 붙인 문자열이 text와 다릅니다"));
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiarSegment {
    pub start: f64,
    pub end: f64,
    pub speaker: u32,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiarizationOutput {
    pub schema: u32,
    pub capability: Capability,
    pub model_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub num_speakers: Option<u32>,
    pub segments: Vec<DiarSegment>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl DiarizationOutput {
    pub fn validate(&self) -> Result<(), String> {
        check_common(
            self.schema,
            self.capability,
            Capability::Diarization,
            &self.model_id,
        )?;
        let mut prev_start = f64::NEG_INFINITY;
        for (i, seg) in self.segments.iter().enumerate() {
            let what = format!("segments[{i}]");
            check_span(seg.start, seg.end, &what)?;
            if seg.start < prev_start {
                return Err(format!("{what}의 시작 시각이 순서대로 정렬되어 있지 않습니다"));
            }
            prev_start = seg.start;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InputSegment {
    pub id: String,
    pub start: f64,
    pub end: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EmbeddingInput {
    pub audio_path: String,
    pub segments: Vec<InputSegment>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EmbeddingVector {
    pub id: String,
    pub vector: Option<Vec<f32>>,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EmbeddingOutput {
    pub schema: u32,
    pub capability: Capability,
    pub model_id: String,
    pub dim: usize,
    pub normalized: bool,
    pub vectors: Vec<EmbeddingVector>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl EmbeddingOutput {
    /// 입력의 모든 `id`가 한 번씩 있는지까지 본다.
    pub fn validate(&self, input: &[InputSegment]) -> Result<(), String> {
        check_common(
            self.schema,
            self.capability,
            Capability::SpeakerEmbedding,
            &self.model_id,
        )?;
        let wanted: HashSet<&str> = input.iter().map(|s| s.id.as_str()).collect();
        let mut seen = HashSet::new();
        for v in &self.vectors {
            if !wanted.contains(v.id.as_str()) {
                return Err(format!("요청하지 않은 id({})가 있습니다", v.id));
            }
            if !seen.insert(v.id.as_str()) {
                return Err(format!("id({})가 중복되었습니다", v.id));
            }
            if let Some(vec) = &v.vector {
                if vec.len() != self.dim {
                    return Err(format!(
                        "id({})의 벡터 길이가 dim({})과 다릅니다",
                        v.id, self.dim
                    ));
                }
                if vec.iter().any(|x| !x.is_finite()) {
                    return Err(format!("id({})의 벡터에 유한하지 않은 값이 있습니다", v.id));
                }
                if self.normalized {
                    let norm = vec
                        .iter()
                        .map(|x| f64::from(*x).powi(2))
                        .sum::<f64>()
                        .sqrt();
                    if (norm - 1.0).abs() > 0.01 {
                        return Err(format!("id({})의 벡터 길이가 1이 아닙니다({norm:.3})", v.id));
                    }
                }
            }
        }
        if let Some(missing) = input.iter().find(|s| !seen.contains(s.id.as_str())) {
            return Err(format!("id({})의 결과가 없습니다", missing.id));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EmbeddingSegment {
    pub id: String,
    pub start: f64,
    pub end: f64,
    pub speaker: u32,
}

/// `analysis/embeddings.<트랙>.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EmbeddingsFile {
    pub schema: u32,
    pub capability: Capability,
    pub model_id: String,
    pub dim: usize,
    pub normalized: bool,
    pub vectors: Vec<EmbeddingVector>,
    pub segments: Vec<EmbeddingSegment>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl EmbeddingsFile {
    pub fn new(output: EmbeddingOutput, segments: Vec<EmbeddingSegment>) -> Self {
        EmbeddingsFile {
            schema: output.schema,
            capability: output.capability,
            model_id: output.model_id,
            dim: output.dim,
            normalized: output.normalized,
            vectors: output.vectors,
            segments,
            extra: output.extra,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Message;
    use serde_json::json;

    fn transcription(words_text: &str) -> serde_json::Value {
        json!({"schema":1,"capability":"transcription","model_id":"m","segments":[
            {"start":0.0,"end":1.0,"text":"안녕 하세요","words":[
                {"text":"안녕","start":0.0,"end":0.4},{"text":words_text,"start":0.5,"end":1.0,"prob":0.9}]}]})
    }

    #[test]
    fn transcription_validates_and_keeps_unknown_fields() {
        let mut v = transcription("하세요");
        v["future"] = json!({"a": 1});
        v["segments"][0]["note"] = json!("x");
        let out: TranscriptionOutput = serde_json::from_value(v.clone()).unwrap();
        out.validate().unwrap();
        assert_eq!(out.word_separator, " ");
        let back = serde_json::to_value(&out).unwrap();
        assert_eq!(back["future"], json!({"a": 1}));
        assert_eq!(back["segments"][0]["note"], json!("x"));
    }

    #[test]
    fn transcription_rejects_word_mismatch_and_disorder() {
        let out: TranscriptionOutput = serde_json::from_value(transcription("하세여")).unwrap();
        assert!(out.validate().unwrap_err().contains("words"));
        let mut out: TranscriptionOutput = serde_json::from_value(transcription("하세요")).unwrap();
        out.segments.push(Segment {
            start: -1.0,
            end: 0.5,
            text: "a".into(),
            words: None,
            extra: Extra::new(),
        });
        assert!(out.validate().is_err());
    }

    #[test]
    fn embedding_requires_every_id_once() {
        let input = vec![
            InputSegment {
                id: "g0001".into(),
                start: 0.0,
                end: 1.0,
            },
            InputSegment {
                id: "g0002".into(),
                start: 1.0,
                end: 2.0,
            },
        ];
        let out: EmbeddingOutput = serde_json::from_value(json!({
            "schema":1,"capability":"speaker_embedding","model_id":"e","dim":2,"normalized":true,
            "vectors":[{"id":"g0001","vector":[0.6,0.8]}]
        }))
        .unwrap();
        assert!(out.validate(&input).unwrap_err().contains("g0002"));
    }

    #[test]
    fn unknown_message_type_is_tolerated() {
        let m: Message = serde_json::from_str(r#"{"type":"future_thing","x":1}"#).unwrap();
        assert_eq!(m, Message::Unknown);
        let m: Message =
            serde_json::from_str(r#"{"type":"error","id":"1","code":"brand_new","message":"x"}"#)
                .unwrap();
        assert!(matches!(
            m,
            Message::Error {
                code: crate::ErrorCode::Unknown,
                retryable: false,
                ..
            }
        ));
    }
}
