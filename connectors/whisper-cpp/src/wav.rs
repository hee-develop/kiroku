use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Debug, PartialEq)]
pub struct WavInfo {
    pub duration_sec: f64,
}

pub fn inspect(path: &Path) -> Result<WavInfo, String> {
    let mut file = File::open(path).map_err(|e| format!("오디오 파일을 열 수 없습니다: {e}"))?;
    let mut head = [0u8; 12];
    file.read_exact(&mut head).map_err(|_| "WAV 파일이 아닙니다".to_string())?;
    if &head[0..4] != b"RIFF" || &head[8..12] != b"WAVE" {
        return Err("WAV 파일이 아닙니다".into());
    }
    let file_len = file.metadata().map_err(|e| e.to_string())?.len();
    let mut format: Option<(u16, u16, u32, u16)> = None;
    loop {
        let mut chunk = [0u8; 8];
        if file.read_exact(&mut chunk).is_err() {
            return Err("WAV 파일에 data 청크가 없습니다".into());
        }
        let size = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]) as u64;
        match &chunk[0..4] {
            b"fmt " => {
                if size < 16 {
                    return Err("WAV fmt 청크가 올바르지 않습니다".into());
                }
                let mut fmt = [0u8; 16];
                file.read_exact(&mut fmt).map_err(|e| e.to_string())?;
                format = Some((
                    u16::from_le_bytes([fmt[0], fmt[1]]),
                    u16::from_le_bytes([fmt[2], fmt[3]]),
                    u32::from_le_bytes([fmt[4], fmt[5], fmt[6], fmt[7]]),
                    u16::from_le_bytes([fmt[14], fmt[15]]),
                ));
                file.seek(SeekFrom::Current(size as i64 - 16 + (size & 1) as i64))
                    .map_err(|e| e.to_string())?;
            }
            b"data" => {
                let (tag, channels, rate, bits) = format.ok_or("WAV fmt 청크가 data 청크 앞에 없습니다")?;
                if tag != 1 && tag != 0xFFFE {
                    return Err("PCM WAV 형식이 아닙니다".into());
                }
                if bits != 16 || channels != 1 || rate != 16000 {
                    return Err(format!(
                        "16kHz 모노 16비트 WAV가 필요합니다(입력: {rate}Hz, {channels}채널, {bits}비트)"
                    ));
                }
                let pos = file.stream_position().map_err(|e| e.to_string())?;
                let available = file_len.saturating_sub(pos);
                let bytes = if size == 0 || size == 0xFFFF_FFFF || size > available { available } else { size };
                return Ok(WavInfo { duration_sec: bytes as f64 / (rate as f64 * 2.0) });
            }
            _ => {
                file.seek(SeekFrom::Current(size as i64 + (size & 1) as i64))
                    .map_err(|e| e.to_string())?;
            }
        }
    }
}

pub fn silence(samples: usize) -> Vec<u8> {
    build(16000, 1, 16, samples)
}

pub fn build(rate: u32, channels: u16, bits: u16, samples: usize) -> Vec<u8> {
    let data_len = (samples * channels as usize * (bits as usize / 8)) as u32;
    let mut v = Vec::new();
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(36 + data_len).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&channels.to_le_bytes());
    v.extend_from_slice(&rate.to_le_bytes());
    v.extend_from_slice(&(rate * channels as u32 * bits as u32 / 8).to_le_bytes());
    v.extend_from_slice(&(channels * bits / 8).to_le_bytes());
    v.extend_from_slice(&bits.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&data_len.to_le_bytes());
    v.extend(std::iter::repeat_n(0u8, data_len as usize));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(bytes: &[u8]) -> tempfile::NamedTempFile {
        use std::io::Write;
        let mut f = tempfile::NamedTempFile::new().unwrap();
        f.write_all(bytes).unwrap();
        f
    }

    #[test]
    fn duration_of_valid_wav() {
        let f = write(&build(16000, 1, 16, 32000));
        assert_eq!(inspect(f.path()).unwrap().duration_sec, 2.0);
    }

    #[test]
    fn rejects_wrong_rate() {
        let f = write(&build(44100, 1, 16, 100));
        assert!(inspect(f.path()).unwrap_err().contains("16kHz"));
    }

    #[test]
    fn rejects_non_wav() {
        let f = write(b"not a wav file at all");
        assert!(inspect(f.path()).is_err());
    }

    #[test]
    fn truncated_data_chunk_uses_available_bytes() {
        let mut bytes = build(16000, 1, 16, 16000);
        bytes.truncate(bytes.len() - 100);
        let f = write(&bytes);
        let d = inspect(f.path()).unwrap().duration_sec;
        assert!((d - (31900.0 / 32000.0)).abs() < 1e-9);
    }
}
