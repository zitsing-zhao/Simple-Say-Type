"""Windows, Python 3 + psutil. Pass the isolated release exe as argv[1]."""
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import time

import psutil

PROFILE = Path(os.environ["LOCALAPPDATA"]) / "com.simplesaytype.e2e"


def seed(native):
    PROFILE.mkdir(exist_ok=True)
    settings = {"shortcutHandsFree": "F13", "shortcutEdit": "F14",
                "runtime.nativeEnabled": native, "workMode": "local",
                "localAsr.modelId": "sensevoice-small-gguf", "localAsr.modelsDir": "",
                "localAsr.accelerator": "cpu", "localAsr.unloadIdleMinutes": 0}
    db = sqlite3.connect(PROFILE / "sayit.db")
    with db:
        db.execute("CREATE TABLE IF NOT EXISTS app_settings (key TEXT PRIMARY KEY,"
                   "value_json TEXT NOT NULL, updated_at INTEGER NOT NULL)")
        db.executemany("INSERT OR REPLACE INTO app_settings VALUES (?,?,?)",
                       [(k, json.dumps(v), int(time.time()*1000)) for k, v in settings.items()])
    db.close()


def run(exe, native, directory):
    seed(native)
    cmd, reply = directory / "command", directory / "response"
    proc = subprocess.Popen([exe, "--minimized"], env=dict(
        os.environ, SST_LIFECYCLE_PROBE=str(directory)), creationflags=subprocess.CREATE_NO_WINDOW)
    root = psutil.Process(proc.pid)
    seen = set()

    def request(action):
        cmd.write_text(action)
        deadline = time.monotonic() + 15
        while proc.poll() is None and time.monotonic() < deadline:
            try:
                data = reply.read_text().split()
                if len(data) == 3:
                    reply.unlink()
                    return list(map(int, data))
            except (FileNotFoundError, PermissionError):
                pass
            time.sleep(.025)
        raise RuntimeError(action)

    def sample(stage, cycle, seconds):
        with (PROFILE / "logs/sayit.log").open("rb") as log:
            log.seek(0, os.SEEK_END)
            windows, tray, model = request("sample")
            health = next(line for line in log if b"[ptt-watchdog] reason=lifecycle " in line)
        hook = int(b"hook_running=true" in health)
        dispatcher = int(b"dispatcher_alive=true" in health)
        # Check creation order for each parent/child pair. Retain process
        # identities across samples so orphaned renderers still count.
        stack, visited = [root], set()
        while stack:
            parent = stack.pop()
            if parent in visited:
                continue
            visited.add(parent)
            try:
                stack.extend(parent.children())
            except psutil.NoSuchProcess:
                pass
        seen.update(visited - {root})
        children = []
        for p in seen:
            try:
                if p.is_running() and p.name().lower() == "msedgewebview2.exe":
                    children.append(p.memory_info())
            except psutil.NoSuchProcess:
                pass
        m = root.memory_info()
        print(int(native), stage, cycle, seconds, windows, tray, hook, dispatcher, model,
              m.private, m.rss, len(children), sum(c.private for c in children),
              sum(c.rss for c in children), sep=",", flush=True)
        if not (tray and hook and dispatcher):
            raise RuntimeError("tray or hook unavailable")
        if native and windows != int(stage == "open"):
            raise RuntimeError("unexpected Settings count")
        return len(children)

    try:
        time.sleep(30)
        count = sample("minimized", 0, 30)
        if not native:
            request("cold-reload")
            time.sleep(5)
            sample("cold-reload", 0, 5)
            return
        if count:
            raise RuntimeError("WebView2 at startup")
        for cycle in range(1, 6):
            request("open")
            time.sleep(5)
            if not sample("open", cycle, 5):
                raise RuntimeError("no WebView2")
            request("close")
            deadline = time.monotonic() + 10
            while request("status")[0]:
                if time.monotonic() > deadline:
                    raise RuntimeError("Settings still open")
                time.sleep(.05)
            closed = time.monotonic()
            for delay in ([5, 15, 60] if cycle == 1 else [5]):
                time.sleep(max(0, closed + delay - time.monotonic()))
                count = sample("closed", cycle, delay)
            if count:
                raise RuntimeError("WebView2 remained")
    finally:
        if proc.poll() is None:
            cmd.write_text("quit")
        if proc.wait(timeout=15):
            raise RuntimeError("exit")


if __name__ == "__main__":
    binary = Path(sys.argv[1]).resolve()
    data = binary.read_bytes()
    if b"com.simplesaytype.e2e" not in data or b"SST_LIFECYCLE_PROBE" not in data or b"com.simplesaytype.app" in data:
        raise SystemExit("Expected an isolated E2E build")
    del data
    print("native,stage,cycle,seconds,windows,tray,hook,dispatcher,model_loaded,"
          "root_private_bytes,root_ws_bytes,webview2_count,webview2_private_bytes,webview2_ws_bytes")
    for mode in [True, False]:
        with tempfile.TemporaryDirectory() as folder:
            run(binary, mode, Path(folder))
