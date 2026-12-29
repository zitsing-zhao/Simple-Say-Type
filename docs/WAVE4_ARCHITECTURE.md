# Wave 4: native runtime

Goal: no WebView2 process while Settings is closed, with Raw, Light, Smart and Voice Edit all working.
Base: `v0.4.0-alpha.3` (`1564b0a`). Everything here is Windows only and off by default.

## One owner per process

`runtime.nativeEnabled` (default false) is read once at startup.

- **classic**: exactly Alpha 3. The page records, the web overlay draws. This is the rollback.
- **native**: `recorder/` records, `overlay_native/` draws, the page only edits settings.

The mode never changes while the process runs. Hotkey events go to exactly one owner, so nothing can
be recorded or inserted twice. Startup falls back to classic, and logs the reason code, when:

| Condition | Why |
|---|---|
| `workMode` is not `local` | cloud and server recognition stay in the page |
| history and audio retention are both on | the native route never keeps audio |
| `historyEnabled` is on | history is written by the page |
| `selectedMic` is neither empty/`default` nor a WASAPI endpoint ID | a browser device ID cannot be matched safely; never match by name |
| context-aware writing, translate, ask, or mute-while-recording is on | not in the shipped UI |

## Modules and owners

| Path (under `client/src-tauri/src/`) | Content |
|---|---|
| `recorder/` | recorder state machine, sessions, AI calls and backup rules, insertion decisions |
| `recorder/overlay_api.rs` | interface between recorder and overlay; supervisor only |
| `overlay_native/` | the window and all drawing |
| `textproc/` | pure text rules |
| `main.rs`, `window/`, `commands/tray.rs`, `src/simple/` | startup, Settings lifetime; one owner at a time |

A worker who needs a change outside their paths asks for it in the report, except for the small hooks
named below.

## Recorder

One thread owns the state. It receives events over a channel: hotkey, Esc, card key, caption, level,
capture lost, recognition done, polish done, insertion done, overlay event, timer. A pure function
`step(state, event) -> actions` decides; actions run elsewhere and report back with their `RunId`.
Events of an older run are dropped. That function carries the tests.

Order for one run, same as `RecorderOrchestrator.ts`:

1. Accept the key and show `Waiting`. Start loading the model in parallel.
2. Read the target window (limit 1500 ms). Refuse a password field **before** opening the microphone.
   Voice Edit also needs a readable selection (one retry after 300 ms) and a stored API key.
3. Freeze the settings for this run.
4. Open the local stream, then WASAPI feeding it directly. `Listening`, the ready tone and the timer
   start with the first PCM, or after 1500 ms.
5. Stop: 150 ms tail unless the speaker already stopped, close capture, drain, finish recognition.
   Under 0.5 s of audio is discarded.
6. Local vocabulary and text rules, then the AI call if the style or intent needs one.
7. Check the target again, wait for modifiers to be released, turn Esc off, insert once.

Must hold, as in Alpha 3:

- Tap toggles, holding 300 ms or more stops on release, `tapToToggle` off discards taps, 500 ms
  cooldown, Ctrl+Win and Ctrl chord rules, 5 minute limit with a warning one minute before.
- A stop or Esc during opening is honoured. Esc works until the paste starts, not after.
- Lost audio (`errors`, `dropped_callbacks`, a gap after the first packet, microphone lost) discards
  the run with "Recording interrupted…". The first packet's discontinuity flag is ignored (`093a267`).
- Dictation: 2 s total for AI, then the locally corrected text. Voice Edit: on failure or doubt the
  selection stays untouched and the result goes on the card.
- Raw sends nothing. Requests carry the text, the prompt and, for Voice Edit, the selection only.
  Keys stay in Credential Manager. Backup needs consent, a cap and the existing accounting.
- Logs hold counts, durations and reason codes. Never text, prompts, titles or keys.
- Every path ends in idle with the microphone closed: stop, Esc, error, panic, device loss, sleep, quit.
  Native sessions have no page, so the 20 s page watchdog must not apply to them, and still must to
  page-owned ones.

Allowed hooks: `keyboard/mod.rs` dispatcher (send to the owner instead of emitting),
`commands/native_capture/` (a Rust sink next to the page channel), `models/local_stream.rs` (a caption
callback next to the event), `commands/paste.rs` (call without a page).

Microphone: native mode stores its choice in `runtime.nativeMic` (a WASAPI ID, `""` = system default),
filled in when the switch is turned on. `selectedMic` keeps the browser ID, so going back changes nothing.
Until `runtime.nativeMic` is set, a specific `selectedMic` means classic. A virtual default is skipped as in
`micRouting.ts`; a chosen microphone that is missing is an error, never replaced.

## Overlay

- Layered, non-activating, topmost tool window on its own thread. Click-through except for `Card`.
- Direct2D and DirectWrite into a memory bitmap, `UpdateLayeredWindow`. No Direct3D device: a GPU
  driver costs tens of MB for a pill.
- Position, sizes, colours and wording follow `overlay/` and `window/mod.rs`. Animation may be simpler.
- The monitor is chosen when a run first shows. Per-monitor DPI and Windows text size are respected.
- No timer and no redraw while hidden or unchanged. Bitmaps are freed when hidden.

## Text rules

- JavaScript `length`, `slice` and character limits count UTF-16 units. Keep the same results.
- `simplified` conversion must match opencc-js `t2cn` (`tw` to `cn`), same dictionary data, embedded.
- Golden vectors: a script runs the TypeScript originals over a fixture corpus and writes JSON;
  Rust tests compare with it. The TypeScript code stays the reference while classic exists.

## Acceptance

| Measure, same PC, release builds | Target |
|---|---|
| WebView2 processes 15 s after Settings closes | 0 |
| Idle private bytes, process tree, model unloaded | at most 60 MB |
| Same, model loaded | at most 310 MB |
| First caption and stop to insertion, p95, warm | at most 50 ms slower than Alpha 3 |
| Final text on the 40-clip suite | identical |

Blockers: lost first or last words, double or wrong-window insertion, stuck microphone, Esc failing,
an unintended request, a bypassed spending cap, text in logs.
