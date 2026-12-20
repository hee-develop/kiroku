//! 긴 오디오를 변환하고 파형을 요약해도 메모리가 파일 크기만큼 늘지 않는지 본다.
//! 힙 사용량의 최댓값을 센다. 1시간 분량은 `cargo test --release -p kiroku-core --features testing --test memory -- --ignored`.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

struct Counting;

static CURRENT: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static SERIAL: Mutex<()> = Mutex::new(());

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = System.alloc(l);
        if !p.is_null() {
            let now = CURRENT.fetch_add(l.size(), Ordering::Relaxed) + l.size();
            PEAK.fetch_max(now, Ordering::Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        System.dealloc(p, l);
        CURRENT.fetch_sub(l.size(), Ordering::Relaxed);
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        let q = System.realloc(p, l, new);
        if !q.is_null() {
            if new >= l.size() {
                let now = CURRENT.fetch_add(new - l.size(), Ordering::Relaxed) + new - l.size();
                PEAK.fetch_max(now, Ordering::Relaxed);
            } else {
                CURRENT.fetch_sub(l.size() - new, Ordering::Relaxed);
            }
        }
        q
    }
}

#[global_allocator]
static A: Counting = Counting;

fn measure<R>(f: impl FnOnce() -> R) -> (R, usize) {
    let base = CURRENT.load(Ordering::Relaxed);
    PEAK.store(base, Ordering::Relaxed);
    let r = f();
    (r, PEAK.load(Ordering::Relaxed).saturating_sub(base))
}

fn run(secs: u64, limit: usize) {
    use kiroku_core::audio::{audio_info, flac_from_audio, to_connector_wav, waveform};
    let _g = SERIAL.lock().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let wav = tmp.path().join("long.wav");
    kiroku_core::testing::write_wav(&wav, 48000, 1, 16, 48000 * secs);
    let size = std::fs::metadata(&wav).unwrap().len() as usize;

    let (_, peak_convert) =
        measure(|| to_connector_wav(&wav, &tmp.path().join("c.wav"), 16000, 1, None).unwrap());
    let (w, peak_wave) = measure(|| waveform(&wav).unwrap());
    let (_, peak_flac) = measure(|| flac_from_audio(&wav, &tmp.path().join("l.flac")).unwrap());
    let flac = tmp.path().join("l.flac");
    let (w2, peak_wave_flac) = measure(|| waveform(&flac).unwrap());

    eprintln!(
        "파일 {} MB, 최대 힙: 변환 {} KB, 파형 {} KB, FLAC {} KB, FLAC 파형 {} KB",
        size >> 20,
        peak_convert >> 10,
        peak_wave >> 10,
        peak_flac >> 10,
        peak_wave_flac >> 10
    );
    assert_eq!(
        audio_info(&tmp.path().join("c.wav")).unwrap().frames,
        16000 * secs
    );
    assert_eq!(w.peaks.len() as u64, 50 * secs);
    assert_eq!(w, w2, "WAV와 FLAC의 파형 요약이 같다");
    for (name, peak) in [
        ("변환", peak_convert),
        ("파형", peak_wave),
        ("FLAC", peak_flac),
        ("FLAC 파형", peak_wave_flac),
    ] {
        assert!(
            peak < limit,
            "{name}: 최대 힙 {peak} 바이트가 한도 {limit}을 넘었다(파일 {size})"
        );
    }
    assert!(limit * 3 < size);
}

#[test]
fn memory_stays_flat_for_five_minutes_of_audio() {
    run(300, 2 << 20);
}

#[test]
#[ignore = "1시간 분량(WAV 345MB)을 만든다. --release로 돌린다"]
fn memory_stays_flat_for_one_hour_of_audio() {
    run(3600, 4 << 20);
}
