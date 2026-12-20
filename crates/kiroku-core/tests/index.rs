mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::*;
use kiroku_core::index::{ListFilter, MeetingStatus};
use kiroku_core::manage::{CreateMeeting, ImportOptions};
use kiroku_core::model::{Meeting, StageState};
use kiroku_core::Kiroku;

fn ts(d: u32) -> kiroku_core::model::Timestamp {
    use chrono::TimeZone;
    chrono::FixedOffset::east_opt(9 * 3600)
        .unwrap()
        .with_ymd_and_hms(2026, 12, d, 10, 0, 0)
        .unwrap()
}

fn imported(env: &Env, k: &Kiroku, project: &str, title: &str, day: u32) -> PathBuf {
    let wav = env.wav("in.wav", 16000, 1, 10.0);
    k.import_file(
        &wav,
        ImportOptions {
            project: Some(project.into()),
            title: Some(title.into()),
            started_at: Some(ts(day)),
            ..Default::default()
        },
    )
    .unwrap()
    .dir
}

fn titles(k: &Kiroku) -> Vec<String> {
    k.list_meetings(&ListFilter::default())
        .unwrap()
        .into_iter()
        .map(|s| s.title)
        .collect()
}

/// 코어를 거치지 않고 디스크에 직접 회의를 만든다(밖에서 바뀐 것처럼).
fn external_meeting(root: &Path, project: &str, folder: &str, title: &str, day: u32) -> PathBuf {
    let dir = root.join(project).join(folder);
    std::fs::create_dir_all(&dir).unwrap();
    let mut m = Meeting::new(title, "ko", ts(day));
    m.ended_at = Some(ts(day));
    m.duration_sec = Some(1.0);
    std::fs::write(
        dir.join("meeting.json"),
        serde_json::to_vec_pretty(&m).unwrap(),
    )
    .unwrap();
    dir
}

