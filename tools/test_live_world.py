#!/usr/bin/env python3
"""Exercise the actual Rust line protocol and HTTP controls, not an offline replay."""
import argparse
import json
import re
import select
import signal
import subprocess
import sys
import time
from pathlib import Path
from urllib.request import urlopen, Request
from urllib.error import HTTPError

def main():
    p = argparse.ArgumentParser()
    p.add_argument("binary", type=Path)
    p.add_argument("output", type=Path)
    a = p.parse_args()
    output = a.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    if (output / "world.ron").exists():
        raise SystemExit("use a fresh smoke-test output")
    child = subprocess.Popen([sys.executable, "tools/live_world.py", "--binary", str(a.binary.resolve()),
        "--output", str(output), "--port", "0", "--paused", "--no-prey", "--no-water",
        "--phidippus", "1", "--trochosa", "0"], stdout=subprocess.PIPE, text=True,
        stderr=subprocess.STDOUT, start_new_session=True)
    try:
        assert select.select([child.stdout], [], [], 150)[0], 'live host startup timeout'
        line = child.stdout.readline()
        match = re.search(r"http://127\.0\.0\.1:\d+/", line)
        assert match, line
        url = match.group()
        html = urlopen(url, timeout=15).read().decode()
        token = re.search(r'const TOKEN="([0-9a-f]+)"', html).group(1)
        def state():
            return json.load(urlopen(url + "state", timeout=15))
        def cmd(action, **extra):
            req = Request(url + "control", data=json.dumps({"action":action, **extra}).encode(),
                headers={"Content-Type":"application/json","X-AranhaPet-Token":token}, method="POST")
            return json.load(urlopen(req, timeout=15))
        initial = state()
        assert not initial["running"] and initial["frame"]["tick"] == 0
        introduced = cmd("spawn", kind="ant", x=0, y=-20, heading=1)
        assert len(introduced["frame"]["insects"]) == 1
        first = cmd("step")
        assert first["frame"]["tick"] == 4
        saved = cmd("save")
        assert saved["savedTick"] == 4
        assert (output / "world.ron").is_file()
        assert cmd("step")["frame"]["tick"] == 8
        loaded = cmd("load")
        assert loaded["frame"] == saved["frame"] and not loaded["running"]
        try:
            req = Request(url + "control", data=b'{"action":"resume"}', method="POST")
            urlopen(req, timeout=15)
            raise AssertionError("unauthenticated request accepted")
        except HTTPError as e:
            assert e.code == 403
        assert cmd("resume")["running"]
        deadline = time.monotonic() + 10
        while state()["frame"]["tick"] < 16 and time.monotonic() < deadline:
            time.sleep(.05)
        stopped = cmd("pause")
        assert stopped["frame"]["tick"] >= 16 and not stopped["running"]
        time.sleep(.1)
        assert state()["frame"]["tick"] == stopped["frame"]["tick"]
        print("I5 live HTTP: introduce, step, save, exact load, authentication, resume, pause PASS")
    finally:
        if child.poll() is None:
            child.send_signal(signal.SIGINT)
        try:
            rest, _ = child.communicate(timeout=20)
        except subprocess.TimeoutExpired:
            child.kill()
            rest, _ = child.communicate()
        print(rest)
        assert child.returncode == 0, child.returncode

if __name__ == "__main__":
    main()
