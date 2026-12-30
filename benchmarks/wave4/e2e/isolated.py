"""Shared release identity, E2E profile, process and lifecycle probe. No UI automation."""
import ctypes
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import tempfile
import time

import psutil

ID = "com.simplesaytype.e2e"
PROFILE = Path(os.environ["LOCALAPPDATA"]) / ID
TRACE = PROFILE / "wave4-timing.jsonl"
# Voice Edit with its real default keys instead of F14.
REAL_KEYS = {"edit-keys", "qwen-edit"}
EXES = {"simple-say-type.exe", "sayit.exe"}
MODEL = PROFILE / "models/sensevoice-small-gguf/SenseVoiceSmall-Q8_0.gguf"


class Unsafe(RuntimeError):
    """Stop the entire plan, even when other runs are still pending."""


def verify(exe):
    exe = Path(exe).resolve(strict=True)
    data = exe.read_bytes()
    markers = (ID.encode(), b"SST_LIFECYCLE_PROBE", b"SST_E2E_WAV", b"SST_E2E_GAP_MS",
               b"127.0.0.1:8978", b"127.0.0.1:8979", b"wave4-timing.jsonl")
    if (exe.name.lower() != "simple-say-type.exe" or b"com.simplesaytype.app" in data
            or not all(m in data for m in markers)):
        raise Unsafe("expected isolated Wave 4 E2E executable")
    for p in (PROFILE, PROFILE / "sayit.db", TRACE, MODEL):
        if p.resolve() != p.absolute() or (p.is_file() and p.stat().st_nlink != 1):
            raise Unsafe("unexpected E2E profile redirection")
    if not MODEL.is_file() or MODEL.stat().st_size != 252684608:
        raise Unsafe("expected the existing Wave 3 E2E model")
    return exe


def apps():
    return [p for p in psutil.process_iter(["name"])
            if (p.info["name"] or "").lower() in EXES]


def refuse_other_apps(own=None):
    if any(p.pid != own for p in apps()):
        raise Unsafe("another Simple Say Type or SayIt is running")


def wait_idle():
    deadline = time.monotonic() + 180
    while time.monotonic() < deadline:
        info = (ctypes.c_uint32 * 2)(8, 0)
        if not ctypes.windll.user32.GetLastInputInfo(ctypes.byref(info)):
            raise Unsafe("cannot establish input idle time")
        if (ctypes.windll.kernel32.GetTickCount() - info[1]) % (1 << 32) >= 15000:
            refuse_other_apps()
            return
        time.sleep(.5)
    raise Unsafe("PC did not become idle")


def qpc():
    ticks = ctypes.c_longlong()
    if not ctypes.windll.kernel32.QueryPerformanceCounter(ctypes.byref(ticks)):
        raise Unsafe("QPC unavailable")
    return ticks.value


def frequency():
    hz = ctypes.c_longlong()
    if not ctypes.windll.kernel32.QueryPerformanceFrequency(ctypes.byref(hz)):
        raise Unsafe("QPC unavailable")
    return hz.value


def seed(mode, style, case):
    settings = {
        "runtime.nativeEnabled": mode == "native", "workMode": "local",
        "runtime.nativeMic": "", "selectedMic": "", "micLastGoodDevice": "",
        "shortcutHandsFree": "F13", "shortcutEdit": "AltRight+Space" if case in REAL_KEYS else "F14", "shortcutPTT": "",
        "shortcutTranslate": "", "shortcutAsk": "", "shortcutToggleAi": "",
        "localAsr.modelId": "sensevoice-small-gguf", "localAsr.modelsDir": "",
        "localAsr.language": "auto", "localAsr.accelerator": "cpu",
        "localAsr.unloadIdleMinutes": 0, "streamingDisplayEnabled": True,
        "tapToToggle": case == "second-key", "readySoundEnabled": False,
        "historyEnabled": False, "audioRetentionEnabled": False,
        "muteSystemAudioWhileRecording": False, "contextAwareWritingEnabled": False,
        "protectClipboard": True, "webdav.enabled": False,
        "polishStyle": style, "aiEnabled": style != "raw", "aiMinDurationSec": 0,
        "vocabulary": [], "textReplacements": [], "chineseScript": "auto",
        "cloudAi.provider": "openai_compat", "cloudAi.model": "mock",
        "cloudAi.apiUrl": "http://127.0.0.1:8978/v1", "cloudAi.apiKey": "",
        "cloudAi.profiles": [], "cloudAi.activeProfileId": "", "cloudAi.profilesMigrated": True,
        "cloudSpeech.enabled": case.startswith("qwen"),
        "cloudAi.quotaFallbackEnabled": False, "contextSelectionAiProfileId": "",
    }
    db = sqlite3.connect(PROFILE / "sayit.db")
    try:
        with db:
            db.execute("CREATE TABLE IF NOT EXISTS app_settings (key TEXT PRIMARY KEY,"
                       "value_json TEXT NOT NULL, updated_at INTEGER NOT NULL)")
            db.executemany("INSERT OR REPLACE INTO app_settings(key,value_json,updated_at) VALUES (?,?,?)",
                           [(k, json.dumps(v), int(time.time()*1000)) for k, v in settings.items()])
    finally:
        db.close()


