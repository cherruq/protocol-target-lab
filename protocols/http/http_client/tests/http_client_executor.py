#!/usr/bin/env python3
"""Exercise the standalone HTTP Client execution entry point on loopback."""

import argparse
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
from pathlib import Path
import select
import ssl
import subprocess
from threading import Thread


def check_executor(command: list[str], host: str, tls: bool) -> None:
    paths: list[str] = []
    credential = "lab-regression-credential-58ae"

    class Target(BaseHTTPRequestHandler):
        def do_GET(self) -> None:
            paths.append(self.path)
            self.send_response(302)
            self.send_header("Location", "/must-not-follow")
            self.send_header("X-Echo", self.headers.get("Authorization", ""))
            self.end_headers()
            self.wfile.write(b"redirect body " + self.headers["Authorization"].encode())

        def log_message(self, format: str, *args: object) -> None:
            pass

    with HTTPServer((host, 0), Target) as server:
        if tls:
            context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
            context.load_cert_chain("protocols/http/common/tls/lab.crt", "protocols/http/common/tls/lab.key")
            server.socket = context.wrap_socket(server.socket, server_side=True)
        target = Thread(target=server.serve_forever, daemon=True)
        target.start()
        scheme = "https" if tls else "http"
        form = {
            "method": "GET",
            "url": f"{scheme}://{host}:{server.server_port}/original?x=a%20b",
            "headers": [{"name": "Authorization", "value": credential}],
            "body": "",
            "timeout_ms": 2000,
            "count": 2,
            "interval_ms": 0,
        }
        try:
            with subprocess.Popen(
                command,
                stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
            ) as worker:
                assert worker.stdin is not None and worker.stdout is not None
                try:
                    worker.stdin.write(json.dumps(form) + "\nsend\n")
                    worker.stdin.flush()
                    assert select.select([worker.stdout], [], [], 5)[0], "worker did not report"
                    assert worker.stdout.readline() == "ready\n", "worker did not start"
                    line = worker.stdout.readline()
                    assert line, f"worker exited without a result: {worker.poll()}"
                    assert credential not in line, "worker response leaked a request credential"
                    result = json.loads(line)
                    valid_name = not tls or host == "127.0.0.1"
                    if valid_name:
                        assert result["status_code"] == 302 and result["body"].startswith("redirect body "), result
                    else:
                        assert result["status_code"] is None and result["error"]["kind"] == "tls", result
                    worker.stdin.close()
                    assert worker.wait(timeout=5) == 0
                    assert paths == (["/original?x=a%20b"] if valid_name else []), paths
                finally:
                    if worker.poll() is None:
                        worker.kill()
                        worker.wait(timeout=5)
        finally:
            server.shutdown()
            target.join(timeout=5)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--image", help="Run the worker in this local container image")
    args = parser.parse_args()
    command = (
        ["docker", "run", "--rm", "--network=host", "-i", args.image]
        if args.image else
        [str(Path("target/debug/plab-http-client-worker").resolve(strict=True))]
    )
    check_executor(command, "127.0.0.1", tls=False)
    check_executor(command, "127.0.0.1", tls=True)
    check_executor(command, "127.0.0.2", tls=True)


if __name__ == "__main__":
    main()
