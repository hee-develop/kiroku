use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kiroku_app_lib::input::{InputBackend, Pace, SamplesBackend};
use kiroku_app_lib::recorder::Recorder;

#[test]
fn keeps_device_format_and_reports_levels() {
    let backend = SamplesBackend::sine(44100, 2, 2.0);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mic.recording.wav");
    let levels = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&levels);
    let recorder = Recorder::start(backend.open(None).unwrap(), &path, move |l| sink.lock().unwrap().push(l)).unwrap();
    assert_eq!((recorder.format().sample_rate, recorder.format().channels), (44100, 2));
    let stats = recorder.stop().unwrap();
    assert_eq!(stats.frames, 88200);
    let reader = hound::WavReader::open(&path).unwrap();
    let spec = reader.spec();
    assert_eq!((spec.sample_rate, spec.channels, spec.bits_per_sample), (44100, 2, 16));
    assert_eq!(reader.duration(), 88200);
    let levels = levels.lock().unwrap();
    assert_eq!(levels.len(), 20, "2초 입력이면 0.1초마다 한 번");
    assert!(levels.iter().all(|l| (0.0..=1.0).contains(&l.rms) && (0.0..=1.0).contains(&l.peak) && l.rms <= l.peak));
    assert!((levels[3].peak - 0.5).abs() < 0.02);
    assert!((levels[3].rms - 0.5 / 2f32.sqrt()).abs() < 0.02);
}

#[test]
fn flushes_to_disk_while_still_recording() {
    let backend = SamplesBackend::sine(16000, 1, 1.0).with_pace(Pace::Looped { speed: 1.0 });
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mic.recording.wav");
    let recorder = Recorder::start(backend.open(None).unwrap(), &path, |_| {}).unwrap();
    std::thread::sleep(Duration::from_millis(1700));
    // 녹음이 끝나지 않았어도 1초 안팎의 소리는 읽을 수 있는 WAV로 내려가 있어야 한다
    let started = Instant::now();
    let reader = hound::WavReader::open(&path).expect("녹음 중에도 WAV 머리가 맞아야 한다");
    assert!(reader.duration() >= 16000, "내려 쓴 길이: {}", reader.duration());
    assert!(started.elapsed() < Duration::from_secs(1));
    let stats = recorder.stop().unwrap();
    assert!(stats.frames >= 16000);
}

#[test]
fn start_fails_cleanly_when_file_cannot_be_created() {
    let backend = SamplesBackend::sine(16000, 1, 1.0);
    let err = Recorder::start(backend.open(None).unwrap(), std::path::Path::new("/nonexistent-dir/x.wav"), |_| {});
    assert!(err.is_err());
}
