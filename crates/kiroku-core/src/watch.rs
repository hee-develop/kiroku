//! 저장 위치 감시: 파일이 바뀌면 색인을 부분 갱신한다(`core.md` 6장).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use notify::{EventKind, RecursiveMode, Watcher};

use crate::error::{Error, Result};
use crate::index::ListFilter;
use crate::kiroku::Kiroku;
use crate::store::{MEETING_FILE, TRANSCRIPT_FILE};

const DEBOUNCE: Duration = Duration::from_millis(500);
const MAX_BATCH: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Affected {
    Project(PathBuf),
    Meeting(PathBuf),
}

fn affected(root: &Path, canonical_root: &Path, path: &Path) -> Option<Affected> {
    let rel = path
        .strip_prefix(canonical_root)
        .or_else(|_| path.strip_prefix(root))
        .ok()?;
    let parts: Vec<_> = rel.components().collect();
    let first = parts.first()?.as_os_str().to_string_lossy();
    if first.starts_with('.') {
        return None;
    }
    match parts.len() {
        1 => Some(Affected::Project(root.join(rel))),
        2 => Some(Affected::Meeting(root.join(rel))),
        3 => {
            let name = parts[2].as_os_str().to_string_lossy();
            (name == MEETING_FILE || name == TRANSCRIPT_FILE)
                .then(|| Affected::Meeting(root.join(parts[0]).join(parts[1])))
        }
        _ => None,
    }
}

/// 버리면 감시가 멈춘다.
pub struct WatchHandle {
    watcher: Option<notify::RecommendedWatcher>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for WatchHandle {
    fn drop(&mut self) {
        self.watcher = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Kiroku {
    fn refresh_project(&self, project_dir: &Path) -> Vec<PathBuf> {
        let mut dirs: BTreeSet<PathBuf> = self
            .store
            .meeting_dirs_in(project_dir)
            .into_iter()
            .collect();
        if let Some(name) = project_dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
        {
            let rows = self
                .index
                .list(&ListFilter {
                    project: Some(name),
                    ..Default::default()
                })
                .unwrap_or_default();
            dirs.extend(rows.into_iter().map(|r| r.path));
        }
        for d in &dirs {
            let _ = self.refresh_meeting(d);
        }
        dirs.into_iter().collect()
    }

    /// 저장 위치를 감시한다. `meeting.json`이나 `transcript.json`이 바뀌거나 회의 폴더가 생기고 없어지고 옮겨지면
    /// 부분 갱신을 하고 `on_change`에 갱신한 회의 폴더들을 알린다. 0.5초 안의 연속 변경은 한 번으로 묶는다.
    pub fn start_watching(
        self: &Arc<Self>,
        on_change: impl Fn(Vec<PathBuf>) + Send + 'static,
    ) -> Result<WatchHandle> {
        let root = self.store.root().to_path_buf();
        std::fs::create_dir_all(&root)
            .map_err(|e| Error::io(format!("저장 위치를 만들지 못했습니다({})", root.display()), e))?;
        let canonical = root.canonicalize().unwrap_or_else(|_| root.clone());
        let (tx, rx) = mpsc::channel::<Affected>();
        let (root2, canon2) = (root.clone(), canonical.clone());
        let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            let Ok(ev) = res else { return };
            if matches!(ev.kind, EventKind::Access(_)) {
                return;
            }
            for p in &ev.paths {
                if let Some(a) = affected(&root2, &canon2, p) {
                    let _ = tx.send(a);
                }
            }
        })
        .map_err(|e| Error::InvalidState(format!("파일 감시를 시작하지 못했습니다: {e}")))?;
        watcher
            .watch(&canonical, RecursiveMode::Recursive)
            .map_err(|e| Error::InvalidState(format!("파일 감시를 시작하지 못했습니다: {e}")))?;

        let me = Arc::clone(self);
        let thread = std::thread::spawn(move || {
            while let Ok(first) = rx.recv() {
                let mut batch = BTreeSet::from([first]);
                let began = Instant::now();
                let mut closed = false;
                while began.elapsed() < MAX_BATCH {
                    match rx.recv_timeout(DEBOUNCE) {
                        Ok(a) => {
                            batch.insert(a);
                        }
                        Err(RecvTimeoutError::Timeout) => break,
                        Err(RecvTimeoutError::Disconnected) => {
                            closed = true;
                            break;
                        }
                    }
                }
                let mut changed: BTreeSet<PathBuf> = BTreeSet::new();
                for a in batch {
                    match a {
                        Affected::Meeting(d) => {
                            let _ = me.refresh_meeting(&d);
                            changed.insert(d);
                        }
                        Affected::Project(p) => changed.extend(me.refresh_project(&p)),
                    }
                }
                on_change(changed.into_iter().collect());
                if closed {
                    break;
                }
            }
        });
        Ok(WatchHandle {
            watcher: Some(watcher),
            thread: Some(thread),
        })
    }
}
