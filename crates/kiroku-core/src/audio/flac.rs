use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use flacenc::bitsink::ByteSink;
use flacenc::component::{BitRepr, Stream, StreamInfo};
use flacenc::config::Encoder as EncoderConfig;
use flacenc::error::Verify;
use flacenc::source::{Context, Fill, FrameBuf};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{Decoder, DecoderOptions};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::{FormatOptions, FormatReader};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use super::{AudioInfo, Container};
use crate::error::{Error, Result};

fn sym_err(path: &Path, e: SymError) -> Error {
    Error::Audio(format!("FLAC을 읽지 못했습니다({}): {e}", path.display()))
}

type OpenedStream = (Box<dyn FormatReader>, Box<dyn Decoder>, u32, AudioInfo);

pub(super) struct FlacReader {
    format: Option<Box<dyn FormatReader>>,
    decoder: Option<Box<dyn Decoder>>,
    track_id: u32,
    info: AudioInfo,
    shift: u32,
    path: PathBuf,
    sample_buf: Option<SampleBuffer<i32>>,
}

impl FlacReader {
    fn open_stream(path: &Path) -> Result<OpenedStream> {
        let file = File::open(path)
            .map_err(|e| Error::io(format!("오디오 파일을 열지 못했습니다({})", path.display()), e))?;
        let mss = MediaSourceStream::new(Box::new(file), Default::default());
        let mut hint = Hint::new();
        hint.with_extension("flac");
        let probed = symphonia::default::get_probe()
            .format(
                &hint,
                mss,
                &FormatOptions::default(),
                &MetadataOptions::default(),
            )
            .map_err(|e| sym_err(path, e))?;
        let format = probed.format;
        let track = format
            .default_track()
            .ok_or_else(|| Error::Audio(format!("오디오 트랙이 없습니다: {}", path.display())))?;
        let p = &track.codec_params;
        let sample_rate = p
            .sample_rate
            .ok_or_else(|| Error::Audio("샘플레이트를 알 수 없습니다".into()))?;
        let channels = p
            .channels
            .map(|c| c.count() as u16)
            .ok_or_else(|| Error::Audio("채널 수를 알 수 없습니다".into()))?;
        let bits = p.bits_per_sample.unwrap_or(16) as u16;
        let frames = p.n_frames.unwrap_or(0);
        let track_id = track.id;
        let decoder = symphonia::default::get_codecs()
            .make(p, &DecoderOptions::default())
            .map_err(|e| sym_err(path, e))?;
        let info = AudioInfo {
            container: Container::Flac,
            sample_rate,
            channels,
            bits_per_sample: bits,
            is_float: false,
            frames,
            duration_sec: frames as f64 / f64::from(sample_rate),
            repaired: false,
        };
        Ok((format, decoder, track_id, info))
    }

    /// 표본이 하나도 없는 FLAC은 프레임이 없어 심포니아가 열지 못한다. 머리만 읽어 빈 입력으로 다룬다.
    fn open_empty(path: &Path) -> Option<FlacReader> {
        use std::io::Read;
        let mut head = [0u8; 42];
        File::open(path).ok()?.read_exact(&mut head).ok()?;
        if &head[0..4] != b"fLaC" || head[4] & 0x7f != 0 {
            return None;
        }
        let si = &head[8..42];
        let packed = u64::from_be_bytes(si[10..18].try_into().ok()?);
        let sample_rate = (packed >> 44) as u32;
        let channels = ((packed >> 41) & 7) as u16 + 1;
        let bits = ((packed >> 36) & 31) as u16 + 1;
        let total = packed & 0xf_ffff_ffff;
        if total != 0 {
            return None;
        }
        let info = AudioInfo {
            container: Container::Flac,
            sample_rate,
            channels,
            bits_per_sample: bits,
            is_float: false,
            frames: 0,
            duration_sec: 0.0,
            repaired: false,
        };
        Some(FlacReader {
            format: None,
            decoder: None,
            track_id: 0,
            shift: 0,
            info,
            path: path.to_path_buf(),
            sample_buf: None,
        })
    }

