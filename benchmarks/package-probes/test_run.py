import importlib.util
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch


RUN_PATH = Path(__file__).with_name("run.py")
SPEC = importlib.util.spec_from_file_location("package_probe_run", RUN_PATH)
assert SPEC and SPEC.loader
run = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(run)


class RequireCleanProbeTests(unittest.TestCase):
    def test_accepts_success_without_stderr(self):
        result = subprocess.CompletedProcess([], 0, "output", "")
        run.require_clean_probe(result, "test probe")

    def test_rejects_unexpected_stderr(self):
        result = subprocess.CompletedProcess([], 0, "output", "diagnostic\n")
        with self.assertRaisesRegex(RuntimeError, "wrote to stderr"):
            run.require_clean_probe(result, "test probe")


class PairingTests(unittest.TestCase):
    def test_pairs_interleaved_variants_by_pair_id(self):
        sequence = [
            {"pair": 0, "variant": "candidate", "primary_ns": [14, 16]},
            {"pair": 0, "variant": "baseline", "primary_ns": [10, 12]},
            {"pair": 1, "variant": "baseline", "primary_ns": [20, 22]},
            {"pair": 1, "variant": "candidate", "primary_ns": [26, 28]},
        ]
        self.assertEqual(run.paired_process_deltas(sequence), [4, 6])

    def test_rejects_an_incomplete_pair(self):
        with self.assertRaisesRegex(ValueError, "one sample from each variant"):
            run.paired_process_deltas(
                [{"pair": 0, "variant": "baseline", "primary_ns": [10]}]
            )


class ExpectedOutputTests(unittest.TestCase):
    def test_generated_manifest_has_an_independent_expected_output(self):
        with tempfile.TemporaryDirectory() as temporary:
            manifest = Path(temporary) / "Package.ashe"
            run.write_manifest(manifest, 33)
            expected_path = manifest.with_suffix(".ashe.expected")
            self.assertEqual(
                expected_path.read_text(encoding="utf-8"),
                run.expected_manifest_output(manifest) + "\n",
            )

    def test_generated_graph_has_an_independent_expected_output(self):
        with tempfile.TemporaryDirectory() as temporary:
            graph = Path(temporary) / "graph"
            run.write_graph(graph, 3)
            expected_path = graph / "Package.ashe.expected"
            self.assertEqual(
                expected_path.read_text(encoding="utf-8"),
                run.expected_graph_output(graph, 3) + "\n",
            )

    def test_deep_graph_has_an_independent_expected_output(self):
        with tempfile.TemporaryDirectory() as temporary:
            graph = Path(temporary) / "graph"
            run.write_graph(graph, 4, "deep")
            expected_path = graph / "Package.ashe.expected"
            self.assertEqual(
                expected_path.read_text(encoding="utf-8"),
                run.expected_deep_graph_output(graph, 4) + "\n",
            )

    def test_equal_wrong_variant_outputs_are_rejected(self):
        with tempfile.TemporaryDirectory() as temporary:
            manifest = Path(temporary) / "Package.ashe"
            run.write_manifest(manifest, 1)
            wrong = "0000000000000000\n"
            result = subprocess.CompletedProcess([], 0, wrong, "")
            with patch.object(run.subprocess, "run", return_value=result):
                with self.assertRaisesRegex(RuntimeError, "fixture expectation"):
                    run.verify_exact_output(
                        {"baseline": Path("baseline"), "candidate": Path("candidate")},
                        "manifest",
                        manifest,
                    )

    def test_expected_output_is_checked_for_both_variants(self):
        with tempfile.TemporaryDirectory() as temporary:
            manifest = Path(temporary) / "Package.ashe"
            run.write_manifest(manifest, 1)
            expected = manifest.with_suffix(".ashe.expected").read_text(encoding="utf-8")
            result = subprocess.CompletedProcess([], 0, expected, "")
            with patch.object(run.subprocess, "run", return_value=result) as probe:
                run.verify_exact_output(
                    {"baseline": Path("baseline"), "candidate": Path("candidate")},
                    "manifest",
                    manifest,
                )
            self.assertEqual(probe.call_count, 2)

    def test_reports_probe_failure(self):
        result = subprocess.CompletedProcess([], 2, "partial", "failed\n")
        with self.assertRaisesRegex(RuntimeError, r"failed \(2\)"):
            run.require_clean_probe(result, "test probe")


if __name__ == "__main__":
    unittest.main()
