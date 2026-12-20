//! 오디오 읽기, 변환, 파형 요약, FLAC 인코딩. 모두 조각 단위로 처리한다.

mod convert;
mod flac;
mod resample;
mod wav;

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

pub use convert::{
    flac_from_audio, recover_wav_to_flac, to_connector_wav, waveform, Waveform, PEAKS_PER_SEC,
};
pub use flac::FlacWriter;
pub use resample::Resampler;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Container {
    Wav,
    Flac,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioInfo {
    pub container: Container,
    pub sample_rate: u32,
    pub channels: u16,
    pub bits_per_sample: u16,
    pub is_float: bool,
    pub frames: u64,
    pub duration_sec: f64,
    /// 머리의 길이 정보가 실제 파일과 맞지 않아 실제 크기에 맞춰 읽는 WAV
    pub repaired: bool,
}

impl AudioInfo {
    /// 읽을 때 돌려주는 정수 표본의 비트 깊이. 부동소수점은 24비트로 바꾼다.
    pub fn effective_bits(&self) -> u16 {
        if self.is_float {
            24
        } else {
            self.bits_per_sample
        }
    }
}

enum Inner {
    Wav(wav::WavReader),
    Flac(flac::FlacReader),
}

pub struct AudioReader {
    inner: Inner,
    info: AudioInfo,
}

impl AudioReader {
    pub fn open(path: &Path) -> Result<AudioReader> {
        let mut magic = [0u8; 4];
        {
            use std::io::Read;
            let mut f = std::fs::File::open(path).map_err(|e| {
                Error::io(format!("오디오 파일을 열지 못했습니다({})", path.display()), e)
            })?;
            f.read_exact(&mut magic).map_err(|_| {
                Error::Audio(format!("오디오 파일이 너무 짧습니다: {}", path.display()))
            })?;
        }
        match &magic {
            b"RIFF" | b"RF64" => {
                let r = wav::WavReader::open(path)?;
                let info = r.info().clone();
                Ok(AudioReader {
                    inner: Inner::Wav(r),
                    info,
                })
            }
            b"fLaC" => {
                let r = flac::FlacReader::open(path)?;
                let info = r.info().clone();
                Ok(AudioReader {
                    inner: Inner::Flac(r),
                    info,
                })
            }
            _ => Err(Error::Audio(format!(
                "WAV 또는 FLAC 파일이 아닙니다: {}",
                path.display()
            ))),
        }
    }

    pub fn info(&self) -> &AudioInfo {
        &self.info
    }

    /// 다음 조각을 `out`에 인터리브된 정수 표본(`effective_bits` 범위)으로 채운다.
    /// 읽은 프레임 수를 돌려주고 0이면 끝이다. 조각의 크기는 구현이 정한다.
    pub fn read_block(&mut self, out: &mut Vec<i32>) -> Result<usize> {
        out.clear();
        match &mut self.inner {
            Inner::Wav(r) => r.read_block(out),
            Inner::Flac(r) => r.read_block(out),
        }
    }
}

pub fn audio_info(path: &Path) -> Result<AudioInfo> {
    Ok(AudioReader::open(path)?.info)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{synth_sample, write_float_wav, write_wav};

    fn read_all(path: &Path) -> (AudioInfo, Vec<i32>) {
        let mut r = AudioReader::open(path).unwrap();
        let info = r.info().clone();
        let mut all = Vec::new();
        let mut block = Vec::new();
        while r.read_block(&mut block).unwrap() > 0 {
            all.extend_from_slice(&block);
        }
        (info, all)
    }

    #[test]
    fn flac_round_trip_is_lossless() {
        let tmp = tempfile::tempdir().unwrap();
        for (rate, ch, bits, frames) in [
            (48000, 1, 16, 10_000u64),
            (44100, 2, 24, 9_001),
            (16000, 1, 16, 40),
            (16000, 1, 16, 4096 * 3 + 7),
            (16000, 1, 16, 4096 + 20),
            (16000, 1, 16, 4096),
            (16000, 1, 16, 0),
        ] {
            let wav = tmp.path().join("a.wav");
            let flac = tmp.path().join("a.flac");
            write_wav(&wav, rate, ch, bits, frames);
            let n = flac_from_audio(&wav, &flac).unwrap();
            assert_eq!(n, frames);
            let (wi, ws) = read_all(&wav);
            let (fi, fs) = read_all(&flac);
            assert_eq!(fi.container, Container::Flac);
            assert_eq!(
                (fi.sample_rate, fi.channels, fi.bits_per_sample, fi.frames),
                (rate, ch, bits, frames)
            );
            assert_eq!(wi.frames, frames);
            assert_eq!(ws, fs, "{rate} {ch} {bits}");
        }
    }

    #[test]
    fn float_wav_becomes_24_bit_flac() {
        let tmp = tempfile::tempdir().unwrap();
        let wav = tmp.path().join("f.wav");
        let flac = tmp.path().join("f.flac");
        write_float_wav(&wav, 16000, 3000);
        let wi = audio_info(&wav).unwrap();
        assert!(wi.is_float);
        flac_from_audio(&wav, &flac).unwrap();
        let (fi, fs) = read_all(&flac);
        assert_eq!(fi.bits_per_sample, 24);
        let (_, ws) = read_all(&wav);
        assert_eq!(ws, fs);
        let expect = (synth_sample(100, 0, 16000) as f32 * 8_388_608.0).round() as i32;
        assert_eq!(fs[100], expect);
    }

    #[test]
    fn truncated_wav_is_recovered() {
        let tmp = tempfile::tempdir().unwrap();
        let wav = tmp.path().join("cut.wav");
        write_wav(&wav, 16000, 1, 16, 16_000);
        let bytes = std::fs::read(&wav).unwrap();
        let cut = &bytes[..44 + 2 * 12_345 + 1];
        std::fs::write(&wav, cut).unwrap();
        let info = audio_info(&wav).unwrap();
        assert!(info.repaired);
        assert_eq!(info.frames, 12_345);
        let flac = tmp.path().join("cut.flac");
        recover_wav_to_flac(&wav, &flac).unwrap();
        let (fi, fs) = read_all(&flac);
        assert_eq!(fi.frames, 12_345);
        assert_eq!(fs.len(), 12_345);
        assert_eq!(fs[1000], (synth_sample(1000, 0, 16000) * 32767.0) as i32);
    }

    #[test]
    fn wav_with_zero_length_header_is_read_to_the_end() {
        let tmp = tempfile::tempdir().unwrap();
        let wav = tmp.path().join("z.wav");
        write_wav(&wav, 8000, 1, 16, 4000);
        let mut bytes = std::fs::read(&wav).unwrap();
        bytes[40..44].copy_from_slice(&0u32.to_le_bytes());
        bytes[4..8].copy_from_slice(&0u32.to_le_bytes());
        std::fs::write(&wav, bytes).unwrap();
        assert_eq!(audio_info(&wav).unwrap().frames, 4000);
    }

    #[test]
    fn connector_wav_has_requested_format() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("s.wav");
        write_wav(&src, 48000, 2, 16, 48_000);
        let dest = tmp.path().join("out/c.wav");
        to_connector_wav(&src, &dest, 16000, 1, None).unwrap();
        let info = audio_info(&dest).unwrap();
        assert_eq!(
            (info.sample_rate, info.channels, info.bits_per_sample),
            (16000, 1, 16)
        );
        assert_eq!(info.frames, 16_000);
    }

    #[test]
    fn downmix_averages_channels() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("s.wav");
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 16000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(&src, spec).unwrap();
        for _ in 0..4000 {
            w.write_sample(10000i16).unwrap();
            w.write_sample(-2000i16).unwrap();
        }
        w.finalize().unwrap();
        let dest = tmp.path().join("m.wav");
        to_connector_wav(&src, &dest, 16000, 1, None).unwrap();
        let (_, s) = read_all(&dest);
        assert!(s.iter().all(|v| *v == 4000), "{:?}", &s[..4]);
    }

    #[test]
    fn waveform_buckets_and_scale() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("w.wav");
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 1000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(&src, spec).unwrap();
        for i in 0..2500u32 {
            let (l, r) = if i == 30 {
                (0, -32768)
            } else if i == 500 {
                (16384, 100)
            } else {
                (0, 0)
            };
            w.write_sample(l as i16).unwrap();
            w.write_sample(r as i16).unwrap();
        }
        w.finalize().unwrap();
        let wf = waveform(&src).unwrap();
        assert_eq!(wf.peaks_per_sec, 50);
        assert_eq!(wf.peaks.len(), 125);
        assert_eq!(wf.duration_sec, 2.5);
        assert_eq!(wf.peaks[1], 255);
        assert_eq!(wf.peaks[25], 128);
        assert_eq!(wf.peaks[0], 0);
    }
}