    pub(super) fn open(path: &Path) -> Result<FlacReader> {
        let (format, decoder, track_id, mut info) = match Self::open_stream(path) {
            Ok(v) => v,
            Err(e) => return Self::open_empty(path).ok_or(e),
        };
        let mut r = FlacReader {
            format: Some(format),
            decoder: Some(decoder),
            track_id,
            shift: 32 - u32::from(info.bits_per_sample),
            info: info.clone(),
            path: path.to_path_buf(),
            sample_buf: None,
        };
        if info.frames == 0 {
            let mut out = Vec::new();
            let mut total = 0u64;
            loop {
                let n = r.read_block(&mut out)?;
                if n == 0 {
                    break;
                }
                total += n as u64;
            }
            info.frames = total;
            info.duration_sec = total as f64 / f64::from(info.sample_rate);
            let (format, decoder, track_id, _) = Self::open_stream(path)?;
            r.format = Some(format);
            r.decoder = Some(decoder);
            r.track_id = track_id;
            r.info = info;
        }
        Ok(r)
    }

    pub(super) fn info(&self) -> &AudioInfo {
        &self.info
    }

    pub(super) fn read_block(&mut self, out: &mut Vec<i32>) -> Result<usize> {
        let (Some(format), Some(decoder)) = (self.format.as_mut(), self.decoder.as_mut()) else {
            return Ok(0);
        };
        loop {
            let packet = match format.next_packet() {
                Ok(p) => p,
                Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                    return Ok(0)
                }
                Err(SymError::ResetRequired) => return Ok(0),
                Err(e) => return Err(sym_err(&self.path, e)),
            };
            if packet.track_id() != self.track_id {
                continue;
            }
            let decoded = match decoder.decode(&packet) {
                Ok(d) => d,
                Err(SymError::DecodeError(_)) => continue,
                Err(e) => return Err(sym_err(&self.path, e)),
            };
            let frames = decoded.frames();
            if frames == 0 {
                continue;
            }
            let spec = *decoded.spec();
            let buf = self
                .sample_buf
                .get_or_insert_with(|| SampleBuffer::<i32>::new(decoded.capacity() as u64, spec));
            buf.copy_interleaved_ref(decoded);
            let shift = self.shift;
            out.extend(buf.samples().iter().map(|s| *s >> shift));
            return Ok(frames);
        }
    }
}

const BLOCK_SIZE: usize = 4096;
const MIN_BLOCK: usize = 32;

/// 표본을 받는 대로 프레임 단위로 인코딩해 파일에 쓴다. 메모리는 파일 크기와 무관하다.
pub struct FlacWriter {
    out: BufWriter<File>,
    tmp: PathBuf,
    dest: PathBuf,
    config: flacenc::error::Verified<EncoderConfig>,
    stream: Stream,
    ctx: Context,
    channels: usize,
    pending: Vec<i32>,
    frame_no: usize,
    total: usize,
    finished: bool,
}

