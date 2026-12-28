"""Fetch the pinned engine, models and licensed audio into a work folder outside the repo, then build the test clips.

    uv run --with numpy python -I prepare.py --work DIR [--sensevoice FILE.gguf]

Nothing fetched here may be committed. See README.md for sources and licences.
"""
import argparse, csv, gzip, hashlib, io, json, re, shutil, struct, subprocess, tarfile, urllib.request, wave
from pathlib import Path
import numpy as np

HERE = Path(__file__).resolve().parent
SR = 16000
ENGINE = "39021c5372df3d311c9968583c60331e03ab097b"
MODELS = "7a22af6ecb5b28aab96afb92be6b528b079a4d7d"
FLEURS = "70bb2e84b976b7e960aa89f1c648e09c59f894dd"
SHA = {
    "en-ru-uk.tzf": "78ab8bfdf294829dcc804ec9403283bb9ce4e69483ea59812c49ea5934b7ee69",
    "zh.tzf": "77e634e6b16298862169df056b9f279dc9d4fd13f982eccc4f690c86a35e1bdd",
    "tinylid.bin": "fd4535843d26625a3267b5ca269e145007c62188da718672930bb409653e64bc",
    "silero_vad.onnx": "f6f4407b41e05e277e7f5cfd9b9ae957b1dfe763c6076a934734c0b448e09b31",
    "SenseVoiceSmall-Q8_0.gguf": "6c759ee4c9748c9b3f7a5a60ca74f0f7e685fb9d45d1378fce7cfd62f59adf29",
}
SOURCES = ["Cargo.toml", "LICENSE", *("src/" + f for f in (
    "compat.rs context.rs fbank.rs ffi.rs file.rs kernels.rs lib.rs model.rs no_std_runtime.rs onnx.rs par.rs pool.rs "
    "session.rs text.rs tinypar.rs vad.rs zapformer.rs lid/ffi.rs lid/gemm.rs lid/mod.rs").split())]

# Synthetic speech (Windows SAPI voices), used only for technical terms: no licensed corpus covers them.
TECH = [
    ("en", "Open the pull request and rebase it onto main before you run the TypeScript compiler.", "pull request|rebase|TypeScript"),
    ("en", "The Kubernetes pod keeps restarting because the PostgreSQL connection string is wrong.", "Kubernetes|PostgreSQL"),
    ("en", "Use the WebSocket endpoint and send the JSON payload with an OAuth token.", "WebSocket|JSON|OAuth"),
    ("en", "Tauri calls the Rust command and React updates the overlay window.", "Tauri|Rust|React"),
    ("en", "We measured the word error rate of SenseVoice against Whisper on the CPU.", "SenseVoice|Whisper|CPU"),
    ("en", "Set the environment variable, then restart Docker and check the nginx log.", "Docker|nginx"),
    ("en", "The GitHub workflow failed while linking the WebAssembly module.", "GitHub|WebAssembly"),
    ("en", "Cache the embeddings in Redis and stream the response from the GraphQL API.", "embeddings|Redis|GraphQL|API"),
    ("mixed", "请先打开 GitHub 然后提交一个 pull request。", "GitHub|pull request"),
    ("mixed", "这个 React 组件每次都会重新渲染，需要加 memo。", "React|memo"),
    ("mixed", "把 API 的返回值改成 JSON 格式。", "API|JSON"),
    ("mixed", "我们用 Docker 部署 PostgreSQL 数据库。", "Docker|PostgreSQL"),
    ("mixed", "先运行 TypeScript 编译器，再检查 Rust 的测试。", "TypeScript|Rust"),
    ("mixed", "这个 bug 出现在 WebSocket 断线重连的时候。", "bug|WebSocket"),
    ("mixed", "今天下午开会讨论 Kubernetes 的内存限制。", "Kubernetes"),
    ("mixed", "麻烦把 Redis 的缓存时间改成十分钟。", "Redis"),
]


def get(url, first=None):
    req = urllib.request.Request(url, headers={"User-Agent": "asr-benchmark"})
    if first:
        req.add_header("Range", f"bytes=0-{first - 1}")
    return urllib.request.urlopen(req, timeout=120).read()


