import unittest
from turn_probe_report import RATES, envelope, expected_keys, index_rows, safe


def row(rate=0.01, mode="preferred", minimum=9.0):
    return dict(speed="0", walk_ticks="0", omega=str(rate), mode=mode, status="ok",
                entry_tick="0", entry_hash="0000000000000000",
                min_px=str(minimum), prefix_min_px="12", prepare_min_px="",
                yaw_min_px=str(minimum), recover_min_px="12", entry_home_error="0",
                prepared_home_error="0", t90_total_s="2", t180_total_s="4", violations="0",
                prepare_ticks="0", turn_ticks="240", recover_ticks="10",
                entry_settled="true", prepared_settled="true", preferred_group="A", first_yaw_active_group="A")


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
