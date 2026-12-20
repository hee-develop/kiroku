use crate::config::Config;
use crate::protocol::{log, Failure};
use serde_json::Value;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub fn run(
    request: &Value,
    data_dir: Option<&Path>,
    progress: &mut dyn FnMut(Option<f64>, &str),
) -> Result<(), Failure> {
    let keys: Vec<&str> = request["keys"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    if let Some(other) = keys.iter().find(|k| **k != "model") {
        return Err(Failure::new("unsupported", format!("설치할 수 없는 항목입니다: {other}"), false));
    }
    if keys.is_empty() {
        return Ok(());
    }
    let config = Config::parse(request.get("config")).map_err(Failure::invalid_input)?;
    if config.model_path.is_some() {
        return Err(Failure::invalid_input("config.model_path로 지정한 모델은 다운로드할 수 없습니다"));
    }
    let data_dir = data_dir.ok_or_else(|| Failure::not_ready("KIROKU_CONNECTOR_DATA_DIR 환경 변수가 설정되어 있지 않습니다"))?;
    let dest = config.model_file(Some(data_dir)).map_err(Failure::internal)?;
    if dest.metadata().map(|m| m.is_file() && m.len() > 0).unwrap_or(false) {
        progress(Some(1.0), "이미 설치되어 있습니다");
        return Ok(());
    }
    download(&config.model_url(), &dest, progress)
}

pub fn part_path(dest: &Path) -> PathBuf {
    let mut name = dest.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".part");
    dest.with_file_name(name)
}

fn net_error(message: String) -> Failure {
    Failure::runtime_failed(message, true)
}

enum Start {
    Resumed { total: Option<u64> },
    Fresh { total: Option<u64> },
    AlreadyComplete,
}

pub fn download(url: &str, dest: &Path, progress: &mut dyn FnMut(Option<f64>, &str)) -> Result<(), Failure> {
    let dir = dest.parent().ok_or_else(|| Failure::internal("대상 경로가 올바르지 않습니다"))?;
    std::fs::create_dir_all(dir).map_err(|e| Failure::internal(format!("폴더를 생성할 수 없습니다: {e}")))?;
    let part = part_path(dest);
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(60))
        .build();

    let mut attempts = 0;
    loop {
        attempts += 1;
        let existing = part.metadata().map(|m| m.len()).unwrap_or(0);
        let mut request = agent.get(url);
        if existing > 0 {
            request = request.set("Range", &format!("bytes={existing}-"));
        }
        let (start, response) = match request.call() {
            Ok(resp) if resp.status() == 206 && existing > 0 => {
                let total = resp
                    .header("Content-Range")
                    .and_then(|h| h.rsplit('/').next())
                    .and_then(|t| t.trim().parse::<u64>().ok());
                (Start::Resumed { total }, Some(resp))
            }
            Ok(resp) => {
                let total = resp.header("Content-Length").and_then(|v| v.trim().parse::<u64>().ok());
                (Start::Fresh { total }, Some(resp))
            }
            Err(ureq::Error::Status(416, resp)) => {
                let total = resp
                    .header("Content-Range")
                    .and_then(|h| h.rsplit('/').next())
                    .and_then(|t| t.trim().parse::<u64>().ok());
                if total == Some(existing) {
                    (Start::AlreadyComplete, None)
                } else if attempts < 2 {
                    let _ = std::fs::remove_file(&part);
                    continue;
                } else {
                    return Err(net_error("이어받기에 실패해 처음부터 다시 시도했으나 서버가 요청을 거부했습니다".into()));
                }
            }
            Err(ureq::Error::Status(code, _)) => {
                return Err(Failure::runtime_failed(format!("서버가 HTTP {code} 오류를 반환했습니다"), code >= 500 || code == 429));
            }
            Err(e) => return Err(net_error(format!("다운로드 연결에 실패했습니다: {e}"))),
        };

        match (start, response) {
            (Start::AlreadyComplete, _) => {}
            (Start::Resumed { total }, Some(resp)) => {
                log(&format!("이어받기: {existing}바이트부터"));
                let file = OpenOptions::new().append(true).open(&part).map_err(io_err)?;
                copy_body(resp.into_reader(), file, existing, total, progress)?;
            }
            (Start::Fresh { total }, Some(resp)) => {
                let file = File::create(&part).map_err(io_err)?;
                copy_body(resp.into_reader(), file, 0, total, progress)?;
            }
            _ => return Err(Failure::internal("다운로드 상태가 올바르지 않습니다")),
        }
        break;
    }
    std::fs::rename(&part, dest).map_err(|e| Failure::internal(format!("파일 이름을 변경할 수 없습니다: {e}")))?;
    progress(Some(1.0), "모델 다운로드 완료");
    Ok(())
}

fn io_err(e: std::io::Error) -> Failure {
    Failure::internal(format!("파일을 쓸 수 없습니다: {e}"))
}

