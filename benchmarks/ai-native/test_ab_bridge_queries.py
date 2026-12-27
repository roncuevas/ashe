import json
import unittest

import ab_bridge_queries as harness

# The recipe v1 generator's source template for the committed fixture recipe.
V1_SOURCE = (
    "public enum JsonError {\n    case invalidArgument\n    case invalidUtf8\n"
    "    case lengthOutOfRange\n    case invalidJson\n    case adapterFailure\n}\n\n"
    "public fn normalize(document: borrow String) throws JsonError -> String {\n"
    "    throw JsonError.adapterFailure\n}\n"
)


class ExpectedRecords(unittest.TestCase):
    def test_built_records_match_the_committed_v1_document(self) -> None:
        expected = json.loads((harness.TESTS / "symbols_bridge_v1.json").read_text())
        built = [
            harness.record(
                "Demo", "JSON", record["kind"], record["name"], record["signature"],
                record["file"], V1_SOURCE, public=True,
            )
            for record in expected
        ]
        self.assertEqual(built, expected)


if __name__ == "__main__":
    unittest.main()
