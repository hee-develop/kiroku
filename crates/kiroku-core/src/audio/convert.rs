use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{AudioReader, FlacWriter, Resampler};
use crate::error::{Error, Result};

pub const PEAKS_PER_SEC: u32 = 50;

type ProgressFn<'a> = &'a mut dyn FnMut(f64);

fn full_scale(bits: u16) -> f32 {
    (1u64 << (bits - 1)) as f32
}

/// 인터리브된 정수 표본을 `out_channels`개 채널의 f32(-1..1)로 바꾼다. 채널을 줄일 때는 평균이다.
fn remix(block: &[i32], in_ch: usize, out_ch: usize, scale: f32, out: &mut [Vec<f32>]) {
    for frame in block.chunks_exact(in_ch) {
        if out_ch == 1 {
            let sum: f32 = frame.iter().map(|s| *s as f32).sum();
            out[0].push(sum / in_ch as f32 / scale);
        } else {
            for (c, o) in out.iter_mut().enumerate() {
                let s = if in_ch == 1 {
                    frame[0]
                } else if c < in_ch {
                    frame[c]
                } else {
                    frame[in_ch - 1]
                };
                o.push(s as f32 / scale);
            }
        }
    }
}

fn to_i16(v: f32) -> i16 {
    (v * 32768.0).round().clamp(-32768.0, 32767.0) as i16
}

/// 원본을 커넥터가 선언한 형식의 16비트 PCM WAV로 바꿔 `dest`에 쓴다.
pub fn to_connector_wav(
    src: &Path,
    dest: &Path,
    sample_rate: u32,
    channels: u16,
    mut progress: Option<ProgressFn<'_>>,
) -> Result<()> {
    let mut reader = AudioReader::open(src)?;
    let info = reader.info().clone();
    let in_ch = usize::from(info.channels);
    let out_ch = usize::from(channels);
    let scale = full_scale(info.effective_bits());
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| Error::io(format!("폴더를 만들지 못했습니다({})", parent.display()), e))?;
    }
    let tmp = crate::fsutil::tmp_sibling(dest);
    let result = (|| -> Result<()> {
        let spec = hound::WavSpec {
            channels,
            sample_rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let file = File::create(&tmp)
            .map_err(|e| Error::io(format!("파일을 만들지 못했습니다({})", tmp.display()), e))?;
        let mut writer = hound::WavWriter::new(BufWriter::new(file), spec)
            .map_err(|e| Error::Audio(format!("WAV를 쓰지 못했습니다: {e}")))?;
        let werr = |e: hound::Error| Error::Audio(format!("WAV를 쓰지 못했습니다: {e}"));
        let mut resamplers: Vec<Resampler> = (0..out_ch)
            .map(|_| Resampler::new(info.sample_rate, sample_rate))
            .collect();
        let mut raw = Vec::new();
        let mut planar: Vec<Vec<f32>> = vec![Vec::new(); out_ch];
        let mut res_out: Vec<Vec<f32>> = vec![Vec::new(); out_ch];
        let mut done_frames = 0u64;
        loop {
            let n = reader.read_block(&mut raw)?;
            if n == 0 {
                break;
            }
            planar.iter_mut().for_each(Vec::clear);
            remix(&raw, in_ch, out_ch, scale, &mut planar);
            res_out.iter_mut().for_each(Vec::clear);
            for c in 0..out_ch {
                resamplers[c].process(&planar[c], &mut res_out[c]);
            }
            write_planar(&mut writer, &res_out).map_err(werr)?;
            done_frames += n as u64;
            if let Some(p) = progress.as_mut() {
                p(done_frames as f64 / info.frames.max(1) as f64);
            }
        }
        res_out.iter_mut().for_each(Vec::clear);
        for c in 0..out_ch {
            resamplers[c].finish(&mut res_out[c]);
        }
        write_planar(&mut writer, &res_out).map_err(werr)?;
        writer.finalize().map_err(werr)?;
        std::fs::rename(&tmp, dest)
            .map_err(|e| Error::io(format!("파일 이름을 바꾸지 못했습니다({})", dest.display()), e))
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

fn write_planar<W: std::io::Write + std::io::Seek>(
    w: &mut hound::WavWriter<W>,
    planar: &[Vec<f32>],
) -> std::result::Result<(), hound::Error> {
    let frames = planar.first().map_or(0, Vec::len);
    for i in 0..frames {
        for ch in planar {
            w.write_sample(to_i16(ch[i]))?;
        }
    }
    Ok(())
}

/// `analysis/waveform.<트랙>.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Waveform {
    pub schema: u32,
    pub peaks_per_sec: u32,
    pub duration_sec: f64,
    pub peaks: Vec<u8>,
}

pub fn waveform(src: &Path) -> Result<Waveform> {
    let mut reader = AudioReader::open(src)?;
    let info = reader.info().clone();
    let ch = usize::from(info.channels);
    let scale = f64::from(full_scale(info.effective_bits()));
    let rate = u64::from(info.sample_rate);
    let buckets = (info.frames * u64::from(PEAKS_PER_SEC)).div_ceil(rate) as usize;
    let mut max_abs = vec![0u64; buckets];
    let mut raw = Vec::new();
    let mut frame_idx = 0u64;
    loop {
        let n = reader.read_block(&mut raw)?;
        if n == 0 {
            break;
        }
        for frame in raw.chunks_exact(ch) {
            let bucket = (frame_idx * u64::from(PEAKS_PER_SEC) / rate) as usize;
            if bucket < buckets {
                let m = frame
                    .iter()
                    .map(|s| i64::from(*s).unsigned_abs())
                    .max()
                    .unwrap_or(0);
                if m > max_abs[bucket] {
                    max_abs[bucket] = m;
                }
            }
            frame_idx += 1;
        }
    }
    let peaks = max_abs
        .into_iter()
        .map(|m| ((m as f64 / scale * 255.0).round()).clamp(0.0, 255.0) as u8)
        .collect();
    Ok(Waveform {
        schema: 1,
        peaks_per_sec: PEAKS_PER_SEC,
        duration_sec: info.frames as f64 / f64::from(info.sample_rate),
        peaks,
    })
}

/// WAV(끊긴 것 포함)나 FLAC을 같은 샘플레이트, 채널 수, 비트 깊이의 FLAC으로 바꾼다.
/// 부동소수점 WAV는 24비트가 된다. 쓴 프레임 수를 돌려준다.
pub fn flac_from_audio(src: &Path, dest: &Path) -> Result<u64> {
    let mut reader = AudioReader::open(src)?;
    let info = reader.info().clone();
    let mut writer =
        FlacWriter::create(dest, info.sample_rate, info.channels, info.effective_bits())?;
    let mut raw = Vec::new();
    loop {
        let n = reader.read_block(&mut raw)?;
        if n == 0 {
            break;
        }
        writer.write(&raw)?;
    }
    writer.finish()
}

/// 머리의 길이 정보가 맞지 않는 WAV를 실제 파일 크기에 맞춰 읽어 FLAC으로 살린다.
pub fn recover_wav_to_flac(src: &Path, dest: &Path) -> Result<super::AudioInfo> {
    let info = super::audio_info(src)?;
    flac_from_audio(src, dest)?;
    Ok(info)
}
