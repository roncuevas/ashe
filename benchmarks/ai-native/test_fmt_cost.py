import sys
import unittest

import fmt_cost


class SampleTest(unittest.TestCase):
    def run_python(self, code):
        return fmt_cost.sample([sys.executable, "-c", code], lambda out: out == b"ok\n")

    def test_keeps_a_quiet_successful_run_with_the_expected_output(self):
        elapsed, rss, stdout = self.run_python("print('ok')")
        self.assertEqual(stdout, b"ok\n")
        self.assertGreater(elapsed, 0)
        self.assertGreater(rss, 0)

    def test_rejects_other_output_a_diagnostic_and_a_failure(self):
        for code in (
            "print('other')",
            "import sys; print('ok'); print('x', file=sys.stderr)",
            "import sys; print('ok'); sys.exit(1)",
        ):
            with self.subTest(code=code), self.assertRaises(RuntimeError):
                self.run_python(code)


if __name__ == "__main__":
    unittest.main()
