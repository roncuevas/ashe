import unittest

from compare_io2_bridge import paired_summary


class PairedSummaryTests(unittest.TestCase):
    def test_bootstrap_interval_uses_paired_candidate_minus_baseline(self):
        result = paired_summary([1.0, 2.0, 3.0, 4.0], [1.1, 2.1, 3.1, 4.1], 7)
        self.assertAlmostEqual(result["paired_median_delta_ms"], 100.0)
        self.assertLessEqual(result["bootstrap_95_percent_ci_ms"][0], 100.0)
        self.assertGreaterEqual(result["bootstrap_95_percent_ci_ms"][1], 100.0)

    def test_rejects_unpaired_sample_counts(self):
        with self.assertRaises(ValueError):
            paired_summary([1.0], [1.0, 2.0], 7)


if __name__ == "__main__":
    unittest.main()
