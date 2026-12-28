# Windows direct capture (experimental, alpha)

Off by default. It has not been verified on real microphones and has no noise suppression, unlike browser capture.

## Turning it on and off

Settings, Dictation tab, **Native capture (experimental)**, below the microphone choice (Windows only). The change applies from the next recording, never to one in progress, and persists across restarts. Off means the native backend is not called at all.

The one stored value is `localStorage['sayit.windowsDirectCapture']`: `on` enables, `off` or nothing disables.

## When it is used

All of these, otherwise the recording uses browser capture:

- the switch is on, local recognition, plain dictation with no text selected (voice edit never uses it);
- live captions are on (the default) and the local streaming session opens;
- Microphone is **Automatic** (the system default), and Windows has exactly one default input that is not virtual;
- audio retention is not combined with history.

The default input is resolved once and opened by its endpoint ID. If another endpoint comes back, the recording fails; no other microphone is tried. Setup failures before any audio fall back to browser capture only while Windows still reports the same default input as the one just verified. A changed or unreadable default, or a permission denial, fails the recording.

An explicitly chosen microphone always uses exact browser selection. If it is missing, the recording fails visibly instead of switching to the default. This applies whether the switch is on or off.

## What happens to the audio

Rust feeds the local streaming session and the window only gets block counts, RMS and the trailing-quiet flag. There is no PCM archive and no batch retry. Text-only history and polishing work as before. The 150 ms tail after release is unchanged.

## Interruptions

An interrupted microphone is never reopened, because a reopened stream leaves a hole. Any known or possible gap cancels the recording: nothing is recognized, polished or pasted, the overlay says **Recording interrupted. Nothing was inserted. Please say it again.**, and the next recording starts normally. That covers:

- a discontinuity reported by WASAPI after the first packet, or a full internal queue;
- 500 ms or more without any callback, mid-recording or before release (a pause in speech does not count: a working microphone keeps delivering silence);
- the stream ending or the device disappearing, also while the key is being released;
- the local session closing, or a drain that does not finish within 5 s.

A discontinuity flag on the very first packet is only logged. Windows leaves it undefined there, and some microphone arrays set it on every start.

A refused real-time priority for the audio thread loses nothing. It is logged and the recording finishes normally.

## Not verified

Real hardware (USB, Bluetooth, sleep and resume, unplugging), how often WASAPI reports discontinuities on a given machine, opening latency compared with browser capture, and recognition accuracy without noise suppression.
