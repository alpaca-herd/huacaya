#!/usr/bin/env python3
"""Serve each client from a separate, fresh loopback HTTP/1.1 listener."""
import argparse
import asyncio
import contextlib
import json
import os
import platform
import statistics
from pathlib import Path

TARGET = Path(os.environ.get("CARGO_TARGET_DIR", Path(__file__).resolve().parents[1] / "target"))
FRAME = b"data: " + b"x" * 248 + b"\n\n"
HEAD = b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n"


def completion(raw):
    request = json.loads(raw)
    results = {m["tool_call_id"]: m["content"] for m in request["messages"] if m["role"] == "tool"}
    if results:
        assert results == {"c-add": "13", "c-multiply": "42"}, results
        message = {"role": "assistant", "content": "13,42"}
        reason = "stop"
    else:
        names = [tool["function"]["name"] for tool in request["tools"]]
        assert sorted(names) == ["add", "multiply"]
        calls = [
            {"id": "c-" + name, "type": "function",
             "function": {"name": name, "arguments": '{"a":6,"b":7}'}}
            for name in names
        ]
        message = {"role": "assistant", "content": None, "tool_calls": calls}
        reason = "tool_calls"
    return {"id": "local", "object": "chat.completion", "created": 1, "model": "gpt-4o-mini",
            "choices": [{"index": 0, "message": message, "finish_reason": reason}]}


def reply(writer, value):
    data = json.dumps(value).encode()
    writer.write(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: "
                 + str(len(data)).encode() + b"\r\n\r\n" + data)


class Peer:
    def __init__(self):
        self.active = self.total = self.requests = 0
        self.errors = []

    async def handle(self, reader, writer):
        try:
            while True:
                head = await reader.readuntil(b"\r\n\r\n")
                method, path, version = head.split(b"\r\n", 1)[0].split()
                assert (method, version) == (b"POST", b"HTTP/1.1")
                headers = dict(line.split(b":", 1) for line in head.lower().split(b"\r\n")[1:] if line)
                body = await reader.readexactly(int(headers[b"content-length"]))
                self.requests += 1
                if path == b"/chat/completions":
                    reply(writer, completion(body))
                else:
                    assert body == b"x" * 512
                    if path == b"/stream":
                        writer.write(HEAD)
                        for index in range(8):
                            if index:
                                await asyncio.sleep(0.001)
                            writer.write(b"100\r\n" + FRAME + b"\r\n")
                            await writer.drain()
                        writer.write(b"0\r\n\r\n")
                    elif path == b"/cancel":
                        self.active += 1
                        self.total += 1
                        try:
                            writer.write(HEAD + b"4\r\nopen\r\n")
                            await writer.drain()
                            assert not await reader.read(1)
                        finally:
                            self.active -= 1
                        return
                    elif path == b"/check":
                        reply(writer, {"opened": self.total, "still_open": self.active})
                    else:
                        raise ValueError(path)
                await writer.drain()
        except (asyncio.IncompleteReadError, ConnectionError):
            pass
        except Exception as exc:
            self.errors.append(repr(exc))
        finally:
            writer.close()
            with contextlib.suppress(ConnectionError):
                await writer.wait_closed()


async def one(binary, mode, n, concurrency):
    peer = Peer()
    async with await asyncio.start_server(peer.handle, "127.0.0.1", 0) as server:
        port = server.sockets[0].getsockname()[1]
        process = await asyncio.create_subprocess_exec(
            TARGET / "release" / binary, str(port), mode, str(n), str(concurrency),
            stdout=asyncio.subprocess.PIPE, stderr=asyncio.subprocess.PIPE)
        try:
            stdout, stderr = await asyncio.wait_for(process.communicate(), timeout=60)
        finally:
            if process.returncode is None:
                process.kill()
                await process.wait()
        if process.returncode or peer.errors:
            raise RuntimeError((binary, mode, peer.errors, stderr.decode()))
        stats = json.loads(stdout)
        if mode == "cancel":
            assert stats["opened"] == concurrency
            expected = concurrency + 1
        else:
            expected = (n + 2 * concurrency) * (2 if mode == "tools" else 1)
        assert peer.requests == expected, (peer.requests, expected)
        return dict(backend=binary, runtime=stderr.decode().strip(), mode=mode,
                    http_requests=peer.requests, **stats)


def report(rows):
    for name in dict.fromkeys((row["backend"], row["mode"]) for row in rows):
        group = [r for r in rows if (r["backend"], r["mode"]) == name]
        metrics = {k: statistics.median(r[k] for r in group)
                   for k, v in group[0].items() if isinstance(v, int) and k != "round"}
        if "wall_us" in metrics:
            metrics["cpu_pct"] = round(statistics.median(
                100 * r["cpu_us"] / r["wall_us"] for r in group), 2)
        else:
            metrics["max_still_open"] = max(r["still_open"] for r in group)
        print(*name, metrics, flush=True)


async def main(args):
    rows = []
    for iteration in range(args.rounds):
        for mode in ["stream", "tools", "cancel"]:
            pairs = [("compio", mode), ("reqwest", mode)]
            if mode == "stream":
                pairs.extend([("compio", "direct"), ("compio", "timed")])
            start = iteration % len(pairs)
            for binary, scenario in pairs[start:] + pairs[:start]:
                stats = await one(binary, scenario, args.count, args.concurrency)
                rows.append(dict(round=iteration + 1, **stats))
        print(f"round {iteration + 1}/{args.rounds} complete", flush=True)
    report(rows)
    if args.output:
        results = dict(kernel=platform.release(), python=platform.python_version(),
                       count=args.count, concurrency=args.concurrency, rounds=args.rounds, rows=rows)
        args.output.write_text(json.dumps(results, indent=2) + "\n", encoding="utf-8")
    assert not any(row.get("still_open") for row in rows), "streams still connected after 250ms"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    if not __debug__:
        parser.error("run without Python's -O flag to keep assertions enabled")
    parser.add_argument("--count", type=int, default=800)
    parser.add_argument("--concurrency", type=int, default=16)
    parser.add_argument("--rounds", type=int, default=8)
    parser.add_argument("--output", type=Path)
    options = parser.parse_args()
    if min(options.count, options.rounds, options.concurrency) < 1 or options.concurrency > 64:
        parser.error("positive values required, maximum concurrency is 64")
    asyncio.run(main(options))
