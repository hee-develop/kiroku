//! `kiroku`: 코어를 명령줄에서 쓰는 도구. 개발과 검증에 쓴다.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Mutex;

use clap::{Parser, Subcommand};
use kiroku_core::export::{clock, ExportFormat};
use kiroku_core::index::{ListFilter, MeetingStatus, MeetingSummary};
use kiroku_core::manage::ImportOptions;
use kiroku_core::model::{Stage, StageState};
use kiroku_core::paths::Paths;
use kiroku_core::pipeline::{ProcessOptions, ProcessReport, ProgressEvent};
use kiroku_core::{Error, Kiroku};
use serde_json::json;

#[derive(Parser)]
#[command(name = "kiroku", version, about = "회의록 코어 명령줄 도구")]
struct Cli {
    /// 결과를 JSON으로 낸다
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// 파일에서 회의를 만들고 처리까지 한다
    Import {
        file: PathBuf,
        #[arg(long)]
        project: Option<String>,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        language: Option<String>,
        /// 회의만 만들고 처리는 하지 않는다
        #[arg(long)]
        no_process: bool,
    },
    /// 처리를 진행한다
    Process {
        meeting: PathBuf,
        /// transcription, diarization, embedding, merge
        #[arg(long)]
        from: Option<String>,
    },
    /// 색인에서 회의 목록을 낸다
    List {
        #[arg(long)]
        project: Option<String>,
        /// YYYY-MM-DD(현지 날짜, 포함)
        #[arg(long)]
        from: Option<String>,
        /// YYYY-MM-DD(현지 날짜, 포함)
        #[arg(long)]
        to: Option<String>,
    },
    /// 회의의 상태와 발화를 낸다
    Show { meeting: PathBuf },
    /// 내보낸 글을 표준 출력에 낸다
    Export {
        meeting: PathBuf,
        /// md 또는 txt
        #[arg(long)]
        format: String,
    },
    /// 색인을 전체 다시 만든다
    Reindex,
    /// 커넥터 점검과 설치
    Connectors {
        #[command(subcommand)]
        command: ConnectorsCommand,
    },
    /// 회의록 수정
    Edit {
        #[command(subcommand)]
        command: EditCommand,
    },
    /// 음원을 지운다
    DeleteAudio { meeting: PathBuf },
    /// 회의를 지운다
    Delete { meeting: PathBuf },
}

#[derive(Subcommand)]
enum ConnectorsCommand {
    /// 설정된 커넥터마다 준비 점검 결과를 낸다
    Check,
    /// 빠진 항목을 설치한다
    Install {
        name: String,
        /// 설치할 항목. 없으면 설치할 수 있는 빠진 항목 전부
        #[arg(long = "key")]
        keys: Vec<String>,
    },
}

#[derive(Subcommand)]
enum EditCommand {
    /// 문장 고치기
    Text {
        meeting: PathBuf,
        utterance: String,
        text: String,
    },
    /// 문장의 화자 바꾸기
    Speaker {
        meeting: PathBuf,
        utterance: String,
        speaker: String,
    },
    /// 화자 이름 바꾸기(빈 이름이면 연결을 끊는다)
    RenameSpeaker {
        meeting: PathBuf,
        speaker: String,
        name: String,
    },
    /// 문장 나누기
    Split {
        meeting: PathBuf,
        utterance: String,
        at_char: usize,
    },
    /// 화자 확인함
    Review {
        meeting: PathBuf,
        /// 확인함을 취소한다
        #[arg(long)]
        unset: bool,
    },
}

fn stage_name(s: Stage) -> &'static str {
    match s {
        Stage::Transcription => "전사",
        Stage::Diarization => "화자분리",
        Stage::Embedding => "화자 임베딩",
        Stage::Merge => "결합",
    }
}

fn state_name(s: StageState) -> &'static str {
    match s {
        StageState::Pending => "대기",
        StageState::Running => "진행 중",
        StageState::Done => "완료",
        StageState::Failed => "실패",
        StageState::Skipped => "건너뜀",
    }
}

fn status_name(s: MeetingStatus) -> &'static str {
    match s {
        MeetingStatus::Unreadable => "읽을 수 없음",
        MeetingStatus::Recording => "녹음 중",
        MeetingStatus::Ready => "완료",
        MeetingStatus::Failed => "실패",
        MeetingStatus::Processing => "처리 중",
    }
}

