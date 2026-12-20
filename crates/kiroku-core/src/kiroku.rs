//! 앱이 들고 쓰는 진입점. 설정, 저장 위치, 색인을 묶는다.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::connector::{self, CheckReport, ConnectorError, InstallProgress, RunOptions};
use crate::error::{Error, Result};
use crate::fsutil;
use crate::index::{self, Index, ListFilter, MeetingSummary, ProjectSummary, ReindexReport};
use crate::model::{Meeting, Person, Settings, Stage, StageState, Terms, Transcript};
use crate::paths::Paths;
use crate::store::Store;
use kiroku_protocol::Capability;

impl Settings {
    /// `settings.json`을 읽는다. 없으면 기본값이다.
    pub fn load(paths: &Paths) -> Result<Settings> {
        let file = paths.settings_file();
        if !file.is_file() {
            return Ok(Settings::defaults());
        }
        fsutil::read_json(&file)
    }

    pub fn save(&self, paths: &Paths) -> Result<()> {
        fsutil::write_json(&paths.settings_file(), self)
    }
}

/// 설정된 기능 하나의 준비 점검 결과.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConfiguredCheck {
    pub capability: Capability,
    /// 설정에 정해진 커넥터 이름. 정해져 있지 않으면 `None`
    pub connector: Option<String>,
    pub report: Option<CheckReport>,
    pub error: Option<String>,
}

pub struct Kiroku {
    pub(crate) paths: Paths,
    pub(crate) settings: Settings,
    pub(crate) store: Store,
    pub(crate) index: Index,
    pub(crate) options: RunOptions,
    locks: Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>,
}

impl Kiroku {
    /// 설정 파일을 읽어 연다. 색인이 새로 만들어졌으면 전체를 다시 만든다.
    pub fn open(paths: Paths) -> Result<Kiroku> {
        let settings = Settings::load(&paths)?;
        Kiroku::open_with(paths, settings, RunOptions::default())
    }

    pub fn open_with(paths: Paths, settings: Settings, options: RunOptions) -> Result<Kiroku> {
        let (index, fresh) = Index::open(&paths.index_file())?;
        let k = Kiroku {
            store: Store::new(settings.data_root.clone()),
            paths,
            settings,
            index,
            options,
            locks: Mutex::new(HashMap::new()),
        };
        if fresh {
            k.reindex()?;
        }
        Ok(k)
    }

    pub fn paths(&self) -> &Paths {
        &self.paths
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    pub fn run_options(&self) -> &RunOptions {
        &self.options
    }

    pub fn set_run_options(&mut self, options: RunOptions) {
        self.options = options;
    }

    pub(crate) fn lock_for(&self, dir: &Path) -> Arc<Mutex<()>> {
        let mut map = self.locks.lock().expect("잠금 표");
        map.entry(dir.to_path_buf()).or_default().clone()
    }

    /// `meeting.json`을 읽어 고치고 쓴 뒤 색인을 갱신한다. 같은 회의의 쓰기는 한 번에 하나씩 한다.
    pub fn modify_meeting<R>(&self, dir: &Path, f: impl FnOnce(&mut Meeting) -> R) -> Result<R> {
        let lock = self.lock_for(dir);
        let result = {
            let _guard = lock.lock().expect("회의 잠금");
            let mut meeting = self.store.read_meeting(dir)?;
            let r = f(&mut meeting);
            self.store.write_meeting(dir, &meeting)?;
            r
        };
        self.refresh_meeting(dir)?;
        Ok(result)
    }

    pub fn read_meeting(&self, dir: &Path) -> Result<Meeting> {
        self.store.read_meeting(dir)
    }

    pub fn read_transcript(&self, dir: &Path) -> Result<Transcript> {
        self.store.read_transcript(dir)
    }

    /// 회의 폴더 하나를 다시 읽어 색인의 그 줄만 고친다. 폴더가 없어졌으면 줄을 뺀다.
    pub fn refresh_meeting(&self, dir: &Path) -> Result<Vec<String>> {
        if !dir.join(crate::store::MEETING_FILE).is_file() {
            self.index.remove_path(dir)?;
            return Ok(Vec::new());
        }
        self.index.upsert(&index::summarize(&self.store, dir))
    }

    /// 저장 위치를 훑어 색인을 새로 채운다. 사라진 회의는 색인에서 빠진다.
    pub fn reindex(&self) -> Result<ReindexReport> {
        let all: Vec<MeetingSummary> = self
            .store
            .meeting_dirs()?
            .iter()
            .map(|d| index::summarize(&self.store, d))
            .collect();
        let unreadable = all
            .iter()
            .filter(|s| s.status == index::MeetingStatus::Unreadable)
            .count();
        let total = all.len();
        let warnings = self.index.replace_all(all)?;
        Ok(ReindexReport {
            meetings: total - warnings.len(),
            unreadable,
            warnings,
        })
    }

    pub fn list_meetings(&self, filter: &ListFilter) -> Result<Vec<MeetingSummary>> {
        self.index.list(filter)
    }

    pub fn meeting_by_id(&self, id: &str) -> Result<Option<MeetingSummary>> {
        self.index.get_by_id(id)
    }

    /// 폴더로 있는 프로젝트와 색인의 회의 수.
    pub fn list_projects(&self) -> Result<Vec<ProjectSummary>> {
        let counts = self.index.project_counts()?;
        let mut names = self.store.projects()?;
        for k in counts.keys() {
            if !names.contains(k) {
                names.push(k.clone());
            }
        }
        names.sort();
        Ok(names
            .into_iter()
            .map(|name| ProjectSummary {
                meetings: counts.get(&name).copied().unwrap_or(0),
                name,
            })
            .collect())
    }

    /// 날짜(`YYYY-MM-DD`, 현지 날짜, 양 끝 포함)로 거른 목록. 최신순.
    pub fn list_meetings_by_local_dates(
        &self,
        project: Option<&str>,
        from: Option<&str>,
        to: Option<&str>,
    ) -> Result<Vec<MeetingSummary>> {
        self.index
            .list(&ListFilter::from_local_dates(project, from, to)?)
    }

    /// 사람 목록(이름순).
    pub fn list_people(&self) -> Vec<Person> {
        self.store.people()
    }

    /// 고유명사 목록. `project`가 없으면 전체 공통 목록이다.
    pub fn get_terms(&self, project: Option<&str>) -> Vec<String> {
        match project {
            Some(p) => self.store.project_terms(p).terms,
            None => self.store.global_terms().terms,
        }
    }

    /// 고유명사 목록을 저장한다. 앞뒤 공백을 지우고 빈 것과 중복을 뺀 목록을 돌려준다.
    pub fn set_terms(&self, project: Option<&str>, terms: &[String]) -> Result<Vec<String>> {
        let mut seen = std::collections::HashSet::new();
        let cleaned: Vec<String> = terms
            .iter()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty() && seen.insert(t.clone()))
            .collect();
        match project {
            Some(p) => {
                self.store.ensure_project(p)?;
                let mut file: Terms = self.store.project_terms(p);
                file.terms = cleaned.clone();
                self.store.write_project_terms(p, &file)?;
            }
            None => {
                let mut file: Terms = self.store.global_terms();
                file.terms = cleaned.clone();
                self.store.write_global_terms(&file)?;
            }
        }
        Ok(cleaned)
    }

