"""Loopback only. No request bodies, transcripts or headers are logged."""
from dataclasses import dataclass, field
import html
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import threading
import time

from mock_speech import TEXT


@dataclass
class Reply:
    case: str
    calls: int = 0
    answers: int = 0
    invalid: bool = False
    done: threading.Event = field(default_factory=threading.Event)

    def answer(self, request):
        self.calls += 1
        message = request["messages"][-1]["content"]
        if self.case == "ai-never":
            self.done.wait()
            return None
        if self.case == "ai-error":
            return 503, {"error": {"message": "offline test", "type": "server_error"}}
        time.sleep(4 if self.case == "ai-slow" else .25)
        if self.case in ("edit", "edit-keys", "qwen-edit", "selection-moved"):
            if "<selected_text>world</selected_text>" not in message or (self.case == "qwen-edit") != (TEXT in message):
                self.invalid = True
            content = "EDITED"
        else:
            _, start, rest = message.partition("<asr_text>\n")
            value, end, _ = rest.partition("\n</asr_text>")
            if not start or not end:
                raise ValueError("unexpected envelope")
            content = html.unescape(value)
        return 200, {"id": "test", "object": "chat.completion", "model": "mock",
                     "choices": [{"index": 0, "finish_reason": "stop",
                                  "message": {"role": "assistant", "content": content}}],
                     "usage": {}}


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        reply = self.server.reply
        if reply is None:
            return self.send_error(409)
        if (self.path != "/v1/chat/completions" or
                self.headers.get("Authorization") != "Bearer wave4-dummy"):
            reply.invalid = True
            return self.send_error(403)
        try:
            request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            result = reply.answer(request)
            if result is None:
                return
            status, body = result
            data = json.dumps(body).encode()
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)
            reply.answers += 1
        except (BrokenPipeError, ConnectionError):
            pass
        except (KeyError, ValueError, TypeError, IndexError):
            reply.invalid = True
            self.send_error(400)


class Mock(ThreadingHTTPServer):
    allow_reuse_address = False
    reply = None

    def __init__(self):
        super().__init__(("127.0.0.1", 8978), Handler)
        threading.Thread(target=self.serve_forever, daemon=True).start()

    def __exit__(self, *args):
        self.shutdown()
        self.server_close()
