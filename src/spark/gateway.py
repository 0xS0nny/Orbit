#!/usr/bin/env python3
# Orbit's remote access: the model the rack runs, for other computers, behind a key.
# Runs on the head as the owner's own service (no root). It listens on one address (the head's
# Tailscale address, or its address at home), checks the key on every request
# (`Authorization: Bearer KEY` or `x-api-key: KEY`) and passes it to Vade's engine
# on the head, addressed to the engine; the answers come back unchanged, streaming ones too.
# It also listens on the head itself (127.0.0.1, same port, no key: only programs on the head reach
# it), the way Orbit's own chat and `orbit code` come in, and counts the tokens of every answer as
# they stream by (each streamed piece carries one `token_id`): `GET /orbit/live` there says how many
# answers are being written, their tokens so far and their speed right now.
# A harness keeps the model name it was set up with, and the rack runs one model at a time: a
# request that names a model the engine does not serve goes to the one it serves. While Orbit stops
# or starts a model on the rack (a switch), requests wait for the new one instead of being refused.
#   gateway.py LISTEN_ADDRESS|- PORT ENGINE_HOST ENGINE_PORT     (- : the head itself only)
import asyncio
import hmac
import itertools
import json
import os
import sys
import time

# This door's version: Orbit puts its own up anew on a head that runs an older one (remote.rs).
DOOR = 2

LISTEN, PORT, ENGINE, ENGINE_PORT = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4])
KEY_FILE = os.environ.get("ORBIT_GATEWAY_KEY_FILE") or os.path.expanduser("~/.orbit-app/gateway.key")
JOBS = os.path.expanduser("~/.orbit-app")
# The longest a request waits for a model that is being stopped and started, in seconds.
HOLD = 600


def key():
    # Read on each connection: a new key works at once, the old one stops.
    with open(KEY_FILE, "rb") as f:
        return f.read().strip()


def answer(code, reason, text):
    body = ('{"error":{"message":"%s","type":"orbit_gateway"}}' % text).encode()
    return b"HTTP/1.1 %d %s\r\nContent-Type: application/json\r\nContent-Length: %d\r\nConnection: close\r\n\r\n" % (code, reason, len(body)) + body


LIVE = {}
DONE = []
IDS = itertools.count(1)


def fresh(head):
    # One request's answer, from its request on. A question without a body (the list of the
    # models) has no answer being written.
    return {"start": time.monotonic(), "tokens": 0, "marks": [], "asks": head.split(b" ", 1)[0] == b"POST"}


def finish(sid):
    # An answer that ended counts as done, timed from its request to its last token (a client
    # may keep its connection open long after, and ask again on it).
    s = LIVE.get(sid)
    if s and s["tokens"] > 0:
        secs = max(s["marks"][-1][0] - s["start"], 0.001)
        DONE.append({"tokens": s["tokens"], "seconds": round(secs, 1), "tps": round(s["tokens"] / secs, 1), "at": time.monotonic()})
        del DONE[:-50]


def live_report():
    now = time.monotonic()
    streams = []
    for s in (s for s in LIVE.values() if s["asks"]):
        recent = [n for t, n in s["marks"] if now - t <= 2.0]
        rate = (s["tokens"] - recent[0]) / 2.0 if recent else 0.0
        streams.append({"tokens": s["tokens"], "seconds": round(now - s["start"], 1), "tps": round(rate, 1), "reading": s["tokens"] == 0})
    done = [d for d in DONE if now - d["at"] <= 60]
    return json.dumps({"streams": streams, "tps": round(sum(x["tps"] for x in streams), 1), "last": done[-1] if done else None, "minute_tokens": sum(d["tokens"] for d in done)}).encode()


