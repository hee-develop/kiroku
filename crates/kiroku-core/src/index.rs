//! `index.sqlite`: 회의 목록 색인(`core.md` 6장). 저장 위치를 훑어 언제든 다시 만들 수 있다.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::fsutil::modified_nanos;
use crate::model::{AudioStateKind, Stage, StageState, Timestamp};
use crate::store::{Store, MEETING_FILE, TRANSCRIPT_FILE};

const USER_VERSION: i32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeetingStatus {
    Unreadable,
    Recording,
    Ready,
    Failed,
    Processing,
}

impl MeetingStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            MeetingStatus::Unreadable => "unreadable",
            MeetingStatus::Recording => "recording",
            MeetingStatus::Ready => "ready",
            MeetingStatus::Failed => "failed",
            MeetingStatus::Processing => "processing",
        }
    }

    fn parse(s: &str) -> MeetingStatus {
        [
            Self::Unreadable,
            Self::Recording,
            Self::Ready,
            Self::Failed,
            Self::Processing,
        ]
        .into_iter()
        .find(|m| m.as_str() == s)
        .unwrap_or(MeetingStatus::Unreadable)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeetingSummary {
    /// 읽을 수 없는 회의는 `None`
    pub id: Option<String>,
    pub path: PathBuf,
    pub project: String,
    pub title: String,
    /// 제목이 비면 회의 폴더의 이름
    pub display_title: String,
    /// 읽을 수 없는 회의도 폴더 이름의 앞부분이나 폴더 수정 시각으로 채운다
    pub started_at: Option<Timestamp>,
    pub duration_sec: Option<f64>,
    pub audio_state: Option<AudioStateKind>,
    pub status: MeetingStatus,
    pub reviewed: bool,
    pub utterance_count: u32,
    pub speakers: Vec<String>,
    pub stages: Option<BTreeMap<Stage, StageState>>,
    /// 단계별 오류(오류가 있는 단계만)
    pub stage_errors: BTreeMap<Stage, String>,
    /// 읽을 수 없는 이유, 아니면 처음 실패한 단계의 오류
    pub error: Option<String>,
    pub meeting_modified_ns: i64,
    pub transcript_modified_ns: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ListFilter {
    pub project: Option<String>,
    /// 시작 시각이 이 시각 이후(포함)
    pub from: Option<Timestamp>,
    /// 시작 시각이 이 시각 이전(포함)
    pub to: Option<Timestamp>,
}

impl ListFilter {
    /// `YYYY-MM-DD`(현지 날짜, 양 끝 포함)로 만든다. `to`는 그날의 마지막 순간까지 포함한다.
    pub fn from_local_dates(
        project: Option<&str>,
        from: Option<&str>,
        to: Option<&str>,
    ) -> crate::error::Result<ListFilter> {
        use chrono::{Local, NaiveDate, TimeZone};
        let parse = |s: &str| {
            NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").map_err(|_| {
                crate::error::Error::InvalidInput(format!("날짜는 YYYY-MM-DD 형식이어야 합니다: {s}"))
            })
        };
        let at = |d: NaiveDate, end: bool| {
            let t = if end {
                d.and_hms_milli_opt(23, 59, 59, 999)
            } else {
                d.and_hms_opt(0, 0, 0)
            }
            .expect("올바른 시각");
            Local
                .from_local_datetime(&t)
                .earliest()
                .map(|t| t.fixed_offset())
                .ok_or_else(|| {
                    crate::error::Error::InvalidInput(format!("현지 시각으로 변환하지 못했습니다: {d}"))
                })
        };
        Ok(ListFilter {
            project: project.map(str::to_string),
            from: from
                .map(|f| parse(f).and_then(|d| at(d, false)))
                .transpose()?,
            to: to.map(|f| parse(f).and_then(|d| at(d, true))).transpose()?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectSummary {
    pub name: String,
    pub meetings: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReindexReport {
    pub meetings: usize,
    pub unreadable: usize,
    pub warnings: Vec<String>,
}

fn stable_id(path: &Path) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in path.to_string_lossy().as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("unreadable-{h:016x}")
}

/// 폴더 이름 앞부분(`YYYY-MM-DD HHMM`)에서 시작 시각을 읽는다. 못 읽으면 폴더의 수정 시각이다.
fn started_from_folder(dir: &Path, folder: &str) -> Option<Timestamp> {
    use chrono::TimeZone;
    let parsed = folder
        .get(..15)
        .and_then(|p| chrono::NaiveDateTime::parse_from_str(p, "%Y-%m-%d %H%M").ok())
        .and_then(|n| chrono::Local.from_local_datetime(&n).earliest())
        .map(|t| t.fixed_offset());
    parsed.or_else(|| {
        let m = std::fs::metadata(dir).ok()?.modified().ok()?;
        let t: chrono::DateTime<chrono::Local> = m.into();
        Some(t.fixed_offset())
    })
}

/// 회의 폴더 하나를 읽어 색인 한 줄을 만든다.
pub fn summarize(store: &Store, dir: &Path) -> MeetingSummary {
    let project = store.project_name_of(dir);
    let folder = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let meeting_ns = modified_nanos(&dir.join(MEETING_FILE)).unwrap_or(0);
    let transcript_ns = modified_nanos(&dir.join(TRANSCRIPT_FILE));
    let unreadable =
        |id: Option<String>, started: Option<Timestamp>, message: String| MeetingSummary {
            id: Some(id.unwrap_or_else(|| stable_id(dir))),
            path: dir.to_path_buf(),
            project: project.clone(),
            title: folder.clone(),
            display_title: folder.clone(),
            started_at: started.or_else(|| started_from_folder(dir, &folder)),
            duration_sec: None,
            audio_state: None,
            status: MeetingStatus::Unreadable,
            reviewed: false,
            utterance_count: 0,
            speakers: Vec::new(),
            stages: None,
            stage_errors: BTreeMap::new(),
            error: Some(message),
            meeting_modified_ns: meeting_ns,
            transcript_modified_ns: transcript_ns,
        };

    let meeting = match store.read_meeting(dir) {
        Ok(m) => m,
        Err(e) => return unreadable(None, None, e.to_string()),
    };
    let (utterance_count, speakers) = if store.has_transcript(dir) {
        match store.read_transcript(dir) {
            Ok(t) => {
                let names = t
                    .speakers
                    .iter()
                    .filter(|s| t.utterances.iter().any(|u| u.speaker == s.id))
                    .map(|s| {
                        s.person_id
                            .as_deref()
                            .and_then(|p| store.person(p))
                            .map_or_else(|| s.label.clone(), |p| p.name)
                    })
                    .collect();
                (t.utterances.len() as u32, names)
            }
            Err(e) => return unreadable(Some(meeting.id), Some(meeting.started_at), e.to_string()),
        }
    } else {
        (0, Vec::new())
    };

    let p = &meeting.processing;
    let status = if meeting.ended_at.is_none() {
        MeetingStatus::Recording
    } else if p.merge.state == StageState::Done {
        MeetingStatus::Ready
    } else if p.transcription.state == StageState::Failed {
        MeetingStatus::Failed
    } else {
        MeetingStatus::Processing
    };
    let stage_errors: BTreeMap<Stage, String> = Stage::ALL
        .into_iter()
        .filter_map(|s| p.get(s).error.clone().map(|e| (s, e)))
        .collect();
    let error = Stage::ALL
        .into_iter()
        .find(|s| p.state(*s) == StageState::Failed)
        .and_then(|s| stage_errors.get(&s).cloned());
    let display_title = if meeting.title.trim().is_empty() {
        folder.clone()
    } else {
        meeting.title.clone()
    };
    MeetingSummary {
        id: Some(meeting.id.clone()),
        path: dir.to_path_buf(),
        project,
        title: meeting.title.clone(),
        display_title,
        started_at: Some(meeting.started_at),
        duration_sec: meeting.duration_sec,
        audio_state: Some(meeting.audio.state),
        status,
        reviewed: meeting.review.speakers_reviewed,
        utterance_count,
        speakers,
        stages: Some(Stage::ALL.into_iter().map(|s| (s, p.state(s))).collect()),
        stage_errors,
        error,
        meeting_modified_ns: meeting_ns,
        transcript_modified_ns: transcript_ns,
    }
}

pub struct Index {
    conn: Mutex<Connection>,
}

const COLUMNS: &str = "path, id, project, title, started_at, duration_sec, audio_state, status, reviewed, utterance_count, speakers, stages, error, meeting_mtime, transcript_mtime, display_title, stage_errors";

fn row_to_summary(r: &rusqlite::Row<'_>) -> rusqlite::Result<MeetingSummary> {
    let started: Option<String> = r.get(4)?;
    let audio: Option<String> = r.get(6)?;
    let speakers: String = r.get(10)?;
    let stages: Option<String> = r.get(11)?;
    let path: String = r.get(0)?;
    Ok(MeetingSummary {
        path: PathBuf::from(path),
        id: r.get(1)?,
        project: r.get(2)?,
        title: r.get(3)?,
        started_at: started.and_then(|s| Timestamp::parse_from_rfc3339(&s).ok()),
        duration_sec: r.get(5)?,
        audio_state: audio.and_then(|a| AudioStateKind::parse(&a)),
        status: MeetingStatus::parse(&r.get::<_, String>(7)?),
        reviewed: r.get::<_, i64>(8)? != 0,
        utterance_count: r.get::<_, i64>(9)? as u32,
        speakers: serde_json::from_str(&speakers).unwrap_or_default(),
        stages: stages.and_then(|s| serde_json::from_str(&s).ok()),
        error: r.get(12)?,
        meeting_modified_ns: r.get(13)?,
        transcript_modified_ns: r.get(14)?,
        display_title: r.get(15)?,
        stage_errors: serde_json::from_str::<BTreeMap<Stage, String>>(&r.get::<_, String>(16)?)
            .unwrap_or_default(),
    })
}

impl Index {
    /// 열어서 돌려준다. 새로 만들었거나 형식이 낡아 비웠으면 `true`(다시 만들어야 한다).
    pub fn open(path: &Path) -> Result<(Index, bool)> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                crate::error::Error::io(format!("폴더를 만들지 못했습니다({})", parent.display()), e)
            })?;
        }
        let conn = Connection::open(path)?;
        let version: i32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        let fresh = version != USER_VERSION;
        if fresh {
            conn.execute_batch(&format!(
                "DROP TABLE IF EXISTS meetings;
                 CREATE TABLE meetings (
                   path TEXT PRIMARY KEY, id TEXT UNIQUE, project TEXT NOT NULL, title TEXT NOT NULL,
                   started_at TEXT, started_ms INTEGER, duration_sec REAL, audio_state TEXT,
                   status TEXT NOT NULL, reviewed INTEGER NOT NULL, utterance_count INTEGER NOT NULL,
                   speakers TEXT NOT NULL, stages TEXT, error TEXT,
                   meeting_mtime INTEGER NOT NULL, transcript_mtime INTEGER,
                   display_title TEXT NOT NULL DEFAULT '', stage_errors TEXT NOT NULL DEFAULT '{{}}');
                 CREATE INDEX meetings_started ON meetings(started_ms);
                 PRAGMA user_version = {USER_VERSION};"
            ))?;
        }
        Ok((
            Index {
                conn: Mutex::new(conn),
            },
            fresh,
        ))
    }

    fn insert(conn: &Connection, s: &MeetingSummary) -> rusqlite::Result<()> {
        conn.execute(
            &format!("INSERT OR REPLACE INTO meetings ({COLUMNS}, started_ms) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18)"),
            params![
                s.path.to_string_lossy(),
                s.id,
                s.project,
                s.title,
                s.started_at.map(|t| t.to_rfc3339()),
                s.duration_sec,
                s.audio_state.map(AudioStateKind::as_str),
                s.status.as_str(),
                i64::from(s.reviewed),
                i64::from(s.utterance_count),
                serde_json::to_string(&s.speakers).unwrap_or_else(|_| "[]".into()),
                s.stages.as_ref().and_then(|v| serde_json::to_string(v).ok()),
                s.error,
                s.meeting_modified_ns,
                s.transcript_modified_ns,
                s.display_title,
                serde_json::to_string(&s.stage_errors).unwrap_or_else(|_| "{}".into()),
                s.started_at.map(|t| t.timestamp_millis()),
            ],
        )?;
        Ok(())
    }

    /// 한 줄을 넣거나 고친다. 같은 `id`의 다른 폴더가 있으면 `meeting.json`이 나중에 고쳐진 쪽을 쓰고 경고를 돌려준다.
    pub fn upsert(&self, s: &MeetingSummary) -> Result<Vec<String>> {
        let conn = self.conn.lock().expect("색인 잠금");
        let mut warnings = Vec::new();
        if let Some(id) = &s.id {
            let other: Option<(String, i64)> = conn
                .query_row(
                    "SELECT path, meeting_mtime FROM meetings WHERE id = ?1 AND path != ?2",
                    params![id, s.path.to_string_lossy()],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            if let Some((other_path, other_mtime)) = other {
                let other_path = PathBuf::from(other_path);
                let alive = other_path.join(MEETING_FILE).is_file();
                if alive && other_mtime >= s.meeting_modified_ns {
                    warnings.push(format!(
                        "같은 ID의 회의 폴더가 중복되었습니다. 더 최근에 수정된 {} 경로를 사용하고 {} 경로는 무시합니다",
                        other_path.display(),
                        s.path.display()
                    ));
                    conn.execute(
                        "DELETE FROM meetings WHERE path = ?1",
                        params![s.path.to_string_lossy()],
                    )?;
                    return Ok(warnings);
                }
                if alive {
                    warnings.push(format!(
                        "같은 ID의 회의 폴더가 중복되었습니다. 더 최근에 수정된 {} 경로를 사용하고 {} 경로는 무시합니다",
                        s.path.display(),
                        other_path.display()
                    ));
                }
                conn.execute(
                    "DELETE FROM meetings WHERE path = ?1",
                    params![other_path.to_string_lossy()],
                )?;
            }
        }
        Self::insert(&conn, s)?;
        Ok(warnings)
    }

    pub fn remove_path(&self, path: &Path) -> Result<()> {
        let conn = self.conn.lock().expect("색인 잠금");
        conn.execute(
            "DELETE FROM meetings WHERE path = ?1",
            params![path.to_string_lossy()],
        )?;
        Ok(())
    }

    /// 폴더 아래의 모든 회의를 뺀다(프로젝트 폴더가 없어졌을 때).
    pub fn remove_under(&self, dir: &Path) -> Result<()> {
        let conn = self.conn.lock().expect("색인 잠금");
        let prefix = format!("{}/", dir.to_string_lossy().trim_end_matches('/'));
        conn.execute(
            "DELETE FROM meetings WHERE substr(path, 1, length(?1)) = ?1",
            params![prefix],
        )?;
        Ok(())
    }

    /// 색인 전체를 `all`로 바꾼다. 같은 `id`가 둘이면 나중에 고친 쪽만 남기고 경고를 돌려준다.
    pub fn replace_all(&self, all: Vec<MeetingSummary>) -> Result<Vec<String>> {
        let mut warnings = Vec::new();
        let mut by_id: HashMap<String, usize> = HashMap::new();
        let mut keep: Vec<Option<MeetingSummary>> = Vec::with_capacity(all.len());
        for s in all {
            match s.id.clone() {
                Some(id) => match by_id.get(&id).copied() {
                    Some(i) => {
                        let existing = keep[i].as_ref().expect("있음");
                        let (winner, loser) =
                            if s.meeting_modified_ns > existing.meeting_modified_ns {
                                (s.path.clone(), existing.path.clone())
                            } else {
                                (existing.path.clone(), s.path.clone())
                            };
                        warnings.push(format!(
                            "같은 ID의 회의 폴더가 중복되었습니다. 더 최근에 수정된 {} 경로를 사용하고 {} 경로는 무시합니다",
                            winner.display(),
                            loser.display()
                        ));
                        if winner == s.path {
                            keep[i] = Some(s);
                        }
                    }
                    None => {
                        by_id.insert(id, keep.len());
                        keep.push(Some(s));
                    }
                },
                None => keep.push(Some(s)),
            }
        }
        let mut conn = self.conn.lock().expect("색인 잠금");
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM meetings", [])?;
        for s in keep.iter().flatten() {
            Self::insert(&tx, s)?;
        }
        tx.commit()?;
        Ok(warnings)
    }

    pub fn list(&self, filter: &ListFilter) -> Result<Vec<MeetingSummary>> {
        let conn = self.conn.lock().expect("색인 잠금");
        let mut sql = format!("SELECT {COLUMNS} FROM meetings WHERE 1=1");
        let mut args: Vec<rusqlite::types::Value> = Vec::new();
        if let Some(p) = &filter.project {
            sql.push_str(" AND project = ?");
            args.push(p.clone().into());
        }
        if let Some(f) = filter.from {
            sql.push_str(" AND started_ms >= ?");
            args.push(f.timestamp_millis().into());
        }
        if let Some(t) = filter.to {
            sql.push_str(" AND started_ms <= ?");
            args.push(t.timestamp_millis().into());
        }
        sql.push_str(" ORDER BY started_ms IS NULL, started_ms DESC, path");
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(args), row_to_summary)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn get_by_id(&self, id: &str) -> Result<Option<MeetingSummary>> {
        let conn = self.conn.lock().expect("색인 잠금");
        Ok(conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM meetings WHERE id = ?1"),
                params![id],
                row_to_summary,
            )
            .optional()?)
    }

    pub fn get_by_path(&self, path: &Path) -> Result<Option<MeetingSummary>> {
        let conn = self.conn.lock().expect("색인 잠금");
        Ok(conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM meetings WHERE path = ?1"),
                params![path.to_string_lossy()],
                row_to_summary,
            )
            .optional()?)
    }

    /// 프로젝트별 회의 수.
    pub fn project_counts(&self) -> Result<BTreeMap<String, usize>> {
        let conn = self.conn.lock().expect("색인 잠금");
        let mut stmt = conn.prepare("SELECT project, COUNT(*) FROM meetings GROUP BY project")?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as usize))
        })?;
        Ok(rows.collect::<rusqlite::Result<BTreeMap<_, _>>>()?)
    }
}
