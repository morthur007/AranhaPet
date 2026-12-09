import math
import tempfile
import unittest
from pathlib import Path
from turn_probe_report import (RATES, TRANSITIONS, TRANSITION_RATES, envelope, expected_keys,
                               index_rows, safe, transition_report)


def row(rate=0.01, mode="preferred", minimum=9.0):
    return dict(speed="0", walk_ticks="0", omega=str(rate), mode=mode, status="ok",
                entry_tick="0", entry_hash="0000000000000000",
                min_px=str(minimum), prefix_min_px="12", prepare_min_px="",
                yaw_min_px=str(minimum), recover_min_px="12", entry_home_error="0",
                prepared_home_error="0", t90_total_s="2", t180_total_s="4", violations="0",
                prepare_ticks="0", turn_ticks="240", recover_ticks="10",
                entry_settled="true", prepared_settled="true", preferred_group="A", first_yaw_active_group="A",
                prepare_tolerance_px="0.000000001")


class ProbeReportTests(unittest.TestCase):
    def test_grid_and_duplicates(self):
        cases = []
        for v, ticks, rate, mode in expected_keys(120):
            item = row(rate, mode)
            item.update(speed=str(v), walk_ticks=str(ticks), entry_tick=str(ticks))
            cases.append(item)
        self.assertEqual(len(index_rows(cases, 120)), len(cases))
        with self.assertRaisesRegex(ValueError, "incomplete"):
            index_rows(cases[1:], 120)
        with self.assertRaisesRegex(ValueError, "duplicate"):
            index_rows(cases + cases[:1], 120)

    def test_rejects_unpaired_entry(self):
        cases = []
        for v, ticks, rate, mode in expected_keys(120):
            item = row(rate, mode)
            item.update(speed=str(v), walk_ticks=str(ticks), entry_tick=str(ticks))
            cases.append(item)
        cases[0]["entry_hash"] = "0000000000000001"
        with self.assertRaisesRegex(ValueError, "unpaired"):
            index_rows(cases, 120)

    def test_rejects_wrong_group_and_violation(self):
        item = row()
        self.assertTrue(safe(item))
        item["first_yaw_active_group"] = "B"
        self.assertFalse(safe(item))
        item["first_yaw_active_group"] = "A"
        item["violations"] = "1"
        self.assertFalse(safe(item))

    def test_precise_mode_rejects_residual_posture(self):
        for mode in ("precise", "strict"):
            item = row(mode=mode)
            self.assertTrue(safe(item))
            item["prepared_home_error"] = "0.15"
            self.assertFalse(safe(item))

    def test_coarse_grid_keeps_both_known_regressions(self):
        keys = expected_keys(120)
        for v, ticks in ((35., 60), (45., 120)):
            self.assertIn((v, ticks, 0.3, "strict"), keys)

    def test_transition_grid_and_reversal_direction(self):
        indexed = {}
        for v, ticks, omega, mode in expected_keys(120):
            item = row(omega, mode)
            item.update(speed=str(v), walk_ticks=str(ticks), entry_tick=str(ticks),
                        preferred_group="A" if omega > 0 else "B",
                        first_yaw_active_group="A" if omega > 0 else "B")
            indexed[v, ticks, omega, mode] = item
        cases = []
        for v, ticks in ((0., 0), (35., 60), (45., 120)):
            for rate in TRANSITION_RATES:
                for sign in (-1, 1):
                    omega = sign * rate
                    wanted = "A" if sign > 0 else "B"
                    other = "B" if sign > 0 else "A"
                    for kind in TRANSITIONS:
                        before = kind == "cancel_before_swing"
                        reverse = kind == "reverse_during_swing"
                        walk = kind.startswith("walk_")
                        angle = omega / 60 if before else sign * (math.pi if kind == "walk_after_half_turn" else 0.1)
                        cases.append(dict(speed=str(v), walk_ticks=str(ticks), omega=str(omega),
                                          transition=kind, entry_hash="0000000000000000", status="ok",
                                          min_px="9", violations="0", resume_ticks="120" if walk else "0",
                                          resume_distance_px="80" if walk else "0", angle_rad=str(angle),
                                          reverse_angle_rad=str(-sign * math.pi / 2 if reverse else 0),
                                          reverse_group=other if reverse else "none",
                                          first_group="none" if before else wanted,
                                          active_at_stop="false" if before else "true"))
        with tempfile.TemporaryDirectory() as directory:
            self.assertEqual(transition_report(cases, indexed, Path(directory)), 0)
            with self.assertRaisesRegex(ValueError, "incomplete"):
                transition_report(cases[:-1], indexed, Path(directory))
            broken = next(r for r in cases if r["transition"] == "reverse_during_swing")
            broken["reverse_angle_rad"] = str(-float(broken["reverse_angle_rad"]))
            self.assertEqual(transition_report(cases, indexed, Path(directory)), 1)

    def test_prefix_not_best_isolated_rate(self):
        cases = [row(rate) for rate in RATES]
        cases[2]["min_px"] = "7.99"
        self.assertEqual(envelope(cases), 0.02)
        self.assertIsNone(envelope(cases[1:]))

    def test_one_unsafe_entry_blocks_rate(self):
        cases = [row(rate) for rate in RATES]
        cases.append(row(0.08, minimum=7.9))
        self.assertEqual(envelope(cases), 0.06)


if __name__ == "__main__":
    unittest.main()
