use serde_json::Value;
use std::path::{Path, PathBuf};

pub const DEFAULT_MODEL: &str = "large-v3";
pub const MODEL_BASE_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Config {
    pub binary_path: Option<PathBuf>,
    pub model: String,
    pub model_path: Option<PathBuf>,
    pub threads: Option<u32>,
}

impl Config {
    pub fn parse(value: Option<&Value>) -> Result<Config, String> {
        let empty = serde_json::Map::new();
        let map = match value {
            None | Some(Value::Null) => &empty,
            Some(Value::Object(m)) => m,
            Some(_) => return Err("config는 객체여야 합니다".into()),
        };
        let text = |key: &str| -> Result<Option<String>, String> {
            match map.get(key) {
                None | Some(Value::Null) => Ok(None),
                Some(Value::String(s)) if s.trim().is_empty() => Ok(None),
                Some(Value::String(s)) => Ok(Some(s.trim().to_string())),
                Some(_) => Err(format!("config.{key} 값은 문자열이어야 합니다")),
            }
        };
        let model = text("model")?.unwrap_or_else(|| DEFAULT_MODEL.to_string());
        if !valid_model_name(&model) {
            return Err(format!("config.model에 사용할 수 없는 문자가 있습니다: {model}"));
        }
        let model_path = match text("model_path")? {
            Some(p) if Path::new(&p).is_absolute() => Some(PathBuf::from(p)),
            Some(_) => return Err("config.model_path는 절대 경로여야 합니다".into()),
            None => None,
        };
        let threads = match map.get("threads") {
            None | Some(Value::Null) => None,
            Some(v) => match v.as_u64() {
                Some(n) if (1..=1024).contains(&n) => Some(n as u32),
                _ => return Err("config.threads는 1 이상의 정수여야 합니다".into()),
            },
        };
        Ok(Config {
            binary_path: text("binary_path")?.map(PathBuf::from),
            model,
            model_path,
            threads,
        })
    }

    pub fn model_file(&self, data_dir: Option<&Path>) -> Result<PathBuf, String> {
        if let Some(p) = &self.model_path {
            return Ok(p.clone());
        }
        let dir = data_dir.ok_or("KIROKU_CONNECTOR_DATA_DIR 환경 변수가 설정되어 있지 않습니다")?;
        Ok(dir.join("models").join(format!("ggml-{}.bin", self.model)))
    }

    pub fn model_url(&self) -> String {
        format!("{MODEL_BASE_URL}/ggml-{}.bin", self.model)
    }

    pub fn model_size(&self) -> Option<u64> {
        known_model_size(&self.model)
    }
}

pub fn valid_model_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('.')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

pub fn known_model_size(model: &str) -> Option<u64> {
    match model {
        "large-v3" => Some(3_095_033_483),
        "large-v3-turbo" => Some(1_624_555_275),
        "medium" => Some(1_533_763_059),
        "small" => Some(487_601_967),
        "base" => Some(147_951_465),
        _ => None,
    }
}

pub fn model_id_for(model_file: &Path) -> String {
    let stem = model_file
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    format!("whisper.cpp/{stem}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn defaults() {
        let c = Config::parse(None).unwrap();
        assert_eq!(c.model, "large-v3");
        assert_eq!(c.threads, None);
        let f = c.model_file(Some(Path::new("/data"))).unwrap();
        assert_eq!(f, PathBuf::from("/data/models/ggml-large-v3.bin"));
    }

    #[test]
    fn model_path_wins() {
        let c = Config::parse(Some(&json!({"model": "small", "model_path": "/m/ggml-foo.bin"}))).unwrap();
        assert_eq!(c.model_file(None).unwrap(), PathBuf::from("/m/ggml-foo.bin"));
        assert_eq!(model_id_for(&c.model_file(None).unwrap()), "whisper.cpp/ggml-foo");
    }

    #[test]
    fn rejects_bad_values() {
        assert!(Config::parse(Some(&json!({"threads": 0}))).is_err());
        assert!(Config::parse(Some(&json!({"threads": "4"}))).is_err());
        assert!(Config::parse(Some(&json!({"model": "../x"}))).is_err());
        assert!(Config::parse(Some(&json!({"model_path": "rel/x.bin"}))).is_err());
        assert!(Config::parse(Some(&json!("x"))).is_err());
    }

    #[test]
    fn unknown_keys_ignored_and_blank_means_default() {
        let c = Config::parse(Some(&json!({"zzz": 1, "model": "  ", "binary_path": ""}))).unwrap();
        assert_eq!(c.model, "large-v3");
        assert_eq!(c.binary_path, None);
    }

    #[test]
    fn known_sizes() {
        assert_eq!(known_model_size("large-v3-turbo"), Some(1_624_555_275));
        assert_eq!(known_model_size("tiny"), None);
    }
}
