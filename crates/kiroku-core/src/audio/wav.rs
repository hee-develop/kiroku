use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use super::{AudioInfo, Container};
use crate::error::{Error, Result};

const BLOCK_FRAMES: usize = 8192;

#[derive(Clone, Copy, PartialEq)]
enum Fmt {
    Pcm,
    Float,
}

pub(super) struct WavReader {
    file: BufReader<File>,
    info: AudioInfo,
    fmt: Fmt,
    bytes_per_sample: usize,
    remaining_frames: u64,
    scratch: Vec<u8>,
}

fn looks_like_chunk_id(id: &[u8; 4]) -> bool {
    id.iter().all(|b| b.is_ascii_alphanumeric() || *b == b' ')
}

impl WavReader {
    pub(super) fn open(path: &Path) -> Result<WavReader> {
        let bad = |m: &str| Error::Audio(format!("WAV를 읽지 못했습니다({}): {m}", path.display()));
        let file = File::open(path)
            .map_err(|e| Error::io(format!("오디오 파일을 열지 못했습니다({})", path.display()), e))?;
        let file_len = file
            .metadata()
            .map_err(|e| Error::io(format!("파일 정보를 읽지 못했습니다({})", path.display()), e))?
            .len();
        let mut r = BufReader::new(file);
        let mut head = [0u8; 12];
        r.read_exact(&mut head).map_err(|_| bad("헤더가 손상되었습니다(크기 부족)"))?;
        if &head[8..12] != b"WAVE" {
            return Err(bad("WAVE 시그니처가 없습니다"));
        }
        let mut pos: u64 = 12;
        let mut fmt_chunk: Option<Vec<u8>> = None;
        let (data_start, declared) = loop {
            let mut ch = [0u8; 8];
            if r.read_exact(&mut ch).is_err() {
                return Err(bad("data 청크가 없습니다"));
            }
            pos += 8;
            let id: [u8; 4] = ch[0..4].try_into().unwrap();
            let size = u64::from(u32::from_le_bytes(ch[4..8].try_into().unwrap()));
            if &id == b"data" {
                break (pos, size);
            }
            let padded = size + (size & 1);
            if &id == b"fmt " {
                if size > 1024 {
                    return Err(bad("fmt 청크가 너무 큽니다"));
                }
                let mut buf = vec![0u8; size as usize];
                r.read_exact(&mut buf).map_err(|_| bad("fmt 청크가 손상되었습니다(크기 부족)"))?;
                if size & 1 == 1 {
                    r.seek_relative(1).map_err(|_| bad("fmt 청크가 손상되었습니다(크기 부족)"))?;
                }
                fmt_chunk = Some(buf);
            } else {
                if pos + padded > file_len {
                    return Err(bad("data 청크가 없습니다"));
                }
                r.seek_relative(padded as i64)
                    .map_err(|_| bad("청크를 건너뛰지 못했습니다"))?;
            }
            pos += padded;
        };
        let fmt = fmt_chunk.ok_or_else(|| bad("fmt 청크가 없습니다"))?;
        if fmt.len() < 16 {
            return Err(bad("fmt 청크가 손상되었습니다(크기 부족)"));
        }
        let mut tag = u16::from_le_bytes([fmt[0], fmt[1]]);
        let channels = u16::from_le_bytes([fmt[2], fmt[3]]);
        let sample_rate = u32::from_le_bytes(fmt[4..8].try_into().unwrap());
        let block_align = usize::from(u16::from_le_bytes([fmt[12], fmt[13]]));
        let bits = u16::from_le_bytes([fmt[14], fmt[15]]);
        if tag == 0xFFFE && fmt.len() >= 40 {
            tag = u16::from_le_bytes([fmt[24], fmt[25]]);
        }
        let kind = match (tag, bits) {
            (1, 8 | 16 | 24 | 32) => Fmt::Pcm,
            (3, 32 | 64) => Fmt::Float,
            _ => return Err(bad(&format!("지원하지 않는 형식(태그 {tag}, {bits}비트)"))),
        };
        if channels == 0 || sample_rate == 0 {
            return Err(bad("채널 수 또는 샘플레이트가 0입니다"));
        }
        let bytes_per_sample = usize::from(bits / 8);
        let frame_bytes = bytes_per_sample * usize::from(channels);
        if block_align != frame_bytes {
            return Err(bad("block_align 값이 올바르지 않습니다"));
        }

        let remaining = file_len.saturating_sub(data_start);
        let mut repaired = false;
        let mut data_len = declared;
        if declared == 0 || declared == u64::from(u32::MAX) || declared > remaining {
            data_len = remaining;
            repaired = declared != remaining;
        } else if declared < remaining {
            let mut tail = [0u8; 4];
            let ok = r
                .seek(SeekFrom::Start(data_start + declared + (declared & 1)))
                .is_ok()
                && r.read_exact(&mut tail).is_ok()
                && looks_like_chunk_id(&tail);
            if !ok {
                data_len = remaining;
                repaired = true;
            }
        }
        r.seek(SeekFrom::Start(data_start))
            .map_err(|_| bad("파일 위치를 되돌리지 못했습니다"))?;
        let frames = data_len / frame_bytes as u64;
        Ok(WavReader {
            file: r,
            info: AudioInfo {
                container: Container::Wav,
                sample_rate,
                channels,
                bits_per_sample: bits,
                is_float: kind == Fmt::Float,
                frames,
                duration_sec: frames as f64 / f64::from(sample_rate),
                repaired,
            },
            fmt: kind,
            bytes_per_sample,
            remaining_frames: frames,
            scratch: Vec::new(),
        })
    }

