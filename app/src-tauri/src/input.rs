//! 오디오 입력의 추상. 실제 장치(`CpalBackend`)와 시험용 신호(`SamplesBackend`)가 같은 약속을 따른다.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};

use crate::platform::{self, MicPermission};
use crate::wire::InputDevice;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputError(pub String);

impl std::fmt::Display for InputError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for InputError {}

/// 장치가 주는 형식. 녹음은 이 형식 그대로 쓴다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputFormat {
    pub sample_rate: u32,
    pub channels: u16,
    pub device_name: String,
}

/// 인터리브된 `f32` 표본(-1.0에서 1.0)을 받는 곳. 오디오 스레드에서 불리므로 오래 막으면 안 된다.
pub type Sink = Box<dyn FnMut(&[f32]) + Send + 'static>;

pub trait InputBackend: Send + Sync {
    fn list_devices(&self) -> Result<Vec<InputDevice>, InputError>;
    /// `device_id`가 없거나 찾을 수 없으면 시스템 기본 입력을 연다.
    fn open(&self, device_id: Option<&str>) -> Result<Box<dyn InputSession>, InputError>;
    /// 마이크 권한의 지금 상태. 권한 창을 띄우지 않는다.
    fn permission(&self) -> MicPermission;
    /// 아직 묻지 않았으면 운영체제의 권한 창을 띄우고 답을 기다린다. 오래 막힐 수 있다.
    fn request_permission(&self) -> MicPermission;
}

pub trait InputSession: Send {
    fn format(&self) -> InputFormat;
    fn start(self: Box<Self>, sink: Sink) -> Result<Box<dyn RunningInput>, InputError>;
}

pub trait RunningInput: Send {
    /// 입력을 멈추고, 멈추기 전에 만들어진 표본이 모두 `Sink`에 전달된 뒤 돌아온다.
    fn stop(self: Box<Self>);
}

pub struct CpalBackend;

fn error_text(e: impl std::fmt::Display) -> InputError {
    InputError(e.to_string())
}

fn device_name(d: &cpal::Device) -> String {
    d.description().map(|desc| desc.name().to_string()).unwrap_or_else(|_| "알 수 없는 입력 장치".into())
}

impl InputBackend for CpalBackend {
    fn permission(&self) -> MicPermission {
        platform::mic_permission()
    }

    fn request_permission(&self) -> MicPermission {
        platform::request_mic_permission()
    }

    fn list_devices(&self) -> Result<Vec<InputDevice>, InputError> {
        let host = cpal::default_host();
        let default_id = host.default_input_device().and_then(|d| d.id().ok()).map(|id| id.to_string());
        let devices = host.input_devices().map_err(error_text)?;
        Ok(devices
            .filter_map(|d| {
                let id = d.id().ok()?.to_string();
                Some(InputDevice { name: device_name(&d), is_default: default_id.as_deref() == Some(id.as_str()), id })
            })
            .collect())
    }

    fn open(&self, device_id: Option<&str>) -> Result<Box<dyn InputSession>, InputError> {
        let host = cpal::default_host();
        let chosen = device_id
            .and_then(|id| id.parse().ok())
            .and_then(|id| host.device_by_id(&id))
            .filter(|d| d.supports_input());
        let device = chosen
            .or_else(|| host.default_input_device())
            .ok_or_else(|| InputError("사용할 수 있는 입력 장치가 없습니다.".into()))?;
        let config = device
            .default_input_config()
            .map_err(|e| InputError(format!("입력 장치의 형식을 읽지 못했습니다: {e}")))?;
        Ok(Box::new(CpalSession { name: device_name(&device), device, config }))
    }
}

struct CpalSession {
    device: cpal::Device,
    config: cpal::SupportedStreamConfig,
    name: String,
}

fn convert<T: SizedSample>(data: &[T], out: &mut Vec<f32>)
where
    f32: FromSample<T>,
{
    out.clear();
    out.extend(data.iter().map(|s| f32::from_sample_(*s)));
}

