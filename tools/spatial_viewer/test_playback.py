"""Exercise the real viewer loop with a deterministic RAF clock (Node optional)."""
import shutil
import subprocess
import unittest
from pathlib import Path


class TestPlayback(unittest.TestCase):
    @unittest.skipUnless(shutil.which("node"), "Node.js unavailable")
    def test_animation_clock_and_controls(self):
        script = Path(__file__).with_name("playback_test.cjs")
        subprocess.run(["node", str(script)], check=True)
