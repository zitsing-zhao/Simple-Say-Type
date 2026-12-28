# Speech recognition benchmark: SenseVoice Small and TinyASR

Compares the app's current recognizer with [TinyASR](https://github.com/dkaraush/tinyasr) on the same Windows PC,
the same audio and the same clock. It is a separate tool: nothing here is built into or shipped with the app.

Results and recommendation: [RESULTS.md](RESULTS.md).

## Run it

Needs Rust, uv, and Visual Studio Build Tools with CMake on `PATH`. `WORK` must be outside the repository.

```sh
uv run --with numpy python -I prepare.py --work WORK [--sensevoice path/to/SenseVoiceSmall-Q8_0.gguf]
(cd sensevoice-runner && CARGO_TARGET_DIR=WORK/sv cargo build --release)
(cd WORK/tinyasr-runner && CARGO_TARGET_DIR=WORK/target cargo build --release)
uv run --with psutil python -I run.py --work WORK --only offline,phrases,lid,memory,live,threads,ablate,strength
uv run --with numpy,whisper-normalizer,cn2an,zhconv python -I score.py --work WORK
```

Run the timed step with nothing else going on: it takes about half an hour, because the live part feeds audio in real
time and one engine runs at a time. (`ablate` and `strength` only measure accuracy.) `run.py` waits for an idle PC and writes the load it saw to `WORK/out/steps.jsonl`.

`prepare.py` downloads about 125 MB, plus 253 MB for SenseVoice unless `--sensevoice` points to the copy the app already
has (it is only read). All downloads are pinned and the models are checked by SHA-256.

## What is measured

- **SenseVoice** runs the app's own code. `sensevoice-runner/build.rs` copies `gguf_asr.rs`, `local_stream.rs` and
  `local_vad.rs` out of `client/src-tauri` and cuts only the Tauri commands and unit tests; it fails if the markers it
  cuts at have moved. Settings are the app's: CPU, 4 threads, automatic language.
- **TinyASR** runs its `Session` (live text) and its `Transcription` (second pass over the whole recording) with
  4 threads and default beam 4. It must be told the language, so English clips use `en-ru-uk` and all others use `zh`.
  The scores therefore assume a perfect language choice; `tinylid` is measured separately.
- **Live** feeds 200 ms frames in real time, each when its last sample would have been spoken.
- **Errors**: words for English, after Whisper's English normalizer; for Chinese and mixed clips, each Chinese character
  and each Latin word is one token, numbers are compared in Chinese reading, and hesitations are ignored in conversation.

## Audio

| Sets | Source | Licence |
|---|---|---|
| `read-*`, and `quiet`, `babble5dB`, `hiss10dB`, `pause3s`, `cut` made from them | [FLEURS](https://huggingface.co/datasets/google/fleurs) test | CC BY 4.0 |
| `talk-*` | [ASCEND](https://huggingface.co/datasets/CAiRE/ASCEND) test, Hong Kong conversation | CC BY-SA 4.0 |
| `tech-*` | Written for this test, spoken by the Windows voices Zira and Huihui (synthetic) | |
| `bundled` | `client/src-tauri/resources` | repository |

TinyASR's code and models are GPL-3.0-or-later; Silero VAD is MIT. No audio or model belongs in Git.
