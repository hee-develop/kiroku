//! 회의록을 글로 만든다(`core.md` 8장). 순수 함수.

use std::collections::HashMap;

use crate::model::{Meeting, Transcript};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Markdown,
    Text,
}

impl ExportFormat {
    pub fn parse(s: &str) -> Option<ExportFormat> {
        match s {
            "md" | "markdown" => Some(ExportFormat::Markdown),
            "txt" | "text" => Some(ExportFormat::Text),
            _ => None,
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            ExportFormat::Markdown => "md",
            ExportFormat::Text => "txt",
        }
    }
}

pub fn clock(seconds: f64) -> String {
    let total = seconds.max(0.0).floor() as u64;
    format!(
        "{:02}:{:02}:{:02}",
        total / 3600,
        total % 3600 / 60,
        total % 60
    )
}

struct Block {
    name: String,
    start: f64,
    text: String,
}

fn blocks(t: &Transcript, names: &HashMap<String, String>) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    let mut last_speaker: Option<&str> = None;
    for u in &t.utterances {
        if last_speaker == Some(u.speaker.as_str()) {
            if let Some(b) = out.last_mut() {
                b.text.push(' ');
                b.text.push_str(&u.text);
                continue;
            }
        }
        last_speaker = Some(&u.speaker);
        out.push(Block {
            name: names
                .get(&u.speaker)
                .cloned()
                .unwrap_or_else(|| u.speaker.clone()),
            start: u.start,
            text: u.text.clone(),
        });
    }
    out
}

fn date_range(m: &Meeting) -> String {
    let start = m.started_at.format("%Y-%m-%d %H:%M").to_string();
    match m.ended_at {
        None => start,
        Some(end) => {
            let end = end.with_timezone(m.started_at.offset());
            if end.date_naive() == m.started_at.date_naive() {
                format!("{start} - {}", end.format("%H:%M"))
            } else {
                format!("{start} - {}", end.format("%Y-%m-%d %H:%M"))
            }
        }
    }
}

/// `names`는 화자 id에서 화면에 보일 이름으로 가는 표, `folder_name`은 제목이 비었을 때 쓴다.
pub fn render(
    format: ExportFormat,
    meeting: &Meeting,
    project: &str,
    folder_name: &str,
    transcript: &Transcript,
    names: &HashMap<String, String>,
) -> String {
    let title = if meeting.title.trim().is_empty() {
        folder_name
    } else {
        meeting.title.trim()
    };
    let blocks = blocks(transcript, names);
    let mut out = String::new();
    match format {
        ExportFormat::Markdown => {
            let mut participants: Vec<&str> = Vec::new();
            for s in &transcript.speakers {
                if transcript.utterances.iter().any(|u| u.speaker == s.id) {
                    let n = names.get(&s.id).map_or(s.label.as_str(), String::as_str);
                    if !participants.contains(&n) {
                        participants.push(n);
                    }
                }
            }
            out.push_str(&format!("# {title}\n\n"));
            out.push_str(&format!("- 일시: {}\n", date_range(meeting)));
            out.push_str(&format!("- 프로젝트: {project}\n"));
            out.push_str(&format!(
                "- 참석자: {}\n\n",
                if participants.is_empty() {
                    "-".to_string()
                } else {
                    participants.join(", ")
                }
            ));
            out.push_str("## 회의록\n");
            for b in blocks {
                out.push_str(&format!(
                    "\n**{}** `{}`\n{}\n",
                    b.name,
                    clock(b.start),
                    b.text
                ));
            }
        }
        ExportFormat::Text => {
            out.push_str(&format!("{title}\n{}\n\n", date_range(meeting)));
            for b in blocks {
                out.push_str(&format!("[{}] {}: {}\n", clock(b.start), b.name, b.text));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Extra, Speaker, Utterance};
    use chrono::TimeZone;

    fn fixtures() -> (Meeting, Transcript, HashMap<String, String>) {
        let tz = chrono::FixedOffset::east_opt(9 * 3600).unwrap();
        let mut m = Meeting::new(
            "주간 회의",
            "ko",
            tz.with_ymd_and_hms(2026, 12, 18, 14, 30, 5).unwrap(),
        );
        m.ended_at = Some(tz.with_ymd_and_hms(2026, 12, 18, 15, 31, 10).unwrap());
        let u = |id: &str, s: f64, sp: &str, text: &str| Utterance {
            id: id.into(),
            track: "mic".into(),
            start: s,
            end: s + 1.0,
            speaker: sp.into(),
            text: text.into(),
            raw_text: None,
            speaker_confidence: None,
            extra: Extra::new(),
        };
        let t = Transcript {
            schema: 1,
            meeting_id: m.id.clone(),
            speakers: vec![Speaker::numbered(1), Speaker::numbered(2)],
            utterances: vec![
                u(
                    "u0001",
                    0.0,
                    "s1",
                    "이번 주 배포 일정은 목요일 오전으로 잡혀 있습니다.",
                ),
                u("u0002", 3.0, "s1", "검증은 수요일까지 끝내야 합니다."),
                u("u0003", 6.9, "s2", "그 부분은 제가 확인해 보겠습니다."),
                u("u0004", 3725.0, "s1", "마무리합시다."),
            ],
            extra: Extra::new(),
        };
        let names = HashMap::from([
            ("s1".to_string(), "김민수".to_string()),
            ("s2".to_string(), "화자 2".to_string()),
        ]);
        (m, t, names)
    }

    #[test]
    fn markdown_matches_spec() {
        let (m, t, names) = fixtures();
        let md = render(
            ExportFormat::Markdown,
            &m,
            "미분류",
            "2026-12-18 1430 주간 회의",
            &t,
            &names,
        );
        let expected = "# 주간 회의

- 일시: 2026-12-18 14:30 - 15:31
- 프로젝트: 미분류
- 참석자: 김민수, 화자 2

## 회의록

**김민수** `00:00:00`
이번 주 배포 일정은 목요일 오전으로 잡혀 있습니다. 검증은 수요일까지 끝내야 합니다.

**화자 2** `00:00:06`
그 부분은 제가 확인해 보겠습니다.

**김민수** `01:02:05`
마무리합시다.
";
        assert_eq!(md, expected);
    }

    #[test]
    fn text_matches_spec() {
        let (m, t, names) = fixtures();
        let txt = render(ExportFormat::Text, &m, "미분류", "x", &t, &names);
        let expected = "주간 회의
2026-12-18 14:30 - 15:31

[00:00:00] 김민수: 이번 주 배포 일정은 목요일 오전으로 잡혀 있습니다. 검증은 수요일까지 끝내야 합니다.
[00:00:06] 화자 2: 그 부분은 제가 확인해 보겠습니다.
[01:02:05] 김민수: 마무리합시다.
";
        assert_eq!(txt, expected);
    }

    #[test]
    fn empty_title_uses_folder_name() {
        let (mut m, t, names) = fixtures();
        m.title = "  ".into();
        let txt = render(ExportFormat::Text, &m, "p", "2026-12-18 1430", &t, &names);
        assert!(txt.starts_with("2026-12-18 1430\n"));
    }
}
