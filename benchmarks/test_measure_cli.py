import os
import sys
import unittest

from measure_cli import measure_command, percentile, repository_revision


class MeasureCliTests(unittest.TestCase):
    def test_percentile_uses_nearest_rank(self):
        self.assertEqual(percentile([4.0, 1.0, 3.0, 2.0], 0.95), 4.0)

    def test_repository_revision_is_a_commit_or_unavailable(self):
        revision = repository_revision()

        self.assertTrue(revision is None or len(revision) == 40)

    def test_measure_command_reports_child_output_and_peak_rss(self):
        measurement = measure_command(
            [sys.executable, "-c", "print('benchmark child')"]
        )

        self.assertEqual(measurement["returncode"], 0)
        self.assertEqual(measurement["stdout"], "benchmark child\n")
        self.assertGreater(measurement["elapsed_seconds"], 0)
        self.assertGreater(measurement["peak_rss_bytes"], 0)

    def test_measure_command_passes_environment_to_child(self):
        environment = os.environ.copy()
        environment["ASHE_BENCHMARK_TEST_VALUE"] = "isolated"
        measurement = measure_command(
            [sys.executable, "-c", "import os; print(os.environ['ASHE_BENCHMARK_TEST_VALUE'])"],
            env=environment,
        )

        self.assertEqual(measurement["returncode"], 0)
        self.assertEqual(measurement["stdout"], "isolated\n")


if __name__ == "__main__":
    unittest.main()
