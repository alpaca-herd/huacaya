#!/usr/bin/env python3
"""Test HTTPS reuse and early SSE completion with local replies or offline GPT-2."""
import argparse
import asyncio
import json
import os
import tempfile
from pathlib import Path

os.environ.update(HF_HUB_OFFLINE="1", HF_HUB_DISABLE_TELEMETRY="1", TOKENIZERS_PARALLELISM="false")

from hypercorn.asyncio import serve
from hypercorn.config import Config

from https import local_certificate

PROMPT = "The capital of France is"
TOKENS = 8
DONE = b"data: [DONE]\n\n"


class Endpoint:
    def __init__(self, path, early_done):
        self.requests = []
        self.peers = []
        self.early_done = early_done
        self.disconnects = asyncio.Queue()
        self.synthetic = path is None
        if self.synthetic:
            self.text = "abcdefgh"
            self.expected = None
            return
        import torch
        from transformers import AutoTokenizer, GPT2LMHeadModel
        torch.set_num_threads(2)
        self.torch = torch
        self.tokenizer = AutoTokenizer.from_pretrained(path, local_files_only=True)
        self.model = GPT2LMHeadModel.from_pretrained(
            path, local_files_only=True, use_safetensors=True
        ).eval()
        inputs = self.tokenizer(PROMPT, return_tensors="pt")
        with torch.inference_mode():
            reference = self.model.generate(
                **inputs, do_sample=False, max_new_tokens=TOKENS,
                pad_token_id=self.tokenizer.eos_token_id,
            )
        self.expected = reference[0, inputs.input_ids.size(1):].tolist()
        self.text = self.tokenizer.decode(self.expected)

    def predict(self, prompt):
        if self.synthetic:
            yield from self.text
            return
        torch = self.torch
        # Generate afresh for every request, emitting a delta at each forward pass.
        ids = self.tokenizer(prompt, return_tensors="pt").input_ids
        for expected in self.expected:
            with torch.inference_mode():
                token = self.model(ids, use_cache=False).logits[0, -1].argmax().item()
                assert token == expected, (token, expected)
                ids = torch.cat((ids, torch.tensor([[token]])), dim=1)
            yield self.tokenizer.decode([token])

    async def __call__(self, scope, receive, send):
        if scope["type"] == "lifespan":
            while True:
                event = await receive()
                await send({"type": event["type"] + ".complete"})
                if event["type"] == "lifespan.shutdown":
                    return
        assert scope["scheme"] == "https" and scope["path"] == "/v1/chat/completions"
        assert dict(scope["headers"])[b"authorization"] == b"Bearer offline-fixture"
        raw = bytearray()
        while True:
            event = await receive()
            if event["type"] == "http.disconnect":
                return
            raw.extend(event["body"])
            if not event.get("more_body"):
                break
        body = json.loads(raw)
        assert body["model"] == "local-gpt2"
        prompt = body["messages"][-1]["content"]
        if isinstance(prompt, list):
            prompt = "".join(part["text"] for part in prompt)
        assert prompt == PROMPT
        streaming = bool(body.get("stream"))
        self.requests.append((scope["http_version"], streaming))
        self.peers.append(scope["client"])
        if self.synthetic:
            await asyncio.sleep(0.004)

        def encode(choice):
            return json.dumps({"id": "local-inference", "created": 1, "model": body["model"],
                               "object": "chat.completion.chunk" if streaming else "chat.completion",
                               "choices": [{"index": 0, **choice}]}).encode()

        def frame(index, text):
            data = encode({"delta": {"content": text},
                           "finish_reason": "stop" if index + 1 == TOKENS else None})
            return b"data: " + data + b"\n\n"

        mime = b"text/event-stream" if streaming else b"application/json"
        headers = [(b"content-type", mime)]
        if streaming and scope["http_version"] == "1.1" and not self.early_done:
            # Rig stops at [DONE]. For the reuse test, the HTTP message must
            # end on the same byte, not on a later chunk terminator.
            expected = self.text if self.synthetic else [self.tokenizer.decode([t]) for t in self.expected]
            length = sum(len(frame(i, t)) for i, t in enumerate(expected)) + len(DONE)
            headers.append((b"content-length", str(length).encode()))
        await send({"type": "http.response.start", "status": 200, "headers": headers})
        tokens = self.predict(prompt)
        if streaming:
            for index, text in enumerate(tokens):
                await send({"type": "http.response.body", "more_body": True,
                            "body": frame(index, text)})
                await asyncio.sleep(0)
            if self.early_done:
                # Keep the chunked HTTP response open after the SSE sentinel.
                # The client must discard the incomplete HTTP/1.1 connection.
                await send({"type": "http.response.body", "more_body": True, "body": DONE})
                event = await asyncio.wait_for(receive(), timeout=5)
                assert event["type"] == "http.disconnect", event
                self.disconnects.put_nowait(scope["client"])
                return
            final = DONE
        else:
            final = encode({"message": {"role": "assistant", "content": "".join(tokens)},
                            "finish_reason": "stop"})
        await send({"type": "http.response.body", "body": final})