fn build<T>(device: &cpal::Device, config: cpal::StreamConfig, mut sink: Sink) -> Result<cpal::Stream, InputError>
where
    T: SizedSample + Send + 'static,
    f32: FromSample<T>,
{
    let mut scratch: Vec<f32> = Vec::new();
    device
        .build_input_stream::<T, _, _>(
            config,
            move |data: &[T], _| {
                convert(data, &mut scratch);
                sink(&scratch);
            },
            |e| eprintln!("오디오 입력 오류: {e}"),
            None,
        )
        .map_err(|e| InputError(format!("오디오 입력을 열지 못했습니다(마이크 권한을 확인해 주세요): {e}")))
}

impl InputSession for CpalSession {
    fn format(&self) -> InputFormat {
        InputFormat {
            sample_rate: self.config.sample_rate(),
            channels: self.config.channels(),
            device_name: self.name.clone(),
        }
    }

    /// 스트림은 만든 스레드를 벗어나지 못하므로 전용 스레드가 만들고 쥐고 있는다.
    fn start(self: Box<Self>, sink: Sink) -> Result<Box<dyn RunningInput>, InputError> {
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), InputError>>();
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let CpalSession { device, config, .. } = *self;
        let thread = std::thread::Builder::new()
            .name("kiroku-input".into())
            .spawn(move || {
                let format = config.sample_format();
                let stream_config: cpal::StreamConfig = config.into();
                let built = match format {
                    SampleFormat::F32 => build::<f32>(&device, stream_config, sink),
                    SampleFormat::I16 => build::<i16>(&device, stream_config, sink),
                    SampleFormat::I32 => build::<i32>(&device, stream_config, sink),
                    SampleFormat::I8 => build::<i8>(&device, stream_config, sink),
                    SampleFormat::U16 => build::<u16>(&device, stream_config, sink),
                    other => Err(InputError(format!("지원하지 않는 입력 형식입니다: {other}"))),
                };
                let stream = match built.and_then(|s| s.play().map(|()| s).map_err(error_text)) {
                    Ok(s) => s,
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                        return;
                    }
                };
                let _ = ready_tx.send(Ok(()));
                let _ = stop_rx.recv();
                drop(stream);
            })
            .map_err(error_text)?;
        match ready_rx.recv() {
            Ok(Ok(())) => Ok(Box::new(CpalRunning { stop: Some(stop_tx), thread: Some(thread) })),
            Ok(Err(e)) => {
                let _ = thread.join();
                Err(e)
            }
            Err(_) => Err(InputError("입력 스레드가 시작 도중 종료되었습니다.".into())),
        }
    }
}

