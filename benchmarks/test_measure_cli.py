import os
import sys
import unittest
from pathlib import Path

from measure_cli import (
    compiler_source_hash,
    measure_command,
    parse_profile_stages,
    percentile,
    repository_revision,
)
from measure_cargo_build import source_hash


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

    def test_parse_profile_stages_reads_internal_nanosecond_records(self):
        stages = parse_profile_stages(
            "ASHE_PROFILE_STAGE\tsemantic\t1234\n"
            "ASHE_PROFILE_STAGE\tllvm_emission\t5678\n"
        )

        self.assertEqual(stages, {"semantic": 1234, "llvm_emission": 5678})

    def test_parse_profile_stages_rejects_duplicate_names(self):
        with self.assertRaisesRegex(RuntimeError, "duplicate compiler profiling stage"):
            parse_profile_stages(
                "ASHE_PROFILE_STAGE\tsemantic\t1234\n"
                "ASHE_PROFILE_STAGE\tsemantic\t5678\n"
            )

    def test_compiler_source_hash_matches_cargo_build_harness(self):
        workspace = Path(__file__).resolve().parents[1]
        self.assertEqual(compiler_source_hash(workspace), source_hash(workspace))


if __name__ == "__main__":
    unittest.main()
