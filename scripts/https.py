#!/usr/bin/env python3
"""Check Rustls trust, hostname validation and streamed Rig decoding on loopback."""
import json
import os
import queue
import ssl
import subprocess
import sys
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path


class LocalTLS(HTTPServer):
    """Distinguish TLS alerts from unrelated request or connection errors."""
    def __init__(self, endpoint):
        super().__init__(("127.0.0.1", 0), endpoint)
        self.rejected = queue.Queue()

    def get_request(self):
        try:
            return super().get_request()
        except ssl.SSLError as error:
            self.rejected.put(error.reason)
            raise


class Endpoint(BaseHTTPRequestHandler):
    def do_POST(self):
        assert self.path == "/v1/chat/completions"
        assert self.headers["Authorization"] == "Bearer fixture"
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        assert body["model"] == "gpt-4o-mini" and body["stream"] is True
        chunk = {"id": "local", "object": "chat.completion.chunk", "model": body["model"],
                 "choices": [{"index": 0, "delta": {"content": "TLS ok"}, "finish_reason": "stop"}]}
        data = f"data: {json.dumps(chunk)}\n\ndata: [DONE]\n\n".encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *_):
        pass


def local_certificate(folder):
    root = Path(folder)
    ca, ca_key = root / "ca.pem", root / "ca.key"
    cert, key, csr = root / "server.pem", root / "server.key", root / "server.csr"
    extensions = root / "server.cnf"
    extensions.write_text("subjectAltName=IP:127.0.0.1\nbasicConstraints=critical,CA:FALSE\n"
                          "extendedKeyUsage=serverAuth\n", encoding="ascii")

    def openssl(*args):
        subprocess.run(["openssl", *args], capture_output=True, check=True, timeout=15)

    gen = ["-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes"]
    openssl("req", "-x509", *gen, "-days", "1", "-subj", "/CN=huacaya test CA",
            "-addext", "basicConstraints=critical,CA:TRUE", "-keyout", ca_key, "-out", ca)
    openssl("req", "-new", *gen, "-subj", "/CN=127.0.0.1", "-keyout", key, "-out", csr)
    openssl("x509", "-req", "-in", csr, "-days", "1", "-extfile", extensions,
            "-CA", ca, "-CAkey", ca_key, "-CAcreateserial", "-out", cert)
    return cert, key, ca


def check(binary):
    with tempfile.TemporaryDirectory() as folder:
        cert, key, ca = local_certificate(folder)
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.load_cert_chain(cert, key)
        context.set_alpn_protocols(["http/1.1"])
        with LocalTLS(Endpoint) as server:
            server.socket = context.wrap_socket(server.socket, server_side=True)
            thread = threading.Thread(target=server.serve_forever, daemon=True)
            thread.start()
            # Give the subprocess no inherited provider keys, proxies, or custom trust roots.
            env = {"OPENAI_API_KEY": "fixture", "OPENAI_MODEL": "gpt-4o-mini",
                   "OPENAI_BASE_URL": f"https://127.0.0.1:{server.server_port}/v1",
                   "PATH": os.environ["PATH"], "NO_PROXY": "*"}
            try:
                def fetch():
                    return subprocess.run([binary, "local TLS"], env=env, timeout=10,
                                          text=True, capture_output=True)

                untrusted = fetch()
                assert untrusted.returncode != 0 and not untrusted.stdout, untrusted
                assert server.rejected.get(timeout=2)
                env["SSL_CERT_FILE"] = str(ca)
                trusted = fetch()
                assert trusted.returncode == 0 and trusted.stdout.strip() == "TLS ok", trusted
                env["OPENAI_BASE_URL"] = f"https://localhost:{server.server_port}/v1"
                wrong_name = fetch()
                assert wrong_name.returncode != 0 and not wrong_name.stdout, wrong_name
                assert server.rejected.get(timeout=2)
                print("HTTPS passed (untrusted rejected, trusted streamed, wrong name rejected)")
            finally:
                server.shutdown()
                thread.join()


if __name__ == "__main__":
    if not __debug__:
        sys.exit("run without Python's -O flag to keep assertions enabled")
    check(sys.argv[1])