class App:
    def __init__(self, exe, mode, style, case, check):
        self.check = check
        self.foreground = None
        self.mode = mode
        # Cloud speech needs no local model until something fails.
        self.model = not case.startswith("qwen")
        self.temp = tempfile.TemporaryDirectory()
        self.directory = Path(self.temp.name)
        self.wav = self.directory / "mic.wav"
        self.cmd = self.directory / "command"
        self.reply = self.directory / "response"
        check()
        seed(mode, style, case)
        env = dict(os.environ, SST_LIFECYCLE_PROBE=str(self.directory), SST_E2E_WAV=str(self.wav),
                   SST_E2E_GAP_MS="850" if case == "gap" else "0",
                   SST_E2E_OPEN_MS="850" if case == "opening" else "0",
                   NO_PROXY="127.0.0.1,localhost",
                   WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--disable-backgrounding-occluded-windows "
                   "--disable-renderer-backgrounding --disable-background-timer-throttling "
                   "--use-fake-device-for-media-stream")
        self.started = time.monotonic()
        self.proc = subprocess.Popen([exe, "--minimized"], env=env, cwd=exe.parent,
                                     creationflags=subprocess.CREATE_NO_WINDOW)
        self.root = psutil.Process(self.proc.pid)

    def wait(self, seconds):
        end = time.monotonic() + seconds
        while True:
            self.check(self.proc.pid)
            if self.foreground:
                self.foreground.require_focus()
            if self.proc.poll() is not None:
                raise Unsafe("early app exit")
            delay = end - time.monotonic()
            if delay <= 0:
                return
            # Answer the app's UI Automation and paste messages at once. A sleep here would add a
            # few milliseconds to every round trip and show up as latency of the app.
            ctypes.windll.user32.MsgWaitForMultipleObjects(0, None, False, max(1, int(min(.01, delay)*1000)), 0x04FF)

    def request(self, action):
        end = time.monotonic() + 15
        self.cmd.write_text(action)
        while time.monotonic() < end:
            self.wait(.01)
            try:
                fields = self.reply.read_text().split()
                if len(fields) == (2 if action == "wave4-mode" else 3):
                    self.reply.unlink()
                    return fields
            except (FileNotFoundError, PermissionError):
                pass
        raise Unsafe("lifecycle probe timeout")

    def confirm(self, loaded=True):
        if self.request("wave4-mode") != [self.mode, str(int(self.mode == "native"))]:
            raise Unsafe("runtime_mode or recorder registration mismatch")
        windows, tray, model = map(int, self.request("status"))
        if not tray or bool(windows) != (self.mode == "classic") or model != loaded:
            raise Unsafe("unexpected windows, tray or model state")
        return windows, tray, model

    def ready(self):
        end = time.monotonic() + 25
        while self.request("status")[1:] != ["1", str(int(self.model))]:
            if time.monotonic() > end:
                raise Unsafe("startup timeout")
        self.wait(max(0, self.started + (2.5 if self.mode == "classic" else .7) - time.monotonic()))
        self.confirm(self.model)

    def close(self, emergency=False):
        try:
            if self.proc.poll() is None and not emergency:
                self.cmd.write_text("quit")
                if self.proc.wait(timeout=12):
                    raise Unsafe("nonzero app exit")
        finally:
            if self.proc.poll() is None:
                self.proc.terminate()  # only this Popen handle
                self.proc.wait(timeout=5)
            self.temp.cleanup()


def snapshot(root):
    """PID + creation time for every live member. psutil checks parent creation order."""
    cpu, private, rss, webviews = {}, 0, 0, 0
    for p in [root] + root.children(recursive=True):
        try:
            with p.oneshot():
                mem, times = p.memory_info(), p.cpu_times()
                name = p.name().lower()
                key = (p.pid, p.create_time())
                if not p.is_running():
                    continue
                cpu[key] = times.user + times.system
                private += mem.private
                rss += mem.rss
                webviews += int(name == "msedgewebview2.exe")
        except psutil.NoSuchProcess:
            continue
    if not root.is_running():
        raise Unsafe("root exited during sample")
    return cpu, dict(processes=len(cpu), webviews=webviews, private_bytes=private, ws_bytes=rss)
