import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import measure_symbols  # noqa: E402


class ExpectedOutputTests(unittest.TestCase):
    def test_expected_documents_list_every_declaration(self):
        counts = {name: len(json.loads(out)["symbols"]) for name, out in measure_symbols.expected_outputs().items()}
        self.assertEqual(counts, {"small": 4, "medium": 5, "large": 961})

    def test_successful_but_empty_output_is_rejected(self):
        with tempfile.TemporaryDirectory() as d:
            stub = Path(d) / "ashe"
            stub.write_text('#!/bin/sh\necho \'{"success":true,"symbols":[]}\'\n')
            stub.chmod(0o755)
            with self.assertRaisesRegex(RuntimeError, "mismatch"):
                measure_symbols.main(["--binary", str(stub), "--output", str(Path(d) / "out.json")])
            self.assertFalse((Path(d) / "out.json").exists())

    def test_sample_with_wrong_stdout_is_rejected(self):
        sample = {"returncode": 0, "stdout": "other\n", "stderr": ""}
        with self.assertRaisesRegex(RuntimeError, "unexpected output"):
            measure_symbols.mcl.require_exact(sample, ["ashe"], "Checked x\n")


if __name__ == "__main__":
    unittest.main()
