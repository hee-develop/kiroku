//! 정수비 다상(polyphase) 윈도 싱크 리샘플러. 조각 단위로 먹이고 마지막에 `finish`를 부른다.

use std::f64::consts::PI;

const ZERO_CROSSINGS: f64 = 12.0;
const KAISER_BETA: f64 = 9.0;

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

fn bessel_i0(x: f64) -> f64 {
    let mut sum = 1.0;
    let mut term = 1.0;
    let q = x * x / 4.0;
    for k in 1..60 {
        term *= q / (f64::from(k) * f64::from(k));
        sum += term;
        if term < sum * 1e-16 {
            break;
        }
    }
    sum
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-12 {
        1.0
    } else {
        (PI * x).sin() / (PI * x)
    }
}

/// 한 채널용.
pub struct Resampler {
    up: u64,
    down: u64,
    half: usize,
    table: Vec<f32>,
    taps: usize,
    buf: Vec<f32>,
    /// `buf[0]`의 입력 인덱스
    buf_start: i64,
    next_out: u64,
    total_in: u64,
    passthrough: bool,
}

impl Resampler {
    pub fn new(in_rate: u32, out_rate: u32) -> Resampler {
        let g = gcd(u64::from(in_rate), u64::from(out_rate));
        let up = u64::from(out_rate) / g;
        let down = u64::from(in_rate) / g;
        let cut = (f64::from(out_rate) / f64::from(in_rate)).min(1.0) * 0.95;
        let support = ZERO_CROSSINGS / cut;
        let half = support.ceil() as usize;
        let taps = half * 2;
        let mut table = vec![0f32; taps * up as usize];
        let i0b = bessel_i0(KAISER_BETA);
        for phase in 0..up as usize {
            let frac = phase as f64 / up as f64;
            let mut row = vec![0f64; taps];
            for (j, slot) in row.iter_mut().enumerate() {
                let x = j as f64 - (half as f64 - 1.0) - frac;
                let r = x / support;
                let w = if r.abs() < 1.0 {
                    bessel_i0(KAISER_BETA * (1.0 - r * r).sqrt()) / i0b
                } else {
                    0.0
                };
                *slot = cut * sinc(cut * x) * w;
            }
            let sum: f64 = row.iter().sum();
            for (j, v) in row.iter().enumerate() {
                table[phase * taps + j] = (v / sum) as f32;
            }
        }
        Resampler {
            up,
            down,
            half,
            table,
            taps,
            buf: vec![0.0; half - 1],
            buf_start: -(half as i64 - 1),
            next_out: 0,
            total_in: 0,
            passthrough: in_rate == out_rate,
        }
    }

    fn drain(&mut self, out: &mut Vec<f32>, flush: bool) {
        loop {
            let pos = self.next_out * self.down;
            let base = (pos / self.up) as i64;
            let phase = (pos % self.up) as usize;
            if flush {
                if base as u64 >= self.total_in {
                    break;
                }
            } else if base - (self.half as i64 - 1) < self.buf_start
                || (base + self.half as i64 - self.buf_start) as usize >= self.buf.len()
            {
                break;
            }
            let first = (base - (self.half as i64 - 1) - self.buf_start) as usize;
            let row = &self.table[phase * self.taps..(phase + 1) * self.taps];
            let avail = self.buf.len().saturating_sub(first).min(self.taps);
            let acc: f32 = self.buf[first..first + avail]
                .iter()
                .zip(row)
                .map(|(a, b)| a * b)
                .sum();
            out.push(acc);
            self.next_out += 1;
        }
        let keep_from = ((self.next_out * self.down / self.up) as i64
            - (self.half as i64 - 1)
            - self.buf_start)
            .max(0) as usize;
        if keep_from > 0 && keep_from <= self.buf.len() {
            self.buf.drain(..keep_from);
            self.buf_start += keep_from as i64;
        }
    }

    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        if self.passthrough {
            out.extend_from_slice(input);
            return;
        }
        self.total_in += input.len() as u64;
        self.buf.extend_from_slice(input);
        self.drain(out, false);
    }

    /// 입력이 끝났음을 알리고 남은 출력을 낸다.
    pub fn finish(&mut self, out: &mut Vec<f32>) {
        if self.passthrough {
            return;
        }
        self.drain(out, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(rate: u32, hz: f64, secs: f64) -> Vec<f32> {
        (0..(rate as f64 * secs) as usize)
            .map(|i| (2.0 * PI * hz * i as f64 / f64::from(rate)).sin() as f32 * 0.5)
            .collect()
    }

    fn run(input: &[f32], from: u32, to: u32, chunk: usize) -> Vec<f32> {
        let mut r = Resampler::new(from, to);
        let mut out = Vec::new();
        for c in input.chunks(chunk) {
            r.process(c, &mut out);
        }
        r.finish(&mut out);
        out
    }

    fn rms(v: &[f32]) -> f64 {
        (v.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / v.len() as f64).sqrt()
    }

    #[test]
    fn keeps_in_band_tone_and_length() {
        for (from, to) in [
            (48000, 16000),
            (44100, 16000),
            (16000, 48000),
            (8000, 16000),
        ] {
            let input = sine(from, 1000.0, 2.0);
            let out = run(&input, from, to, 1000);
            let expect = (input.len() as u64 * u64::from(to)).div_ceil(u64::from(from)) as usize;
            assert_eq!(out.len(), expect, "{from}->{to}");
            let mid = &out[out.len() / 4..out.len() * 3 / 4];
            assert!(
                (rms(mid) - 0.5 / 2f64.sqrt()).abs() < 0.01,
                "{from}->{to} rms {}",
                rms(mid)
            );
        }
    }

    #[test]
    fn rejects_out_of_band_tone() {
        let input = sine(48000, 10000.0, 1.0);
        let out = run(&input, 48000, 16000, 4096);
        assert!(rms(&out[200..out.len() - 200]) < 0.005);
    }

    #[test]
    fn chunking_does_not_change_output() {
        let input = sine(48000, 700.0, 1.0);
        assert_eq!(
            run(&input, 48000, 16000, 7),
            run(&input, 48000, 16000, 48000)
        );
    }
}
