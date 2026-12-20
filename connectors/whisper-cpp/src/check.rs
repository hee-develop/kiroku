use crate::config::{model_id_for, Config};
use crate::runtime::{self, Runtime};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub const TERMS_MAX_TOKENS: u64 = 224;
pub const INSTALL_HINT: &str = "macOS에서는 `brew install whisper-cpp`로 설치하거나 config.binary_path에 whisper-cli 경로를 지정해 주세요.";

pub struct Evaluation {
    pub config: Option<Config>,
    pub runtime: Option<Runtime>,
    pub model_file: Option<PathBuf>,
    pub model_present: bool,
    pub items: Vec<Value>,
}

impl Evaluation {
    pub fn ready(&self) -> bool {
        self.items.iter().all(|i| i["ok"] == true)
    }

    pub fn model_id(&self) -> Option<String> {
        if self.ready() {
            self.model_file.as_deref().map(model_id_for)
        } else {
            None
        }
    }

    pub fn report(&self) -> Value {
        json!({
            "ready": self.ready(),
            "model_id": self.model_id(),
            "items": self.items,
            "limits": {"terms_max_tokens": TERMS_MAX_TOKENS},
        })
    }
}

fn item(key: &str, label: &str, ok: bool, detail: String, installable: bool, size: Option<u64>, source: Option<String>) -> Value {
    json!({
        "key": key,
        "label": label,
        "ok": ok,
        "detail": detail,
        "installable": installable,
        "size_bytes": size,
        "source": source,
    })
}

pub fn evaluate(config_value: Option<&Value>, data_dir: Option<&Path>) -> Evaluation {
    let mut eval = Evaluation { config: None, runtime: None, model_file: None, model_present: false, items: Vec::new() };
    let config = match Config::parse(config_value) {
        Ok(c) => c,
        Err(e) => {
            eval.items.push(item("config", "설정", false, e, false, None, None));
            return eval;
        }
    };
    eval.items.push(runtime_item(&config, data_dir, &mut eval.runtime));
    let model = model_item(&config, data_dir, &mut eval);
    eval.items.push(model);
    eval.config = Some(config);
    eval
}

fn runtime_item(config: &Config, data_dir: Option<&Path>, slot: &mut Option<Runtime>) -> Value {
    const LABEL: &str = "전사 런타임";
    let Some(path) = runtime::find(config.binary_path.as_deref(), data_dir) else {
        let detail = match &config.binary_path {
            Some(p) => format!("config.binary_path의 실행 파일을 찾을 수 없습니다: {}. {INSTALL_HINT}", p.display()),
            None => format!("whisper-cli를 찾을 수 없습니다. {INSTALL_HINT}"),
        };
        return item("runtime", LABEL, false, detail, false, None, None);
    };
    match runtime::probe(&path) {
        Err(e) => item("runtime", LABEL, false, e, false, None, None),
        Ok(rt) => {
            let version = rt.version.clone().unwrap_or_else(|| "버전 알 수 없음".into());
            let detail = if rt.usable() {
                format!("{version}, {}", rt.path.display())
            } else {
                format!(
                    "필요한 옵션이 없습니다: {}. 더 최신 버전의 whisper.cpp가 필요합니다({version}, {})",
                    rt.missing_options.join(", "),
                    rt.path.display()
                )
            };
            let ok = rt.usable();
            *slot = Some(rt);
            item("runtime", LABEL, ok, detail, false, None, None)
        }
    }
}

