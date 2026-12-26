"""Tests for the corpus validator: real manifest plus negative cases."""

import json
import sys
import tempfile
import unittest
from pathlib import Path

import validate_corpus as vc


class ManifestTests(unittest.TestCase):
    def setUp(self):
        self.manifest = vc.load_manifest()

    def test_real_manifest_has_no_static_problems(self):
        self.assertEqual(vc.manifest_problems(self.manifest), [])

    def test_every_category_of_the_plan_is_represented_or_excluded(self):
        categories = {entry["category"] for entry in self.manifest["entries"]}
        for required in ("modules", "ownership", "errors", "async", "interop"):
            self.assertIn(required, categories)
        self.assertIn("http", {item["category"] for item in self.manifest["excluded"]})

    def test_missing_path_is_reported(self):
        broken = {"entries": [{"id": "x", "kind": "single", "path": "no/such.ashe",
                               "expected_stdout": "no/such.stdout"}]}
        problems = vc.manifest_problems(broken)
        self.assertTrue(any("missing path" in p for p in problems))

    def test_duplicate_id_and_unknown_kind_are_reported(self):
        entry = self.manifest["entries"][0]
        broken = {"entries": [entry, dict(entry), {"id": "bad", "kind": "weird", "path": entry["path"]}]}
        problems = vc.manifest_problems(broken)
        self.assertTrue(any("duplicate id" in p for p in problems))
        self.assertTrue(any("unknown kind" in p for p in problems))

    def test_negative_entry_without_codes_is_reported(self):
        broken = {"entries": [{"id": "n", "kind": "negative", "path": self.manifest["entries"][0]["path"]}]}
        self.assertTrue(any("expected_codes" in p for p in vc.manifest_problems(broken)))


class PositiveEvaluationTests(unittest.TestCase):
    def test_exact_match_passes(self):
        self.assertEqual(vc.evaluate_positive(b"3\n", b"", 0, b"3\n"), [])

    def test_wrong_stdout_fails(self):
        problems = vc.evaluate_positive(b"4\n", b"", 0, b"3\n")
        self.assertTrue(any("stdout mismatch" in p for p in problems))

    def test_nonzero_exit_and_stderr_fail(self):
        problems = vc.evaluate_positive(b"3\n", b"warning", 1, b"3\n")
        self.assertTrue(any("exit status 1" in p for p in problems))
        self.assertTrue(any("stderr not empty" in p for p in problems))

    def test_trailing_newline_difference_is_not_hidden(self):
        self.assertTrue(vc.evaluate_positive(b"3", b"", 0, b"3\n"))


class NegativeEvaluationTests(unittest.TestCase):
    ENVELOPE = json.dumps({"schemaVersion": 1, "command": "check", "success": False,
                           "diagnostics": [{"severity": "error", "code": "semantic.missing_try",
                                            "message": "m", "file": "f", "range": None,
                                            "location": None}]}).encode()

    def test_exact_code_set_passes(self):
        self.assertEqual(vc.evaluate_negative(1, self.ENVELOPE, ["semantic.missing_try"]), [])

    def test_different_code_fails(self):
        problems = vc.evaluate_negative(1, self.ENVELOPE, ["semantic.unknown_name"])
        self.assertTrue(any("!= expected" in p for p in problems))

    def test_success_exit_status_fails(self):
        self.assertTrue(vc.evaluate_negative(0, self.ENVELOPE, ["semantic.missing_try"]))

    def test_non_json_stderr_fails_closed(self):
        problems = vc.evaluate_negative(1, b"plain text error", ["semantic.missing_try"])
        self.assertTrue(any("unreadable" in p for p in problems))


class WorkingCopyTests(unittest.TestCase):
    def test_project_copy_excludes_generated_and_build_output(self):
        entry = {"id": "copy_probe", "kind": "project",
                 "path": "benchmarks/ai-native/corpus/project/modules_basic"}
        with tempfile.TemporaryDirectory() as directory:
            work = Path(directory)
            (vc.ROOT / entry["path"] / ".ashe").mkdir(exist_ok=True)
            try:
                target = vc.prepare_working_copy(entry, work)
                self.assertFalse((target / ".ashe").exists())
                self.assertTrue((target / "Sources" / "main.ashe").is_file())
            finally:
                (vc.ROOT / entry["path"] / ".ashe").rmdir()


class PrepareFailureTests(unittest.TestCase):
    def test_failing_prepare_step_raises_instead_of_passing(self):
        entry = {"id": "p", "kind": "project", "prepare": ["ashe no-such-subcommand-xyz"]}
        with tempfile.TemporaryDirectory() as directory:
            with self.assertRaises(RuntimeError):
                vc.run_prepare_steps(entry, Path(directory), Path(sys.executable))

    def test_unsupported_prepare_command_is_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            with self.assertRaises(ValueError):
                vc.run_prepare_steps({"prepare": ["rm -rf x"]}, Path(directory), Path(sys.executable))


if __name__ == "__main__":
    unittest.main()
