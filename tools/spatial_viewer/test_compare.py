import copy
import unittest

from compare import compare


def frame():
    leg = dict(stance=True, target=[0, 0, 0], radii=[1] * 7,
               joints=[[0, 0, i] for i in range(8)])
    return dict(tick=1, body=[0, 0, 32], angles=[0] * 5,
                issues=0, legs=[copy.deepcopy(leg) for _ in range(8)])


class CompareTests(unittest.TestCase):
    def test_changes_and_invalid_are_visible(self):
        a = frame()
        b = copy.deepcopy(a)
        b["legs"][0]["joints"][1][0] = 2
        b["legs"][1]["joints"] = None
        result = compare([a], [b])
        self.assertEqual(result["changed_frames"], 1)
        self.assertEqual(result["invalid_legs"], 1)
        self.assertEqual(result["max_joint_delta"], 2)

    def test_contact_and_count_mismatch(self):
        a = frame()
        b = copy.deepcopy(a)
        b["legs"][0]["target"][0] = 1
        with self.assertRaises(ValueError):
            compare([a], [b])
        with self.assertRaises(ValueError):
            compare([a], [])
