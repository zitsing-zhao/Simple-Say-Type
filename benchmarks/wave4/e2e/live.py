"""Interactive runs. Never imported for a dry run."""
from hashlib import sha256
import json
import re
import shutil
import time

from desktop import Guard, Hotkey, Target
from isolated import App, PROFILE, TRACE, Unsafe, frequency, qpc, refuse_other_apps, snapshot, verify, wait_idle
from mock_ai import Mock, Reply
from mock_speech import Speech, TEXT
from run import EDIT, compare, fail, measurements, report

NO_TEXT = {"opening", "cancel", "gap", "target-changed", "target-closed", "selection-moved", "password", "qwen-cancel"}


class Trace:
    def __init__(self, app):
        self.pid = app.proc.pid
        self.offset = TRACE.stat().st_size if TRACE.exists() else 0

    def read(self):
        if not TRACE.exists():
            return []
        with TRACE.open("rb") as f:
            f.seek(self.offset)
            lines = f.readlines()
        events = [json.loads(line) for line in lines if line.endswith(b"\n")]
        return [e for e in events if e["pid"] == self.pid]


def until(app, test, seconds, reason):
    end = time.monotonic() + seconds
    while not test():
        if time.monotonic() > end:
            raise TimeoutError(reason)
        app.wait(.005)


def recent_key(app):
    # A refused password field can legitimately produce no capture events at all.
    with (PROFILE / "logs/sayit.log").open("rb") as log:
        log.seek(0, 2)
        app.request("sample")
        match = re.search(rb"reason=lifecycle hook_running=true dispatcher_alive=true "
                          rb"last_callback_age_ms=(\d+) try_send_fail_count=0 ", log.read())
    return bool(match and int(match.group(1)) < 1000)


def check_speech(row, text, speech, seconds):
    case, light = row["case"], row["style"] == "light"
    if speech.connections != 1:
        fail(row, "speech_connections")
    if case == "qwen-cancel":
        if speech.finished:
            fail(row, "cancel_finished_the_request")
        return
    edit = case == "qwen-edit"  # the mock AI checks who heard the instruction
    answered = edit or case in ("qwen", "qwen-resources")
    if not edit and (text == TEXT) != answered:
        fail(row, "wrong_recognizer")
    if answered and (speech.audio < seconds * 32000 * .95 or not speech.finished):
        fail(row, "audio_missing")
    if speech.options and speech.options["disfluency_removal_enabled"] != (row["style"] != "raw" and not edit):
        fail(row, "clean_up_option")
    # Qwen has done the light clean-up. After a fallback it goes to the AI provider as usual.
    if row["mock_calls"] != int(edit or row["style"] == "smart" or (light and not answered)):
        fail(row, "polish_requests")


def check_result(row, text, reply):
    case = row["case"]
    if row["opens"] != row["closes"] or row["opens"] > 1:
        fail(row, "mic_balance")
    if case != "password" and row["opens"] != 1:
        fail(row, "missing_capture")
    # An EDIT control reports a replaced selection as two changes: removed, then inserted.
    limit = 2 if case in EDIT and text == "hello EDITED again" else 1
    if row["menus"]:
        fail(row, "window_menu_opened")
    if row["decoy_changes"] or row["changes"] > limit or row["sends"] > 1:
        fail(row, "wrong_or_duplicate_insertion")
    if reply.invalid or (row["style"] == "raw" and reply.calls):
        fail(row, "unexpected_request")
    if row["style"] != "raw" and case != "selection-moved" and not case.startswith("qwen"):
        if not reply.calls:
            fail(row, "missing_mock_request")
        if not case.startswith("ai-") and reply.answers != 1:
            fail(row, "mock_response")
    if case in NO_TEXT:
        expected = "hello world again" if case == "selection-moved" else ""
        if row["sends"] or row["changes"] or text != expected:
            fail(row, "unwanted_insert")
        if case == "opening" and (row["stop_closed_ms"] == "" or row["stop_closed_ms"] < 0):
            fail(row, "opening_not_exercised")
        if case == "gap" and (row["stop_closed_ms"] == "" or row["stop_closed_ms"] >= 0):
            fail(row, "gap_not_detected_before_stop")
        if case == "cancel" and row["stop_final_ms"] != "":
            fail(row, "cancel_finalized")
        return
    if not 1 <= row["changes"] <= limit or row["sends"] != 1 or not text:
        fail(row, "missing_insert")
    if case in EDIT and text != "hello EDITED again":
        fail(row, "edit_failed")
    if case in ("ai-slow", "ai-never") and row["stop_arrival_ms"] != "" and row["stop_final_ms"] != "":
        if row["stop_arrival_ms"] - row["stop_final_ms"] >= 4000:
            fail(row, "missed_fallback_before_late_reply")
    for field in ("key_open_ms", "key_packet_ms", "stop_final_ms", "stop_sent_ms", "stop_arrival_ms"):
        if row[field] == "" or row[field] < 0:
            fail(row, field)
    if case == "latency" and (row["key_caption_ms"] == "" or row["key_caption_ms"] < 0):
        fail(row, "no_caption")
    if row["stage"] == "reload" and row["reload_ms"] == "":
        fail(row, "no_reload")


