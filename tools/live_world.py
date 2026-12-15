#!/usr/bin/env python3
"""Local, single-authority real-time AranhaPet host (no third-party packages)."""
import argparse
import json
import math
import os
import select
from pathlib import Path
import secrets
import subprocess
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import webbrowser

ROOT = Path(__file__).resolve().parents[1]
TEMPLATE = Path(__file__).with_name("live_world.html")
RATES = (0.25, 0.5, 1.0, 2.0, 4.0)

class CommandError(ValueError):
    """A rejected user command, not a simulation fault."""

class Runtime:
    def __init__(self, binary, output, extra, paused, autosave):
        self.output = output
        self.lock = threading.RLock()
        self.stop = threading.Event()
        self.running = not paused
        self.speed = 1.0
        self.actual = 0.0
        self.error = None
        self.saved_tick = None
        self.autosave = autosave
        self.log = (output / "live-stderr.log").open("a", encoding="utf-8")
        self.child = subprocess.Popen(
            [str(binary), str(output), "1", "--live", *extra], cwd=ROOT,
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=self.log,
            text=True, encoding="utf-8", bufsize=1, start_new_session=True,
        )
        self.pending = bytearray()
        os.set_blocking(self.child.stdout.fileno(), False)
        try:
            self.frame = self._read()
        except Exception:
            self.child.kill()
            self.child.wait()
            self.log.close()
            raise
        self.thread = threading.Thread(target=self._clock, name="physics-clock", daemon=True)
        self.thread.start()

    def _read(self):
        deadline = time.monotonic() + 120.0
        while b"\n" not in self.pending:
            remaining = deadline - time.monotonic()
            if remaining <= 0 or not select.select([self.child.stdout], [], [], remaining)[0]:
                self.child.kill()
                raise RuntimeError("tempo limite de resposta do motor Rust; checkpoint anterior preservado")
            chunk = os.read(self.child.stdout.fileno(), 65536)
            if not chunk:
                raise RuntimeError("motor Rust encerrou; consulte live-stderr.log")
            self.pending.extend(chunk)
            if len(self.pending) > 2 * 1024 * 1024:
                self.child.kill()
                raise RuntimeError("resposta do motor excedeu limite")
        raw, _, rest = self.pending.partition(b"\n")
        self.pending = rest
        line = raw.decode("utf-8")
        if line.startswith("ERR "):
            raise CommandError(line[4:].strip())
        frame = json.loads(line)
        if not isinstance(frame, dict) or "tick" not in frame or "animals" not in frame:
            raise RuntimeError("resposta inválida do motor")
        return frame

    def _command(self, command):
        if self.child.poll() is not None:
            raise RuntimeError("motor Rust não está ativo")
        self.child.stdin.write(command + "\n")
        self.child.stdin.flush()
        frame = self._read()
        self.frame = frame
        return frame

    def _save(self):
        self._command("save")
        self.saved_tick = self.frame["tick"]

    def _clock(self):
        last = sample = time.monotonic()
        sample_tick = self.frame["tick"]
        last_save = last
        debt = 0.0
        while not self.stop.wait(1 / 120):
            with self.lock:
                now = time.monotonic()
                elapsed = max(0.0, now - last)
                last = now
                try:
                    if self.running and self.error is None:
                        # Bound wall-clock backlog, never skip a physical tick.
                        # If the CPU cannot keep up, simulation time runs slower.
                        debt = min(240.0, debt + elapsed * 240 * self.speed)
                        n = min(16, int(debt))
                        if n:
                            self._command(f"step {n}")
                            debt -= n
                    else:
                        debt = 0.0
                    if now - sample >= 0.5:
                        self.actual = max(0.0, (self.frame["tick"] - sample_tick) / (240 * (now - sample)))
                        sample = now
                        sample_tick = self.frame["tick"]
                    if self.error is None and now - last_save >= self.autosave:
                        self._save()
                        last_save = now
                except Exception as exc:
                    self.running = False
                    self.error = str(exc)

    def state(self):
        with self.lock:
            return {
                "frame": self.frame, "running": self.running, "speed": self.speed,
                "actual": self.actual, "error": self.error, "savedTick": self.saved_tick,
            }

    def control(self, payload):
        if not isinstance(payload, dict):
            raise CommandError("comando inválido")
        with self.lock:
            if self.stop.is_set():
                raise CommandError("host encerrando")
            action = payload.get("action")
            if action == "pause":
                self.running = False
            elif action == "resume":
                if self.error:
                    raise CommandError("motor com falha; restaure ou reinicie")
                self.running = True
            elif action == "speed":
                rate = payload.get("value")
                if isinstance(rate, bool) or rate not in RATES:
                    raise CommandError("velocidade inválida")
                self.speed = float(rate)
            elif action == "step":
                if self.running or self.error:
                    raise CommandError("pause antes de avançar manualmente")
                self._command("step 4")
            elif action == "save":
                if self.error:
                    raise CommandError("estado em falha; checkpoint anterior preservado")
                self._save()
            elif action == "load":
                self.running = False
                self._command("load")
                self.error = None
                self.saved_tick = self.frame["tick"]
                self.actual = 0.0
            elif action == "spawn":
                if self.error:
                    raise CommandError("estado em falha")
                kind = payload.get("kind")
                if kind not in ("ant", "fly", "cricket", "caterpillar"):
                    raise CommandError("tipo de inseto inválido")
                values = [payload.get(k) for k in ("x", "y", "heading")]
                if not all(isinstance(v, (int, float)) and not isinstance(v, bool)
                           and math.isfinite(v) for v in values):
                    raise CommandError("coordenadas inválidas")
                x, y, heading = values
                self._command(f"spawn {kind} {x:.9g} {y:.9g} {heading:.9g}")
            else:
                raise CommandError("comando desconhecido")
            return self.state()

    def close(self):
        self.stop.set()
        self.thread.join()
        with self.lock:
            try:
                if self.child.poll() is None and self.error is None:
                    self._command("quit")
                elif self.child.poll() is None:
                    # Do not overwrite a previous valid checkpoint on a fault.
                    self.child.terminate()
            except Exception as exc:
                print("Falha no fechamento:", exc, flush=True)
                if self.child.poll() is None:
                    self.child.terminate()
            finally:
                try:
                    self.child.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    self.child.kill()
                    self.child.wait()
                self.child.stdin.close()
                self.child.stdout.close()
                self.log.close()