def cached(path, url, first=None):
    if not path.exists():
        path.parent.mkdir(parents=True, exist_ok=True)
        print("fetch", url)
        path.write_bytes(get(url, first))
    return path.read_bytes()


def read(b):
    """16 kHz mono WAV, 16-bit or (FLEURS) 32-bit float."""
    b = b if isinstance(b, bytes) else Path(b).read_bytes()
    at = b.index(b"fmt ") + 8
    tag, ch, rate, bits = *struct.unpack("<HHI", b[at:at + 8]), struct.unpack("<H", b[at + 14:at + 16])[0]
    assert (ch, rate) == (1, SR) and (tag, bits) in ((1, 16), (3, 32)), (tag, ch, rate, bits)
    d = b.index(b"data", at) + 8
    n = min(struct.unpack("<I", b[d - 4:d])[0], len(b) - d) // (bits // 8) * (bits // 8)
    x = np.frombuffer(b[d:d + n], "<i2" if tag == 1 else "<f4").astype(np.float32)
    return x / 32768 if tag == 1 else x


def write(path, x):
    path.parent.mkdir(parents=True, exist_ok=True)
    with wave.open(str(path), "wb") as w:
        w.setnchannels(1); w.setsampwidth(2); w.setframerate(SR)
        w.writeframes((np.clip(x, -1, 0.99997) * 32768).astype("<i2").tobytes())


def frames_db(x, hop=160):
    n = len(x) // hop
    return 10 * np.log10((x[: n * hop].reshape(n, hop) ** 2).mean(1) + 1e-12)


def voiced(x):
    """10 ms frames within 35 dB of the loud ones and 9 dB above the floor. Independent of both engines' VAD."""
    db = frames_db(x)
    return db > max(np.percentile(db, 95) - 35, np.percentile(db, 5) + 9)


def speech_span(x):
    v = np.convolve(voiced(x), np.ones(5), "same") >= 3  # ignore clicks
    i = np.flatnonzero(v)
    return int(i[0]) * 160, (int(i[-1]) + 1) * 160


