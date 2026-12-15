import hashlib
import json
import tempfile
import unittest
from pathlib import Path
import numpy as np
from PIL import Image
from compile import ROOT, compile_display


class TestDisplay(unittest.TestCase):
    def test_real_artwork_and_reproducibility(self):
        source = ROOT / 'assets/source'
        directory = ROOT / 'assets/compiled/maratus_volans_male'
        meta = json.loads((directory / 'display.json').read_text())
        self.assertEqual(meta['source_sha256'], hashlib.sha256((source / 'atlas-pavao-abdomem-aberto.webp').read_bytes()).hexdigest())
        im = np.asarray(Image.open(directory / 'display.png'))
        self.assertEqual(im.shape[2], 4)
        self.assertEqual(meta['rect'], [0, 0, im.shape[1], im.shape[0]])
        x, y, w, h = meta['core']
        self.assertGreater(w, h)
        self.assertGreater(np.count_nonzero(im[:, :, 3] > 0), 100000)
        self.assertFalse(im[im[:, :, 3] == 0, :3].any())
        self.assertTrue(x + w <= im.shape[1] and y + h <= im.shape[0])
        with tempfile.TemporaryDirectory() as tmp:
            compile_display(source, Path(tmp))
            regen = Path(tmp) / 'maratus_volans_male'
            self.assertTrue(np.array_equal(im, np.asarray(Image.open(regen / 'display.png'))))
            for name in ('display.ron', 'display.json'):
                self.assertEqual((directory / name).read_bytes(), (regen / name).read_bytes())
