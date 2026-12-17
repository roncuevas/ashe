import tempfile
import unittest
from pathlib import Path

from count_tokens import read_fixtures, source_metrics
from tokenizer_fixtures import (
    LANGUAGE_EXTENSIONS,
    TASKS,
    VARIANTS,
    discover_fixtures,
)


class TokenizerFixtureDiscoveryTests(unittest.TestCase):
    def setUp(self):
        self.temp_dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp_dir.cleanup)
        self.root = Path(self.temp_dir.name)

    def write_complete_language(self, language="python"):
        directory = self.root / language
        directory.mkdir()
        extension = LANGUAGE_EXTENSIONS[language]
        for task in TASKS:
            for variant in VARIANTS:
                (directory / f"{task}.{variant}.{extension}").write_text(
                    "fixture\n", encoding="utf-8"
                )
        return directory

    def write_complete_fixture_set(self):
        for language in LANGUAGE_EXTENSIONS:
            self.write_complete_language(language)

    def test_accepts_a_complete_language_fixture_set(self):
        self.write_complete_fixture_set()

        fixtures, issues = discover_fixtures(self.root)

        self.assertEqual(
            len(fixtures), len(LANGUAGE_EXTENSIONS) * len(TASKS) * len(VARIANTS)
        )
        self.assertEqual(issues, [])

    def test_reports_unknown_task_variant_and_missing_fixture(self):
        self.write_complete_fixture_set()
        directory = self.root / "python"
        (directory / "protocals.canonical.py").write_text("typo\n", encoding="utf-8")
        (directory / "summary.minified.py").write_text("unknown variant\n", encoding="utf-8")
        (directory / "invoice.compact.py").unlink()

        _, issues = discover_fixtures(self.root)

        self.assertTrue(any("unrecognized task" in issue for issue in issues), issues)
        self.assertTrue(any("unrecognized variant" in issue for issue in issues), issues)
        self.assertTrue(any("missing fixture for python: invoice.compact.py" in issue for issue in issues), issues)

    def test_rejects_wrong_extension_and_invalid_utf8(self):
        self.write_complete_fixture_set()
        directory = self.root / "python"
        (directory / "summary.canonical.txt").write_text("wrong extension\n", encoding="utf-8")
        (directory / "invoice.canonical.py").write_bytes(b"\xff")

        _, issues = discover_fixtures(self.root)

        self.assertTrue(any("expected .py extension" in issue for issue in issues), issues)
        self.assertTrue(any("not valid UTF-8" in issue for issue in issues), issues)

    def test_reports_a_missing_language_directory(self):
        self.write_complete_language("python")

        _, issues = discover_fixtures(self.root)

        self.assertTrue(
            any("missing language fixture directory: julia" in issue for issue in issues),
            issues,
        )

    def test_reports_nested_directories_in_language_fixtures(self):
        directory = self.write_complete_language()
        (directory / "nested").mkdir()

        _, issues = discover_fixtures(self.root)

        self.assertTrue(
            any("unexpected non-file fixture entry" in issue for issue in issues),
            issues,
        )

    def test_token_counter_reads_the_complete_validated_fixture_set(self):
        fixtures = read_fixtures()

        self.assertEqual(
            len(fixtures), len(LANGUAGE_EXTENSIONS) * len(TASKS) * len(VARIANTS)
        )

    def test_source_metrics_count_characters_physical_and_code_lines(self):
        metrics = source_metrics("ashe", 'fn main() {\n    print("á")\n    // note\n}\n')

        self.assertEqual(metrics, {
            "source_characters": 37,
            "source_lines": 4,
            "source_code_lines": 3,
        })


if __name__ == "__main__":
    unittest.main()