def handler(runtime, token, html):
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_args):
            pass

        def reply(self, status, data, mime):
            self.send_response(status)
            self.send_header("Content-Type", mime)
            self.send_header("Content-Length", str(len(data)))
            self.send_header("Cache-Control", "no-store")
            self.send_header("X-Content-Type-Options", "nosniff")
            self.end_headers()
            try:
                self.wfile.write(data)
            except (BrokenPipeError, ConnectionResetError):
                pass

        def json_reply(self, status, obj):
            self.reply(status, json.dumps(obj, allow_nan=False, separators=(",", ":")).encode(),
                       "application/json; charset=utf-8")

        def valid_host(self):
            # Reject DNS rebinding. This service is for the local desktop only.
            return self.headers.get("Host") in {
                f"127.0.0.1:{self.server.server_port}", f"localhost:{self.server.server_port}"
            }

        def do_GET(self):
            if not self.valid_host():
                return self.json_reply(403, {"error": "host inválido"})
            if self.path == "/":
                self.reply(200, html, "text/html; charset=utf-8")
            elif self.path == "/state":
                self.json_reply(200, runtime.state())
            else:
                self.json_reply(404, {"error": "não encontrado"})

        def do_POST(self):
            if not self.valid_host() or self.headers.get("X-AranhaPet-Token") != token:
                return self.json_reply(403, {"error": "comando não autorizado"})
            if self.path != "/control":
                return self.json_reply(404, {"error": "não encontrado"})
            try:
                length = int(self.headers.get("Content-Length", "0"))
                if not 1 <= length <= 4096:
                    raise CommandError("tamanho inválido")
                payload = json.loads(self.rfile.read(length))
                result = runtime.control(payload)
                self.json_reply(200, result)
            except (ValueError, TypeError) as exc:
                self.json_reply(400, {"error": str(exc)})
            except Exception as exc:
                with runtime.lock:
                    runtime.running = False
                    runtime.error = str(exc)
                self.json_reply(500, {"error": str(exc)})
    return Handler

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=ROOT / "out/live-world")
    parser.add_argument("--binary", type=Path, default=ROOT / "target/release/examples/procedural_world")
    parser.add_argument("--port", type=int, default=8765)
    parser.add_argument("--seed", type=int)
    parser.add_argument("--phidippus", type=int)
    parser.add_argument("--trochosa", type=int)
    parser.add_argument("--maratus", type=int)
    parser.add_argument("--maratus-females", type=int)
    parser.add_argument("--misumena", type=int)
    parser.add_argument("--community", action="store_true")
    parser.add_argument("--prey-spacing", type=int)
    parser.add_argument("--no-prey", action="store_true")
    parser.add_argument("--no-water", action="store_true")
    parser.add_argument("--fresh", action="store_true", help="ignore an existing checkpoint; use a new output directory")
    parser.add_argument("--paused", action="store_true")
    parser.add_argument("--autosave", type=float, default=30.0)
    parser.add_argument("--open", action="store_true")
    args = parser.parse_args()
    if not 5 <= args.autosave <= 3600 or not 0 <= args.port <= 65535:
        parser.error("autosave 5–3600 s; port 0–65535")
    binary = args.binary.resolve()
    if not binary.is_file():
        parser.error("compile procedural_world --release primeiro")
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    checkpoint = output / "world.ron"
    checkpoint_existed = checkpoint.exists()
    configured = (args.seed is not None or args.phidippus is not None or
                  args.trochosa is not None or args.maratus is not None or args.maratus_females is not None or args.misumena is not None or args.community or args.prey_spacing is not None or
                  args.no_prey or args.no_water)
    if checkpoint.exists() and args.fresh:
        parser.error("para começar outro mundo, use um novo --output; checkpoint preservado")
    extra = []
    if checkpoint.exists():
        if configured:
            parser.error("checkpoint existente usa configuração salva; escolha outro --output")
        extra += ["--resume", str(checkpoint)]
    else:
        if args.community:
            extra += ["--community"]
        for key in ("seed", "phidippus", "trochosa", "maratus", "maratus_females", "misumena", "prey_spacing"):
            value = getattr(args, key)
            if value is not None:
                extra += ["--" + key.replace("_", "-"), str(value)]
        for key in ("no_prey", "no_water"):
            if getattr(args, key):
                extra += ["--" + key.replace("_", "-")]
    # Advisory lock prevents two hosts from writing the same checkpoint.
    # Fedora/Linux is the target for this host.
    import fcntl
    with (output / ".live.lock").open("a") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            parser.error("já existe um host usando este diretório")
        if checkpoint.exists() != checkpoint_existed:
            parser.error("checkpoint mudou durante a abertura; execute novamente")
        token = secrets.token_hex(24)
        html = TEMPLATE.read_text(encoding="utf-8").replace("__TOKEN__", token).encode()
        runtime = Runtime(binary, output, extra, args.paused, args.autosave)
        try:
            server = ThreadingHTTPServer(("127.0.0.1", args.port), handler(runtime, token, html))
            with server:
                url = f"http://127.0.0.1:{server.server_port}/"
                print(f"AranhaPet ao vivo: {url}", flush=True)
                print(f"Checkpoint: {checkpoint} · Ctrl+C salva e encerra", flush=True)
                if args.open:
                    webbrowser.open(url)
                try:
                    server.serve_forever(poll_interval=0.2)
                except KeyboardInterrupt:
                    pass
        finally:
            runtime.close()

if __name__ == "__main__":
    main()