def counted(sid, data, carry):
    # Tokens in this piece of the answer: OpenAI-style pieces carry "token_id", Anthropic-style
    # ones are content_block_delta events. The last bytes of the piece before are looked at again,
    # so a marker split between two reads is found, and what was found there is not counted twice.
    chunk = carry + data
    n = 0
    for mark in (b'"token_id"', b'"type":"content_block_delta"'):
        n += chunk.count(mark) - carry.count(mark)
    s = LIVE.get(sid)
    if s is not None and n > 0:
        s["tokens"] += n
        s["marks"].append((time.monotonic(), s["tokens"]))
        s["marks"] = s["marks"][-64:]
    return chunk[-32:]


def allowed(head, want, local=False):
    if local:
        return True
    if not want:
        return False
    for line in head.split(b"\r\n")[1:]:
        name, _, value = line.partition(b":")
        name, value = name.strip().lower(), value.strip()
        if name == b"authorization" and value[:7].lower() == b"bearer ":
            value = value[7:].strip()
        elif name != b"x-api-key":
            continue
        if hmac.compare_digest(value, want):
            return True
    return False


async def pipe(reader, writer, half, sid=None):
    carry = b""
    try:
        while True:
            data = await reader.read(65536)
            if not data:
                break
            if sid is not None:
                carry = counted(sid, data, carry)
            writer.write(data)
            await writer.drain()
    except (ConnectionError, OSError, asyncio.IncompleteReadError):
        pass
    finally:
        try:
            # The client is done sending: the engine still answers. The engine is done: close.
            if half and writer.can_write_eof():
                writer.write_eof()
            else:
                writer.close()
        except (ConnectionError, OSError, RuntimeError):
            pass


def rewrite(head, length=None):
    # Vade's engine takes requests addressed to itself only: the Host line names it. A body that
    # came in chunks goes on with its length (Vade takes no chunked requests).
    drop = {b"host"} | ({b"transfer-encoding", b"content-length"} if length is not None else set())
    lines = head.split(b"\r\n")
    out = [lines[0]] + [l for l in lines[1:] if l and l.split(b":", 1)[0].strip().lower() not in drop]
    out.insert(1, b"Host: %s:%d" % (ENGINE.encode(), ENGINE_PORT))
    if length is not None:
        out.append(b"Content-Length: %d" % length)
    return b"\r\n".join(out) + b"\r\n\r\n"


def header(head, name):
    for line in head.split(b"\r\n")[1:]:
        k, _, v = line.partition(b":")
        if k.strip().lower() == name:
            return v.strip()
    return b""


async def chunks(reader):
    # A chunked body, whole (at most 64 MB).
    data = bytearray()
    while True:
        size = int((await reader.readuntil(b"\r\n")).split(b";")[0].strip() or b"0", 16)
        if size == 0:
            while await reader.readuntil(b"\r\n") != b"\r\n":
                pass
            return bytes(data)
        data += (await reader.readexactly(size + 2))[:-2]
        if len(data) > 64 << 20:
            raise ValueError("body too large")


def fold_system(body):
    # Claude Code puts "system" turns between the others; Vade's Anthropic route takes system text
    # only at the top. Each such turn goes into the next user turn (else the one before) as a
    # <system-reminder> text block, in its place in the conversation.
    try:
        d = json.loads(body)
    except ValueError:
        return body
    msgs = d.get("messages")
    if not isinstance(msgs, list) or not any(isinstance(m, dict) and m.get("role") == "system" for m in msgs):
        return body
    def text_of(c):
        if isinstance(c, str):
            return c
        return "\n".join(b.get("text", "") for b in c if isinstance(b, dict) and b.get("type") == "text") if isinstance(c, list) else ""
    def blocks(c):
        return [{"type": "text", "text": c}] if isinstance(c, str) else list(c or [])
    out, waiting = [], []
    for m in msgs:
        if isinstance(m, dict) and m.get("role") == "system":
            waiting.append({"type": "text", "text": "<system-reminder>\n" + text_of(m.get("content")) + "\n</system-reminder>"})
            continue
        if waiting and isinstance(m, dict) and m.get("role") == "user":
            m = dict(m, content=waiting + blocks(m.get("content")))
            waiting = []
        out.append(m)
    if waiting:
        for m in reversed(out):
            if m.get("role") == "user":
                m["content"] = blocks(m.get("content")) + waiting
                break
        else:
            out.append({"role": "user", "content": waiting})
    d["messages"] = out
    return json.dumps(d).encode()


