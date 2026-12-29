"""Minimized native proof only. No target, UI actions, hotkeys, audio file or mock."""
import csv
from pathlib import Path
import sys
import time

from isolated import App, TRACE, Unsafe, refuse_other_apps, snapshot, verify, wait_idle


def main(exe):
    refuse_other_apps()
    binary = verify(exe)
    wait_idle()
    start_size = TRACE.stat().st_size if TRACE.exists() else 0
    app = App(binary, "native", "raw", "idle", lambda pid=None: refuse_other_apps() if pid is None else None)
    rows = []
    try:
        app.ready()
        app.wait(max(0, app.started + 30 - time.monotonic()))
        for loaded in (True, False):
            if not loaded:
                app.request("unload")
                app.wait(5)
            refuse_other_apps(app.proc.pid)
            windows, tray, model = app.confirm(loaded)
            _, stats = snapshot(app.root)
            if stats["webviews"]:
                raise Unsafe("unexpected native WebView2")
            rows.append(dict(mode=app.mode, recorder_registered=1, windows=windows,
                             tray=tray, loaded=model, **stats))
    finally:
        app.close()
    with TRACE.open("rb") as f:
        f.seek(start_size)
        if b'"opening"' in f.read():
            raise Unsafe("unexpected capture attempt")
    out = csv.DictWriter(sys.stdout, [*rows[0], "exit_code"])
    out.writeheader()
    for row in rows:
        out.writerow(dict(row, exit_code=app.proc.returncode))


if __name__ == "__main__":
    main(Path(sys.argv[1]))
