import math
import unittest
from check_motor_probe import check_rows, expected_keys


def rows():
    for kind, v, ticks, omega, degrees, profile in sorted(expected_keys(120)):
        group = "A" if omega > 0 else "B"
        yield dict(kind=kind, speed=str(v), walk_ticks=str(ticks), omega=str(omega),
                   degrees=str(degrees), profile=profile, entry_hash="0000000000000000",
                   expected_group=group, status="ok", min_px="9", violations="0",
                   angle_rad=str(math.copysign(math.radians(degrees), omega)), brake_ticks="0",
                   prepare_ticks="0", yaw_ticks="10", recover_ticks="10", first_group=group,
                   hash="0000000000000000", error="")


class MotorGateTests(unittest.TestCase):
    def test_complete_grid(self):
        self.assertEqual(check_rows(list(rows()), 120), [])

    def test_missing_case_rejected(self):
        with self.assertRaisesRegex(ValueError, "incomplete"):
            check_rows(list(rows())[1:], 120)

    def test_wrong_sign_and_margin_rejected(self):
        data = list(rows())
        data[0]["angle_rad"] = str(-float(data[0]["angle_rad"]))
        data[1]["min_px"] = "7.999"
        self.assertEqual(len(check_rows(data, 120)), 2)

    def test_execution_error_rejected(self):
        data = list(rows())
        data[0].update(status="error", error="strict scheduler rejected tick")
        self.assertEqual(len(check_rows(data, 120)), 1)


if __name__ == "__main__":
    unittest.main()