def job_runs(kind):
    # One of Orbit's jobs on the head (`start`, `stop`) runs now: its process lives.
    try:
        with open(os.path.join(JOBS, kind + ".pid")) as f:
            os.kill(int(f.read().strip()), 0)
        return True
    except (OSError, ValueError):
        return False


def switching():
    # Orbit stops or starts the rack's model now, or stopped it in the last two minutes and has
    # started nothing since (a switch: the start follows the stop).
    if job_runs("start") or job_runs("stop"):
        return True
    try:
        stopped = os.path.getmtime(os.path.join(JOBS, "stop.log"))
    except OSError:
        return False
    try:
        started = os.path.getmtime(os.path.join(JOBS, "start.log"))
    except OSError:
        started = 0
    return time.time() - stopped < 120 and started < stopped


async def engine():
    # A connection to the engine. While a model is being switched, the request waits for the new
    # one (at most HOLD seconds); otherwise none, at once: no model runs.
    waited = 0
    while True:
        # A stop under way ends the model that still answers: the request waits for the next.
        if not job_runs("stop"):
            try:
                return await asyncio.wait_for(asyncio.open_connection(ENGINE, ENGINE_PORT), 5)
            except (OSError, asyncio.TimeoutError):
                pass
        SERVED["at"] = 0
        if waited >= HOLD or not switching():
            return None
        await asyncio.sleep(2)
        waited += 2


SERVED = {"at": 0, "ids": []}


async def served():
    # The models the engine serves now, by their names (asked again after two seconds, and after
    # the engine was away).
    if time.monotonic() - SERVED["at"] < 2:
        return SERVED["ids"]
    ids = []
    try:
        r, w = await asyncio.wait_for(asyncio.open_connection(ENGINE, ENGINE_PORT), 3)
        # HTTP/1.1 (Vade's engine takes no other), and the answer ends with the connection.
        w.write(b"GET /v1/models HTTP/1.1\r\nHost: %s:%d\r\nConnection: close\r\n\r\n" % (ENGINE.encode(), ENGINE_PORT))
        await w.drain()
        top = await asyncio.wait_for(r.readuntil(b"\r\n\r\n"), 3)
        body = await asyncio.wait_for(chunks(r) if b"chunked" in header(top, b"transfer-encoding").lower() else r.read(1 << 20), 3)
        w.close()
        data = json.loads(body).get("data") if top.split(b" ")[1:2] == [b"200"] else []
        data = data if isinstance(data, list) else []
        ids = [m["id"] for m in data if isinstance(m, dict) and isinstance(m.get("id"), str)]
    except (OSError, asyncio.TimeoutError, asyncio.IncompleteReadError, asyncio.LimitOverrunError, ValueError, AttributeError):
        pass
    SERVED.update(at=time.monotonic(), ids=ids)
    return ids


def named(body, ids):
    # A request for a model the engine does not serve goes to the one it serves (the first it
    # lists); one for a model it serves, or that names none, goes on unchanged.
    if not ids:
        return body
    try:
        d = json.loads(body)
    except ValueError:
        return body
    if not isinstance(d, dict) or not isinstance(d.get("model"), str) or d["model"] in ids:
        return body
    d["model"] = ids[0]
    return json.dumps(d).encode()


