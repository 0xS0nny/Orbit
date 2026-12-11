#!/usr/bin/env python3
# The door (gateway.py), run against a stand-in for Vade's engine: a request that names another
# model goes to the one that runs, one that names it goes on unchanged, and while Orbit switches
# the model a request waits for the new one instead of being refused.
#   gateway_test.py PATH/TO/gateway.py
import http.client
import json
import os
import socket
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

GATEWAY = sys.argv[1]
MODEL = "new-model"
SEEN = []


class Engine(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, *a):
        pass

    def send(self, body):
        data = json.dumps(body).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        # Vade's engine answers HTTP/1.1 only.
        if self.request_version != "HTTP/1.1":
            self.send_response(400)
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        self.send({"object": "list", "data": [{"id": MODEL, "object": "model"}]})

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        SEEN.append(body)
        self.send({"model": json.loads(body).get("model"), "ok": True})


def free_port():
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    port = s.getsockname()[1]
    s.close()
    return port


def ask(port, body, path="/v1/chat/completions", chunked=False):
    c = http.client.HTTPConnection("127.0.0.1", port, timeout=60)
    data = json.dumps(body).encode()
    if chunked:
        c.putrequest("POST", path)
        c.putheader("Transfer-Encoding", "chunked")
        c.putheader("Content-Type", "application/json")
        c.endheaders()
        c.send(b"%x\r\n%s\r\n0\r\n\r\n" % (len(data), data))
    else:
        c.request("POST", path, body=data, headers={"Content-Type": "application/json"})
    r = c.getresponse()
    out = r.status, r.read()
    c.close()
    return out


def main():
    home = tempfile.mkdtemp()
    jobs = os.path.join(home, ".orbit-app")
    os.makedirs(jobs)
    with open(os.path.join(jobs, "gateway.key"), "w") as f:
        f.write("k")
    door, engine_port = free_port(), free_port()
    env = dict(os.environ, HOME=home)
    g = subprocess.Popen([sys.executable, "-I", GATEWAY, "-", str(door), "127.0.0.1", str(engine_port)], env=env, stdout=subprocess.DEVNULL)
    try:
        for _ in range(50):
            try:
                socket.create_connection(("127.0.0.1", door), 0.2).close()
                break
            except OSError:
                time.sleep(0.1)

        # No model runs and Orbit switches nothing: refused at once.
        t = time.monotonic()
        status, body = ask(door, {"model": "x", "messages": []})
        assert status == 503 and b"no model is running" in body and time.monotonic() - t < 3, (status, body)

        engine = ThreadingHTTPServer(("127.0.0.1", engine_port), Engine)
        threading.Thread(target=engine.serve_forever, daemon=True).start()

        # Another model's name: the running one gets it. Its own name: the body as it was sent.
        status, body = ask(door, {"model": "old-model", "messages": [{"role": "user", "content": "hi ü"}]})
        assert status == 200 and json.loads(body)["model"] == MODEL, body
        assert json.loads(SEEN[-1])["messages"][0]["content"] == "hi ü"
        sent = {"model": MODEL, "messages": [{"role": "user", "content": "hi"}]}
        ask(door, sent)
        assert SEEN[-1] == json.dumps(sent).encode()
        status, body = ask(door, {"model": "old-model", "messages": []}, chunked=True)
        assert status == 200 and json.loads(body)["model"] == MODEL, body
        # Anthropic-style: renamed, and its system turns still folded into the user turn.
        status, body = ask(door, {"model": "claude-x", "max_tokens": 5, "messages": [{"role": "system", "content": "be brief"}, {"role": "user", "content": "hi"}]}, path="/v1/messages")
        d = json.loads(SEEN[-1])
        assert d["model"] == MODEL and [m["role"] for m in d["messages"]] == ["user"] and "be brief" in d["messages"][0]["content"][0]["text"], d

        # A switch: the engine is gone while Orbit's start job runs; the request waits for the new one.
        engine.shutdown()
        engine.server_close()
        sleeper = subprocess.Popen(["sleep", "30"])
        with open(os.path.join(jobs, "start.pid"), "w") as f:
            f.write(str(sleeper.pid))
        result = {}
        asker = threading.Thread(target=lambda: result.update(r=ask(door, {"model": "old-model", "messages": []})))
        t = time.monotonic()
        asker.start()
        time.sleep(4)
        assert asker.is_alive(), result
        engine = ThreadingHTTPServer(("127.0.0.1", engine_port), Engine)
        threading.Thread(target=engine.serve_forever, daemon=True).start()
        asker.join(20)
        status, body = result["r"]
        assert status == 200 and json.loads(body)["model"] == MODEL and time.monotonic() - t >= 4, (status, body)
        sleeper.kill()
        sleeper.wait()
        engine.shutdown()
        engine.server_close()

        # Stopped just now and nothing started since: a switch on its way, so a request waits too;
        # after a start that ended, the model is not coming: refused at once.
        open(os.path.join(jobs, "stop.log"), "w").close()
        asker = threading.Thread(target=lambda: result.update(r=ask(door, {"model": "x", "messages": []})))
        asker.start()
        time.sleep(3)
        assert asker.is_alive()
        time.sleep(0.1)
        open(os.path.join(jobs, "start.log"), "w").close()
        asker.join(10)
        status, body = result["r"]
        assert status == 503 and b"no model is running" in body, (status, body)
        print("gateway: all good")
    finally:
        g.kill()
        g.wait()


main()
