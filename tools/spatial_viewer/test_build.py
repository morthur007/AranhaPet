import json
import tempfile
import unittest
from pathlib import Path
from build import read_frames


def frame(tick):
    leg = {"stance": True, "target": [1, 2, 0], "radii": [1]*7, "joints": None}
    return {"tick": tick, "body": [0, 0, 32], "angles": [0]*5, "issues": 1, "legs": [leg]*8}


class TestTrace(unittest.TestCase):
    def test_valid_and_gap(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp)/"trace.jsonl"
            p.write_text("\n".join(json.dumps(frame(t)) for t in [1, 2]))
            self.assertEqual(len(read_frames(p)), 2)
            p.write_text("\n".join(json.dumps(frame(t)) for t in [1, 3]))
            with self.assertRaises(ValueError):
                read_frames(p)

    def test_nonfinite(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp)/"trace.jsonl"
            f = frame(1)
            f["body"][0] = float("nan")
            p.write_text(json.dumps(f))
            with self.assertRaises(ValueError):
                read_frames(p)
