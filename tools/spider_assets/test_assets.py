import json
import unittest
from pathlib import Path
import numpy as np
from PIL import Image
from compile import ROOT, SOURCES, SEGMENTS, ROWS, ron_metadata

class TestCompiled(unittest.TestCase):
    def test_all_components(self):
        expected={'prosoma','abdomen'}|{f'palp.{s}.{p}' for s in 'LR' for p in ('extended','retracted')}|{f'{r}.{s}' for r in ROWS for s in SEGMENTS}
        for name in SOURCES:
            with self.subTest(name=name):
                folder=ROOT/'assets/compiled'/name
                m=json.loads((folder/'sprites.json').read_text()); im=np.array(Image.open(folder/'atlas.png'))
                self.assertEqual(set(m['sprites']),expected)
                self.assertEqual(m['atlas_size'],[im.shape[1],im.shape[0]])
                self.assertEqual((folder/'sprites.ron').read_text(),ron_metadata(m))
                occupied=np.zeros(im.shape[:2],bool)
                for k,s in m['sprites'].items():
                    x,y,w,h=s['rect']; bx,by,bw,bh=s['core']
                    self.assertTrue(x>=0 and y>=0 and x+w<=im.shape[1] and y+h<=im.shape[0])
                    self.assertFalse(occupied[y:y+h,x:x+w].any());occupied[y:y+h,x:x+w]=True
                    self.assertGreater((im[y:y+h,x:x+w,3]>0).sum(),500)
                    self.assertTrue(bx+bw<=w and by+bh<=h)
                    for px,py in (s['proximal'],s['distal']):self.assertTrue(0<=px<w and 0<=py<h)
                    if '.' in k and not k.startswith('palp'):
                        self.assertGreater(s['distal'][0],s['proximal'][0])
                    self.assertGreater(s['reference_width'],0)
                self.assertFalse(im[~occupied,3].any())
                self.assertFalse(im[im[:,:,3]==0,:3].any())
    def test_yellow_same_alpha(self):
        folder=ROOT/'assets/compiled/misumena_vatia'
        a=np.array(Image.open(folder/'atlas.png'));b=np.array(Image.open(folder/'yellow.png'))
        self.assertTrue(np.array_equal(a[:,:,3],b[:,:,3]));self.assertGreater(np.mean(np.abs(a[:,:,:3].astype(float)-b[:,:,:3])),1)

if __name__=='__main__': unittest.main()
