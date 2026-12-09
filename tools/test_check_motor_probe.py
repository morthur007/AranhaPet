import csv
import math
import tempfile
import unittest
from pathlib import Path
from check_motor_probe import check_rows, check_world, expected_keys, WORLD_SCENARIOS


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


class WorldGateTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.path = Path(self.temp.name) / "world.csv"
        self.data = [dict(scenario=name, status="PASS", violations="0",
                          min_neighbor_clearance_px="9", efficiency_own="0.7",
                          translation_efficiency_own="0.9", final_state="Arrived",
                          frame_delta_ticks="44", frame_delta_distance_px="73.333333",
                          surface_switches="1", release_events="0")
                     for name in sorted(WORLD_SCENARIOS)]

    def check(self):
        with self.path.open("w", newline="", encoding="utf-8") as f:
            writer = csv.DictWriter(f, fieldnames=list(self.data[0]))
            writer.writeheader()
            writer.writerows(self.data)
        return check_world(self.path)

    def row(self, name):
        return next(r for r in self.data if r["scenario"] == name)

    def test_complete_world_gate(self):
        self.assertEqual(self.check(), [])

    def test_false_pass_with_low_translation_fails(self):
        self.row("rail_corner_hard")["translation_efficiency_own"] = "0.799999"
        self.row("rail_loop_window_mirror")["translation_efficiency_own"] = "0.331063"
        self.assertEqual({name for name, _ in self.check()},
                         {"rail_corner_hard", "rail_loop_window_mirror"})

    def test_bad_goal_transport_and_violations_fail(self):
        self.row("rail_corner_smooth")["final_state"] = "Following"
        self.row("switch_carried")["frame_delta_ticks"] = "43"
        self.row("rail_straight")["violations"] = "1"
        self.assertEqual({name for name, _ in self.check()},
                         {"rail_corner_smooth", "switch_carried", "rail_straight"})

    def test_missing_mirror_fails(self):
        self.data.remove(self.row("rail_corner_hard_mirror"))
        with self.assertRaisesRegex(ValueError, "missing"):
            self.check()

    def test_nonfinite_translation_fails(self):
        self.row("screen_border_loop")["translation_efficiency_own"] = "nan"
        self.assertEqual(len(self.check()), 1)


if __name__ == "__main__":
    unittest.main()