impl FlacWriter {
    pub fn create(dest: &Path, sample_rate: u32, channels: u16, bits: u16) -> Result<FlacWriter> {
        let bad =
            |e: &dyn std::fmt::Display| Error::Audio(format!("FLAC 설정이 올바르지 않습니다: {e}"));
        let info = StreamInfo::new(
            sample_rate as usize,
            usize::from(channels),
            usize::from(bits),
        )
        .map_err(|e| bad(&e))?;
        let mut stream = Stream::with_stream_info(info);
        stream
            .stream_info_mut()
            .set_block_sizes(BLOCK_SIZE, BLOCK_SIZE)
            .map_err(|e| bad(&e))?;
        let config = EncoderConfig::default()
            .into_verified()
            .map_err(|e| bad(&format!("{e:?}")))?;
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| Error::io(format!("폴더를 만들지 못했습니다({})", parent.display()), e))?;
        }
        let tmp = crate::fsutil::tmp_sibling(dest);
        let file = File::create(&tmp)
            .map_err(|e| Error::io(format!("파일을 만들지 못했습니다({})", tmp.display()), e))?;
        let mut w = FlacWriter {
            out: BufWriter::new(file),
            tmp,
            dest: dest.to_path_buf(),
            config,
            stream,
            ctx: Context::new(usize::from(bits), usize::from(channels)),
            channels: usize::from(channels),
            pending: Vec::new(),
            frame_no: 0,
            total: 0,
            finished: false,
        };
        w.write_header()?;
        Ok(w)
    }

    fn write_header(&mut self) -> Result<()> {
        let mut sink = ByteSink::new();
        self.stream
            .write(&mut sink)
            .map_err(|e| Error::Audio(format!("FLAC 헤더를 쓰지 못했습니다: {e:?}")))?;
        self.out
            .write_all(sink.as_slice())
            .map_err(|e| Error::io("FLAC을 쓰지 못했습니다", e))
    }

    fn encode_block(&mut self, samples: &[i32]) -> Result<()> {
        let frames = samples.len() / self.channels;
        let mut fb = FrameBuf::with_size(self.channels, frames)
            .map_err(|e| Error::Audio(format!("FLAC 버퍼 오류: {e:?}")))?;
        fb.fill_interleaved(samples)
            .map_err(|e| Error::Audio(format!("FLAC 버퍼 오류: {e:?}")))?;
        self.ctx
            .fill_interleaved(samples)
            .map_err(|e| Error::Audio(format!("FLAC 체크섬(MD5) 계산 오류: {e:?}")))?;
        let frame = flacenc::encode_fixed_size_frame(
            &self.config,
            &fb,
            self.frame_no,
            self.stream.stream_info(),
        )
        .map_err(|e| Error::Audio(format!("FLAC 인코딩 오류: {e:?}")))?;
        self.stream.stream_info_mut().update_frame_info(&frame);
        let mut sink = ByteSink::new();
        frame
            .write(&mut sink)
            .map_err(|e| Error::Audio(format!("FLAC 프레임을 쓰지 못했습니다: {e:?}")))?;
        self.out
            .write_all(sink.as_slice())
            .map_err(|e| Error::io("FLAC을 쓰지 못했습니다", e))?;
        self.frame_no += 1;
        self.total += frames;
        Ok(())
    }

    /// 인터리브된 표본을 더한다. 마지막 블록이 32프레임보다 짧아지지 않게 한 블록 분량을 남겨 둔다.
    pub fn write(&mut self, samples: &[i32]) -> Result<()> {
        self.pending.extend_from_slice(samples);
        let per_block = BLOCK_SIZE * self.channels;
        let hold = (BLOCK_SIZE + MIN_BLOCK) * self.channels;
        let mut offset = 0;
        while self.pending.len() - offset >= hold {
            let block: Vec<i32> = self.pending[offset..offset + per_block].to_vec();
            self.encode_block(&block)?;
            offset += per_block;
        }
        self.pending.drain(..offset);
        Ok(())
    }

    /// 남은 표본을 쓰고 머리를 최종 값으로 고친 뒤 이름을 바꿔 완성한다. 쓴 프레임 수를 돌려준다.
    pub fn finish(mut self) -> Result<u64> {
        let mut rest = std::mem::take(&mut self.pending);
        if self.frame_no == 0 && !rest.is_empty() && rest.len() < MIN_BLOCK * self.channels {
            rest.resize(MIN_BLOCK * self.channels, 0);
        }
        let frames = rest.len() / self.channels;
        if frames > BLOCK_SIZE {
            let half = frames / 2 * self.channels;
            self.encode_block(&rest[..half])?;
            self.encode_block(&rest[half..])?;
        } else if frames > 0 {
            self.encode_block(&rest)?;
        }
        let digest = self.ctx.md5_digest();
        let total = self.total;
        // 마지막 프레임이 짧아도 고정 블록 크기 스트림으로 보이게 한다(심포니아가 그렇게 요구한다).
        let block = if self.frame_no <= 1 {
            total.max(16)
        } else {
            BLOCK_SIZE
        };
        let info = self.stream.stream_info_mut();
        info.set_block_sizes(block, block)
            .map_err(|e| Error::Audio(format!("FLAC 헤더를 수정하지 못했습니다: {e:?}")))?;
        info.set_md5_digest(&digest);
        info.set_total_samples(total);
        self.out
            .flush()
            .map_err(|e| Error::io("FLAC을 쓰지 못했습니다", e))?;
        self.out
            .seek(SeekFrom::Start(0))
            .map_err(|e| Error::io("FLAC을 쓰지 못했습니다", e))?;
        self.write_header()?;
        self.out
            .flush()
            .map_err(|e| Error::io("FLAC을 쓰지 못했습니다", e))?;
        self.out
            .get_ref()
            .sync_all()
            .map_err(|e| Error::io("FLAC을 쓰지 못했습니다", e))?;
        std::fs::rename(&self.tmp, &self.dest).map_err(|e| {
            Error::io(
                format!("파일 이름을 바꾸지 못했습니다({})", self.dest.display()),
                e,
            )
        })?;
        self.finished = true;
        Ok(total as u64)
    }
}

impl Drop for FlacWriter {
    fn drop(&mut self) {
        if !self.finished {
            let _ = std::fs::remove_file(&self.tmp);
        }
    }
}
