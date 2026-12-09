import itertools
import unittest

from yaw_certification import (
    PROTOCOLS, SIGNED_RATES, SPECIES, SPEEDS,
    envelope, moving_cap, publishable, validate_grid,
)


def grid():
    return [dict(species=s, protocol=p, v=v, omega=w,
                 yaw_phase_v=0 if p == "post_brake" else v,
                 min_clearance_px=9., violations=0)
            for s, p, v, w in itertools.product(SPECIES, PROTOCOLS, SPEEDS, SIGNED_RATES)]


class CertificationTests(unittest.TestCase):
    def test_complete_grid(self):
        rows = grid()
        validate_grid(rows)
        for invalid in (rows[:-1], rows + rows[:1]):
            with self.assertRaises(ValueError):
                validate_grid(invalid)
        rows[0]["min_clearance_px"] = float("nan")
        with self.assertRaises(ValueError):
            validate_grid(rows)

    def test_unsafe_lower_rate_stops_prefix(self):
        rows = [r for r in grid() if r["species"] == "generic" and r["v"] == 0]
        for row in rows:
            if row["omega"] == .03 and row["protocol"] == "post_brake":
                row["min_clearance_px"] = 7.99
        self.assertEqual(envelope(rows, 1), .02)
        self.assertEqual(envelope(rows, -1), .3)

    def test_missing_condition_is_not_safe(self):
        rows = [r for r in grid() if r["species"] == "generic" and r["v"] == 0]
        rows = [r for r in rows if not (r["omega"] == .01 and r["protocol"] == "moving")]
        with self.assertRaises(ValueError):
            envelope(rows, 1)

    def test_global_cap_preserves_local_limits(self):
        cells = [dict(safe_cw=.3, safe_ccw=.06), dict(safe_cw=.08, safe_ccw=.08)]
        self.assertEqual(moving_cap(cells), .3)
        self.assertTrue(publishable(dict(safe_cw=.01, safe_ccw=.02), cells))
        self.assertFalse(publishable(dict(safe_cw=0, safe_ccw=.02), cells))


if __name__ == "__main__":
    unittest.main()
