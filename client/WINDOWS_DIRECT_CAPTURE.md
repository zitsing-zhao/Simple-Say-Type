# Windows direct capture (experimental, alpha)

Off by default. It has not been verified on real microphones and has no noise suppression, unlike browser capture.

## Turning it on and off

Settings, Dictation tab, **Native capture (experimental)**, below the microphone choice (Windows only). The change applies from the next recording, never to one in progress, and persists across restarts. Off means the native backend is not called at all.

The one stored value is `localStorage['sayit.windowsDirectCapture']`: `on` enables, `off` or nothing disables.

## When it is used

All of these, otherwise the recording uses browser capture:

- the switch is on, local recognition, plain dictation with no text selected (voice edit never uses it);
- live captions are on (the default) and the local streaming session opens;
- Microphone is **System default**, and Windows has exactly one default input that is not virtual;
- audio retention is not combined with history.

The default input is resolved once and opened by its endpoint ID. If another endpoint comes back, the recording fails; no other microphone is tried. Setup failures before any audio fall back to browser capture, except a permission denial, which fails the recording.

An explicitly chosen microphone always uses exact browser selection. If it is missing, the recording fails visibly instead of switching to the default. This applies whether the switch is on or off.

## What happens to the audio

Rust feeds the local streaming session and the window only gets block counts, RMS and the trailing-quiet flag. There is no PCM archive and no batch retry. Text-only history and polishing work as before. The 150 ms tail after release is unchanged.

## Faults

Anything that loses audio discards the recording and pastes nothing:

- a discontinuity reported by WASAPI, or a full internal queue;
- a device that stays silent long enough to count as stalled, even if reopening then works;
- the device gone, or not reopened when the key is released;
- no callbacks at all for 500 ms before release;
- the local session closing, or a drain that does not finish within 5 s.

These are only logged, and the recording finishes normally:

- no real-time priority for the audio thread;
- an ended stream that was reopened on the same endpoint. The reopen takes a moment (normally well under a second), and speech during it is missing.

## Not verified

Real hardware (USB, Bluetooth, sleep and resume, unplugging), how often WASAPI reports discontinuities on a given machine, opening latency compared with browser capture, and recognition accuracy without noise suppression.
