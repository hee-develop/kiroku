//! 입력을 WAV 파일로 쓰고 입력 크기를 알린다. 파일 쓰기는 오디오 스레드가 아닌 전용 스레드가 한다.

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::input::{InputError, InputFormat, InputSession, RunningInput};

/// 디스크에 내려 쓰는 간격. 끊긴 녹음이 이 간격만큼만 잃도록 한다.
const FLUSH_EVERY: Duration = Duration::from_millis(500);
/// 입력 크기를 알리는 간격은 `sample_rate / LEVELS_PER_SEC` 프레임마다다.
const LEVELS_PER_SEC: u32 = 10;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Level {
    pub rms: f32,
    pub peak: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RecordingStats {
    pub frames: u64,
    pub duration_sec: f64,
}

pub struct Recorder {
    input: Option<Box<dyn RunningInput>>,
    writer: Option<JoinHandle<Result<u64, String>>>,
    format: InputFormat,
}

fn to_i16(s: f32) -> i16 {
    (s.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16
}

fn write_loop(
    rx: mpsc::Receiver<Vec<f32>>,
    mut writer: hound::WavWriter<BufWriter<File>>,
    channels: usize,
    sample_rate: u32,
    on_level: Box<dyn Fn(Level) + Send>,
) -> Result<u64, String> {
    let window_frames = u64::from((sample_rate / LEVELS_PER_SEC).max(1));
    let mut frames = 0u64;
    let (mut window, mut sum_sq, mut peak) = (0u64, 0f64, 0f32);
    let mut last_flush = Instant::now();
    let mut failure: Option<String> = None;
    loop {
        let chunk = match rx.recv_timeout(FLUSH_EVERY) {
            Ok(c) => Some(c),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        if let Some(chunk) = chunk {
            for frame in chunk.chunks(channels) {
                for s in frame {
                    if failure.is_none() {
                        if let Err(e) = writer.write_sample(to_i16(*s)) {
                            failure = Some(format!("녹음 파일에 기록하지 못했습니다: {e}"));
                        }
                    }
                    sum_sq += f64::from(*s) * f64::from(*s);
                    peak = peak.max(s.abs());
                }
                frames += 1;
                window += 1;
                if window >= window_frames {
                    let n = (window * channels as u64) as f64;
                    on_level(Level { rms: ((sum_sq / n).sqrt() as f32).min(1.0), peak: peak.min(1.0) });
                    (window, sum_sq, peak) = (0, 0.0, 0.0);
                }
            }
        }
        if failure.is_none() && last_flush.elapsed() >= FLUSH_EVERY {
            if let Err(e) = writer.flush() {
                failure = Some(format!("녹음 파일을 디스크에 저장하지 못했습니다: {e}"));
            }
            last_flush = Instant::now();
        }
    }
    if let Some(e) = failure {
        return Err(e);
    }
    writer.finalize().map_err(|e| format!("녹음 파일을 마무리하지 못했습니다: {e}"))?;
    Ok(frames)
}

impl Recorder {
    pub fn start(
        session: Box<dyn InputSession>,
        path: &Path,
        on_level: impl Fn(Level) + Send + 'static,
    ) -> Result<Recorder, InputError> {
        let format = session.format();
        let spec = hound::WavSpec {
            channels: format.channels,
            sample_rate: format.sample_rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let writer = hound::WavWriter::create(path, spec)
            .map_err(|e| InputError(format!("녹음 파일을 만들지 못했습니다({}): {e}", path.display())))?;
        let (tx, rx) = mpsc::channel::<Vec<f32>>();
        let (channels, rate) = (usize::from(format.channels.max(1)), format.sample_rate);
        let handle = std::thread::Builder::new()
            .name("kiroku-recorder".into())
            .spawn(move || write_loop(rx, writer, channels, rate, Box::new(on_level)))
            .map_err(|e| InputError(e.to_string()))?;
        let input = session.start(Box::new(move |data| {
            let _ = tx.send(data.to_vec());
        }));
        match input {
            Ok(input) => Ok(Recorder { input: Some(input), writer: Some(handle), format }),
            Err(e) => {
                let _ = handle.join();
                let _ = std::fs::remove_file(path);
                Err(e)
            }
        }
    }

    pub fn format(&self) -> &InputFormat {
        &self.format
    }

    pub fn stop(mut self) -> Result<RecordingStats, String> {
        if let Some(input) = self.input.take() {
            input.stop();
        }
        let frames = self
            .writer
            .take()
            .ok_or_else(|| "녹음 스레드가 없습니다.".to_string())?
            .join()
            .map_err(|_| "녹음 스레드가 비정상적으로 종료되었습니다.".to_string())??;
        Ok(RecordingStats { frames, duration_sec: frames as f64 / f64::from(self.format.sample_rate.max(1)) })
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        if let Some(input) = self.input.take() {
            input.stop();
        }
        if let Some(w) = self.writer.take() {
            let _ = w.join();
        }
    }
}