struct CpalRunning {
    stop: Option<mpsc::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl RunningInput for CpalRunning {
    fn stop(mut self: Box<Self>) {
        drop(self.stop.take());
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[derive(Clone)]
pub struct SamplesBackend {
    pub device_name: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub samples: Arc<Vec<f32>>,
    pub pace: Pace,
    /// 시험이 교체할 수 있는 권한 상태. 기본은 `Granted`
    pub permission: Arc<Mutex<MicPermission>>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pace {
    /// `start`가 돌아오기 전에 표본을 모두 전달한다.
    Instant,
    /// 실제 시간의 `speed`배 속도로 흘리고, 끝나면 처음부터 되풀이한다.
    Looped { speed: f64 },
}

impl SamplesBackend {
    pub fn sine(sample_rate: u32, channels: u16, seconds: f64) -> SamplesBackend {
        let frames = (f64::from(sample_rate) * seconds) as usize;
        let mut samples = Vec::with_capacity(frames * usize::from(channels));
        for f in 0..frames {
            let v = (2.0 * std::f64::consts::PI * 220.0 * f as f64 / f64::from(sample_rate)).sin() * 0.5;
            for _ in 0..channels {
                samples.push(v as f32);
            }
        }
        SamplesBackend {
            device_name: "합성 입력".into(),
            sample_rate,
            channels,
            samples: Arc::new(samples),
            pace: Pace::Instant,
            permission: Arc::new(Mutex::new(MicPermission::Granted)),
        }
    }

    pub fn from_wav(path: &std::path::Path, pace: Pace) -> Result<SamplesBackend, InputError> {
        let mut reader = hound::WavReader::open(path)
            .map_err(|e| InputError(format!("WAV를 열지 못했습니다({}): {e}", path.display())))?;
        let spec = reader.spec();
        let samples: Vec<f32> = match spec.sample_format {
            hound::SampleFormat::Float => reader.samples::<f32>().collect::<Result<_, _>>().map_err(error_text)?,
            hound::SampleFormat::Int => {
                let max = (1i64 << (spec.bits_per_sample - 1)) as f32;
                reader
                    .samples::<i32>()
                    .map(|s| s.map(|v| v as f32 / max))
                    .collect::<Result<_, _>>()
                    .map_err(error_text)?
            }
        };
        Ok(SamplesBackend {
            device_name: "WAV 파일 입력".into(),
            sample_rate: spec.sample_rate,
            channels: spec.channels,
            samples: Arc::new(samples),
            pace,
            permission: Arc::new(Mutex::new(MicPermission::Granted)),
        })
    }

    pub fn with_pace(mut self, pace: Pace) -> Self {
        self.pace = pace;
        self
    }

    pub fn with_permission(self, permission: MicPermission) -> Self {
        self.set_permission(permission);
        self
    }

    /// 복제본과도 공유된다.
    pub fn set_permission(&self, permission: MicPermission) {
        *self.permission.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = permission;
    }
}

impl InputBackend for SamplesBackend {
    fn list_devices(&self) -> Result<Vec<InputDevice>, InputError> {
        Ok(vec![InputDevice { id: "synthetic".into(), name: self.device_name.clone(), is_default: true }])
    }

    fn open(&self, _device_id: Option<&str>) -> Result<Box<dyn InputSession>, InputError> {
        Ok(Box::new(self.clone()))
    }

    fn permission(&self) -> MicPermission {
        *self.permission.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// 가짜 입력은 권한 창을 띄우지 않고 지금 상태를 그대로 돌려준다.
    fn request_permission(&self) -> MicPermission {
        self.permission()
    }
}

impl InputSession for SamplesBackend {
    fn format(&self) -> InputFormat {
        InputFormat { sample_rate: self.sample_rate, channels: self.channels, device_name: self.device_name.clone() }
    }

    fn start(self: Box<Self>, mut sink: Sink) -> Result<Box<dyn RunningInput>, InputError> {
        let chunk = (self.sample_rate as usize / 100).max(1) * usize::from(self.channels);
        match self.pace {
            Pace::Instant => {
                for part in self.samples.chunks(chunk) {
                    sink(part);
                }
                Ok(Box::new(Finished))
            }
            Pace::Looped { speed } => {
                if self.samples.is_empty() {
                    return Err(InputError("전달할 오디오 샘플이 없습니다.".into()));
                }
                let stop = Arc::new(AtomicBool::new(false));
                let flag = Arc::clone(&stop);
                let wait = Duration::from_secs_f64(0.01 / speed.max(0.01));
                let thread = std::thread::spawn(move || 'outer: loop {
                    for part in self.samples.chunks(chunk) {
                        if flag.load(Ordering::Relaxed) {
                            break 'outer;
                        }
                        sink(part);
                        std::thread::sleep(wait);
                    }
                });
                Ok(Box::new(Paced { stop, thread: Some(thread) }))
            }
        }
    }
}

struct Finished;

impl RunningInput for Finished {
    fn stop(self: Box<Self>) {}
}

struct Paced {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl RunningInput for Paced {
    fn stop(mut self: Box<Self>) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
