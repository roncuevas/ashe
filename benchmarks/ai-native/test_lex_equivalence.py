import unittest

import lex_equivalence


class SummaryTest(unittest.TestCase):
    def test_accepts_totals_that_add_up(self):
        self.assertEqual(
            lex_equivalence.summary("identical: 2 valid, 3 invalid\n", 5),
            {"valid": 2, "invalid": 3},
        )

    def test_rejects_missing_extra_or_short_output(self):
        for text in (
            "",
            "identical: 2 valid, 2 invalid\n",
            "identical: 2 valid, 3 invalid\nmore\n",
        ):
            with self.subTest(text=text), self.assertRaises(RuntimeError):
                lex_equivalence.summary(text, 5)


if __name__ == "__main__":
    unittest.main()
