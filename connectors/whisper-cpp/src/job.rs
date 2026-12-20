use crate::check::evaluate;
use crate::config::model_id_for;
use crate::protocol::{log, Failure};
use crate::terms;
use crate::transcript;
use crate::wav;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

pub struct JobOutcome {
    pub output_path: PathBuf,
    pub model_id: String,
}

struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(None)) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

struct TempJson(PathBuf);

impl Drop for TempJson {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub fn parse_prompt_tokens(line: &str) -> Option<usize> {
    let (_, rest) = line.split_once("initial prompt is too long (")?;
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

fn probe_prompt_tokens(
    runtime: &crate::runtime::Runtime,
    model_file: &Path,
    lang: &str,
    prompt: &str,
    threads: Option<u32>,
    scratch: &Path,
) -> Result<usize, Failure> {
    let silence = PathBuf::from(format!("{}-probe.wav", scratch.display()));
    let _cleanup = TempJson(silence.clone());
    std::fs::write(&silence, wav::silence(16000)).map_err(|e| Failure::internal(format!("임시 파일을 쓸 수 없습니다: {e}")))?;
    let mut cmd = Command::new(&runtime.path);
    cmd.arg("-m").arg(model_file).arg("-f").arg(&silence);
    cmd.args(["-l", lang, "-mc", "2", "-bs", "1", "-bo", "1", "-nt", "--prompt", prompt, crate::runtime::CARRY_OPTION]);
    if let Some(t) = threads {
        cmd.args(["-t", &t.to_string()]);
    }
    let output = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| Failure::runtime_failed(format!("런타임을 실행할 수 없습니다: {e}"), false))?;
    if !output.status.success() {
        return Err(Failure::runtime_failed(
            format!("프롬프트 길이 확인이 비정상 종료되었습니다({})", output.status),
            true,
        ));
    }
    let text = String::from_utf8_lossy(&output.stderr);
    Ok(text.lines().find_map(parse_prompt_tokens).unwrap_or(1))
}

pub fn parse_progress(line: &str) -> Option<f64> {
    let (_, rest) = line.split_once("progress =")?;
    let digits: String = rest.trim_start().chars().take_while(|c| c.is_ascii_digit()).collect();
    let pct: f64 = digits.parse().ok()?;
    Some((pct / 100.0).clamp(0.0, 1.0))
}

fn absolute_path(value: &Value, what: &str) -> Result<PathBuf, Failure> {
    let s = value
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Failure::invalid_input(format!("{what} 값이 없습니다")))?;
    let p = Path::new(s);
    if !p.is_absolute() {
        return Err(Failure::invalid_input(format!("{what} 값은 절대 경로여야 합니다")));
    }
    Ok(p.to_path_buf())
}

fn string_list(value: &Value) -> Result<Vec<String>, Failure> {
    match value {
        Value::Null => Ok(Vec::new()),
        Value::Array(items) => items
            .iter()
            .map(|v| {
                v.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| Failure::invalid_input("options.terms는 문자열 배열이어야 합니다"))
            })
            .collect(),
        _ => Err(Failure::invalid_input("options.terms는 문자열 배열이어야 합니다")),
    }
}

fn language(options: &Value) -> Result<String, Failure> {
    match &options["language"] {
        Value::Null => Ok("auto".into()),
        Value::String(s) if !s.trim().is_empty() => {
            let s = s.trim().to_ascii_lowercase();
            if s.chars().all(|c| c.is_ascii_alphabetic() || c == '-') {
                Ok(s)
            } else {
                Err(Failure::invalid_input(format!("options.language 값이 올바르지 않습니다: {s}")))
            }
        }
        _ => Err(Failure::invalid_input("options.language는 문자열이어야 합니다")),
    }
}

