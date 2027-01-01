"""The AI-5.2b harness must not take the tool's word for its result."""

import importlib.util
import json
import unittest
from pathlib import Path

PATH = Path(__file__).resolve().parent / "ai-native" / "representations" / "measure_edit.py"
SPEC = importlib.util.spec_from_file_location("measure_edit", PATH)
measure_edit = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(measure_edit)

SOURCE = f"fn a() {{\n    {measure_edit.EDITED}\n}}\n\nfn b() {{\n    {measure_edit.EDITED}\n}}\n".encode()


def response(**changes):
    expected = measure_edit.edited(SOURCE, [1])
    fields = {"status": "applied", "source": expected.decode(), "digestBefore": measure_edit.digest(SOURCE),
              "digestAfter": measure_edit.digest(expected), "removedComments": [], "adjustments": [],
              "changed": [{"operation": 0, "firstLine": 6, "lastLine": 6}]}
    return json.dumps({**fields, **changes}).encode()


class ExpectedResult(unittest.TestCase):
    def test_only_the_named_occurrence_changes(self):
        expected = measure_edit.edited(SOURCE, [1]).decode().splitlines()
        self.assertEqual(expected[1].strip(), measure_edit.EDITED)
        self.assertEqual(expected[5].strip(), measure_edit.NEW)
        measure_edit.verify_applied(response(), SOURCE, [1])

    def test_a_wrong_result_stops_the_run(self):
        wrong = [b'{"status":"applied"}', response(source=SOURCE.decode()), response(digestAfter="sha256:0"),
                 response(changed=[]), response(status="rejected")]
        for output in wrong:
            with self.subTest(output=output[:60]), self.assertRaises(SystemExit):
                measure_edit.verify_applied(output, SOURCE, [1])

    def test_a_view_must_show_the_file(self):
        path = Path("x.ashe")
        head = f"file: {path}\ndigest: {measure_edit.digest(SOURCE)}\n"
        view = head + "".join(f"\t{line}\n" for line in SOURCE.decode().split("\n")[:-1])
        measure_edit.verify_view(view.encode(), path, SOURCE, whole=True)
        with self.assertRaises(SystemExit):
            measure_edit.verify_view((head + "\tfn other() {\n").encode(), path, SOURCE, whole=False)


if __name__ == "__main__":
    unittest.main()
