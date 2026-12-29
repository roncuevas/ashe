import os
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


if __name__ == "__main__":
    unittest.main()
