# Wave 1 Offline Recognition Accuracy Evaluation

Reproducible offline evaluation for Simple Say Type Windows (`0.4.0-alpha.1` Wave 1) comparing SenseVoice Small Q8_0:
- **ITN-on** (`abl-base.jsonl`, plus `offline-sv.jsonl` VAD baseline reference)
- **ITN-off** (`abl-noitn.jsonl`)
- **Two-pass Latin repair** (`repair()` loaded directly from [`benchmarks/asr/score.py`](../../asr/score.py) at `close=0.0` and `close=0.5`, alongside an offline `guarded_repair` reference candidate)

No model downloads, no ASR inference, no builds, and no modifications to app runtime or `benchmarks/asr/*`. No external licensed audio or bulk transcripts are stored in Git.

Results and limitations: [RESULTS.md](RESULTS.md) and [summary.json](summary.json).

## Reproduce

1. **Score existing local benchmark outputs + regression fixtures** (offline, `<0.5 s`, uses cached packages from `benchmarks/asr/score.py`):

```powershell
uv run --offline --with numpy,whisper-normalizer,cn2an,zhconv python -I benchmarks/wave1/accuracy/evaluate.py --work "$env:TEMP\sst-asr-bench" --write
```

2. **Run focused unit & regression fixture tests** (stdlib-only mode works on any Python 3.9+ without third-party packages; full corpus assertions run automatically when normalizer packages and `%TEMP%\sst-asr-bench` are present):

```powershell
python -I -m unittest discover -s benchmarks/wave1/accuracy -p "test_*.py" -v
uv run --offline --with numpy,whisper-normalizer,cn2an,zhconv python -I -m unittest discover -s benchmarks/wave1/accuracy -p "test_*.py" -v
```