def floor_noise(x, n, rng):
    """Room noise at the level of the clip's quietest frames."""
    return rng.normal(0, 10 ** (np.percentile(frames_db(x), 5) / 20), n).astype(np.float32)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--work", type=Path, required=True)
    ap.add_argument("--sensevoice", type=Path, help="existing weight to copy; downloaded (253 MB) if absent")
    a = ap.parse_args()
    W = a.work.resolve()
    assert HERE.parents[1] not in [W, *W.parents], "keep the work folder outside the repo"

    for f in SOURCES:
        cached(W / "engine" / f, f"https://raw.githubusercontent.com/dkaraush/tinyasr/{ENGINE}/{f}")
    for d in ("common", "tinyasr-runner"):
        shutil.copytree(HERE / d, W / d, dirs_exist_ok=True)
    for f in ("en-ru-uk.tzf", "zh.tzf", "tinylid.bin", "silero_vad.onnx"):
        z = cached(W / "models" / f"{f}.gz", f"https://huggingface.co/TelegramMessenger/TinyASR/resolve/{MODELS}/models/{f}.gz")
        if not (W / "models" / f).exists():
            (W / "models" / f).write_bytes(gzip.decompress(z))
        assert hashlib.sha256((W / "models" / f).read_bytes()).hexdigest() == SHA[f], f
    g = W / "models/sensevoice-small-gguf/SenseVoiceSmall-Q8_0.gguf"
    if not g.exists():
        g.parent.mkdir(parents=True, exist_ok=True)
        if a.sensevoice:
            shutil.copyfile(a.sensevoice, g)
        else:
            cached(g, "https://huggingface.co/cswk/sayit-asr-gguf/resolve/main/SenseVoiceSmall-Q8_0.gguf")
    assert hashlib.sha256(g.read_bytes()).hexdigest() == SHA[g.name]

    rng = np.random.default_rng(20261228)
    clips = []  # id, set, lang, ref, samples, phrases

    def add(set_, lang, name, ref, x, phrases=""):
        clips.append(dict(id=f"{set_}/{name}", set=set_, lang=lang, ref=ref, phrases=phrases, x=x))

    # FLEURS test: the first 25 MB of each archive, one speaker per sentence, 4-14 s
    fleurs = {}
    for lang, cfg in (("en", "en_us"), ("zh", "cmn_hans_cn")):
        base = f"https://huggingface.co/datasets/google/fleurs/resolve/{FLEURS}/data/{cfg}"
        tsv = cached(W / f"audio/dl/{cfg}.tsv", f"{base}/test.tsv").decode()
        rows = {r[1]: (r[0], r[2]) for r in csv.reader(io.StringIO(tsv), delimiter="\t", quoting=csv.QUOTE_NONE)}
        raw = io.BytesIO(cached(W / f"audio/dl/{cfg}.part.tgz", f"{base}/audio/test.tar.gz", 25_000_000))
        got, seen = [], set()
        try:
            for m in (t := tarfile.open(fileobj=raw, mode="r|gz")):
                if not m.name.endswith(".wav"):
                    continue
                x = read(t.extractfile(m).read())
                sent, ref = rows[Path(m.name).name]
                if sent not in seen and 4 <= len(x) / SR <= 14:
                    seen.add(sent); got.append((Path(m.name).stem, ref, x))
        except (EOFError, tarfile.ReadError):
            pass  # the archive is cut on purpose
        fleurs[lang] = got[:30]
        for n, ref, x in fleurs[lang]:
            add(f"read-{lang}", lang, n, ref, x)

    # ASCEND test: spontaneous Hong Kong conversation, 3-12 s
    want = {"mixed": 30, "zh": 15, "en": 15}
    for off in range(0, 600, 100):
        p = W / f"audio/dl/ascend_{off}.json"
        rows = json.loads(cached(p, f"https://datasets-server.huggingface.co/rows?dataset=CAiRE%2FASCEND&config=main&split=test&offset={off}&length=100"))["rows"]
        for r in (r["row"] for r in rows):
            lang = r["language"]
            if want[lang] and 3 <= r["duration"] <= 12 and "[" not in r["transcription"] and len(r["transcription"]) >= 8:
                want[lang] -= 1
                b = cached(W / f"audio/dl/ascend/{r['id']}.wav", r["audio"][0]["src"])  # the links expire: delete the .json files to renew
                add(f"talk-{lang}", lang, r["id"], r["transcription"], read(b))

    res = HERE.parents[1] / "client/src-tauri/resources"
    for lang in ("en", "zh"):
        add("bundled", lang, f"test_{lang}", "", read(res / f"test_{lang}.wav"))

    # technical terms, synthetic
    todo = [(i, t) for i, t in enumerate(TECH) if not (W / f"audio/tts/{i}.wav").exists()]
    if todo:
        (W / "audio/tts").mkdir(parents=True, exist_ok=True)
        (W / "audio/tts/in.json").write_text(json.dumps([dict(t=t[1], l=t[0], f=str(W / f"audio/tts/{i}.wav")) for i, t in todo], ensure_ascii=False), "utf-8")
        subprocess.run(["powershell", "-NoProfile", "-Command", "Add-Type -AssemblyName System.Speech; $s=New-Object System.Speech.Synthesis.SpeechSynthesizer;"
            "$f=New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(16000,'Sixteen','Mono');"
            f"foreach($c in (Get-Content -Raw -Encoding UTF8 '{W / 'audio/tts/in.json'}' | ConvertFrom-Json)){{"
            "$s.SelectVoice($(if($c.l -eq 'en'){'Microsoft Zira Desktop'}else{'Microsoft Huihui Desktop'}));$s.SetOutputToWaveFile($c.f,$f);$s.Speak($c.t)}$s.Dispose()"], check=True)
    for i, (lang, ref, phrases) in enumerate(TECH):
        add("tech-" + lang, lang, str(i), ref, read(W / f"audio/tts/{i}.wav"), phrases)

    # derived conditions, 12 + 12 of the read clips
    for lang in ("en", "zh"):
        picks = fleurs[lang][:12]
        others = [x for _, _, x in fleurs[lang][12:30]]
        for k, (n, ref, x) in enumerate(picks):
            level = np.sqrt((x[slice(*speech_span(x))] ** 2).mean())
            add(f"quiet-{lang}", lang, n, ref, x * (10 ** (-50 / 20) / level))
            babble = sum(np.resize(others[(k + j * 3) % len(others)], len(x)) / np.sqrt((others[(k + j * 3) % len(others)] ** 2).mean()) for j in range(6))
            add(f"babble5dB-{lang}", lang, n, ref, 0.5 * (x + babble / np.sqrt((babble ** 2).mean()) * level * 10 ** (-5 / 20)))
            hiss = rng.normal(0, 1, len(x)).astype(np.float32)
            add(f"hiss10dB-{lang}", lang, n, ref, x + hiss * level * 10 ** (-10 / 20))
            if k % 2 == 0:
                n2, ref2, x2 = picks[k + 1]
                add(f"pause3s-{lang}", lang, f"{n}+{n2}", ref + " " + ref2, np.concatenate([x, floor_noise(x, 3 * SR, rng), x2]))
            s, e = speech_span(x)
            for off in (-300, -200, -150, -100, -50, 0, 50, 100, 150, 300):
                y = np.concatenate([x, floor_noise(x, SR, rng)])[: e + off * 16]
                add(f"cut{off:+d}-{lang}", lang, n, ref, y)

    # real-time set: the key is released 150 ms (the app's capture tail) after the last word, or 1 s after it
    live = []
    for set_ in ("read-en", "read-zh", "talk-mixed"):
        for j, c in enumerate([c for c in clips if c["set"] == set_][:15]):
            s, e = speech_span(c["x"])
            for tag, extra in [("prompt", 2400)] + ([("paused", SR)] if j < 5 else []):
                y = np.concatenate([c["x"], floor_noise(c["x"], SR, rng)])[max(0, s - 4800): e + extra]
                live.append(dict(c, id=f"{tag}/{c['id']}", set=f"live-{tag}-{set_}", x=y))

    meta = {}
    for name, items in (("offline", clips), ("live", live)):
        lines = []
        for c in items:
            p = W / "audio" / name / (re.sub(r"[^\w+-]", "_", c["id"]) + ".wav")
            write(p, c["x"])
            on, off = speech_span(c["x"])
            v = voiced(c["x"])
            meta[f"{name}:{c['id']}"] = {k: c[k] for k in ("set", "lang", "ref", "phrases")} | dict(sec=len(c["x"]) / SR, onset_ms=on / 16, offset_ms=off / 16, voiced="".join("01"[int(b)] for b in v))
            lines.append((c, p.as_posix()))
        (W / f"{name}.tsv").write_text("".join(f"{c['id']}\t{p}\t{c['lang']}\t\n" for c, p in lines), "utf-8")
        if name == "offline":
            (W / "phrases.tsv").write_text("".join(f"{c['id']}\t{p}\t{c['lang']}\t{c['phrases']}\n" for c, p in lines if c["phrases"]), "utf-8")
            c, p = next((c, p) for c, p in lines if c["set"] == "pause3s-zh")
            (W / "memory.tsv").write_text(f"{c['id']}\t{p}\t{c['lang']}\t\n", "utf-8")
    # spread sets evenly over the live run, so slow drift of the PC does not land on one set
    lines = (W / "live.tsv").read_text("utf-8").splitlines(True)
    (W / "live.tsv").write_text("".join(lines[i] for k in range(20) for i in range(k, len(lines), 20)), "utf-8")
    (W / "meta.json").write_text(json.dumps(meta, ensure_ascii=False), "utf-8")
    n = {}
    for c in clips + live:
        n.setdefault(c["set"], []).append(len(c["x"]) / SR)
    for k, v in n.items():
        print(f"{k:28} n={len(v):3} {sum(v):6.0f} s")


main()
