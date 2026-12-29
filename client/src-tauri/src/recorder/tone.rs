use windows::{
    core::PCSTR,
    Win32::Media::Audio::{PlaySoundA, SND_MEMORY, SND_NODEFAULT, SND_SYNC},
};

// 16 kHz, mono, signed PCM. Keep the buffer alive only for synchronous playback
// on a helper thread. No persistent output stream or audio context.
pub fn ready() {
    const RATE: u32 = 16000;
    const N: u32 = RATE * 150 / 1000;
    let mut wav = Vec::with_capacity(44 + 2 * N as usize);
    wav.extend(b"RIFF");
    wav.extend((36 + N * 2).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend([1, 0, 1, 0]);
    wav.extend(RATE.to_le_bytes());
    wav.extend((RATE * 2).to_le_bytes());
    wav.extend([2, 0, 16, 0]);
    wav.extend(b"data");
    wav.extend((N * 2).to_le_bytes());
    for i in 0..N {
        let t = i as f64 / RATE as f64;
        let gain = 0.2 * (0.001f64 / 0.2).powf(t / 0.15);
        let sample = (std::f64::consts::TAU * 880. * t).sin() * gain;
        wav.extend(((sample * 32767.).round() as i16).to_le_bytes());
    }
    unsafe {
        let _ = PlaySoundA(
            PCSTR(wav.as_ptr()),
            None,
            SND_MEMORY | SND_NODEFAULT | SND_SYNC,
        );
    }
}