def sample(app, trial, rows, stage, duration, loaded=True):
    app.confirm(loaded)
    start = time.monotonic()
    before, _ = snapshot(app.root)
    app.wait(duration)
    after, stats = snapshot(app.root)
    elapsed = time.monotonic() - start
    cpu = sum(value - before.get(key, 0) for key, value in after.items())
    row = trial.row(stage)
    row.update(stats, pid=app.proc.pid, loaded=int(loaded), sample_ms=round(elapsed*1000),
               cpu_ms=round(cpu*1000, 3), cpu_one_core_pct=round(100*cpu/elapsed, 3))
    if trial.mode == "native" and stats["webviews"]:
        fail(row, "unexpected_webview")
    if before.keys() - after.keys():
        fail(row, "cpu_member_exited")
    rows.append(row)


def dictate(app, trial, mock, speech, rows, stage="dictation"):
    """One attempt. Keep the row even on timeout, partial capture or safety abort."""
    row = trial.row(stage)
    row["pid"] = app.proc.pid
    rows.append(row)
    case = trial.case
    hz = frequency()
    reload = stage == "reload"
    app.confirm(app.model and not reload)
    speech.reset(case)
    shutil.copyfile(trial.clip.path, app.wav)
    trace = Trace(app)
    mock.reply = reply = Reply(case)
    target = Target(password=case == "password")
    other = None
    key = Hotkey(app, case)
    down = stop = None
    text = ""
    try:
        target.focus(case in EDIT)
        app.foreground = target
        app.wait(.15)
        down = key.send(target, True)
        if case == "second-key":
            app.wait(.09)
            key.send(target, False)
        if case in ("cancel", "qwen-cancel", "password"):
            app.wait(1.5 if case == "password" else .25)
        elif case == "opening":
            until(app, lambda: any(e["event"] == "opening" for e in trace.read()), 4, "no_opening")
            app.wait(.4)
            if any(e["event"] == "mic_open" for e in trace.read()):
                fail(row, "opened_before_release")
        else:
            def packet():
                return next((e["qpc"] for e in trace.read() if e["event"] == "first_packet"), None)
            until(app, packet, 7, "no_packet")
            end = packet() + hz * (1.7 if case == "gap" else trial.clip.seconds)
            if case in ("resources", "qwen-resources") and not reload:
                app.wait(.5)
                sample(app, trial, rows, "recording", 2, app.model)
            if case in ("target-changed", "target-closed", "selection-moved"):
                app.wait(2)
                if case == "selection-moved":
                    target.select(0, 5)
                else:
                    other = Target()
                    other.focus()
                    app.foreground = other
                    if case == "target-closed":
                        target.close()
            app.wait(max(0, (end-qpc())/hz))
        stop = key.send(other or target, case == "second-key")
        if case == "second-key":
            app.wait(.08)
            key.send(target, False)
        if case == "password" and not recent_key(app):
            fail(row, "unconfirmed_key")
        if case in NO_TEXT:
            app.wait(3.2 if case in ("selection-moved", "target-changed", "target-closed") else 1.8)
        else:
            until(app, lambda: target.arrivals, 14, "no_arrival")
            # Include clipboard restore and late/duplicate deliveries in the observation.
            app.wait(4.5 if case in ("ai-slow", "ai-never") else .65)
        (other or target).require_focus()
    except TimeoutError as e:
        fail(row, str(e))
    except Unsafe:
        # Stop only this child before releasing a held test key after a safety abort.
        if app.proc.poll() is None:
            app.proc.terminate()
        raise
    finally:
        app.foreground = None
        key.release()
        reply.done.set()
        mock.reply = None
        try:
            text = target.read()
            events = trace.read()
            if case == "opening" and stop and not any(
                    e["event"] == "mic_open" and e["qpc"] > stop for e in events):
                fail(row, "release_outside_open")
            arrival = target.arrivals[0] if target.arrivals else None
            row.update(measurements(events, down, stop, arrival, hz),
                       changes=len(target.arrivals), decoy_changes=len(other.arrivals) if other else 0,
                       menus=target.menus, mock_calls=reply.calls, chars=len(text), text_sha256=sha256(text.encode()).hexdigest())
            check_result(row, text, reply)
            if case.startswith("qwen"):
                check_speech(row, text, speech, trial.clip.seconds)
        finally:
            target.close()
            if other:
                other.close()
    return row, text, arrival


