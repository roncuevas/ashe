"""Tests for the `references` cost harness."""

from __future__ import annotations

import json
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import measure_references as mr  # noqa: E402


class ExpectedDocumentTest(unittest.TestCase):
    def test_places_name_every_use_and_only_the_name(self) -> None:
        files = mr.dense_project(calls=3)
        document = json.loads(
            mr.expected_document(
                files, "Dense.Lib#function:target", "Sources/Lib.ashe",
                [("Sources/main.ashe", "target()")],
            )
        )
        self.assertEqual(len(document["references"]), 3)
        for place in [document["target"], *document["references"]]:
            text = files[place["file"]]
            self.assertEqual(text[place["range"]["start"]:place["range"]["end"]], "target")
        self.assertEqual(document["references"][0]["location"], {"line": 4, "column": 11})

    def test_local_places_are_the_definition_and_both_uses(self) -> None:
        files = mr.locals_project(count=3)
        symbol, raw = mr.expected_local_document(files, "v0001")
        document = json.loads(raw)
        self.assertTrue(symbol.startswith("Locals.main#function:main/local:v0001@"))
        self.assertEqual(len(document["references"]), 2)
        for place in [document["target"], *document["references"]]:
            text = files[place["file"]]
            self.assertEqual(text[place["range"]["start"]:place["range"]["end"]], "v0001")

    def test_missing_binary_is_rejected(self) -> None:
        with self.assertRaises(SystemExit):
            mr.main(["--binary", "/nonexistent/ashe", "--output", "unused.json"])


if __name__ == "__main__":
    unittest.main()