fn print_json(v: &impl serde::Serialize) {
    println!("{}", serde_json::to_string_pretty(v).expect("직렬화"));
}

fn resolve_meeting(k: &Kiroku, arg: &Path) -> Result<PathBuf, Error> {
    if arg.join("meeting.json").is_file() {
        return Ok(arg.to_path_buf());
    }
    match arg.to_str().map(|id| k.meeting_dir_by_id(id)) {
        Some(Ok(p)) => Ok(p),
        _ => Err(Error::NotFound(format!(
            "회의 폴더가 아니다: {}",
            arg.display()
        ))),
    }
}

fn progress_printer() -> impl Fn(ProgressEvent) + Send + Sync {
    let last: Mutex<HashMap<Stage, (StageState, i64)>> = Mutex::new(HashMap::new());
    move |e: ProgressEvent| {
        let pct = e
            .fraction
            .map_or(-1, |f| (f * 100.0).floor() as i64 / 5 * 5);
        let mut map = last.lock().expect("출력 잠금");
        if map.get(&e.stage) == Some(&(e.state, pct)) && e.message.is_none() {
            return;
        }
        map.insert(e.stage, (e.state, pct));
        let mut line = format!("[{}] {}", stage_name(e.stage), state_name(e.state));
        if let Some(f) = e.fraction {
            line.push_str(&format!(" {}%", (f * 100.0).round()));
        }
        if let Some(m) = &e.message {
            line.push_str(&format!(" - {m}"));
        }
        eprintln!("{line}");
    }
}

fn report_failed(report: &ProcessReport) -> bool {
    report
        .stages
        .values()
        .any(|s| s.state == StageState::Failed)
}

fn print_report(report: &ProcessReport) {
    for (s, r) in &report.stages {
        match &r.error {
            Some(e) => println!("{}: {} ({e})", stage_name(*s), state_name(r.state)),
            None => println!("{}: {}", stage_name(*s), state_name(r.state)),
        }
    }
    if let Some(m) = report.merge {
        println!(
            "다시 적용하지 못한 수정: 문장 {}건, 화자 {}건",
            m.unapplied_text, m.unapplied_speaker
        );
    }
}

fn exit_for(report: &ProcessReport) -> ExitCode {
    if report_failed(report) {
        ExitCode::from(2)
    } else {
        ExitCode::SUCCESS
    }
}

fn run_process(k: &Kiroku, dir: &Path, from: Option<Stage>, json: bool) -> Result<ExitCode, Error> {
    let report = k.process(dir, ProcessOptions { from }, &progress_printer())?;
    if json {
        print_json(&report);
    } else {
        print_report(&report);
    }
    Ok(exit_for(&report))
}

fn print_list(list: &[MeetingSummary]) {
    if list.is_empty() {
        println!("회의가 없다");
        return;
    }
    for s in list {
        let started = s.started_at.map_or_else(
            || "-".to_string(),
            |t| t.format("%Y-%m-%d %H:%M").to_string(),
        );
        let dur = s.duration_sec.map_or_else(|| "-".to_string(), clock);
        println!(
            "{}  {}  {}  {}  {}  발화 {}  {}",
            s.id.as_deref().unwrap_or("-"),
            started,
            dur,
            s.project,
            status_name(s.status),
            s.utterance_count,
            s.display_title
        );
    }
}

