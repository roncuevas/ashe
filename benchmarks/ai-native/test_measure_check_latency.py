"""Tests for the latency harness helpers (no timing assertions)."""

import unittest

import measure_check_latency as mcl


class GeneratedProjectTests(unittest.TestCase):
    def test_generation_is_deterministic(self):
        import hashlib
        first = mcl.generated_large_project(5, 3)
        second = mcl.generated_large_project(5, 3)
        self.assertEqual(first, second)
        digest = hashlib.sha256("".join(sorted(first.values())).encode()).hexdigest()
        self.assertEqual(digest, hashlib.sha256("".join(sorted(second.values())).encode()).hexdigest())

    def test_module_and_function_counts(self):
        files = mcl.generated_large_project(7, 4)
        modules = [p for p in files if p.startswith("Sources/Gen/")]
        self.assertEqual(len(modules), 7)
        self.assertEqual(files[modules[0]].count("public fn"), 4)
        self.assertEqual(files["Sources/main.ashe"].count("import Gen."), 7)

    def test_expected_stdout_matches_formula(self):
        self.assertEqual(mcl.expected_large_stdout(3), b"1\n2\n3\n")


class SummaryTests(unittest.TestCase):
    def test_samples_keep_round_order_when_unsorted(self):
        # Round order must survive summarize(); a sorted copy would hide outliers.
        elapsed = [0.005, 0.001, 0.003]
        samples = [{"elapsed_seconds": e, "peak_rss_bytes": 1024 * 1024} for e in elapsed]
        result = mcl.summarize(samples)
        self.assertEqual(result["samples_ms"], [5.0, 1.0, 3.0])
        self.assertEqual(result["peak_rss_mib"], [1.0, 1.0, 1.0])

    def test_percentiles_and_rss_units(self):
        samples = [{"elapsed_seconds": s / 1000, "peak_rss_bytes": 2 * 1024 * 1024}
                   for s in range(1, 21)]
        result = mcl.summarize(samples)
        self.assertEqual(result["samples"], 20)
        self.assertEqual(len(result["samples_ms"]), 20)
        self.assertEqual(result["samples_ms"][0], 1.0)
        self.assertEqual(len(result["peak_rss_mib"]), 20)
        self.assertAlmostEqual(result["p50_ms"], 10.0)
        self.assertAlmostEqual(result["p95_ms"], 19.0)
        self.assertAlmostEqual(result["peak_rss_median_mib"], 2.0)


if __name__ == "__main__":
    unittest.main()
