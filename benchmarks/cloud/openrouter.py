"""Send benchmark clips (public or synthetic audio only) to OpenRouter speech models and record text, wait and price.

    uv run --with requests python -I openrouter.py --key-file FILE --out DIR --cap USD --clips LIST.tsv --models a/b,c/d

One request at a time per model on a kept-open connection, --workers models at once. The run stops before it can pass
--cap: every answer's own price is added up and, where an answer names none, the key's usage is read instead.
"""
import argparse, base64, json, threading, time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import requests

API = "https://openrouter.ai/api/v1"
PROMPT = ("以下是中文转写，使用全角标点，例如逗号、句号和问号。The following is an English transcript with half-width punctuation, "
          "such as commas, periods, and question marks.")  # PUNCTUATION_PROMPT, sent to Whisper only, as asr_openrouter.rs does
ap = argparse.ArgumentParser()
for a in ("--key-file", "--out", "--clips", "--models"):
    ap.add_argument(a, required=True)
ap.add_argument("--cap", type=float, required=True)
ap.add_argument("--workers", type=int, default=2)
ap.add_argument("--limit", type=int, default=0)
a = ap.parse_args()
head = {"Authorization": "Bearer " + Path(a.key_file).read_text().strip()}
rows = [l.split("\t") for l in Path(a.clips).read_text("utf-8").splitlines() if l.strip()][: a.limit or None]
used = lambda: requests.get(API + "/key", headers=head, timeout=20).json()["data"]["usage"]
start, spent, lock, stop = used(), [0.0], threading.Lock(), threading.Event()


def run(model):
    out = Path(a.out) / (model.split("/")[1] + ".jsonl")
    done = {json.loads(l)["id"] for l in out.read_text("utf-8").splitlines()} if out.exists() else set()
    s, n, cost = requests.Session(), 0, 0.0
    s.headers.update(head)
    with out.open("a", encoding="utf-8") as f:
        for r in (r for r in rows if r[0] not in done):
            wav = Path(r[1]).read_bytes()
            body = dict(model=model, input_audio=dict(data=base64.b64encode(wav).decode(), format="wav"), temperature=0, response_format="json")
            if "whisper" in model:
                body["prompt"] = PROMPT
            for attempt in range(12):
                if stop.is_set():
                    return f"{model}: stopped at the cap after {n} clips"
                t = time.perf_counter()
                x = s.post(API + "/audio/transcriptions", json=body, timeout=60)
                ms = (time.perf_counter() - t) * 1000
                # 402 with this reason: credit is held for a request still running, so a small balance limits how many fit.
                if x.status_code not in (429, 500, 502, 503) and "in_flight" not in x.text[:600]:
                    break
                time.sleep(1.5)
            if x.status_code != 200:
                return f"{model}: {r[0]} HTTP {x.status_code} {x.text[:300]}"
            j = x.json()
            c = (j.get("usage") or {}).get("cost")
            with lock:
                spent[0] = spent[0] + c if c is not None else max(spent[0], used() - start)
                if spent[0] > a.cap:
                    stop.set()
            cost += c or 0
            f.write(json.dumps(dict(id=r[0], text=j["text"].strip(), ms=round(ms, 1), sec=round((len(wav) - 44) / 32000, 2), first=n == 0,
                                    waited=attempt, cost=c), ensure_ascii=False) + "\n")
            f.flush()
            n += 1
    return f"{model}: {n} clips, ${cost:.5f}"


with ThreadPoolExecutor(a.workers) as pool:
    for line in pool.map(run, a.models.split(",")):
        print(line, flush=True)
print(f"counted ${spent[0]:.5f}, key usage ${used() - start:.5f}")
