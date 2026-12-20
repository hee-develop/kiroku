//! 저장 위치의 파일을 읽고 쓰는 함수들(`storage.md` 2-9장).

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{Error, IoContext, Result};
use crate::fsutil;
use crate::model::{
    Correction, Meeting, Person, Terms, Timestamp, Transcript, SCHEMA, UNCATEGORIZED,
};

pub const MEETING_FILE: &str = "meeting.json";
pub const TRANSCRIPT_FILE: &str = "transcript.json";
pub const CORRECTIONS_FILE: &str = "corrections.jsonl";
pub const ANALYSIS_DIR: &str = "analysis";
pub const AUDIO_DIR: &str = "audio";

const MAX_TITLE_CHARS: usize = 100;
const MAX_TITLE_BYTES: usize = 200;

/// 제목에서 `/`, `:`, 제어 문자를 `-`로 바꾼다.
pub fn sanitize_title(title: &str) -> String {
    let replaced: String = title
        .chars()
        .map(|c| {
            if c == '/' || c == ':' || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect();
    let mut out = String::new();
    for c in replaced.trim().chars().take(MAX_TITLE_CHARS) {
        if out.len() + c.len_utf8() > MAX_TITLE_BYTES {
            break;
        }
        out.push(c);
    }
    out.trim_end().to_string()
}

/// `YYYY-MM-DD HHMM 제목`. 제목이 비면 `YYYY-MM-DD HHMM`. 시각은 `started_at`에 적힌 시각이다.
pub fn meeting_folder_name(started_at: &Timestamp, title: &str) -> String {
    let stamp = started_at.format("%Y-%m-%d %H%M").to_string();
    let title = sanitize_title(title);
    if title.is_empty() {
        stamp
    } else {
        format!("{stamp} {title}")
    }
}

/// `parent` 아래에서 쓸 수 있는 폴더 이름. 이미 있으면 ` (2)`, ` (3)`을 붙인다.
/// `own`은 이름을 바꾸려는 폴더 자신이라 충돌로 보지 않는다.
pub fn unique_folder_name(parent: &Path, base: &str, own: Option<&Path>) -> String {
    let free = |name: &str| {
        let candidate = parent.join(name);
        !candidate.exists() || own.is_some_and(|o| o == candidate)
    };
    if free(base) {
        return base.to_string();
    }
    (2..)
        .map(|n| format!("{base} ({n})"))
        .find(|name| free(name))
        .expect("무한 반복자")
}

pub fn validate_project_name(name: &str) -> Result<()> {
    let bad = name.trim().is_empty()
        || name.starts_with('.')
        || name.chars().any(|c| c == '/' || c.is_control());
    if bad || name.trim() != name {
        return Err(Error::InvalidInput(format!(
            "프로젝트 이름으로 사용할 수 없습니다: {name:?}"
        )));
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn new(root: impl Into<PathBuf>) -> Store {
        Store { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn kiroku_dir(&self) -> PathBuf {
        self.root.join(".kiroku")
    }

    pub fn project_dir(&self, name: &str) -> Result<PathBuf> {
        validate_project_name(name)?;
        Ok(self.root.join(name))
    }

    pub fn ensure_project(&self, name: &str) -> Result<PathBuf> {
        let dir = self.project_dir(name)?;
        fs::create_dir_all(&dir).ctx("프로젝트 폴더를 만들지 못했습니다", &dir)?;
        Ok(dir)
    }

    /// 저장 위치 바로 아래의 `.`으로 시작하지 않는 폴더들.
    pub fn project_dirs(&self) -> Result<Vec<PathBuf>> {
        let mut out = Vec::new();
        let rd = match fs::read_dir(&self.root) {
            Ok(rd) => rd,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(out),
            Err(e) => {
                return Err(Error::io(
                    format!("저장 위치를 읽지 못했습니다({})", self.root.display()),
                    e,
                ))
            }
        };
        for entry in rd.flatten() {
            let name = entry.file_name();
            if name.to_string_lossy().starts_with('.') {
                continue;
            }
            let path = entry.path();
            if path.is_dir() {
                out.push(path);
            }
        }
        out.sort();
        Ok(out)
    }

    pub fn projects(&self) -> Result<Vec<String>> {
        Ok(self
            .project_dirs()?
            .iter()
            .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .collect())
    }

    /// 프로젝트 폴더 바로 아래의 `meeting.json`이 있는 폴더들.
    pub fn meeting_dirs_in(&self, project_dir: &Path) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = fs::read_dir(project_dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.join(MEETING_FILE).is_file())
            .collect();
        out.sort();
        out
    }

    pub fn meeting_dirs(&self) -> Result<Vec<PathBuf>> {
        Ok(self
            .project_dirs()?
            .iter()
            .flat_map(|p| self.meeting_dirs_in(p))
            .collect())
    }

    /// 회의 폴더가 속한 프로젝트 이름.
    pub fn project_name_of(&self, meeting_dir: &Path) -> String {
        meeting_dir
            .parent()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| UNCATEGORIZED.to_string())
    }

    pub fn read_meeting(&self, dir: &Path) -> Result<Meeting> {
        let path = dir.join(MEETING_FILE);
        if !path.is_file() {
            return Err(Error::NotFound(format!(
                "회의 폴더가 아닙니다: {}",
                dir.display()
            )));
        }
        let meeting: Meeting = fsutil::read_json(&path)?;
        if meeting.schema != SCHEMA {
            return Err(Error::Format {
                path,
                message: format!("지원하지 않는 schema({})", meeting.schema),
            });
        }
        Ok(meeting)
    }

    pub fn write_meeting(&self, dir: &Path, meeting: &Meeting) -> Result<()> {
        fsutil::write_json(&dir.join(MEETING_FILE), meeting)
    }

    pub fn transcript_path(&self, dir: &Path) -> PathBuf {
        dir.join(TRANSCRIPT_FILE)
    }

    pub fn has_transcript(&self, dir: &Path) -> bool {
        self.transcript_path(dir).is_file()
    }

    pub fn read_transcript(&self, dir: &Path) -> Result<Transcript> {
        let path = self.transcript_path(dir);
        if !path.is_file() {
            return Err(Error::NotFound(format!(
                "transcript.json 파일이 없습니다: {}",
                dir.display()
            )));
        }
        let t: Transcript = fsutil::read_json(&path)?;
        if t.schema != SCHEMA {
            return Err(Error::Format {
                path,
                message: format!("지원하지 않는 schema({})", t.schema),
            });
        }
        Ok(t)
    }

    pub fn write_transcript(&self, dir: &Path, transcript: &Transcript) -> Result<()> {
        fsutil::write_json(&self.transcript_path(dir), transcript)
    }

    pub fn corrections_path(&self, dir: &Path) -> PathBuf {
        dir.join(CORRECTIONS_FILE)
    }

    pub fn has_corrections(&self, dir: &Path) -> bool {
        fs::metadata(self.corrections_path(dir)).is_ok_and(|m| m.len() > 0)
    }

    /// 읽을 수 없는 줄은 건너뛴다.
    pub fn read_corrections(&self, dir: &Path) -> Result<Vec<Correction>> {
        let path = self.corrections_path(dir);
        let text = match fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => {
                return Err(Error::io(
                    format!("수정 기록을 읽지 못했습니다({})", path.display()),
                    e,
                ))
            }
        };
        Ok(text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect())
    }

    pub fn append_correction(&self, dir: &Path, correction: &Correction) -> Result<()> {
        let line = serde_json::to_string(correction).map_err(|e| Error::Format {
            path: self.corrections_path(dir),
            message: e.to_string(),
        })?;
        fsutil::append_line(&self.corrections_path(dir), &line)
    }

    pub fn analysis_path(&self, dir: &Path, name: &str, track: &str) -> PathBuf {
        dir.join(ANALYSIS_DIR).join(format!("{name}.{track}.json"))
    }

    pub fn people_dir(&self) -> PathBuf {
        self.kiroku_dir().join("people")
    }

    pub fn people(&self) -> Vec<Person> {
        let mut out: Vec<Person> = fs::read_dir(self.people_dir())
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .filter_map(|e| fsutil::read_json::<Person>(&e.path()).ok())
            .collect();
        out.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
        out
    }

    pub fn person(&self, id: &str) -> Option<Person> {
        if id.contains('/') || id.contains("..") {
            return None;
        }
        fsutil::read_json(&self.people_dir().join(format!("{id}.json"))).ok()
    }

    pub fn find_person_by_name(&self, name: &str) -> Option<Person> {
        let name = name.trim();
        self.people().into_iter().find(|p| p.name.trim() == name)
    }

    /// 이름이 같은 사람이 있으면 그 사람을, 없으면 새로 만든다.
    pub fn person_for_name(&self, name: &str) -> Result<Person> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::InvalidInput("사람 이름이 비어 있습니다".into()));
        }
        if let Some(p) = self.find_person_by_name(name) {
            return Ok(p);
        }
        let person = Person {
            schema: SCHEMA,
            id: format!("p_{}", ulid::Ulid::new()),
            name: name.to_string(),
            created_at: crate::model::now(),
            extra: Default::default(),
        };
        fsutil::write_json(
            &self.people_dir().join(format!("{}.json", person.id)),
            &person,
        )?;
        Ok(person)
    }

    pub fn global_terms_path(&self) -> PathBuf {
        self.kiroku_dir().join("terms.json")
    }

    pub fn project_terms_path(&self, project: &str) -> Result<PathBuf> {
        Ok(self.project_dir(project)?.join("project.json"))
    }

    pub fn read_terms_file(path: &Path) -> Terms {
        fsutil::read_json(path).unwrap_or_default()
    }

    pub fn global_terms(&self) -> Terms {
        Self::read_terms_file(&self.global_terms_path())
    }

    pub fn write_global_terms(&self, terms: &Terms) -> Result<()> {
        fsutil::write_json(&self.global_terms_path(), terms)
    }

    pub fn project_terms(&self, project: &str) -> Terms {
        self.project_terms_path(project)
            .map(|p| Self::read_terms_file(&p))
            .unwrap_or_default()
    }

    pub fn write_project_terms(&self, project: &str, terms: &Terms) -> Result<()> {
        fsutil::write_json(&self.project_terms_path(project)?, terms)
    }

    /// 전사에 넘기는 목록: 프로젝트 `terms`, 사람 이름(이름 순), 전체 `terms`. 빈 것과 중복은 뺀다.
    pub fn terms_for_transcription(&self, project: &str) -> Vec<String> {
        let people: Vec<String> = self.people().into_iter().map(|p| p.name).collect();
        let all = self
            .project_terms(project)
            .terms
            .into_iter()
            .chain(people)
            .chain(self.global_terms().terms);
        let mut seen = HashSet::new();
        all.map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty() && seen.insert(t.clone()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn ts() -> Timestamp {
        chrono::FixedOffset::east_opt(9 * 3600)
            .unwrap()
            .with_ymd_and_hms(2026, 12, 18, 14, 30, 5)
            .unwrap()
    }

    #[test]
    fn folder_names() {
        assert_eq!(
            meeting_folder_name(&ts(), "주간 회의"),
            "2026-12-18 1430 주간 회의"
        );
        assert_eq!(meeting_folder_name(&ts(), ""), "2026-12-18 1430");
        assert_eq!(meeting_folder_name(&ts(), "  "), "2026-12-18 1430");
        assert_eq!(
            meeting_folder_name(&ts(), "a/b:c\nd\te"),
            "2026-12-18 1430 a-b-c-d-e"
        );
    }

    #[test]
    fn folder_name_collisions() {
        let tmp = tempfile::tempdir().unwrap();
        let base = "2026-12-18 1430 주간 회의";
        assert_eq!(unique_folder_name(tmp.path(), base, None), base);
        fs::create_dir(tmp.path().join(base)).unwrap();
        assert_eq!(
            unique_folder_name(tmp.path(), base, None),
            format!("{base} (2)")
        );
        fs::create_dir(tmp.path().join(format!("{base} (2)"))).unwrap();
        assert_eq!(
            unique_folder_name(tmp.path(), base, None),
            format!("{base} (3)")
        );
        let own = tmp.path().join(base);
        assert_eq!(unique_folder_name(tmp.path(), base, Some(&own)), base);
    }

    #[test]
    fn long_titles_are_cut() {
        let title = "가".repeat(300);
        let name = meeting_folder_name(&ts(), &title);
        assert!(name.len() < 255);
    }

    #[test]
    fn project_names_are_checked() {
        assert!(validate_project_name("시험").is_ok());
        for bad in ["", " ", ".hidden", "a/b", " x", "tab\t"] {
            assert!(validate_project_name(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn terms_order_and_dedup() {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::new(tmp.path());
        store.ensure_project("p").unwrap();
        store
            .write_project_terms(
                "p",
                &Terms {
                    terms: vec!["베타".into(), " ".into(), "알파".into()],
                    ..Default::default()
                },
            )
            .unwrap();
        store
            .write_global_terms(&Terms {
                terms: vec!["알파".into(), "공통".into(), "김민수".into()],
                ..Default::default()
            })
            .unwrap();
        store.person_for_name("김민수").unwrap();
        store.person_for_name(" 가나 ").unwrap();
        assert_eq!(
            store.terms_for_transcription("p"),
            vec!["베타", "알파", "가나", "김민수", "공통"]
        );
    }

    #[test]
    fn same_name_person_is_reused() {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::new(tmp.path());
        let a = store.person_for_name("김민수").unwrap();
        let b = store.person_for_name(" 김민수 ").unwrap();
        assert_eq!(a.id, b.id);
        assert!(a.id.starts_with("p_"));
        assert_eq!(store.people().len(), 1);
    }
}