def cloud_resources(app, trial, mock, speech, rows):
    app.wait(max(0, app.started + 10 - time.monotonic()))
    sample(app, trial, rows, "idle", 5, False)
    row, _, arrival = dictate(app, trial, mock, speech, rows)
    if row["ok"]:
        app.wait(max(0, 25 - (qpc()-arrival)/frequency()))
        sample(app, trial, rows, "post-30s", 5, False)


def resources(app, trial, mock, speech, rows):
    app.wait(max(0, app.started + 25 - time.monotonic()))
    sample(app, trial, rows, "idle-loaded", 5)
    row, _, arrival = dictate(app, trial, mock, speech, rows)
    if not row["ok"]:
        return
    app.wait(max(0, 25 - (qpc()-arrival)/frequency()))
    sample(app, trial, rows, "post-30s", 5)
    app.request("unload")
    sample(app, trial, rows, "idle-unloaded", 5, False)
    dictate(app, trial, mock, speech, rows, "reload")
    app.confirm()


def execute(exe, directory, trials):
    refuse_other_apps()
    exe = verify(exe)
    wait_idle()
    directory.mkdir(parents=True, exist_ok=False)
    guard = Guard()
    rows, pending = [], None
    app = None
    try:
        with Mock() as mock, Speech() as speech:
            for i, t in enumerate(trials):
                start = len(rows)
                try:
                    if app is None:
                        app = App(exe, t.mode, t.style, t.case, guard.check)
                        app.ready()
                    if t.case == "resources":
                        resources(app, t, mock, speech, rows)
                    elif t.case == "qwen-resources":
                        cloud_resources(app, t, mock, speech, rows)
                    else:
                        row, text, _ = dictate(app, t, mock, speech, rows)
                        if t.case == "parity":
                            if pending is None:
                                pending = row, text
                            else:
                                compare(pending, (row, text))
                                pending = None
                    nxt = trials[i+1] if i+1 < len(trials) else None
                    if not (nxt and t.case in ("latency", "parity") and rows[-1]["ok"]
                            and (t.mode, t.style, t.case) == (nxt.mode, nxt.style, nxt.case)):
                        closing, app = app, None
                        closing.close()
                except BaseException as e:
                    if len(rows) == start:
                        rows.append(t.row())
                    fail(rows[-1], str(e) if isinstance(e, Unsafe) else type(e).__name__)
                    if pending is not None:
                        fail(pending[0], "incomplete_pair")
                    if app:
                        closing, app = app, None
                        closing.close(emergency=True)
                    raise
                finally:
                    report(directory, rows)
                print(i+1, t.case, t.mode, t.style, t.iteration,
                      [r["failure"] for r in rows[start:] if not r["ok"]] or "ok", flush=True)
    finally:
        guard.close()
    return int(any(not row["ok"] for row in rows))