fn run(cli: Cli) -> Result<ExitCode, Error> {
    let k = Kiroku::open(Paths::from_env())?;
    let json = cli.json;
    match cli.command {
        Command::Import {
            file,
            project,
            title,
            language,
            no_process,
        } => {
            let n = k.import_file(
                &file,
                ImportOptions {
                    project,
                    title,
                    language,
                    ..Default::default()
                },
            )?;
            if !no_process {
                if !json {
                    println!("{}", n.dir.display());
                }
                let report = k.process(&n.dir, ProcessOptions::default(), &progress_printer())?;
                if json {
                    print_json(&json!({"path": n.dir, "id": n.id, "report": report}));
                } else {
                    print_report(&report);
                }
                return Ok(exit_for(&report));
            }
            if json {
                print_json(&json!({"path": n.dir, "id": n.id}));
            } else {
                println!("{}", n.dir.display());
            }
        }
        Command::Process { meeting, from } => {
            let dir = resolve_meeting(&k, &meeting)?;
            let from = from
                .map(|f| {
                    Stage::parse(&f).ok_or_else(|| {
                        Error::InvalidInput(format!(
                            "모르는 단계다: {f}(transcription, diarization, embedding, merge)"
                        ))
                    })
                })
                .transpose()?;
            return run_process(&k, &dir, from, json);
        }
        Command::List { project, from, to } => {
            let filter: ListFilter =
                ListFilter::from_local_dates(project.as_deref(), from.as_deref(), to.as_deref())?;
            let list = k.list_meetings(&filter)?;
            if json {
                print_json(&list);
            } else {
                print_list(&list);
            }
        }
        Command::Show { meeting } => {
            let dir = resolve_meeting(&k, &meeting)?;
            let view = k.meeting_view(&dir)?;
            let summary = k
                .refresh_meeting(&dir)
                .ok()
                .and_then(|_| k.list_meetings(&Default::default()).ok())
                .and_then(|l| l.into_iter().find(|s| s.path == dir));
            if json {
                print_json(&json!({"summary": summary, "view": view}));
                return Ok(ExitCode::SUCCESS);
            }
            let m = &view.meeting;
            let p = &m.processing;
            println!(
                "제목: {}",
                if m.title.is_empty() {
                    "(없음)"
                } else {
                    &m.title
                }
            );
            println!("프로젝트: {}", view.project);
            println!("id: {}", m.id);
            println!("시작: {}", m.started_at.format("%Y-%m-%d %H:%M:%S"));
            if let Some(d) = m.duration_sec {
                println!("길이: {}", clock(d));
            }
            if let Some(s) = &summary {
                println!("상태: {}", status_name(s.status));
            }
            println!("음원: {}", m.audio.state.as_str());
            println!(
                "화자 확인: {}",
                if m.review.speakers_reviewed {
                    "함"
                } else {
                    "안 함"
                }
            );
            for s in Stage::ALL {
                let i = p.get(s);
                let extra = i
                    .error
                    .as_deref()
                    .map(|e| format!(" ({e})"))
                    .unwrap_or_default();
                println!("{}: {}{extra}", stage_name(s), state_name(i.state));
            }
            if let Some(t) = &view.transcript {
                println!();
                for u in &t.utterances {
                    let name = view
                        .speaker_names
                        .get(&u.speaker)
                        .map_or(u.speaker.as_str(), String::as_str);
                    println!(
                        "[{}] {} {} ({}): {}",
                        clock(u.start),
                        u.id,
                        u.speaker,
                        name,
                        u.text
                    );
                }
            } else if let Some(prov) = &view.provisional {
                println!("\n(임시 보기: 결합 전의 전사 결과)");
                for u in prov {
                    println!("[{}] {}: {}", clock(u.start), u.id, u.text);
                }
            }
        }
        Command::Export { meeting, format } => {
            let dir = resolve_meeting(&k, &meeting)?;
            let f = ExportFormat::parse(&format)
                .ok_or_else(|| Error::InvalidInput(format!("형식은 md 또는 txt다: {format}")))?;
            let text = k.export(&dir, f)?;
            if json {
                print_json(&json!({"format": format, "text": text}));
            } else {
                print!("{text}");
            }
        }
        Command::Reindex => {
            let r = k.reindex()?;
            if json {
                print_json(&r);
            } else {
                println!(
                    "회의 {}개를 색인했다(읽을 수 없는 것 {}개)",
                    r.meetings, r.unreadable
                );
                for w in &r.warnings {
                    println!("경고: {w}");
                }
            }
        }
        Command::Connectors {
            command: ConnectorsCommand::Check,
        } => {
            let checks = k.check_configured();
            let mut all_ready = true;
            if json {
                print_json(&checks);
            }
            for c in &checks {
                let ready = c.report.as_ref().is_some_and(|r| r.ready);
                all_ready &= ready || c.connector.is_none();
                if json {
                    continue;
                }
                let cap = match c.capability {
                    kiroku_protocol::Capability::Transcription => "전사",
                    kiroku_protocol::Capability::Diarization => "화자분리",
                    kiroku_protocol::Capability::SpeakerEmbedding => "화자 임베딩",
                };
                match (&c.connector, &c.report, &c.error) {
                    (None, _, _) => println!("{cap}: 정해진 커넥터가 없다"),
                    (Some(n), Some(r), _) => {
                        println!(
                            "{cap}: {n} - {}{}",
                            if r.ready {
                                "준비됨"
                            } else {
                                "준비 안 됨"
                            },
                            r.model_id
                                .as_deref()
                                .map(|m| format!(" (모델 {m})"))
                                .unwrap_or_default()
                        );
                        for i in &r.items {
                            let flag = if i.ok {
                                "ok"
                            } else if i.installable {
                                "설치 가능"
                            } else {
                                "없음"
                            };
                            println!("  - {} [{}] {}", i.label, flag, i.detail);
                        }
                    }
                    (Some(n), None, e) => println!(
                        "{cap}: {n} - 점검하지 못했다: {}",
                        e.as_deref().unwrap_or("")
                    ),
                }
            }
            if !all_ready {
                return Ok(ExitCode::from(1));
            }
        }
        Command::Connectors {
            command: ConnectorsCommand::Install { name, mut keys },
        } => {
            if keys.is_empty() {
                let config = [
                    kiroku_protocol::Capability::Transcription,
                    kiroku_protocol::Capability::Diarization,
                    kiroku_protocol::Capability::SpeakerEmbedding,
                ]
                .into_iter()
                .filter_map(|c| k.settings().connectors.for_capability(c))
                .find(|s| s.name == name)
                .map_or_else(|| json!({}), |s| s.config.clone());
                let report = k.check_connector(&name, &config).map_err(Error::from)?;
                keys = report
                    .items
                    .iter()
                    .filter(|i| !i.ok && i.installable)
                    .map(|i| i.key.clone())
                    .collect();
                if keys.is_empty() {
                    println!("설치할 항목이 없다");
                    return Ok(ExitCode::SUCCESS);
                }
            }
            k.install_connector(&name, &keys, &|p| {
                let pct = p
                    .fraction
                    .map(|f| format!(" {}%", (f * 100.0).round()))
                    .unwrap_or_default();
                eprintln!(
                    "[설치] {}{pct} {}",
                    p.connector,
                    p.message.unwrap_or_default()
                );
            })
            .map_err(Error::from)?;
            println!("설치했다: {}", keys.join(", "));
        }
        Command::Edit { command } => {
            let (meeting, done) = match command {
                EditCommand::Text {
                    meeting,
                    utterance,
                    text,
                } => {
                    let d = resolve_meeting(&k, &meeting)?;
                    k.edit_text(&d, &utterance, &text)?;
                    (d, "문장을 고쳤다")
                }
                EditCommand::Speaker {
                    meeting,
                    utterance,
                    speaker,
                } => {
                    let d = resolve_meeting(&k, &meeting)?;
                    k.edit_speaker(&d, &utterance, &speaker)?;
                    (d, "화자를 바꿨다")
                }
                EditCommand::RenameSpeaker {
                    meeting,
                    speaker,
                    name,
                } => {
                    let d = resolve_meeting(&k, &meeting)?;
                    k.rename_speaker(&d, &speaker, &name)?;
                    (d, "화자 이름을 바꿨다")
                }
                EditCommand::Split {
                    meeting,
                    utterance,
                    at_char,
                } => {
                    let d = resolve_meeting(&k, &meeting)?;
                    let id = k.split_utterance(&d, &utterance, at_char)?;
                    if !json {
                        println!("새 발화: {id}");
                    }
                    (d, "문장을 나눴다")
                }
                EditCommand::Review { meeting, unset } => {
                    let d = resolve_meeting(&k, &meeting)?;
                    k.set_review(&d, !unset)?;
                    (
                        d,
                        if unset {
                            "화자 확인을 취소했다"
                        } else {
                            "화자를 확인했다"
                        },
                    )
                }
            };
            if json {
                print_json(&json!({"meeting": meeting, "result": done}));
            } else {
                println!("{done}");
            }
        }
        Command::DeleteAudio { meeting } => {
            let dir = resolve_meeting(&k, &meeting)?;
            k.delete_audio(&dir)?;
            println!("음원을 지웠다");
        }
        Command::Delete { meeting } => {
            let dir = resolve_meeting(&k, &meeting)?;
            k.delete_meeting(&dir)?;
            println!("회의를 지웠다");
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let json = cli.json;
    match run(cli) {
        Ok(code) => code,
        Err(e) => {
            if json {
                eprintln!(
                    "{}",
                    serde_json::to_string(&json!({"error": e.info()})).unwrap_or_default()
                );
            } else {
                eprintln!("오류: {e}");
            }
            ExitCode::from(1)
        }
    }
}