fn wait_for(what: &str, mut cond: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(15);
    while Instant::now() < until {
        if cond() {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    panic!("시간 안에 이뤄지지 않았다: {what}");
}

#[test]
fn full_rebuild_matches_disk_and_drops_vanished_meetings() {
    let env = Env::new();
    let k = env.open();
    let a = imported(&env, &k, "가", "첫째", 10);
    let b = imported(&env, &k, "나", "둘째", 11);
    imported(&env, &k, "나", "셋째", 12);
    assert_eq!(titles(&k), ["셋째", "둘째", "첫째"], "시작 시각 최신순");
    drop(k);

    std::fs::remove_file(env.paths.index_file()).unwrap();
    let k = env.open();
    assert_eq!(
        titles(&k),
        ["셋째", "둘째", "첫째"],
        "색인 파일이 없어져도 다시 만들어진다"
    );

    std::fs::remove_dir_all(&a).unwrap();
    std::fs::create_dir_all(env.data_root().join("나/폴더만 있음")).unwrap();
    external_meeting(env.data_root(), "다", "2026-12-13 1000 넷째", "넷째", 13);
    assert_eq!(titles(&k).len(), 3, "다시 만들기 전에는 색인이 그대로");
    let r = k.reindex().unwrap();
    assert_eq!((r.meetings, r.unreadable), (3, 0));
    assert_eq!(titles(&k), ["넷째", "셋째", "둘째"]);
    let projects: Vec<_> = k
        .list_projects()
        .unwrap()
        .into_iter()
        .map(|p| (p.name, p.meetings))
        .collect();
    assert_eq!(
        projects,
        [
            ("가".to_string(), 0),
            ("나".to_string(), 2),
            ("다".to_string(), 1)
        ]
    );
    let nested = b.join("analysis/깊은/회의");
    std::fs::create_dir_all(&nested).unwrap();
    std::fs::copy(b.join("meeting.json"), nested.join("meeting.json")).unwrap();
    assert_eq!(
        k.reindex().unwrap().meetings,
        3,
        "더 깊은 폴더는 회의로 보지 않는다"
    );
}

#[test]
fn partial_refresh_touches_only_that_meeting() {
    let env = Env::new();
    let k = env.open();
    let a = imported(&env, &k, "가", "첫째", 10);
    let b = imported(&env, &k, "가", "둘째", 11);
    let edit = |dir: &Path, title: &str| {
        let mut v = read(dir, "meeting.json");
        v["title"] = title.into();
        std::fs::write(dir.join("meeting.json"), serde_json::to_vec(&v).unwrap()).unwrap();
    };
    edit(&a, "첫째 고침");
    edit(&b, "둘째 고침");
    k.refresh_meeting(&a).unwrap();
    assert_eq!(titles(&k), ["둘째", "첫째 고침"], "갱신한 줄만 바뀐다");
    std::fs::remove_dir_all(&b).unwrap();
    k.refresh_meeting(&b).unwrap();
    assert_eq!(titles(&k), ["첫째 고침"]);

    process(&k, &a, None);
    let s = &k.list_meetings(&Default::default()).unwrap()[0];
    assert_eq!((s.status, s.utterance_count), (MeetingStatus::Ready, 2));
    let mut t = read(&a, "transcript.json");
    t["utterances"].as_array_mut().unwrap().pop();
    std::fs::write(a.join("transcript.json"), serde_json::to_vec(&t).unwrap()).unwrap();
    k.refresh_meeting(&a).unwrap();
    assert_eq!(
        k.list_meetings(&Default::default()).unwrap()[0].utterance_count,
        1
    );
}

#[test]
fn status_rules() {
    let env = Env::new();
    let k = env.open();
    let status = |dir: &Path| {
        k.list_meetings(&Default::default())
            .unwrap()
            .into_iter()
            .find(|s| s.path == dir)
            .unwrap()
            .status
    };
    let rec = k
        .create_meeting(CreateMeeting {
            title: "녹음".into(),
            sample_rate: 1,
            channels: 1,
            ..Default::default()
        })
        .unwrap()
        .dir;
    assert_eq!(status(&rec), MeetingStatus::Recording);
    let dir = imported(&env, &k, "가", "처리", 10);
    assert_eq!(status(&dir), MeetingStatus::Processing);
    process(&k, &dir, None);
    assert_eq!(status(&dir), MeetingStatus::Ready);
    k.modify_meeting(&dir, |m| m.processing.merge.state = StageState::Pending)
        .unwrap();
    assert_eq!(status(&dir), MeetingStatus::Processing);
    k.modify_meeting(&dir, |m| {
        m.processing.transcription.state = StageState::Failed
    })
    .unwrap();
    assert_eq!(status(&dir), MeetingStatus::Failed);
    k.modify_meeting(&dir, |m| m.processing.merge.state = StageState::Done)
        .unwrap();
    assert_eq!(
        status(&dir),
        MeetingStatus::Ready,
        "merge가 done이면 먼저 ready"
    );
    std::fs::write(dir.join("meeting.json"), "{").unwrap();
    k.refresh_meeting(&dir).unwrap();
    assert_eq!(status(&dir), MeetingStatus::Unreadable);
    assert_eq!(status(&rec), MeetingStatus::Recording, "다른 회의는 정상");

    let bad_t = imported(&env, &k, "가", "깨진 회의록", 11);
    process(&k, &bad_t, None);
    std::fs::write(bad_t.join("transcript.json"), "[]").unwrap();
    k.refresh_meeting(&bad_t).unwrap();
    assert_eq!(status(&bad_t), MeetingStatus::Unreadable);
}

#[test]
fn filters_by_project_and_start_time() {
    let env = Env::new();
    let k = env.open();
    imported(&env, &k, "가", "a", 10);
    imported(&env, &k, "가", "b", 12);
    imported(&env, &k, "나", "c", 14);
    let f = |project: Option<&str>, from: Option<u32>, to: Option<u32>| -> Vec<String> {
        k.list_meetings(&ListFilter {
            project: project.map(Into::into),
            from: from.map(ts),
            to: to.map(ts),
        })
        .unwrap()
        .into_iter()
        .map(|s| s.title)
        .collect()
    };
    assert_eq!(f(Some("가"), None, None), ["b", "a"]);
    assert_eq!(f(None, Some(12), None), ["c", "b"]);
    assert_eq!(f(None, None, Some(12)), ["b", "a"]);
    assert_eq!(f(None, Some(11), Some(13)), ["b"]);
    assert_eq!(f(Some("나"), Some(15), None), Vec::<String>::new());
}

#[test]
fn duplicate_ids_keep_the_newer_and_warn() {
    let env = Env::new();
    let k = env.open();
    let a = imported(&env, &k, "가", "원본", 10);
    let copy = env.data_root().join("나/복사본");
    std::fs::create_dir_all(&copy).unwrap();
    std::thread::sleep(Duration::from_millis(20));
    let mut v = read(&a, "meeting.json");
    v["title"] = "복사본".into();
    std::fs::write(copy.join("meeting.json"), serde_json::to_vec(&v).unwrap()).unwrap();
    let r = k.reindex().unwrap();
    assert_eq!(titles(&k), ["복사본"]);
    assert_eq!(r.warnings.len(), 1);
    assert!(
        r.warnings[0].contains("복사본") && r.warnings[0].contains(&a.display().to_string()),
        "{:?}",
        r.warnings
    );

    let w = k.refresh_meeting(&a).unwrap();
    assert_eq!(w.len(), 1, "부분 갱신도 경고한다");
    assert_eq!(titles(&k), ["복사본"], "더 나중에 고친 쪽이 유지된다");
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(
        a.join("meeting.json"),
        serde_json::to_vec(&read(&a, "meeting.json")).unwrap(),
    )
    .unwrap();
    k.refresh_meeting(&a).unwrap();
    assert_eq!(titles(&k), ["원본"], "원본을 다시 고치면 그쪽이 이긴다");
}

#[test]
fn watcher_follows_file_changes() {
    let env = Env::new();
    let k = Arc::new(env.open());
    let existing = imported(&env, &k, "가", "기존", 10);
    let batches = Arc::new(Mutex::new(Vec::<Vec<PathBuf>>::new()));
    let seen = batches.clone();
    let handle = k
        .start_watching(move |paths| seen.lock().unwrap().push(paths))
        .unwrap();
    std::thread::sleep(Duration::from_millis(500));

    let added = external_meeting(
        env.data_root(),
        "나",
        "2026-12-14 1000 밖에서 만듦",
        "밖에서 만듦",
        14,
    );
    wait_for("새 회의 폴더", || {
        titles(&k).contains(&"밖에서 만듦".to_string())
    });
    assert!(batches.lock().unwrap().iter().any(|b| b.contains(&added)));

    let mut v = read(&added, "meeting.json");
    v["title"] = "제목이 바뀜".into();
    std::fs::write(added.join("meeting.json"), serde_json::to_vec(&v).unwrap()).unwrap();
    wait_for("meeting.json 변경", || {
        titles(&k).contains(&"제목이 바뀜".to_string())
    });

    process(&k, &existing, None);
    wait_for("transcript.json 변경", || {
        k.list_meetings(&Default::default())
            .unwrap()
            .iter()
            .any(|s| s.path == existing && s.utterance_count == 2)
    });

    let moved = env.data_root().join("다").join(added.file_name().unwrap());
    std::fs::create_dir_all(moved.parent().unwrap()).unwrap();
    std::fs::rename(&added, &moved).unwrap();
    wait_for("폴더 옮김", || {
        k.list_meetings(&Default::default())
            .unwrap()
            .iter()
            .any(|s| s.path == moved && s.project == "다")
    });
    assert!(!k
        .list_meetings(&Default::default())
        .unwrap()
        .iter()
        .any(|s| s.path == added));

    std::fs::remove_dir_all(&moved).unwrap();
    wait_for("폴더 지움", || {
        !titles(&k).contains(&"제목이 바뀜".to_string())
    });

    let proj_from = env.data_root().join("가");
    let proj_to = env.data_root().join("새이름");
    std::fs::rename(&proj_from, &proj_to).unwrap();
    wait_for("프로젝트 폴더 이름 바꿈", || {
        k.list_meetings(&Default::default())
            .unwrap()
            .iter()
            .any(|s| s.project == "새이름")
    });

    drop(handle);
    let before = titles(&k);
    external_meeting(
        env.data_root(),
        "나",
        "2026-12-15 1000 감시 끝난 뒤",
        "감시 끝난 뒤",
        15,
    );
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(titles(&k), before, "감시를 끄면 갱신하지 않는다");
}

#[test]
fn watcher_coalesces_bursts_and_ignores_other_files() {
    let env = Env::new();
    let k = Arc::new(env.open());
    let dir = imported(&env, &k, "가", "기존", 10);
    let batches = Arc::new(Mutex::new(Vec::<Vec<PathBuf>>::new()));
    let seen = batches.clone();
    let _handle = k
        .start_watching(move |paths| seen.lock().unwrap().push(paths))
        .unwrap();
    std::thread::sleep(Duration::from_millis(500));

    std::fs::write(dir.join("notes.txt"), "x").unwrap();
    std::fs::create_dir_all(dir.join("analysis")).unwrap();
    std::fs::write(dir.join("analysis/other.json"), "{}").unwrap();
    std::fs::create_dir_all(env.data_root().join(".kiroku")).unwrap();
    std::fs::write(env.data_root().join(".kiroku/terms.json"), "{}").unwrap();
    std::thread::sleep(Duration::from_millis(1500));
    assert!(
        batches.lock().unwrap().is_empty(),
        "meeting.json과 transcript.json이 아닌 파일은 무시한다: {:?}",
        batches.lock().unwrap()
    );

    for i in 0..8 {
        let mut v = read(&dir, "meeting.json");
        v["title"] = format!("연속 {i}").into();
        std::fs::write(dir.join("meeting.json"), serde_json::to_vec(&v).unwrap()).unwrap();
        std::thread::sleep(Duration::from_millis(30));
    }
    wait_for("연속 변경 반영", || titles(&k) == ["연속 7"]);
    std::thread::sleep(Duration::from_millis(1200));
    let n = batches.lock().unwrap().len();
    assert!(
        n <= 2,
        "0.5초 안의 연속 변경은 한 번으로 묶는다(실제 {n}번)"
    );
}