pub fn run(
    request: &Value,
    data_dir: Option<&Path>,
    progress: &mut dyn FnMut(Option<f64>, &str),
) -> Result<JobOutcome, Failure> {
    if request["capability"] != "transcription" {
        return Err(Failure::new("unsupported", "transcription만 지원합니다", false));
    }
    let audio_path = absolute_path(&request["input"]["audio_path"], "input.audio_path")?;
    let output_path = absolute_path(&request["output_path"], "output_path")?;
    if !audio_path.is_file() {
        return Err(Failure::invalid_input(format!("오디오 파일을 찾을 수 없습니다: {}", audio_path.display())));
    }
    let lang = language(&request["options"])?;
    let term_list = string_list(&request["options"]["terms"])?;
    let wav_info = wav::inspect(&audio_path).map_err(Failure::invalid_input)?;

    let eval = evaluate(request.get("config"), data_dir);
    if eval.config.is_none() {
        let detail = eval.items[0]["detail"].as_str().unwrap_or("").to_string();
        return Err(Failure::invalid_input(detail));
    }
    if !eval.ready() {
        let reasons: Vec<String> = eval
            .items
            .iter()
            .filter(|i| i["ok"] != true)
            .map(|i| format!("{}: {}", i["label"].as_str().unwrap_or(""), i["detail"].as_str().unwrap_or("")))
            .collect();
        return Err(Failure::not_ready(reasons.join(" / ")));
    }
    let (Some(config), Some(runtime), Some(model_file)) = (eval.config.as_ref(), eval.runtime.as_ref(), eval.model_file.as_ref()) else {
        return Err(Failure::internal("점검 결과가 비어 있습니다"));
    };
    let model_id = model_id_for(model_file);

    let base = std::env::temp_dir().join(format!(
        "kiroku-whisper-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let json_path = PathBuf::from(format!("{}.json", base.display()));
    let _cleanup = TempJson(json_path.clone());

    let mut selected = terms::select(&term_list);
    if selected.used > 0 && !runtime.has_carry_prompt {
        log(&format!("런타임에 {} 옵션이 없어 고유명사를 사용하지 않습니다", crate::runtime::CARRY_OPTION));
        selected = terms::SelectedTerms { prompt: String::new(), used: 0 };
    }
    let mut max_context = 0u64;
    let mut budget = terms::PROMPT_BUDGET;
    for _ in 0..4 {
        if selected.used == 0 {
            break;
        }
        let tokens = probe_prompt_tokens(runtime, model_file, &lang, &selected.prompt, config.threads, &base)? as u64;
        if tokens <= terms::PROMPT_BUDGET {
            max_context = (tokens + 1).max(2);
            log(&format!("고유명사 {}개, 프롬프트 {tokens}토큰, -mc {max_context}", selected.used));
            break;
        }
        log(&format!("프롬프트가 {tokens}토큰이라 길이를 줄입니다"));
        budget = budget.saturating_sub(tokens - terms::PROMPT_BUDGET + 1);
        selected = terms::select_within(&term_list, budget);
    }
    if selected.used > 0 && max_context == 0 {
        selected = terms::SelectedTerms { prompt: String::new(), used: 0 };
        log("프롬프트 길이를 맞추지 못해 고유명사를 사용하지 않습니다");
    }

    let mut cmd = Command::new(&runtime.path);
    cmd.arg("-m").arg(model_file).arg("-f").arg(&audio_path);
    cmd.args(["-l", &lang, "-mc", &max_context.to_string(), "-bs", "5", "-bo", "5", "-ojf", "-pp"]);
    cmd.arg("-of").arg(&base);
    if let Some(t) = config.threads {
        cmd.args(["-t", &t.to_string()]);
    }
    let dtw_preset = if runtime.has_dtw && runtime.has_no_flash_attn { crate::dtw::preset_for(model_file) } else { None };
    match dtw_preset {
        Some(preset) => {
            log(&format!("단어 시각: DTW({preset})"));
            cmd.args(["-nfa", "-dtw", preset]);
        }
        None => log("단어 시각: 런타임 기본 토큰 시각(DTW를 사용할 수 없는 모델 또는 런타임)"),
    }
    if selected.used > 0 {
        cmd.args(["--prompt", &selected.prompt]);
        if runtime.has_carry_prompt {
            cmd.arg(crate::runtime::CARRY_OPTION);
        }
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut child = ChildGuard(
        cmd.spawn()
            .map_err(|e| Failure::runtime_failed(format!("런타임을 실행할 수 없습니다: {e}"), false))?,
    );
    log(&format!("전사 시작: 고유명사 {}개", selected.used));
    progress(Some(0.0), "전사 시작");

    let stderr = child.0.stderr.take().ok_or_else(|| Failure::internal("런타임 표준 오류를 열 수 없습니다"))?;
    let mut reader = BufReader::new(stderr);
    let mut tail: Vec<String> = Vec::new();
    let mut last_sent = -1.0f64;
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let line = String::from_utf8_lossy(&buf).trim().to_string();
        if line.is_empty() {
            continue;
        }
        if let Some(f) = parse_progress(&line) {
            if f > last_sent {
                last_sent = f;
                progress(Some(f.min(0.99)), "전사 중");
            }
            continue;
        }
        if line.contains("initial prompt is too long") {
            log(&format!("런타임 경고: {line}"));
        }
        tail.push(line);
        if tail.len() > 8 {
            tail.remove(0);
        }
    }
    let status = child
        .0
        .wait()
        .map_err(|e| Failure::runtime_failed(format!("런타임 종료를 확인할 수 없습니다: {e}"), true))?;
    if !status.success() {
        let shown: Vec<&str> = tail.iter().rev().take(3).rev().map(String::as_str).collect();
        return Err(Failure::runtime_failed(
            format!("런타임이 비정상 종료되었습니다({status}): {}", shown.join(" | ")),
            true,
        ));
    }

    let bytes = std::fs::read(&json_path)
        .map_err(|e| Failure::runtime_failed(format!("런타임이 결과 파일을 생성하지 않았습니다: {e}"), true))?;
    let parsed = transcript::parse(&bytes, dtw_preset.is_some()).map_err(|e| Failure::runtime_failed(e, false))?;
    let segments = transcript::clean(parsed.segments);
    let language_out = parsed.language.unwrap_or_else(|| lang.clone());
    let output = transcript::to_output(&model_id, &language_out, wav_info.duration_sec, selected.used, &segments);
    write_atomic(&output_path, &output)?;
    progress(Some(1.0), "전사 완료");
    Ok(JobOutcome { output_path, model_id })
}

fn write_atomic(path: &Path, value: &Value) -> Result<(), Failure> {
    let tmp = PathBuf::from(format!("{}.tmp-{}", path.display(), std::process::id()));
    let body = serde_json::to_vec_pretty(value).map_err(|e| Failure::internal(e.to_string()))?;
    std::fs::write(&tmp, body).map_err(|e| Failure::internal(format!("결과 파일을 쓸 수 없습니다: {e}")))?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        Failure::internal(format!("결과 파일 이름을 변경할 수 없습니다: {e}"))
    })
}

