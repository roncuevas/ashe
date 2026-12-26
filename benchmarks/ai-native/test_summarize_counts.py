"""Tests for the AI-1 Markdown summarizer, including real committed records."""

import unittest

import reproduce_baseline as harness
import summarize_counts as summary


def record(language, task, variant="canonical", tokenizer="tiktoken:0.14.0:cl100k_base:x", count=1):
    return {"language": language, "task": task, "variant": variant,
            "tokenizer_id": tokenizer, "token_count": count, "source_sha256": "h"}


class TokenizerLabelTests(unittest.TestCase):
    def test_tiktoken_identity_uses_encoding_name(self):
        self.assertEqual(summary.tokenizer_label("tiktoken:0.14.0:o200k_base:abc"), "o200k_base")

    def test_huggingface_identity_uses_model_name_without_revision(self):
        label = summary.tokenizer_label(
            "huggingface:Qwen/Qwen2.5-Coder-7B-Instruct@c03e:tokenizer.json:abc:tokenizers-0.23.3")
        self.assertEqual(label, "hf:Qwen2.5-Coder-7B-Instruct")

    def test_unknown_identity_is_rejected(self):
        with self.assertRaises(ValueError):
            summary.tokenizer_label("mystery:tokenizer")


class CountTableTests(unittest.TestCase):
    def test_missing_language_is_a_gap_not_zero(self):
        records = [record("ashe", "summary", count=65), record("julia", "summary", count=56),
                   record("ruby", "invoice", count=83)]
        markdown = summary.render_count_table(records, "cl100k_base", "canonical")
        # Columns are sorted languages: ashe, julia, ruby.
        self.assertIn("| summary | 65 | 56 | n/a |", markdown)
        self.assertIn("| invoice | n/a | n/a | 83 |", markdown)
        # A task with no record for any language stays a gap, never zero.
        self.assertIn("| generics | n/a | n/a | n/a |", markdown)

    def test_duplicate_record_is_rejected(self):
        records = [record("ashe", "summary", count=1), record("ashe", "summary", count=2)]
        with self.assertRaises(ValueError):
            summary.count_table(records, "cl100k_base", "canonical")

    def test_other_variant_or_tokenizer_is_not_mixed_in(self):
        records = [record("ashe", "summary", variant="compact", count=99),
                   record("ashe", "summary", tokenizer="tiktoken:0.14.0:o200k_base:x", count=98)]
        self.assertEqual(summary.count_table(records, "cl100k_base", "canonical"), {})


class ValidationRenderTests(unittest.TestCase):
    def test_skipped_language_is_marked_and_passed_counted(self):
        validation = {"languages": [
            {"language": "ashe", "available": True,
             "variants": [{"passed": True}, {"passed": True}]},
            {"language": "lua", "available": False, "variants": []},
            {"language": "ruby", "available": True, "variants": [{"passed": False}]},
        ]}
        markdown = summary.render_validation(validation)
        self.assertIn("| ashe | yes | 2/2 |", markdown)
        self.assertIn("| lua | no (skipped) | 0/0 |", markdown)
        self.assertIn("| ruby | yes | 0/1 |", markdown)


class CommittedSnapshotTests(unittest.TestCase):
    """Positive check against the committed v0.4 reference snapshot."""

    @classmethod
    def setUpClass(cls):
        cls.records = harness.load_records(harness.REFERENCE_COUNTS)

    def test_reference_generics_cl100k_ashe_value(self):
        table = summary.count_table(self.records, "cl100k_base", "canonical")
        self.assertEqual(table["generics"]["ashe"], 120)

    def test_reference_generics_huggingface_ashe_value(self):
        # The documentation's "Ashe 122" for generics is the Qwen tokenizer, not cl100k_base.
        table = summary.count_table(self.records, "hf:Qwen2.5-Coder-7B-Instruct", "canonical")
        self.assertEqual(table["generics"]["ashe"], 122)

    def test_full_report_renders_every_tokenizer_and_variant(self):
        validation = {"languages": [{"language": "ashe", "available": True,
                                     "variants": [{"passed": True}] * 20}]}
        report = summary.render_report({"records": self.records}, validation)
        self.assertEqual(report.count("\n### "), 3 * 4)
        generics_rows = [line for line in report.splitlines()
                         if line.startswith("| generics |")]
        # Sorted languages ashe, julia, ... ; cl100k canonical, then o200k canonical.
        self.assertTrue(any(row.startswith("| generics | 120 | 55 |") for row in generics_rows),
                        generics_rows)


if __name__ == "__main__":
    unittest.main()