class Loopback(Config):
    def create_sockets(self):
        sockets = super().create_sockets()
        self.port = sockets.secure_sockets[0].getsockname()[1]
        return sockets


async def exercise(app, cert, key, ca, alpn, clients, rounds):
    cfg = Loopback()
    cfg.bind = ["127.0.0.1:0"]
    cfg.certfile, cfg.keyfile = str(cert), str(key)
    cfg.alpn_protocols = [alpn]
    cfg.loglevel = "warning"
    ready, stop = asyncio.Event(), asyncio.Event()

    async def shutdown():
        ready.set()
        await stop.wait()

    server = asyncio.create_task(serve(app, cfg, shutdown_trigger=shutdown, mode="asgi"))
    try:
        await asyncio.wait_for(ready.wait(), timeout=10)
        for index, client in enumerate(clients * rounds):
            app.requests.clear()
            app.peers.clear()
            process = await asyncio.create_subprocess_exec(
                client.resolve(), str(cfg.port), PROMPT, stdout=asyncio.subprocess.PIPE,
                env={"PATH": os.environ["PATH"], "SSL_CERT_FILE": str(ca), "NO_PROXY": "*"},
            )
            try:
                stdout, _ = await asyncio.wait_for(process.communicate(), timeout=15 if app.synthetic else 90)
            except TimeoutError as exc:
                raise TimeoutError(f"{client.name} {alpn} round {index // len(clients)+1}, "
                                   f"received {len(app.requests)} full requests") from exc
            finally:
                if process.returncode is None:
                    process.kill()
                    await process.wait()
            assert process.returncode == 0, process.returncode
            rows = list(map(json.loads, stdout.splitlines()))
            assert [row["timed"] for row in rows] == [False, True]
            assert all(r["text"] == app.text and r["events"] == TOKENS for r in rows), rows
            protocol = "2" if alpn == "h2" else "1.1"
            assert app.requests == [(protocol, flag) for flag in (False, True, False) * 2], app.requests
            if app.early_done:
                closed = [await asyncio.wait_for(app.disconnects.get(), timeout=5) for _ in range(2)]
                assert set(closed) == {app.peers[1], app.peers[4]}, (closed, app.peers)
            for first in (0, 3):
                normal, stream, agent = app.peers[first:first+3]
                assert normal == stream, (client, alpn, index, first, app.peers)
                if app.early_done:
                    assert agent != stream, "reused a connection with an unfinished response"
                else:
                    assert agent == stream, (client, alpn, index, first, app.peers)
            if index >= len(clients) * (rounds - 1):
                mode = "fixture" if app.synthetic else "inference"
                print(json.dumps({"binary": client.name, "http": protocol, "rounds": rounds,
                                  "requests": 6 * rounds, "driver": rows[0]["driver"],
                                  "mode": "early-done" if app.early_done else mode,
                                  "tokens": app.expected}), flush=True)
    finally:
        stop.set()
        await server


async def main(args):
    app = Endpoint(args.snapshot.resolve(strict=True) if args.snapshot else None, args.early_done)
    with tempfile.TemporaryDirectory() as directory:
        cert, key, ca = local_certificate(directory)
        for alpn in ([args.alpn] if args.alpn else ["http/1.1", "h2"]):
            await exercise(app, cert, key, ca, alpn, args.clients, args.reuse or 1)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--snapshot", type=Path, help="path to a local GPT-2 safetensors snapshot")
    mode.add_argument("--reuse", type=int, help="rounds of synthetic connection reuse checks")
    parser.add_argument("--early-done", action="store_true",
                        help="with --reuse, keep HTTP/1.1 open after the SSE [DONE] event")
    parser.add_argument("--alpn", choices=["http/1.1", "h2"], help="default: check both protocols")
    parser.add_argument("clients", nargs="+", type=Path)
    if not __debug__:
        parser.error("run without Python's -O flag to keep assertions enabled")
    args = parser.parse_args()
    if args.reuse is not None and args.reuse < 1:
        parser.error("--reuse must be positive")
    if args.early_done:
        if args.reuse is None or args.alpn == "h2":
            parser.error("--early-done requires --reuse and HTTP/1.1")
        args.alpn = "http/1.1"
    asyncio.run(main(args))
