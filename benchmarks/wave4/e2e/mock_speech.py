"""Loopback stand-in for the Qwen speech service. Standard library only; nothing is logged."""
from base64 import b64encode
from hashlib import sha1
import json
import socketserver
import struct
import threading
import time

TEXT = "Qwen heard this sentence."
GUID = b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11"


class Handler(socketserver.StreamRequestHandler):
    def frame(self):
        head = self.rfile.read(2)
        if len(head) < 2:
            raise ConnectionError
        size = head[1] & 127
        if size > 125:
            size = struct.unpack(">H" if size == 126 else ">Q", self.rfile.read(2 if size == 126 else 8))[0]
        mask = self.rfile.read(4)
        data = self.rfile.read(size)
        return head[0] & 15, bytes(b ^ mask[i & 3] for i, b in enumerate(data)) if head[0] & 15 == 1 else data

    def event(self, name, **sentence):
        data = json.dumps({"header": {"event": name}, "payload": {"output": {"sentence": sentence}}}).encode()
        size = bytes([len(data)]) if len(data) < 126 else b"\x7e" + struct.pack(">H", len(data))
        self.wfile.write(b"\x81" + size + data)

    def handle(self):
        s = self.server
        case = s.case
        headers = {}
        self.rfile.readline()
        while line := self.rfile.readline().strip():
            name, _, value = line.partition(b":")
            headers[name.lower()] = value.strip()
        s.connections += 1
        if case == "qwen-refused" or headers.get(b"authorization") != b"Bearer wave4-dummy":
            self.wfile.write(b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\n\r\n")
            return
        accept = b64encode(sha1(headers[b"sec-websocket-key"] + GUID).digest())
        self.wfile.write(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n"
                         b"Connection: Upgrade\r\nSec-WebSocket-Accept: " + accept + b"\r\n\r\n")
        try:
            while True:
                kind, data = self.frame()
                if kind == 8:
                    return
                if kind == 2:
                    before, s.audio = s.audio, s.audio + len(data)
                    if case == "qwen-drop" and s.audio > 32000:
                        return
                    if before <= 16000 < s.audio:
                        self.event("result-generated", text="Qwen heard")
                    continue
                action = json.loads(data)
                if action["header"]["action"] == "run-task":
                    s.options = action["payload"]["parameters"]
                    time.sleep(.5)  # opening takes about a second in reality
                    self.event("task-started")
                else:
                    s.finished += 1
                    if case == "qwen-silent":
                        continue
                    time.sleep(.25)
                    self.event("result-generated", text=TEXT + " ", sentence_end=True)
                    self.event("task-finished")
        except ConnectionError:
            pass


class Speech(socketserver.ThreadingTCPServer):
    allow_reuse_address = False
    daemon_threads = True

    def __init__(self):
        super().__init__(("127.0.0.1", 8979), Handler)
        self.reset("")
        threading.Thread(target=self.serve_forever, daemon=True).start()

    def reset(self, case):
        self.case, self.connections, self.audio, self.finished, self.options = case, 0, 0, 0, {}

    def __exit__(self, *args):
        self.shutdown()
        self.server_close()
