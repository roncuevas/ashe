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

    def test_member_places_select_the_member_name(self) -> None:
        for files, expected, name, uses, related in (
            (mr.field_project(uses=3), mr.expected_field_document, "value", 4, 0),
            (mr.requirement_project(count=2), mr.expected_requirement_document, "area", 1, 2),
        ):
            document = json.loads(expected(files)[1])
            self.assertEqual(len(document["references"]), uses)
            self.assertEqual(len(document["relatedTo"]), related)
            for place in [document["target"], *document["references"], *document["relatedTo"]]:
                text = files[place["file"]]
                self.assertEqual(text[place["range"]["start"]:place["range"]["end"]], name)

    def test_declaration_ranges_cover_each_declaration(self) -> None:
        files = mr.declarations_project(count=2)
        symbols = json.loads(mr.expected_declarations(files, 2))["symbols"]
        text = files["Sources/main.ashe"]
        covered = [text[s["range"]["start"]:s["range"]["end"]] for s in symbols]
        self.assertEqual(covered[1], "struct S00001 { value: Int }")
        self.assertTrue(covered[2].startswith("fn main()"))
        self.assertEqual([s["location"]["line"] for s in symbols], [1, 2, 3])

    def test_type_places_cover_the_call_and_its_argument(self) -> None:
        files = mr.types_project(lines=2)
        text = files["Sources/main.ashe"]
        entries = json.loads(mr.expected_types(files))["types"]
        covered = [text[e["range"]["start"]:e["range"]["end"]] for e in entries]
        self.assertEqual(covered, ["print(1)", "1"] * 2)
        one = json.loads(mr.expected_types(files, entries[1]["range"]["start"]))
        self.assertEqual(one["types"], [entries[1]])

    def test_missing_binary_is_rejected(self) -> None:
        with self.assertRaises(SystemExit):
            mr.main(["--binary", "/nonexistent/ashe", "--output", "unused.json"])


if __name__ == "__main__":
    unittest.main()
