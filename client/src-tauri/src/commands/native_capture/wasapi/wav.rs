//! E2E input at the WASAPI callback boundary. The engine owns conversion, accounting and drain.
use super::{Backend, NativeInputDevice, OpenError, Opened, Sink};
use crate::e2e::mark;
use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

pub(super) fn device() -> NativeInputDevice {
    NativeInputDevice {
        uid: "wave4-wav".into(),
        name: "Wave 4 WAV".into(),
        is_default: true,
        is_virtual: false,
    }
}

pub(super) struct Wav {
    samples: Vec<f32>,
    gap: Duration,
}

pub(super) fn from_env() -> Result<Wav, OpenError> {
    mark("opening");
    let delay = |name| {
        Duration::from_millis(std::env::var(name).ok().and_then(|n| n.parse().ok()).unwrap_or(0u64).min(5000))
    };
    thread::sleep(delay("SST_E2E_OPEN_MS"));
    let path = std::env::var_os("SST_E2E_WAV").ok_or_else(|| OpenError::Failed("missing WAV".into()))?;
    let bytes = std::fs::read(path).map_err(|e| OpenError::Failed(e.to_string()))?;
    let samples = decode(&bytes)
        .ok_or_else(|| OpenError::Failed("expected 16/48 kHz mono PCM16 or float WAV".into()))?;
    Ok(Wav { samples, gap: delay("SST_E2E_GAP_MS") })
}

fn decode(wav: &[u8]) -> Option<Vec<f32>> {
    if wav.get(..4)? != b"RIFF" || wav.get(8..12)? != b"WAVE" {
        return None;
    }
    let mut chunks = &wav[12..];
    let mut format = None;
    let mut audio = None;
    while let Some(header) = chunks.get(..8) {
        let n = u32::from_le_bytes(header[4..].try_into().ok()?) as usize;
        let data = chunks.get(8..8 + n)?;
        match &header[..4] {
            b"fmt " if n >= 16 => {
                if data[2..4] != [1, 0] {
                    return None;
                }
                let rate = u32::from_le_bytes(data[4..8].try_into().ok()?);
                format = Some((rate, [data[0], data[1]], [data[14], data[15]]));
            }
            b"data" => audio = Some(data),
            _ => {}
        }
        chunks = chunks.get(8 + n + (n % 2)..)?;
    }
    let (rate, encoding, bits) = format?;
    let data = audio.filter(|s| !s.is_empty())?;
    let samples: Vec<f32> = match (encoding, bits) {
        ([1, 0], [16, 0]) if data.len() % 2 == 0 => {
            data.chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.).collect()
        }
        ([3, 0], [32, 0]) if data.len() % 4 == 0 => {
            data.chunks_exact(4).map(|s| f32::from_le_bytes([s[0], s[1], s[2], s[3]])).collect()
        }
        _ => return None,
    };
    match rate {
        48000 => Some(samples),
        // Wave 3 fixtures. Interpolate up to the device rate before the real resampler.
        16000 => Some(
            samples
                .iter()
                .enumerate()
                .flat_map(|(i, &a)| {
                    let b = samples.get(i + 1).copied().unwrap_or(0.);
                    [a, (2. * a + b) / 3., (a + 2. * b) / 3.]
                })
                .collect(),
        ),
        _ => None,
    }
}

pub(super) struct Stream(mpsc::Sender<()>, Option<thread::JoinHandle<()>>);

impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.0.send(());
        if let Some(worker) = self.1.take() {
            let _ = worker.join();
        }
        mark("mic_closed");
    }
}

impl Backend for Wav {
    type Stream = Stream;

    fn open(&mut self, sink: Sink) -> Result<(Opened, Stream), OpenError> {
        let (stop, rx) = mpsc::channel();
        let samples = std::mem::take(&mut self.samples);
        let gap = self.gap;
        let worker = thread::Builder::new()
            .name("wave4-wav".into())
            .spawn(move || {
                mark("mic_open");
                let mut deadline = Instant::now() + Duration::from_millis(10);
                let mut packets = samples.chunks(480);
                let mut first = true;
                while let Err(mpsc::RecvTimeoutError::Timeout) =
                    rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
                {
                    let mut packet = [0f32; 480];
                    if let Some(chunk) = packets.next() {
                        packet[..chunk.len()].copy_from_slice(chunk);
                    }
                    if first {
                        mark("first_packet");
                    }
                    sink.audio(&packet, 1);
                    deadline += Duration::from_millis(10);
                    if first {
                        deadline += gap;
                        first = false;
                    }
                }
            })
            .map_err(|e| OpenError::Failed(e.to_string()))?;
        let mic = device();
        Ok((
            Opened { uid: mic.uid, name: mic.name, is_default: true, rate: 48000, channels: 1 },
            Stream(stop, Some(worker)),
        ))
    }

    fn endpoint_present(&mut self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Channel, Registry, Timing};
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn wav_through_engine_reports_a_gap_to_the_recorder() {
        use crate::commands::native_capture::CaptureEvent;
        static REG: Registry = Registry::new();
        let (tx, lost) = mpsc::channel();
        let wav = Wav { samples: vec![0.25; 960], gap: Duration::from_millis(850) };
        let info = REG
            .start_recorder(
                wav,
                Box::new(move |event| {
                    if matches!(event, CaptureEvent::Lost) {
                        let _ = tx.send(());
                    }
                }),
                Box::new(|_| Ok(true)),
                Timing::default(),
            )
            .unwrap();
        let reported = lost.recv_timeout(Duration::from_secs(3));
        let stats = REG.stop(info.session_id).unwrap();
        assert!(reported.is_ok());
        assert_eq!(stats.errors.len(), 1);
        assert!(stats.callbacks >= 2);
    }

    #[test]
    fn wav_through_engine_resamples_pads_and_drains() {
        static REG: Registry = Registry::new();
        let mut bytes = b"RIFF\x64\x01\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\x3e\0\0\0\x7d\0\0\x02\0\x10\0data\x40\x01\0\0".to_vec();
        bytes.extend([0, 64].repeat(160));
        let wav = Wav { samples: decode(&bytes).unwrap(), gap: Duration::ZERO };
        let pcm = Arc::new(Mutex::new(Vec::new()));
        let received = pcm.clone();
        let info = REG
            .start(
                wav,
                Channel::new(|_| Ok(())),
                Some(Box::new(move |s| {
                    received.lock().unwrap().extend_from_slice(s);
                    Ok(true)
                })),
                Timing::default(),
            )
            .unwrap();
        thread::sleep(Duration::from_millis(110));
        let stats = REG.stop(info.session_id).unwrap();
        let pcm = pcm.lock().unwrap();
        assert!(stats.errors.is_empty());
        assert!(stats.callbacks >= 5);
        assert_eq!(stats.input_frames, stats.callbacks * 480);
        assert_eq!(stats.output_samples, stats.input_frames / 3);
        assert_eq!(stats.output_samples as usize, pcm.len());
        assert!(pcm[..160].iter().any(|&s| s > 12000));
        assert!(pcm[480..].iter().all(|&s| s == 0));
    }
}
