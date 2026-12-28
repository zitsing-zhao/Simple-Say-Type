# Simple Say Type 0.4.0-alpha.2 (Windows, CPU)

## New: Native capture (experimental), off by default

**Dictation** tab, **Shortcuts & audio**, **Native capture (experimental)**, below **Microphone**. It applies from the next recording and persists across restarts.

It is used only when all of these hold; otherwise browser capture records as before:

- **Microphone** is **Automatic**, and Windows has one default input that is not virtual;
- plain dictation with no text selected (never for editing selected text);
- local recognition with live captions on (the default; this app has no caption switch);
- audio retention is not combined with history.

It has **no noise suppression and no automatic gain control**. Browser capture applies noise suppression by default; it applies no automatic gain either.

If the microphone is interrupted or audio may be missing, nothing is inserted or polished and you see **Recording interrupted. Nothing was inserted. Please say it again.** The microphone is not reopened mid-recording.

## Changed: an explicitly chosen microphone is never replaced

If the microphone you picked under **Microphone** is missing, the recording now fails instead of switching to the system default. This applies with native capture off too. Reconnect it, or choose **Automatic**.

## Not yet verified

Native capture has not been tried on real microphones (USB, Bluetooth, unplugging, sleep and resume). Start-up latency, first-word clipping, how often Windows reports audio glitches, and accuracy without noise suppression are unmeasured.