    /// 프로젝트 폴더를 만든다. 이미 있으면 `Error::AlreadyExists`.
    pub fn create_project(&self, name: &str) -> Result<ProjectSummary> {
        let dir = self.store.project_dir(name)?;
        if dir.exists() {
            return Err(Error::AlreadyExists(format!("프로젝트 '{name}'")));
        }
        self.store.ensure_project(name)?;
        Ok(ProjectSummary {
            name: name.to_string(),
            meetings: 0,
        })
    }

    /// 회의 `id`로 회의 폴더를 찾는다. 색인에 없거나 낡았으면 한 번 다시 만들어 찾는다.
    pub fn meeting_dir_by_id(&self, id: &str) -> Result<PathBuf> {
        for attempt in 0..2 {
            if let Some(s) = self.index.get_by_id(id)? {
                if s.path.join(crate::store::MEETING_FILE).is_file() {
                    return Ok(s.path);
                }
            }
            if attempt == 0 {
                self.reindex()?;
            }
        }
        Err(Error::NotFound(format!("회의를 찾을 수 없습니다: {id}")))
    }

    /// 끝나지 않은 회의: 녹음이 끝났고 전사가 실패하지 않았으며 `pending`이나 `running`인 단계가 남은 회의.
    /// 앱이 시작할 때 `recover_on_startup` 뒤에 부르면 처리 대기열에 넣을 목록이 된다(오래된 것부터).
    pub fn unfinished_meetings(&self) -> Result<Vec<MeetingSummary>> {
        let mut all = self.index.list(&ListFilter::default())?;
        all.retain(|s| {
            let Some(stages) = &s.stages else {
                return false;
            };
            s.status != crate::index::MeetingStatus::Recording
                && stages.get(&Stage::Transcription) != Some(&StageState::Failed)
                && stages
                    .values()
                    .any(|st| matches!(st, StageState::Pending | StageState::Running))
        });
        all.reverse();
        Ok(all)
    }

    pub fn check_connector(
        &self,
        name: &str,
        config: &serde_json::Value,
    ) -> std::result::Result<CheckReport, ConnectorError> {
        connector::check(&self.paths, &self.options, name, config)
    }

    /// 설정에 정해진 기능마다 준비 점검을 한다.
    pub fn check_configured(&self) -> Vec<ConfiguredCheck> {
        Capability::ALL
            .into_iter()
            .map(
                |capability| match self.settings.connectors.for_capability(capability) {
                    None => ConfiguredCheck {
                        capability,
                        connector: None,
                        report: None,
                        error: None,
                    },
                    Some(s) => match self.check_connector(&s.name, &s.config) {
                        Ok(r) => ConfiguredCheck {
                            capability,
                            connector: Some(s.name.clone()),
                            report: Some(r),
                            error: None,
                        },
                        Err(e) => ConfiguredCheck {
                            capability,
                            connector: Some(s.name.clone()),
                            report: None,
                            error: Some(e.to_string()),
                        },
                    },
                },
            )
            .collect()
    }

    /// `name`을 쓰도록 설정된 기능의 `config`를 넘겨 설치한다. 설정에 없으면 빈 `config`다.
    pub fn install_connector(
        &self,
        name: &str,
        keys: &[String],
        on_progress: &(dyn Fn(InstallProgress) + Send + Sync),
    ) -> std::result::Result<(), ConnectorError> {
        let config = Capability::ALL
            .into_iter()
            .filter_map(|c| self.settings.connectors.for_capability(c))
            .find(|s| s.name == name)
            .map_or_else(|| serde_json::json!({}), |s| s.config.clone());
        connector::install(&self.paths, &self.options, name, keys, &config, on_progress)
    }

    pub(crate) fn require_meeting_dir(&self, dir: &Path) -> Result<()> {
        if dir.join(crate::store::MEETING_FILE).is_file() {
            Ok(())
        } else {
            Err(Error::NotFound(format!(
                "회의 폴더가 아닙니다: {}",
                dir.display()
            )))
        }
    }
}
