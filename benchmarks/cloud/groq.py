"""Send benchmark clips (public or synthetic audio only) to Groq Whisper and record text and wait.

    uv run --with requests python -I groq.py --key-file FILE --tsv LIST --model MODEL --out FILE.jsonl [--vocab "a, b"] [--limit N]

LIST is the runners' format: id, wav path, language, phrases. Requests run one at a time on a kept-open connection, as the
app would send them; `ms` runs from the start of the upload to the whole answer. Clips already in OUT are skipped.
"""
import argparse, json, sys, time
from pathlib import Path
import requests

URL = "https://api.groq.com/openai/v1/audio/transcriptions"
# Same text as PUNCTUATION_PROMPT in asr_groq.rs.
PROMPT = ("以下是中文转写，使用全角标点，例如逗号、句号和问号。The following is an English transcript with half-width punctuation, "
          "such as commas, periods, and question marks.")
ap = argparse.ArgumentParser()
for a in ("--key-file", "--tsv", "--model", "--out"):
    ap.add_argument(a, required=True)
ap.add_argument("--vocab", default="")
ap.add_argument("--english", action="store_true", help="name the language and send no prompt")
ap.add_argument("--limit", type=int, default=0)
ap.add_argument("--only", default="", help="sets in order, each with an optional clip count: talk-en,talk-mixed:20")
ap.add_argument("--gap", type=float, default=6.3, help="seconds between request starts; the free plan allows 10 a minute, 100 a day")
a = ap.parse_args()
rows = [l.split("\t") for l in Path(a.tsv).read_text("utf-8").splitlines() if l.strip()]
if a.only:
    sets = [x.partition(":") for x in a.only.split(",")]
    rows = [r for name, _, n in sets for r in [r for r in rows if r[0].split("/")[0] == name][: int(n or 0) or None]]
out = Path(a.out)
done = {json.loads(l)["id"] for l in out.read_text("utf-8").splitlines()} if out.exists() else set()
rows = [r for r in rows if r[0] not in done][: a.limit or None]
s = requests.Session()
s.headers["Authorization"] = "Bearer " + Path(a.key_file).read_text().strip()
prompt = PROMPT + (f" Vocabulary: {a.vocab}." if a.vocab else "")
with out.open("a", encoding="utf-8") as f:
    for i, r in enumerate(rows):
        if i:
            time.sleep(max(0, a.gap - (time.perf_counter() - began)))
        began = time.perf_counter()
        wav = Path(r[1]).read_bytes()
        for attempt in range(4):
            t = time.perf_counter()
            x = s.post(URL, files={"file": ("audio.wav", wav, "audio/wav")}, timeout=60,
                       data=dict(model=a.model, temperature="0", response_format="json",
                                 **(dict(language="en") if a.english else dict(prompt=prompt))))
            ms = (time.perf_counter() - t) * 1000
            if x.status_code != 429:
                break
            time.sleep(min(30, float(x.headers.get("retry-after", 5)) + 0.2))
        if x.status_code != 200:
            sys.exit(f"{r[0]}: HTTP {x.status_code} {x.text[:300]}")
        f.write(json.dumps(dict(id=r[0], text=x.json()["text"].strip(), ms=round(ms, 1), sec=round((len(wav) - 44) / 32000, 2),
                                first=i == 0, waited=attempt), ensure_ascii=False) + "\n")
        f.flush()
        if i == 0:
            print({k: v for k, v in x.headers.items() if "ratelimit" in k.lower()}, flush=True)
print(a.model, "clips", len(rows))