    pub(super) fn info(&self) -> &AudioInfo {
        &self.info
    }

    pub(super) fn read_block(&mut self, out: &mut Vec<i32>) -> Result<usize> {
        let ch = usize::from(self.info.channels);
        let frames = (self.remaining_frames as usize).min(BLOCK_FRAMES);
        if frames == 0 {
            return Ok(0);
        }
        self.scratch.resize(frames * ch * self.bytes_per_sample, 0);
        let mut got = 0;
        while got < self.scratch.len() {
            match self.file.read(&mut self.scratch[got..]) {
                Ok(0) => break,
                Ok(n) => got += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(Error::io("WAV를 읽지 못했습니다", e)),
            }
        }
        let frame_bytes = ch * self.bytes_per_sample;
        let frames_read = got / frame_bytes;
        self.remaining_frames = if frames_read < frames {
            0
        } else {
            self.remaining_frames - frames_read as u64
        };
        let bytes = &self.scratch[..frames_read * frame_bytes];
        out.reserve(frames_read * ch);
        match (self.fmt, self.bytes_per_sample) {
            (Fmt::Pcm, 1) => out.extend(bytes.iter().map(|b| i32::from(*b) - 128)),
            (Fmt::Pcm, 2) => out.extend(
                bytes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| i32::from(i16::from_le_bytes([c[0], c[1]]))),
            ),
            (Fmt::Pcm, 3) => out.extend(
                bytes
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|c| i32::from_le_bytes([0, c[0], c[1], c[2]]) >> 8),
            ),
            (Fmt::Pcm, _) => out.extend(
                bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]])),
            ),
            (Fmt::Float, 4) => {
                out.extend(
                    bytes.as_chunks::<4>().0.iter().map(|c| {
                        float_to_i24(f64::from(f32::from_le_bytes([c[0], c[1], c[2], c[3]])))
                    }),
                )
            }
            (Fmt::Float, _) => out.extend(
                bytes
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .map(|c| float_to_i24(f64::from_le_bytes(*c))),
            ),
        }
        Ok(frames_read)
    }
}

fn float_to_i24(v: f64) -> i32 {
    let v = if v.is_nan() { 0.0 } else { v };
    (v * 8_388_608.0).round().clamp(-8_388_608.0, 8_388_607.0) as i32
}
