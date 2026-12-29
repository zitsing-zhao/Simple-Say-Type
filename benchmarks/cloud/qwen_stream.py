"""Stream benchmark clips (public or synthetic audio only) to Qwen at speaking speed and time the wait after the stop.

    uv run --with websockets python -I qwen_stream.py --key-file FILE --clips LIST.tsv --out FILE.jsonl [--host HOST] [--seconds N]

Frames of 100 ms leave on the clock, as a microphone would deliver them; audio recorded while the connection opens is sent
as soon as it is ready. `ms`: last frame sent (the stop) to the end of the answer. `text_ms`: to the last text received
before that. `open_ms`: key press to ready. `first_ms`: key press to the first caption. --seconds ends the run early.
"""
import argparse, asyncio, json, time, uuid
from pathlib import Path
import websockets

ap = argparse.ArgumentParser()
for a in ("--key-file", "--clips", "--out"):
    ap.add_argument(a, required=True)
ap.add_argument("--host", default="wss://ap-southeast-1.maas.qwencloudapi.com", help="QwenCloud, Singapore; keys belong to one region")
ap.add_argument("--model", default="qwen-audio-3.1-asr-flash-streaming")
ap.add_argument("--params", default="{}", help="more run-task parameters as JSON, e.g. {\\"disfluency_removal_enabled\\": true}")
ap.add_argument("--workers", type=int, default=4)
ap.add_argument("--limit", type=int, default=0)
ap.add_argument("--seconds", type=float, default=900, help="most audio seconds to send in this run")
a = ap.parse_args()
key = Path(a.key_file).read_text().strip()
rows = [l.split("\t") for l in Path(a.clips).read_text("utf-8").splitlines() if l.strip()]
out = Path(a.out)
done = {json.loads(l)["id"] for l in out.read_text("utf-8").splitlines()} if out.exists() else set()
rows = [r for r in rows if r[0] not in done][: a.limit or None]
now = time.perf_counter
FRAME = 3200


async def clip(r):
    pcm = Path(r[1]).read_bytes()[44:]
    task, said, t = str(uuid.uuid4()), dict(done="", now=""), {}
    use = {}
    head = lambda action: {"action": action, "task_id": task, "streaming": "duplex"}
    begin = now()
    async with websockets.connect(a.host + "/api-ws/v1/inference", additional_headers={"Authorization": "bearer " + key}, max_size=None) as ws:
        await ws.send(json.dumps(dict(header=head("run-task"), payload=dict(
            task_group="audio", task="asr", function="recognition", model=a.model, input={},
            parameters=dict(format="pcm", sample_rate=16000, **json.loads(a.params))))))
        ready = asyncio.Event()

        async def listen():
            async for raw in ws:
                e = json.loads(raw)
                kind = e["header"].get("event")
                if kind == "task-started":
                    t["open"] = now()
                    ready.set()
                elif kind == "result-generated":
                    use.update(e["payload"].get("usage") or {})
                    s = e["payload"]["output"].get("sentence") or {}
                    if s.get("text"):  # the whole current sentence, as asr_qwen_audio_stream.rs reads it
                        t.setdefault("first", now())
                        before = said["done"] + said["now"]
                        said["done"], said["now"] = (said["done"] + s["text"], "") if s.get("sentence_end") else (said["done"], s["text"])
                        if said["done"] + said["now"] != before:
                            t["text"] = now()
                elif kind == "task-finished":
                    t["end"] = now()
                    use.update(e["payload"].get("usage") or {})
                    return
                elif kind == "task-failed":
                    raise RuntimeError(json.dumps(e["header"])[:300])

        ear = asyncio.create_task(listen())
        wait = asyncio.create_task(ready.wait())
        await asyncio.wait({ear, wait}, return_when=asyncio.FIRST_COMPLETED, timeout=15)
        if not ready.is_set():
            wait.cancel()
            await ear
            raise RuntimeError("no task-started")
        for n, i in enumerate(range(0, len(pcm), FRAME), 1):
            await asyncio.sleep(max(0, begin + min(n * 0.1, len(pcm) / 32000) - now()))
            await ws.send(pcm[i:i + FRAME])
        stop = now()
        await ws.send(json.dumps(dict(header=head("finish-task"), payload=dict(input={}))))
        await asyncio.wait_for(ear, 30)
    ms = lambda k: round((t[k] - begin) * 1000, 1) if k in t else None
    return dict(id=r[0], text=(said["done"] + said["now"]).strip(), ms=round((t["end"] - stop) * 1000, 1),
                text_ms=round((t.get("text", stop) - stop) * 1000, 1), open_ms=ms("open"), first_ms=ms("first"),
                sec=round(len(pcm) / 32000, 2), first=False, waited=0,
                tokens=[use.get("input_tokens"), use.get("output_tokens")])


async def main():
    todo, left = asyncio.Queue(), a.seconds
    for r in rows:
        left -= Path(r[1]).stat().st_size / 32000
        if left >= 0:
            todo.put_nowait(r)
    with out.open("a", encoding="utf-8") as f:
        async def work():
            while not todo.empty():
                r = todo.get_nowait()
                f.write(json.dumps(await clip(r), ensure_ascii=False) + "\n")
                f.flush()
        await asyncio.gather(*(work() for _ in range(a.workers)))


asyncio.run(main())
r = [json.loads(l) for l in out.read_text("utf-8").splitlines()]
for name, k in (("under 20 s", [x for x in r if x["sec"] < 20]), ("longer", [x for x in r if x["sec"] >= 20])):
    if k:
        q = lambda key, p: sorted(x[key] for x in k if x[key] is not None)[int(p * (len(k) - 1))] if all(x[key] is not None for x in k) else None
        print(f"{name}: {len(k)} clips; stop to finished p50 {q('ms', .5)} p95 {q('ms', .95)}; last text p50 {q('text_ms', .5)}; "
              f"open p50 {q('open_ms', .5)}; first caption p50 {q('first_ms', .5)}; empty {sum(not x['text'] for x in k)}")