fn model_item(config: &Config, data_dir: Option<&Path>, eval: &mut Evaluation) -> Value {
    const LABEL: &str = "전사 모델";
    let file = match config.model_file(data_dir) {
        Ok(f) => f,
        Err(e) => return item("model", LABEL, false, e, false, None, None),
    };
    let present = file.metadata().map(|m| m.is_file() && m.len() > 0).unwrap_or(false);
    eval.model_file = Some(file.clone());
    eval.model_present = present;
    if present {
        return item("model", LABEL, true, file.display().to_string(), false, None, None);
    }
    if config.model_path.is_some() {
        let detail = format!("config.model_path의 파일이 없습니다: {}", file.display());
        return item("model", LABEL, false, detail, false, None, None);
    }
    item(
        "model",
        LABEL,
        false,
        format!("파일이 없습니다: {}", file.display()),
        true,
        config.model_size(),
        Some(config.model_url()),
    )
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    pub fn fake_runtime(dir: &Path, help: &str) -> PathBuf {
        let path = dir.join("whisper-cli");
        let script = format!(
            "#!/bin/sh\ncase \"$1\" in\n--version) echo 'whisper.cpp version: 9.9.9' >&2;;\n--help) cat <<'EOF'\n{help}\nEOF\n;;\nesac\n"
        );
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    pub const FULL_HELP: &str = "-mc N, --max-context N\n-ojf, --output-json-full\n--prompt PROMPT\n--carry-initial-prompt";

    #[test]
    fn ready_with_fake_runtime_and_model_path() {
        let dir = tempfile::tempdir().unwrap();
        let rt = fake_runtime(dir.path(), FULL_HELP);
        let model = dir.path().join("ggml-tiny.bin");
        std::fs::write(&model, b"x").unwrap();
        let cfg = json!({"binary_path": rt, "model_path": model});
        let eval = evaluate(Some(&cfg), Some(dir.path()));
        assert!(eval.ready());
        assert_eq!(eval.model_id().as_deref(), Some("whisper.cpp/ggml-tiny"));
        assert!(eval.items[0]["detail"].as_str().unwrap().starts_with("9.9.9, "));
        assert_eq!(eval.report()["limits"]["terms_max_tokens"], 224);
    }

    #[test]
    fn missing_option_fails_runtime() {
        let dir = tempfile::tempdir().unwrap();
        let rt = fake_runtime(dir.path(), "-mc N, --max-context N\n-oj, --output-json");
        let cfg = json!({"binary_path": rt});
        let eval = evaluate(Some(&cfg), Some(dir.path()));
        assert_eq!(eval.items[0]["ok"], false);
        assert!(eval.items[0]["detail"].as_str().unwrap().contains("-ojf, --prompt"));
        assert!(!eval.ready());
    }

    #[test]
    fn missing_known_model_is_installable_and_creates_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let rt = fake_runtime(dir.path(), FULL_HELP);
        let cfg = json!({"binary_path": rt, "model": "small"});
        let eval = evaluate(Some(&cfg), Some(dir.path()));
        let model = &eval.items[1];
        assert_eq!(model["ok"], false);
        assert_eq!(model["installable"], true);
        assert_eq!(model["size_bytes"], 487_601_967u64);
        assert_eq!(model["source"], "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.bin");
        assert!(!dir.path().join("models").exists());
        assert!(eval.model_id().is_none());
    }

    #[test]
    fn unknown_model_has_null_size() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = json!({"model": "tiny"});
        let eval = evaluate(Some(&cfg), Some(dir.path()));
        assert!(eval.items[1]["size_bytes"].is_null());
        assert_eq!(eval.items[1]["installable"], true);
    }

    #[test]
    fn model_path_without_file_is_not_installable() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = json!({"model_path": dir.path().join("nope.bin")});
        let eval = evaluate(Some(&cfg), Some(dir.path()));
        assert_eq!(eval.items[1]["installable"], false);
        assert!(eval.items[1]["source"].is_null());
    }

    #[test]
    fn missing_runtime_explains_install() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = json!({"binary_path": dir.path().join("none")});
        let eval = evaluate(Some(&cfg), Some(dir.path()));
        assert_eq!(eval.items[0]["ok"], false);
        assert_eq!(eval.items[0]["installable"], false);
        assert!(eval.items[0]["detail"].as_str().unwrap().contains("brew install whisper-cpp"));
    }

    #[test]
    fn invalid_config_is_reported() {
        let eval = evaluate(Some(&json!({"threads": -1})), None);
        assert!(!eval.ready());
        assert_eq!(eval.items[0]["key"], "config");
    }
}
