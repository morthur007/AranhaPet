#!/usr/bin/env python3
"""Serve the existing 3D viewer with live poses from the procedural Rust motor."""
import argparse
import json
import subprocess
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

from build import render_viewer

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
MOTOR = ["cargo", "run", "--quiet", "--release", "--locked", "-p", "spider-bridge",
         "--example", "procedural_lab"]


def request_pose(motor, command):
    motor.stdin.write(command + "\n")
    motor.stdin.flush()
    reply = motor.stdout.readline()
    if not reply:
        raise RuntimeError("O processo Rust encerrou.")
    if reply.startswith("ERROR "):
        raise ValueError(reply[6:].strip())
    return reply


def build_lab(initial):
    page = render_viewer([json.loads(initial)])
    controls = (HERE / "procedural.html").read_text(encoding="utf-8")
    footer = ('<kbd>WASD</kbd> ou setas para transladar no plano · <kbd>Q</kbd>/<kbd>E</kbd> para girar '
              '· <kbd>Espaço</kbd> para frear. Arraste para orbitar e use a roda para zoom. '
              'Pés verdes em apoio e âmbar em balanço. <span id="error" role="alert"></span>')
    before, rest = page.split("<footer>", 1)
    _, after = rest.split("</footer>", 1)
    page = before + "<footer>" + footer + "</footer>" + after
    return (page.replace("Spatial Replay", "Laboratório de locomoção")
            .replace("replay 3D", "locomoção procedural")
            .replace('<canvas id="view">', '<canvas id="view" tabindex="0" aria-label="Visualização da aranha">', 1)
            .replace("</header>", controls + "</header>", 1)
            .replace("</html>", '<script src="/procedural.js"></script></html>', 1))


def serve(motor, port):
    seed = request_pose(motor, "reset phidippus_regius")
    page = build_lab(seed)
    script = (HERE / "procedural.js").read_text(encoding="utf-8")

    class Handler(BaseHTTPRequestHandler):
        def log_request(self, code="-", size="-"):
            if self.path != "/pose" or code != 200:
                super().log_request(code, size)

        def reply(self, status, content_type, value):
            payload = value.encode("utf-8")
            self.send_response(status)
            self.send_header("Content-Type", f"{content_type}; charset=utf-8")
            self.send_header("Content-Length", str(len(payload)))
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.wfile.write(payload)

        def local_host(self):
            return self.headers.get("Host") in {f"127.0.0.1:{port}", f"localhost:{port}"}

        def do_GET(self):
            if not self.local_host():
                self.send_error(403)
            elif self.path == "/":
                self.reply(200, "text/html", page)
            elif self.path == "/procedural.js":
                self.reply(200, "text/javascript", script)
            elif self.path == "/favicon.ico":
                self.reply(204, "text/plain", "")
            else:
                self.send_error(404)

        def do_POST(self):
            host = self.headers.get("Host")
            if not self.local_host() or self.headers.get("Origin") not in {None, f"http://{host}"}:
                self.send_error(403)
                return
            if self.path != "/pose":
                self.send_error(404)
                return
            try:
                size = int(self.headers.get("Content-Length", "0"))
                if not 1 <= size <= 256:
                    raise ValueError("Tamanho de comando inválido.")
                body = self.rfile.read(size).decode("ascii")
                if len(body.splitlines()) != 1 or not body.strip():
                    raise ValueError("Envie um único comando.")
                reply = request_pose(motor, body.strip())
            except ValueError as error:
                self.reply(400, "text/plain", str(error))
            except (OSError, RuntimeError) as error:
                self.reply(503, "text/plain", str(error))
            else:
                self.reply(200, "application/json", reply)

    with HTTPServer(("127.0.0.1", port), Handler) as server:
        print(f"Laboratório em http://127.0.0.1:{port}", flush=True)
        server.serve_forever()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=8765)
    args = parser.parse_args()
    with subprocess.Popen(MOTOR, cwd=ROOT, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          text=True, encoding="utf-8") as motor:
        try:
            serve(motor, args.port)
        except KeyboardInterrupt:
            pass
        finally:
            motor.stdin.close()
            motor.terminate()


if __name__ == "__main__":
    main()
