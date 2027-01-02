import importlib.util
from pathlib import Path
import subprocess
import tempfile
import unittest


RUN_PATH = Path(__file__).with_name("run.py")
SPEC = importlib.util.spec_from_file_location("loader_allocations_run", RUN_PATH)
assert SPEC and SPEC.loader
run = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(run)


class FixtureTests(unittest.TestCase):
    def test_fixture_expectation_matches_written_package(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary) / "project"
            expected = run.write_fixture(root, 3)
            self.assertEqual(expected, {"root_matches": True, "modules": 4})
            self.assertIn('package "Dep2"', (root / "Package.ashe").read_text())
            self.assertTrue((root / "deps/p2/Sources/dep.ashe").is_file())

    def test_standard_import_adds_the_bundled_module(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary) / "project"
            expected = run.write_fixture(root, 3, standard_import=True)
            self.assertEqual(expected, {"root_matches": True, "modules": 5})
            self.assertIn("import Std.Math", (root / "Sources/main.ashe").read_text())


class ProbeOutputTests(unittest.TestCase):
    def test_accepts_expected_result_and_allocation_metrics(self):
        result = subprocess.CompletedProcess(
            [], 0,
            '{"root_matches":true,"modules":4,"elapsed_ns":10,"allocations":12,"requested_bytes":120}\n',
            "",
        )
        self.assertEqual(
            run.parse_probe_result(result, {"root_matches": True, "modules": 4})["allocations"],
            12,
        )

    def test_rejects_semantic_result_mismatch(self):
        result = subprocess.CompletedProcess(
            [], 0,
            '{"root_matches":true,"modules":3,"elapsed_ns":10,"allocations":12,"requested_bytes":120}\n',
            "",
        )
        with self.assertRaisesRegex(RuntimeError, "fixture expectation"):
            run.parse_probe_result(result, {"root_matches": True, "modules": 4})

    def test_rejects_stderr(self):
        result = subprocess.CompletedProcess([], 0, "{}\n", "warning\n")
        with self.assertRaisesRegex(RuntimeError, "stderr"):
            run.parse_probe_result(result, {})


class PairingTests(unittest.TestCase):
    def test_pairs_samples_by_pair_id_and_variant(self):
        samples = [
            {"pair": 0, "variant": "candidate", "allocations": 8},
            {"pair": 0, "variant": "baseline", "allocations": 10},
            {"pair": 1, "variant": "baseline", "allocations": 15},
            {"pair": 1, "variant": "candidate", "allocations": 12},
        ]
        self.assertEqual(
            run.paired_deltas(samples, ("allocations",)),
            [{"pair": 0, "allocations": -2}, {"pair": 1, "allocations": -3}],
        )

    def test_rejects_incomplete_pairs(self):
        with self.assertRaisesRegex(ValueError, "one sample from each variant"):
            run.paired_deltas([{"pair": 0, "variant": "baseline", "allocations": 10}], ("allocations",))

    def test_bootstrap_interval_is_repeatable_and_contains_median(self):
        values = [5, 7, 8, 12, 15]
        interval = run.bootstrap_median_interval(values, seed=11, repetitions=200)
        self.assertEqual(interval, run.bootstrap_median_interval(values, seed=11, repetitions=200))
        self.assertLessEqual(interval["low"], 8)
        self.assertGreaterEqual(interval["high"], 8)


if __name__ == "__main__":
    unittest.main()
