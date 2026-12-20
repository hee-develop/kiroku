//! 커넥터 찾기와 실행(`connector-protocol.md`). 작업마다 프로세스를 새로 띄운다.

use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use kiroku_protocol::{
    Capability, CheckItem, ConnectorManifest, ErrorCode, Message, Request, HELLO_TIMEOUT_SECS,
    PROTOCOL_VERSION,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::paths::Paths;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectorErrorKind {
    NotInstalled,
    BadManifest,
    Spawn,
    HelloTimeout,
    ProtocolMismatch,
    Protocol,
    Timeout,
    Crashed,
    /// 커넥터가 `error` 메시지로 알려 온 실패
    Reported,
    InvalidResult,
    NotReady,
}

#[derive(Debug, Clone, thiserror::Error, Serialize, Deserialize)]
#[error("커넥터 {connector}: {message}")]
pub struct ConnectorError {
    pub connector: String,
    pub kind: ConnectorErrorKind,
    pub message: String,
    /// 같은 요청을 다시 보내면 성공할 수 있는지
    pub retryable: bool,
}

impl ConnectorError {
    fn new(connector: &str, kind: ConnectorErrorKind, message: impl Into<String>) -> Self {
        use ConnectorErrorKind::*;
        ConnectorError {
            connector: connector.to_string(),
            kind,
            message: message.into(),
            retryable: matches!(kind, HelloTimeout | Timeout | Crashed),
        }
    }
}

/// 제한 시간과 대기 시간. 기본값은 명세의 값이다.
#[derive(Debug, Clone)]
pub struct RunOptions {
    pub hello_timeout: Duration,
    /// 작업 제한 시간은 `job_timeout_min`과 `오디오 길이 * job_timeout_factor` 중 긴 쪽
    pub job_timeout_min: Duration,
    pub job_timeout_factor: f64,
    pub check_timeout: Duration,
    /// 설치는 메시지가 이 시간 동안 없으면 멈춘 것으로 본다
    pub install_idle_timeout: Duration,
    pub shutdown_grace: Duration,
}

impl Default for RunOptions {
    fn default() -> Self {
        RunOptions {
            hello_timeout: Duration::from_secs(HELLO_TIMEOUT_SECS),
            job_timeout_min: Duration::from_secs(600),
            job_timeout_factor: 3.0,
            check_timeout: Duration::from_secs(60),
            install_idle_timeout: Duration::from_secs(600),
            shutdown_grace: Duration::from_secs(2),
        }
    }
}

impl RunOptions {
    pub fn job_timeout(&self, audio_duration_sec: f64) -> Duration {
        let scaled =
            Duration::from_secs_f64((audio_duration_sec * self.job_timeout_factor).max(0.0));
        scaled.max(self.job_timeout_min)
    }
}

#[derive(Debug, Clone)]
pub struct ConnectorDir {
    pub dir: PathBuf,
    pub manifest: ConnectorManifest,
}

/// 설치된 커넥터를 이름으로 찾는다.
pub fn find(paths: &Paths, name: &str) -> Result<ConnectorDir, ConnectorError> {
    use ConnectorErrorKind::*;
    if !ConnectorManifest::is_valid_name(name) {
        return Err(ConnectorError::new(
            name,
            NotInstalled,
            "커넥터 이름이 올바르지 않습니다",
        ));
    }
    let dir = paths.connectors_dir.join(name);
    let file = dir.join("connector.json");
    let bytes = std::fs::read(&file).map_err(|_| {
        ConnectorError::new(
            name,
            NotInstalled,
            format!("설치되어 있지 않습니다({})", dir.display()),
        )
    })?;
    let manifest: ConnectorManifest = serde_json::from_slice(&bytes).map_err(|e| {
        ConnectorError::new(
            name,
            BadManifest,
            format!("connector.json 형식이 올바르지 않습니다: {e}"),
        )
    })?;
    if manifest.protocol != PROTOCOL_VERSION {
        return Err(ConnectorError::new(
            name,
            BadManifest,
            format!("지원하지 않는 규약 버전입니다({})", manifest.protocol),
        ));
    }
    if manifest.name != name {
        return Err(ConnectorError::new(
            name,
            BadManifest,
            "connector.json의 name이 폴더 이름과 다릅니다",
        ));
    }
    if manifest.command.first().is_none_or(|c| c.is_empty()) {
        return Err(ConnectorError::new(
            name,
            BadManifest,
            "command가 비어 있습니다",
        ));
    }
    if !manifest.audio.is_supported() {
        return Err(ConnectorError::new(
            name,
            BadManifest,
            "지원하지 않는 오디오 형식입니다",
        ));
    }
    let dir = dir.canonicalize().unwrap_or(dir);
    Ok(ConnectorDir { dir, manifest })
}

/// 설치된 커넥터 중 읽을 수 있는 것들(이름 순).
pub fn list_installed(paths: &Paths) -> Vec<ConnectorDir> {
    let mut names: Vec<String> = std::fs::read_dir(&paths.connectors_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names.iter().filter_map(|n| find(paths, n).ok()).collect()
}

enum Line {
    Msg(Message),
    Garbage(String),
    Eof,
}

struct Session {
    name: String,
    child: Child,
    stdin: Option<ChildStdin>,
    rx: Receiver<Line>,
    reaped: bool,
    grace: Duration,
}

impl Session {
    fn start(
        paths: &Paths,
        opts: &RunOptions,
        c: &ConnectorDir,
    ) -> Result<Session, ConnectorError> {
        let name = c.manifest.name.clone();
        let spawn_err = |m: String| ConnectorError::new(&name, ConnectorErrorKind::Spawn, m);
        let data_dir = paths.connector_data_dir(&name);
        std::fs::create_dir_all(&data_dir)
            .map_err(|e| spawn_err(format!("데이터 폴더를 만들지 못했습니다: {e}")))?;
        let program = &c.manifest.command[0];
        let program: PathBuf = if program.contains('/') && !Path::new(program).is_absolute() {
            c.dir.join(program)
        } else {
            PathBuf::from(program)
        };
        let log_path = paths.log_file(&name);
        let stderr = log_path
            .parent()
            .and_then(|p| std::fs::create_dir_all(p).ok())
            .and_then(|()| {
                OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&log_path)
                    .ok()
            })
            .map_or_else(Stdio::null, Stdio::from);
        let mut child = Command::new(&program)
            .args(&c.manifest.command[1..])
            .current_dir(&c.dir)
            .env("KIROKU_CONNECTOR_DIR", &c.dir)
            .env(
                "KIROKU_CONNECTOR_DATA_DIR",
                data_dir.canonicalize().unwrap_or(data_dir),
            )
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(stderr)
            .spawn()
            .map_err(|e| spawn_err(format!("실행하지 못했습니다({}): {e}", program.display())))?;
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().expect("piped");
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if line.trim().is_empty() {
                    continue;
                }
                let item = match serde_json::from_str::<Message>(&line) {
                    Ok(m) => Line::Msg(m),
                    Err(_) => Line::Garbage(line),
                };
                if tx.send(item).is_err() {
                    return;
                }
            }
            let _ = tx.send(Line::Eof);
        });
        let mut s = Session {
            name,
            child,
            stdin,
            rx,
            reaped: false,
            grace: opts.shutdown_grace,
        };
        s.expect_hello(opts.hello_timeout)?;
        Ok(s)
    }

    fn err(&self, kind: ConnectorErrorKind, m: impl Into<String>) -> ConnectorError {
        ConnectorError::new(&self.name, kind, m)
    }

    fn exit_note(&mut self) -> String {
        let status = (0..20).find_map(|_| match self.child.try_wait() {
            Ok(Some(s)) => Some(s),
            _ => {
                std::thread::sleep(Duration::from_millis(10));
                None
            }
        });
        match status {
            Some(s) => {
                self.reaped = true;
                format!("프로세스가 종료되었습니다({s})")
            }
            None => "표준 출력이 닫혔습니다".to_string(),
        }
    }

    fn kill(&mut self) {
        if !self.reaped {
            let _ = self.child.kill();
            let _ = self.child.wait();
            self.reaped = true;
        }
    }

    fn expect_hello(&mut self, timeout: Duration) -> Result<(), ConnectorError> {
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(left) {
                Ok(Line::Msg(Message::Hello { protocol, .. })) => {
                    if protocol != PROTOCOL_VERSION {
                        self.kill();
                        return Err(self.err(
                            ConnectorErrorKind::ProtocolMismatch,
                            format!("규약 버전이 다릅니다({protocol})"),
                        ));
                    }
                    return Ok(());
                }
                Ok(Line::Msg(Message::Unknown | Message::Progress { .. })) => {}
                Ok(Line::Msg(_) | Line::Garbage(_)) => {
                    self.kill();
                    return Err(
                        self.err(ConnectorErrorKind::Protocol, "hello 대신 예상과 다른 응답을 받았습니다")
                    );
                }
                Ok(Line::Eof) | Err(RecvTimeoutError::Disconnected) => {
                    let note = self.exit_note();
                    self.kill();
                    return Err(self.err(
                        ConnectorErrorKind::Crashed,
                        format!("hello 응답 전에 프로세스가 종료되었습니다: {note}"),
                    ));
                }
                Err(RecvTimeoutError::Timeout) => {
                    self.kill();
                    return Err(self.err(
                        ConnectorErrorKind::HelloTimeout,
                        format!("{}초 안에 hello 응답을 받지 못했습니다", timeout.as_secs_f64()),
                    ));
                }
            }
        }
    }

    fn send(&mut self, req: &Request) -> Result<(), ConnectorError> {
        let mut line = serde_json::to_string(req).expect("직렬화");
        line.push('\n');
        let ok = self.stdin.as_mut().is_some_and(|w| {
            w.write_all(line.as_bytes())
                .and_then(|()| w.flush())
                .is_ok()
        });
        if ok {
            Ok(())
        } else {
            let note = self.exit_note();
            self.kill();
            Err(self.err(
                ConnectorErrorKind::Crashed,
                format!("요청을 보내지 못했습니다: {note}"),
            ))
        }
    }

    /// 요청을 보내고 `id`가 같은 최종 응답을 기다린다. `idle`이면 메시지마다 기한을 새로 잡는다.
    fn request(
        &mut self,
        req: &Request,
        id: &str,
        limit: Duration,
        idle: bool,
        on_progress: &mut dyn FnMut(Option<f64>, Option<&str>),
    ) -> Result<Message, ConnectorError> {
        self.send(req)?;
        let mut deadline = Instant::now() + limit;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(left) {
                Ok(Line::Msg(msg)) => {
                    if idle {
                        deadline = Instant::now() + limit;
                    }
                    if matches!(msg, Message::Unknown | Message::Hello { .. }) {
                        continue;
                    }
                    if msg.request_id().is_some_and(|m| m != id) {
                        continue;
                    }
                    match msg {
                        Message::Progress {
                            fraction, message, ..
                        } => {
                            on_progress(fraction.map(|f| f.clamp(0.0, 1.0)), message.as_deref());
                        }
                        Message::Error {
                            code,
                            message,
                            retryable,
                            ..
                        } => {
                            let kind = if code == ErrorCode::NotReady {
                                ConnectorErrorKind::NotReady
                            } else {
                                ConnectorErrorKind::Reported
                            };
                            let mut e = self.err(kind, message);
                            e.retryable = retryable;
                            return Err(e);
                        }
                        other => return Ok(other),
                    }
                }
                Ok(Line::Garbage(text)) => {
                    self.kill();
                    let shown: String = text.chars().take(80).collect();
                    return Err(self.err(
                        ConnectorErrorKind::Protocol,
                        format!("표준 출력에서 규약에 맞지 않는 메시지를 받았습니다: {shown}"),
                    ));
                }
                Ok(Line::Eof) | Err(RecvTimeoutError::Disconnected) => {
                    let note = self.exit_note();
                    self.kill();
                    return Err(self.err(
                        ConnectorErrorKind::Crashed,
                        format!("응답을 받기 전에 프로세스가 종료되었습니다: {note}"),
                    ));
                }
                Err(RecvTimeoutError::Timeout) => {
                    self.kill();
                    return Err(self.err(
                        ConnectorErrorKind::Timeout,
                        format!("제한 시간({}초)을 초과했습니다", limit.as_secs_f64()),
                    ));
                }
            }
        }
    }

    fn shutdown(&mut self) {
        let _ = self.send(&Request::Shutdown);
        self.stdin = None;
        let deadline = Instant::now() + self.grace;
        while Instant::now() < deadline {
            if let Ok(Some(_)) = self.child.try_wait() {
                self.reaped = true;
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        self.kill();
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stdin = None;
        self.kill();
    }
}

fn request_id() -> String {
    ulid::Ulid::new().to_string()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckReport {
    pub connector: String,
    pub ready: bool,
    pub model_id: Option<String>,
    pub items: Vec<CheckItem>,
    pub limits: serde_json::Map<String, Value>,
}

impl CheckReport {
    /// 준비되지 않은 이유(갖춰지지 않은 첫 항목의 설명).
    pub fn not_ready_reason(&self) -> String {
        self.items
            .iter()
            .find(|i| !i.ok)
            .map(|i| format!("{}: {}", i.label, i.detail))
            .unwrap_or_else(|| "준비되지 않았습니다".to_string())
    }
}

/// 준비 점검. 부작용이 없다.
pub fn check(
    paths: &Paths,
    opts: &RunOptions,
    name: &str,
    config: &Value,
) -> Result<CheckReport, ConnectorError> {
    let c = find(paths, name)?;
    let mut s = Session::start(paths, opts, &c)?;
    let id = request_id();
    let req = Request::Check {
        id: id.clone(),
        config: config.clone(),
    };
    let reply = s.request(&req, &id, opts.check_timeout, false, &mut |_, _| {})?;
    s.shutdown();
    match reply {
        Message::CheckResult {
            ready,
            model_id,
            items,
            limits,
            ..
        } => Ok(CheckReport {
            connector: name.to_string(),
            ready,
            model_id,
            items,
            limits,
        }),
        _ => Err(ConnectorError::new(
            name,
            ConnectorErrorKind::Protocol,
            "check 요청에 예상과 다른 응답을 받았습니다",
        )),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstallProgress {
    pub connector: String,
    pub fraction: Option<f64>,
    pub message: Option<String>,
}

/// 빠진 항목을 설치한다. 진행은 콜백으로 알린다.
pub fn install(
    paths: &Paths,
    opts: &RunOptions,
    name: &str,
    keys: &[String],
    config: &Value,
    on_progress: &(dyn Fn(InstallProgress) + Send + Sync),
) -> Result<(), ConnectorError> {
    let c = find(paths, name)?;
    let mut s = Session::start(paths, opts, &c)?;
    let id = request_id();
    let req = Request::Install {
        id: id.clone(),
        keys: keys.to_vec(),
        config: config.clone(),
    };
    let reply = s.request(
        &req,
        &id,
        opts.install_idle_timeout,
        true,
        &mut |fraction, message| {
            on_progress(InstallProgress {
                connector: name.to_string(),
                fraction,
                message: message.map(str::to_string),
            });
        },
    )?;
    s.shutdown();
    match reply {
        Message::InstallResult { ok: true, .. } => Ok(()),
        Message::InstallResult { ok: false, .. } => Err(ConnectorError::new(
            name,
            ConnectorErrorKind::Reported,
            "설치에 실패했습니다",
        )),
        _ => Err(ConnectorError::new(
            name,
            ConnectorErrorKind::Protocol,
            "install 요청에 예상과 다른 응답을 받았습니다",
        )),
    }
}

#[derive(Debug, Clone)]
pub struct JobSpec {
    pub capability: Capability,
    pub input: Value,
    pub options: Value,
    pub output_path: PathBuf,
    pub config: Value,
    /// 제한 시간 계산에 쓴다
    pub audio_duration_sec: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct JobOutcome {
    pub model_id: Option<String>,
    pub attempts: u32,
}

#[derive(Debug, Clone)]
pub struct JobFailure {
    pub error: ConnectorError,
    pub attempts: u32,
}

fn job_once(
    paths: &Paths,
    opts: &RunOptions,
    c: &ConnectorDir,
    spec: &JobSpec,
    validate: &dyn Fn(&Path) -> Result<(), String>,
    on_progress: &mut dyn FnMut(Option<f64>, Option<&str>),
) -> Result<Option<String>, ConnectorError> {
    let name = &c.manifest.name;
    let _ = std::fs::remove_file(&spec.output_path);
    if let Some(parent) = spec.output_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut s = Session::start(paths, opts, c)?;
    let id = request_id();
    let req = Request::Job {
        id: id.clone(),
        capability: spec.capability,
        input: spec.input.clone(),
        options: spec.options.clone(),
        output_path: spec.output_path.to_string_lossy().into_owned(),
        config: spec.config.clone(),
    };
    let limit = opts.job_timeout(spec.audio_duration_sec);
    let reply = s.request(&req, &id, limit, false, on_progress)?;
    s.shutdown();
    let Message::Result { model_id, .. } = reply else {
        return Err(ConnectorError::new(
            name,
            ConnectorErrorKind::Protocol,
            "job 요청에 예상과 다른 응답을 받았습니다",
        ));
    };
    validate(&spec.output_path).map_err(|m| {
        ConnectorError::new(
            name,
            ConnectorErrorKind::InvalidResult,
            format!("결과 파일이 규약에 맞지 않습니다: {m}"),
        )
    })?;
    Ok(model_id)
}

/// 작업을 돌린다. 재시도할 수 있는 실패(`retryable` 오류, 제한 시간, 이상 종료)는 한 번 더 시도한다.
/// 결과 파일은 `validate`로 검사하고 맞지 않으면 실패다(재시도하지 않는다).
pub fn run_job(
    paths: &Paths,
    opts: &RunOptions,
    name: &str,
    spec: &JobSpec,
    validate: &dyn Fn(&Path) -> Result<(), String>,
    on_progress: &mut dyn FnMut(Option<f64>, Option<&str>),
) -> Result<JobOutcome, JobFailure> {
    let c = find(paths, name).map_err(|error| JobFailure { error, attempts: 0 })?;
    let mut attempts = 0;
    loop {
        attempts += 1;
        match job_once(paths, opts, &c, spec, validate, on_progress) {
            Ok(model_id) => return Ok(JobOutcome { model_id, attempts }),
            Err(error) if error.retryable && attempts < 2 => {}
            Err(error) => return Err(JobFailure { error, attempts }),
        }
    }
}