pub fn result_json(id: &Value, outcome: &JobOutcome) -> Value {
    json!({"type": "result", "id": id, "output_path": outcome.output_path, "model_id": outcome.model_id})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check::tests::{fake_runtime, FULL_HELP};

    fn request(extra: Value) -> Value {
        let mut base = json!({"type": "job", "id": "1", "capability": "transcription", "options": {}, "config": {}});
        for (k, v) in extra.as_object().unwrap() {
            base[k] = v.clone();
        }
        base
    }

    fn run_quiet(req: &Value, data: &Path) -> Result<JobOutcome, Failure> {
        run(req, Some(data), &mut |_, _| {})
    }

    #[test]
    fn prompt_warning_line() {
        let line = "whisper_full_with_state: initial prompt is too long (18 tokens), will use only the last 1 tokens";
        assert_eq!(parse_prompt_tokens(line), Some(18));
        assert_eq!(parse_prompt_tokens("whisper_print_progress_callback: progress = 5%"), None);
    }

    #[test]
    fn progress_lines() {
        assert_eq!(parse_progress("whisper_print_progress_callback: progress =  21%"), Some(0.21));
        assert_eq!(parse_progress("progress = 100%"), Some(1.0));
        assert_eq!(parse_progress("something else"), None);
    }

    #[test]
    fn unknown_capability_is_unsupported() {
        let dir = tempfile::tempdir().unwrap();
        let req = request(json!({"capability": "diarization"}));
        assert_eq!(run_quiet(&req, dir.path()).err().unwrap().code, "unsupported");
    }

    #[test]
    fn missing_audio_is_invalid_input() {
        let dir = tempfile::tempdir().unwrap();
        let req = request(json!({
            "input": {"audio_path": dir.path().join("none.wav")},
            "output_path": dir.path().join("out.json"),
        }));
        assert_eq!(run_quiet(&req, dir.path()).err().unwrap().code, "invalid_input");
    }

    #[test]
    fn relative_paths_are_invalid_input() {
        let dir = tempfile::tempdir().unwrap();
        let req = request(json!({"input": {"audio_path": "a.wav"}, "output_path": "/x/out.json"}));
        assert_eq!(run_quiet(&req, dir.path()).err().unwrap().code, "invalid_input");
    }

    #[test]
    fn missing_model_is_not_ready() {
        let dir = tempfile::tempdir().unwrap();
        let rt = fake_runtime(dir.path(), FULL_HELP);
        let wav_path = dir.path().join("a.wav");
        std::fs::write(&wav_path, wav::build(16000, 1, 16, 1600)).unwrap();
        let req = request(json!({
            "input": {"audio_path": wav_path},
            "output_path": dir.path().join("out.json"),
            "config": {"binary_path": rt, "model_path": dir.path().join("none.bin")},
        }));
        let err = run_quiet(&req, dir.path()).err().unwrap();
        assert_eq!(err.code, "not_ready");
        assert!(!dir.path().join("out.json").exists());
    }

    #[test]
    fn bad_terms_type_is_invalid_input() {
        let dir = tempfile::tempdir().unwrap();
        let wav_path = dir.path().join("a.wav");
        std::fs::write(&wav_path, wav::build(16000, 1, 16, 1600)).unwrap();
        let req = request(json!({
            "input": {"audio_path": wav_path},
            "output_path": dir.path().join("out.json"),
            "options": {"terms": "x"},
        }));
        assert_eq!(run_quiet(&req, dir.path()).err().unwrap().code, "invalid_input");
    }
}
