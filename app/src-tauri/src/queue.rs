//! 처리 대기열. 회의를 한 번에 하나씩, 들어온 순서대로 처리한다.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use kiroku_core::model::Stage;
use kiroku_core::pipeline::ProcessOptions;
use kiroku_core::Kiroku;
use serde_json::json;

use crate::host::Host;
use crate::wire::Live;

pub fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Job {
    core: Arc<Kiroku>,
    meeting_id: String,
    from: Option<Stage>,
}

struct Shared {
    host: Arc<dyn Host>,
    /// 대기 중이거나 처리 중인 회의 id
    pending: Mutex<HashSet<String>>,
    live: Mutex<HashMap<String, Live>>,
}

pub struct ProcessingQueue {
    shared: Arc<Shared>,
    tx: Sender<Job>,
}

impl ProcessingQueue {
    pub fn new(host: Arc<dyn Host>) -> ProcessingQueue {
        let shared = Arc::new(Shared { host, pending: Mutex::new(HashSet::new()), live: Mutex::new(HashMap::new()) });
        let (tx, rx) = mpsc::channel();
        let worker = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("kiroku-queue".into())
            .spawn(move || work(&worker, &rx))
            .expect("처리 스레드를 시작하지 못했습니다");
        ProcessingQueue { shared, tx }
    }

    /// 이미 대기 중이거나 처리 중이면 `false`.
    pub fn enqueue(&self, core: Arc<Kiroku>, meeting_id: String, from: Option<Stage>) -> bool {
        if !locked(&self.shared.pending).insert(meeting_id.clone()) {
            return false;
        }
        if self.tx.send(Job { core, meeting_id: meeting_id.clone(), from }).is_err() {
            locked(&self.shared.pending).remove(&meeting_id);
            return false;
        }
        true
    }

    pub fn is_pending(&self, meeting_id: &str) -> bool {
        locked(&self.shared.pending).contains(meeting_id)
    }

    pub fn live(&self, meeting_id: &str) -> Option<Live> {
        locked(&self.shared.live).get(meeting_id).cloned()
    }

    pub fn pending_count(&self) -> usize {
        locked(&self.shared.pending).len()
    }
}

fn work(shared: &Shared, rx: &Receiver<Job>) {
    while let Ok(job) = rx.recv() {
        run(shared, &job);
        locked(&shared.live).remove(&job.meeting_id);
        locked(&shared.pending).remove(&job.meeting_id);
        shared.host.emit("meeting-changed", json!({ "meeting_id": job.meeting_id }));
    }
}

fn run(shared: &Shared, job: &Job) {
    let id = job.meeting_id.as_str();
    let dir = match job.core.meeting_dir_by_id(id) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("처리할 회의를 찾지 못했습니다({id}): {e}");
            return;
        }
    };
    let on_event = |ev: kiroku_core::pipeline::ProgressEvent| {
        {
            let mut live = locked(&shared.live);
            let entry = live.entry(ev.meeting_id.clone()).or_default();
            if ev.state == kiroku_core::model::StageState::Running {
                entry.insert(ev.stage, ev.fraction);
            } else {
                entry.remove(&ev.stage);
            }
        }
        shared.host.emit(
            "processing-progress",
            json!({
                "meeting_id": ev.meeting_id,
                "step": ev.stage.as_str(),
                "state": ev.state.as_str(),
                "fraction": ev.fraction,
            }),
        );
    };
    if let Err(e) = job.core.process(&dir, ProcessOptions { from: job.from }, &on_event) {
        eprintln!("처리하지 못했습니다({id}): {e}");
    }
}
