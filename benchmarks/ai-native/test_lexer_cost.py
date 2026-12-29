import os
import subprocess
import tempfile
import unittest

import lexer_cost


class RunTest(unittest.TestCase):
    def probe(self, body):
        with tempfile.NamedTemporaryFile("w", delete=False) as script:
            script.write(f"#!/bin/sh\n{body}\n")
        os.chmod(script.name, 0o755)
        self.addCleanup(os.remove, script.name)
        return lexer_cost.run(script.name, "input", 1, 7)

    def test_keeps_a_sample_with_the_expected_count(self):
        self.assertEqual(self.probe("echo '123 7'")[:2], (123, 7))

    def test_rejects_a_wrong_count_a_diagnostic_extra_output_and_a_failure(self):
        for body in (
            "echo '1 0'",
            "echo '123 7'; echo warning >&2",
            "echo '123 7'; echo more",
            "echo 'x 7'",
            "echo '123 7'; exit 1",
        ):
            with self.subTest(body=body), self.assertRaises(RuntimeError):
                self.probe(body)


class ProvenanceTest(unittest.TestCase):
    def test_records_revisions_compiler_and_hashes(self):
        with tempfile.TemporaryDirectory() as inputs:
            lexer_cost.write_inputs(inputs)
            built = lexer_cost.provenance("HEAD", "HEAD", "stable", inputs)
            self.assertEqual(len(built["revisions"]["baseline"]), 40)
            self.assertIn("release:", built["rustc"])
            self.assertEqual(sorted(built["inputs"]), ["200k", "20k", "2m"])
            self.assertEqual(len(built["probe_sources"]), 2)
            with self.assertRaises(subprocess.CalledProcessError):
                lexer_cost.provenance("no-such-revision", "HEAD", "stable", inputs)


if __name__ == "__main__":
    unittest.main()
