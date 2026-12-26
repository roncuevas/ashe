"""Tests for the AI-1 baseline reproduction harness (no tokenizer download)."""

import copy
import hashlib
import io
import json
import tempfile
import unittest
from contextlib import redirect_stderr
from pathlib import Path

import reproduce_baseline as harness


def count_record(language="ashe", task="summary", variant="canonical",
                 tokenizer="tiktoken:0.14.0:cl100k_base:abc", count=10, sha="s1"):
    return {"language": language, "task": task, "variant": variant,
            "tokenizer_id": tokenizer, "token_count": count, "source_sha256": sha}


class CompareRecordsTests(unittest.TestCase):
    def test_identical_records_all_match(self):
        records = [count_record(), count_record(language="python", count=7, sha="s2")]
        result = harness.compare_records(records, copy.deepcopy(records))
        self.assertEqual(result["compared"], 2)
        self.assertEqual(result["matched"], 2)
        self.assertEqual(result["mismatched"], [])
        self.assertEqual(result["only_in_current"], [])
        self.assertEqual(result["only_in_reference"], [])

    def test_changed_count_is_reported_not_hidden(self):
        reference = [count_record(count=10)]
        current = [count_record(count=11)]
        result = harness.compare_records(current, reference)
        self.assertEqual(result["matched"], 0)
        self.assertEqual(result["mismatched"][0]["token_count"], [10, 11])

    def test_changed_source_hash_counts_as_mismatch(self):
        result = harness.compare_records([count_record(sha="new")],
                                         [count_record(sha="old")])
        self.assertEqual(len(result["mismatched"]), 1)
        self.assertFalse(result["mismatched"][0]["source_sha256_matches"])

    def test_missing_records_on_either_side_are_listed(self):
        result = harness.compare_records([count_record(language="ruby")],
                                         [count_record(language="rust")])
        self.assertEqual(result["compared"], 0)
        self.assertEqual(len(result["only_in_current"]), 1)
        self.assertEqual(len(result["only_in_reference"]), 1)

    def test_async_records_are_keyed_by_fixture(self):
        record = {"fixture": "benchmarks/fixtures/ashe/async_task.ashe",
                  "tokenizer_id": "tiktoken:0.14.0:o200k_base:x",
                  "token_count": 41, "source_sha256": "h"}
        result = harness.compare_records([record], [dict(record)])
        self.assertEqual(result["matched"], 1)

    def test_duplicate_keys_fail_instead_of_hiding_a_mismatch(self):
        record = count_record(sha="a", count=5)
        conflicting = count_record(sha="a", count=6)
        with self.assertRaises(ValueError):
            harness.compare_records([record, conflicting], [record])
        with self.assertRaises(ValueError):
            harness.compare_records([record], [record, conflicting])



class ProvenanceHelpersTests(unittest.TestCase):
    def test_sha256_file_matches_hashlib(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "sample.txt"
            path.write_bytes(b"ashe")
            self.assertEqual(harness.sha256_file(path),
                             hashlib.sha256(b"ashe").hexdigest())

    def test_run_raises_with_stderr_tail_on_failure(self):
        with self.assertRaises(RuntimeError) as context:
            harness.run(["python3", "-c", "import sys; sys.stderr.write('boom'); sys.exit(3)"])
        self.assertIn("boom", str(context.exception))

    def test_reference_snapshot_is_complete_and_self_consistent(self):
        records = harness.load_records(harness.REFERENCE_COUNTS)
        self.assertEqual(len(records), 480)
        result = harness.compare_records(records, records)
        self.assertEqual(result["matched"], 480)
        async_records = harness.load_records(harness.REFERENCE_ASYNC)
        self.assertEqual(len(async_records), 12)


class MainArgumentTests(unittest.TestCase):
    def test_missing_binary_is_rejected_before_running_steps(self):
        with redirect_stderr(io.StringIO()) as captured:
            with self.assertRaises(SystemExit) as context:
                harness.main(["--ashe-binary", "/nonexistent/ashe",
                              "--output-dir", "unused-output"])
        self.assertEqual(context.exception.code, 2)
        self.assertIn("Ashe binary not found", captured.getvalue())


if __name__ == "__main__":
    unittest.main()
