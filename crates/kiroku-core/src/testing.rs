//! 시험 도우미(기능 `testing`). 합성 음성 만들기와 가짜 커넥터 설치.

use std::path::{Path, PathBuf};

/// 결정적인 의사 잡음 섞인 사인파. 값은 -1.0에서 1.0 사이.
pub fn synth_sample(frame: u64, channel: usize, rate: u32) -> f64 {
    let t = frame as f64 / f64::from(rate);
    let tone = (2.0 * std::f64::consts::PI * (220.0 + 110.0 * channel as f64) * t).sin() * 0.6;
    let mut x = frame
        .wrapping_mul(6364136223846793005)
        .wrapping_add(channel as u64 * 1442695040888963407);
    x ^= x >> 29;
    let noise = ((x % 2001) as f64 / 1000.0 - 1.0) * 0.05;
    (tone + noise).clamp(-1.0, 1.0)
}

/// 16비트 또는 24비트 정수 WAV를 쓴다.
pub fn write_wav(path: &Path, rate: u32, channels: u16, bits: u16, frames: u64) {
    let spec = hound::WavSpec {
        channels,
        sample_rate: rate,
        bits_per_sample: bits,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    let max = ((1i64 << (bits - 1)) - 1) as f64;
    for f in 0..frames {
        for c in 0..channels {
            w.write_sample((synth_sample(f, usize::from(c), rate) * max) as i32)
                .unwrap();
        }
    }
    w.finalize().unwrap();
}

pub fn write_float_wav(path: &Path, rate: u32, frames: u64) {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: rate,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    for f in 0..frames {
        w.write_sample(synth_sample(f, 0, rate) as f32).unwrap();
    }
    w.finalize().unwrap();
}

/// 가짜 커넥터 실행 파일의 경로. 없으면 한 번 빌드한다.
pub fn fake_connector_path() -> PathBuf {
    use std::sync::OnceLock;
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        let workspace = manifest.parent().and_then(Path::parent).unwrap();
        let target = std::env::var_os("CARGO_TARGET_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| workspace.join("target"));
        let exe = std::env::current_exe().unwrap();
        let profile_dir = exe
            .ancestors()
            .find(|p| {
                p.file_name()
                    .is_some_and(|n| n == "debug" || n == "release")
            })
            .map(Path::to_path_buf)
            .unwrap_or_else(|| target.join("debug"));
        let bin = profile_dir.join("kiroku-fake-connector");
        let mut cmd =
            std::process::Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
        cmd.args(["build", "-q", "-p", "kiroku-fake-connector"])
            .current_dir(workspace);
        if profile_dir.file_name().is_some_and(|n| n == "release") {
            cmd.arg("--release");
        }
        let status = cmd.status().expect("cargo를 실행하지 못했다");
        assert!(status.success(), "가짜 커넥터를 빌드하지 못했다");
        assert!(bin.exists(), "가짜 커넥터가 없다: {}", bin.display());
        bin
    })
    .clone()
}

/// `<connectors_dir>/<name>/connector.json`을 만든다.
pub fn install_fake_connector(
    connectors_dir: &Path,
    name: &str,
    capabilities: &[&str],
    sample_rate: u32,
    channels: u16,
) -> PathBuf {
    let dir = connectors_dir.join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let manifest = serde_json::json!({
        "name": name,
        "version": "0.1.0",
        "protocol": 1,
        "capabilities": capabilities,
        "command": [fake_connector_path()],
        "audio": {"container": "wav", "encoding": "pcm_s16le", "sample_rate": sample_rate, "channels": channels}
    });
    std::fs::write(
        dir.join("connector.json"),
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .unwrap();
    dir
}