fn copy_body(
    mut reader: impl Read,
    mut file: File,
    already: u64,
    total: Option<u64>,
    progress: &mut dyn FnMut(Option<f64>, &str),
) -> Result<(), Failure> {
    let mut written = already;
    let mut buf = vec![0u8; 256 * 1024];
    let mut last_fraction = -1.0f64;
    let mut last_time = Instant::now();
    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => {
                let _ = file.flush();
                return Err(net_error(format!("다운로드 중 연결이 끊겼습니다: {e}")));
            }
        };
        file.write_all(&buf[..n]).map_err(io_err)?;
        written += n as u64;
        let fraction = total.filter(|t| *t > 0).map(|t| (written as f64 / t as f64).min(1.0));
        let due = match fraction {
            Some(f) => f - last_fraction >= 0.005,
            None => last_time.elapsed() >= Duration::from_secs(1),
        };
        if due {
            last_fraction = fraction.unwrap_or(0.0);
            last_time = Instant::now();
            progress(fraction.map(|f| f.min(0.99)), "모델 다운로드 중");
        }
    }
    file.flush().map_err(io_err)?;
    if let Some(t) = total {
        if written != t {
            return Err(net_error(format!("다운로드한 파일 크기가 일치하지 않습니다({written}/{t}바이트)")));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;

    fn serve(body: Vec<u8>, honor_range: bool, cut_first_at: Option<usize>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let mut first = true;
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut range = None;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line.trim().is_empty() {
                        break;
                    }
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                        range = v.trim().trim_end_matches('-').parse::<usize>().ok();
                    }
                }
                let total = body.len();
                let (head, slice) = match (range, honor_range) {
                    (Some(s), true) if s >= total => (
                        format!("HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{total}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"),
                        &body[0..0],
                    ),
                    (Some(s), true) => (
                        format!(
                            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {s}-{}/{total}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            total - 1,
                            total - s
                        ),
                        &body[s..],
                    ),
                    _ => (
                        format!("HTTP/1.1 200 OK\r\nContent-Length: {total}\r\nConnection: close\r\n\r\n"),
                        &body[..],
                    ),
                };
                let _ = stream.write_all(head.as_bytes());
                if first {
                    first = false;
                    if let Some(cut) = cut_first_at {
                        let _ = stream.write_all(&slice[..cut.min(slice.len())]);
                        continue;
                    }
                }
                let _ = stream.write_all(slice);
            }
        });
        format!("http://127.0.0.1:{port}/m.bin")
    }

    fn body() -> Vec<u8> {
        (0..300_000u32).map(|i| (i % 251) as u8).collect()
    }

    #[test]
    fn interrupted_download_resumes_and_renames() {
        let data = body();
        let url = serve(data.clone(), true, Some(100_000));
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("models").join("ggml-x.bin");
        let err = download(&url, &dest, &mut |_, _| {}).unwrap_err();
        assert!(err.retryable);
        assert!(!dest.exists());
        assert_eq!(part_path(&dest).metadata().unwrap().len(), 100_000);
        let mut fractions = Vec::new();
        download(&url, &dest, &mut |f, _| fractions.push(f)).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), data);
        assert!(!part_path(&dest).exists());
        assert!(fractions.first().unwrap().unwrap() > 0.3);
        assert_eq!(fractions.last().unwrap(), &Some(1.0));
    }

    #[test]
    fn server_without_range_restarts() {
        let data = body();
        let url = serve(data.clone(), false, None);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("ggml-y.bin");
        std::fs::write(part_path(&dest), b"stale bytes").unwrap();
        download(&url, &dest, &mut |_, _| {}).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), data);
    }

    #[test]
    fn complete_part_file_is_just_renamed() {
        let data = body();
        let url = serve(data.clone(), true, None);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("ggml-z.bin");
        std::fs::write(part_path(&dest), &data).unwrap();
        download(&url, &dest, &mut |_, _| {}).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), data);
    }

    #[test]
    fn unknown_key_is_unsupported_and_model_path_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let req = serde_json::json!({"keys": ["runtime"], "config": {}});
        assert_eq!(run(&req, Some(dir.path()), &mut |_, _| {}).unwrap_err().code, "unsupported");
        let req = serde_json::json!({"keys": ["model"], "config": {"model_path": "/x/y.bin"}});
        assert_eq!(run(&req, Some(dir.path()), &mut |_, _| {}).unwrap_err().code, "invalid_input");
    }

    #[test]
    fn existing_model_is_skipped() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("models")).unwrap();
        std::fs::write(dir.path().join("models/ggml-large-v3.bin"), b"x").unwrap();
        let req = serde_json::json!({"keys": ["model"], "config": {}});
        assert!(run(&req, Some(dir.path()), &mut |_, _| {}).is_ok());
    }
}
