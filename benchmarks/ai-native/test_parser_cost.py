import os
import tempfile
import unittest

import parser_cost


def fake(directory, body):
    path = os.path.join(directory, "probe")
    with open(path, "w") as file:
        file.write("#!/bin/sh\n" + body + "\n")
    os.chmod(path, 0o755)
    return path


class ParserCostTests(unittest.TestCase):
    def test_inputs_are_deterministic_and_have_the_declared_counts(self):
        text, items = parser_cost.source("mixed", 3)
        self.assertEqual(text, parser_cost.source("mixed", 3)[0])
        self.assertEqual(items, 5)
        self.assertEqual(text.count("struct "), 3)
        self.assertEqual(text.count("print("), 3)
        self.assertEqual(parser_cost.source("control", 3)[1], 2)

    def test_only_the_unrunnable_baseline_is_skipped(self):
        self.assertTrue(parser_cost.skip_baseline("mixed", 100_000))
        self.assertFalse(parser_cost.skip_baseline("mixed", 10_000))
        self.assertFalse(parser_cost.skip_baseline("structs-calls", 100_000))
        self.assertFalse(parser_cost.skip_baseline("control", 100_000))

    @unittest.skipUnless(os.name == "posix" and os.uname().sysname == "Darwin", "wait4 RSS in bytes")
    def test_a_sample_needs_success_silence_and_the_expected_count(self):
        with tempfile.TemporaryDirectory() as directory:
            good = fake(directory, "echo 10 2 30 5")
            self.assertEqual(parser_cost.run(good, "x", 1, 5)[:3], (10, 2, 30))
            for body in ("echo 10 2 30 4", "echo 10 2 30", "echo 10 2 30 5; echo no >&2", "echo 10 2 30 5; exit 1"):
                with self.assertRaises(RuntimeError):
                    parser_cost.run(fake(directory, body), "x", 1, 5)


if __name__ == "__main__":
    unittest.main()