async def forward(head, reader, writer):
    # The request to the engine: its head, then its body by its length. Requests with a body are
    # read whole (up to 64 MB), so the model they name can be the one that runs (see named), and the
    # system turns of Anthropic-style ones folded (see fold_system).
    line = head.split(b"\r\n", 1)[0].split(b" ")
    path = line[1].split(b"?")[0].rstrip(b"/") if len(line) > 1 else b""
    posted = line[0] == b"POST" and path.startswith(b"/v1/")
    messages = posted and path == b"/v1/messages"
    chunked = b"chunked" in header(head, b"transfer-encoding").lower()
    length = int(header(head, b"content-length") or b"0")
    if chunked or posted and length <= 64 << 20:
        data = await chunks(reader) if chunked else await reader.readexactly(length)
        if messages:
            data = fold_system(data)
        if posted:
            data = named(data, await served())
        writer.write(rewrite(head, len(data)) + data)
        await writer.drain()
        return
    writer.write(rewrite(head))
    left = length
    while left > 0:
        data = await reader.read(min(left, 65536))
        if not data:
            raise ConnectionError("body cut short")
        writer.write(data)
        left -= len(data)
        await writer.drain()
    await writer.drain()


async def requests(head, reader, up_writer, writer, local=False, sid=None):
    # Every request on the connection is checked and addressed to the engine, one after another.
    # A new one on it means the answer before has ended.
    try:
        while True:
            try:
                want = key()
            except OSError:
                want = b""
            if not allowed(head, want, local):
                up_writer.close()
                writer.close()
                return
            await forward(head, reader, up_writer)
            head = await reader.readuntil(b"\r\n\r\n")
            if sid is not None:
                finish(sid)
                LIVE[sid] = fresh(head)
    except (asyncio.IncompleteReadError, asyncio.LimitOverrunError, ConnectionError, OSError, ValueError):
        pass
    try:
        if up_writer.can_write_eof():
            up_writer.write_eof()
    except (ConnectionError, OSError, RuntimeError):
        pass


async def serve(reader, writer, local=False):
    try:
        head = await asyncio.wait_for(reader.readuntil(b"\r\n\r\n"), 30)
    except Exception:
        writer.close()
        return
    # Orbit's live count, for programs on the head.
    if local and head.split(b" ")[1:2] == [b"/orbit/live"]:
        body = live_report()
        writer.write(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: %d\r\nConnection: close\r\n\r\n" % len(body) + body)
        await writer.drain()
        writer.close()
        return
    try:
        want = key()
    except OSError:
        want = b""
    if not allowed(head, want, local):
        writer.write(answer(401, b"Unauthorized", "Orbit: this needs the rack's key (Authorization: Bearer KEY)."))
        await writer.drain()
        writer.close()
        return
    up = await engine()
    if up is None:
        said = "Orbit: the rack's model is still being started; try again shortly." if switching() else "Orbit: no model is running on the rack right now."
        writer.write(answer(503, b"Service Unavailable", said))
        await writer.drain()
        writer.close()
        return
    up_reader, up_writer = up
    sid = next(IDS)
    LIVE[sid] = fresh(head)
    out = asyncio.ensure_future(requests(head, reader, up_writer, writer, local, sid))
    try:
        await pipe(up_reader, writer, False, sid)
    finally:
        # Only answers count as done (a question about the models has no tokens).
        finish(sid)
        LIVE.pop(sid, None)
    out.cancel()
    try:
        up_writer.close()
    except (ConnectionError, OSError):
        pass


async def main():
    servers = [await asyncio.start_server(lambda r, w: serve(r, w, True), "127.0.0.1", PORT, limit=1 << 16)]
    if LISTEN not in ("-", "127.0.0.1"):
        servers.append(await asyncio.start_server(serve, LISTEN, PORT, limit=1 << 16))
    print(f"Orbit's door on 127.0.0.1:{PORT}" + ("" if LISTEN in ("-", "127.0.0.1") else f" and {LISTEN}:{PORT} (with the key)") + f" -> {ENGINE}:{ENGINE_PORT}", flush=True)
    await asyncio.gather(*(s.serve_forever() for s in servers))


asyncio.run(main())
