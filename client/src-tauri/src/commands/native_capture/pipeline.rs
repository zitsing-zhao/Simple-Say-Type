//! 设备采样率 → 16 kHz 单声道 Int16 的流水线，macOS（CoreAudio）和 Windows（WASAPI）共用。

use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};

pub const TARGET_RATE: u32 = 16_000;
/// 每条消息 480 个样本（30 ms，960 字节）。Tauri 对 1024 字节以内的二进制消息直接 eval 进页面，
/// 超过就要多走一次 fetch 往返。
pub const OUT_CHUNK: usize = 480;

/// 交错多声道 → 单声道（各声道取平均）。
/// Windows 在回调里直接写进环形缓冲，不走这里。
#[cfg(any(target_os = "macos", test))]
pub fn downmix(data: &[f32], channels: usize) -> Vec<f32> {
    if channels <= 1 {
        return data.to_vec();
    }
    let scale = 1.0 / channels as f32;
    data.chunks_exact(channels)
        .map(|frame| frame.iter().sum::<f32>() * scale)
        .collect()
}

fn to_i16(sample: f32) -> i16 {
    let s = sample.clamp(-1.0, 1.0);
    if s < 0.0 {
        (s * 32768.0) as i16
    } else {
        (s * 32767.0) as i16
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct PipelineTotals {
    pub input_frames: u64,
    pub output_samples: u64,
}

/// 设备采样率的单声道 f32 → 16 kHz Int16，按 OUT_CHUNK 切块输出。
///
/// 重采样器有固定的启动延迟（输出开头是一段静音）：开头按 `output_delay` 丢掉这么多样本，
/// 结束时补零把尾巴推出来，再按「输入帧数 × 16000 / 设备采样率」截齐，
/// 所以输出和输入在时间上对齐，不多也不少。
pub struct Pipeline {
    resampler: Option<Fft<f32>>,
    chunk_in: usize,
    input_rate: u32,
    pending_in: Vec<f32>,
    out_buf: Vec<f32>,
    pending_out: Vec<i16>,
    skip_remaining: usize,
    totals: PipelineTotals,
    produced: u64,
}

impl Pipeline {
    pub fn new(input_rate: u32) -> Result<Self, String> {
        if input_rate == 0 {
            return Err("device reported a sample rate of 0".into());
        }
        let (resampler, chunk_in, out_max, delay) = if input_rate == TARGET_RATE {
            (None, 0, 0, 0)
        } else {
            // 一次 20 ms 输入
            let chunk_in = (input_rate as usize / 50).max(64);
            let resampler = Fft::<f32>::new(input_rate as usize, TARGET_RATE as usize, chunk_in, 1, FixedSync::Input)
                .map_err(|e| e.to_string())?;
            let out_max = resampler.output_frames_max();
            let delay = resampler.output_delay();
            (Some(resampler), chunk_in, out_max, delay)
        };
        Ok(Self {
            resampler,
            chunk_in,
            input_rate,
            pending_in: Vec::with_capacity(chunk_in * 4),
            out_buf: vec![0.0; out_max],
            pending_out: Vec::with_capacity(OUT_CHUNK * 4),
            skip_remaining: delay,
            totals: PipelineTotals::default(),
            produced: 0,
        })
    }

    #[cfg(target_os = "macos")]
    pub fn totals(&self) -> PipelineTotals {
        self.totals
    }

    /// 输入总帧数对应的 16 kHz 样本数
    fn expected_output(&self) -> u64 {
        self.totals.input_frames * TARGET_RATE as u64 / self.input_rate as u64
    }

    pub fn push(&mut self, mono: &[f32], emit: &mut dyn FnMut(&[i16])) {
        self.totals.input_frames += mono.len() as u64;
        if self.resampler.is_none() {
            self.pending_out.extend(mono.iter().map(|s| to_i16(*s)));
            self.produced += mono.len() as u64;
            self.flush_chunks(emit, false);
            return;
        }
        self.pending_in.extend_from_slice(mono);
        let mut offset = 0;
        while self.pending_in.len() - offset >= self.chunk_in {
            let end = offset + self.chunk_in;
            let chunk: Vec<f32> = self.pending_in[offset..end].to_vec();
            self.resample_chunk(&chunk);
            offset = end;
        }
        self.pending_in.drain(..offset);
        self.flush_chunks(emit, false);
    }

    fn resample_chunk(&mut self, chunk: &[f32]) {
        let Some(resampler) = self.resampler.as_mut() else { return };
        let Ok(input) = InterleavedSlice::new(chunk, 1, chunk.len()) else { return };
        let out_len = self.out_buf.len();
        let Ok(mut output) = InterleavedSlice::new_mut(&mut self.out_buf[..], 1, out_len) else { return };
        let Ok((_, written)) = resampler.process_into_buffer(&input, &mut output, None) else { return };
        let mut produced = &self.out_buf[..written];
        if self.skip_remaining > 0 {
            let skip = self.skip_remaining.min(produced.len());
            self.skip_remaining -= skip;
            produced = &produced[skip..];
        }
        self.pending_out.extend(produced.iter().map(|s| to_i16(*s)));
        self.produced += produced.len() as u64;
    }

    pub fn finish(&mut self, emit: &mut dyn FnMut(&[i16])) {
        if self.resampler.is_some() {
            let expected = self.expected_output();
            // 补零把剩余输入和重采样器内部的延迟推出来；上限防止异常情况下死循环
            let mut guard = 0;
            while self.produced < expected && guard < 16 {
                let mut chunk = std::mem::take(&mut self.pending_in);
                chunk.resize(self.chunk_in, 0.0);
                self.resample_chunk(&chunk);
                guard += 1;
            }
            if self.produced > expected {
                let extra = (self.produced - expected) as usize;
                let keep = self.pending_out.len().saturating_sub(extra);
                self.pending_out.truncate(keep);
                self.produced = expected;
            }
        }
        self.flush_chunks(emit, true);
    }

    fn flush_chunks(&mut self, emit: &mut dyn FnMut(&[i16]), all: bool) {
        let mut offset = 0;
        while self.pending_out.len() - offset >= OUT_CHUNK {
            emit(&self.pending_out[offset..offset + OUT_CHUNK]);
            self.totals.output_samples += OUT_CHUNK as u64;
            offset += OUT_CHUNK;
        }
        if all && offset < self.pending_out.len() {
            emit(&self.pending_out[offset..]);
            self.totals.output_samples += (self.pending_out.len() - offset) as u64;
            offset = self.pending_out.len();
        }
        self.pending_out.drain(..offset);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(rate: u32, input: &[f32], block: usize) -> Vec<i16> {
        let mut pipeline = Pipeline::new(rate).unwrap();
        let mut out = Vec::new();
        for part in input.chunks(block) {
            pipeline.push(part, &mut |chunk| {
                assert_eq!(chunk.len(), OUT_CHUNK, "中间的块都应该是整块");
                out.extend_from_slice(chunk);
            });
        }
        pipeline.finish(&mut |chunk| out.extend_from_slice(chunk));
        out
    }

    fn sine(rate: u32, freq: f32, seconds: f32, amp: f32) -> Vec<f32> {
        let n = (rate as f32 * seconds) as usize;
        (0..n)
            .map(|i| amp * (2.0 * std::f32::consts::PI * freq * i as f32 / rate as f32).sin())
            .collect()
    }

    fn rms(samples: &[i16]) -> f32 {
        let sum: f64 = samples.iter().map(|s| (*s as f64 / 32768.0).powi(2)).sum();
        (sum / samples.len().max(1) as f64).sqrt() as f32
    }

    #[test]
    fn output_length_matches_input_duration() {
        for rate in [48_000u32, 44_100, 96_000, 16_000, 24_000] {
            let input = sine(rate, 440.0, 1.37, 0.5);
            let out = run(rate, &input, 512);
            let expected = input.len() as u64 * 16_000 / rate as u64;
            assert_eq!(out.len() as u64, expected, "rate {rate}");
        }
    }

    #[test]
    fn speech_band_tone_keeps_its_level() {
        // 1 kHz、幅度 0.5 的正弦，RMS 应约为 0.354；重采样不应改变语音频段的音量
        let out = run(48_000, &sine(48_000, 1_000.0, 1.0, 0.5), 480);
        let level = rms(&out[1600..out.len() - 1600]);
        assert!((level - 0.3536).abs() < 0.01, "rms {level}");
    }

    #[test]
    fn no_leading_silence_from_resampler_delay() {
        // 开头就有声音：去掉重采样延迟后，第一个 10 ms 里就该有信号
        let out = run(48_000, &sine(48_000, 500.0, 0.5, 0.5), 480);
        assert!(rms(&out[..160]) > 0.1, "rms {}", rms(&out[..160]));
    }

    #[test]
    fn content_above_8khz_is_filtered_out() {
        // 12 kHz 超出 16 kHz 的奈奎斯特频率，没有抗混叠的话会折回 4 kHz
        let out = run(48_000, &sine(48_000, 12_000.0, 1.0, 0.5), 480);
        let level = rms(&out[1600..out.len() - 1600]);
        assert!(level < 0.01, "aliasing rms {level}");
    }

    #[test]
    fn downmix_averages_channels() {
        assert_eq!(downmix(&[1.0, 0.0, 0.5, 0.5], 2), vec![0.5, 0.5]);
        assert_eq!(downmix(&[0.25, -0.25], 1), vec![0.25, -0.25]);
    }
}
