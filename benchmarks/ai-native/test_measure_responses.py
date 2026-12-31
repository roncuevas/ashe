import unittest

import measure_responses as subject


def rows(values):
    return {"samples": [{"wall_ns": value, "peak_rss": value} for value in values]}


class MeasureResponses(unittest.TestCase):
    def test_ratio_is_paired_by_round(self):
        timed = {"a": rows([2, 30, 8]), "b": rows([1, 10, 2])}
        self.assertEqual(subject.ratio(timed, "a", "b"), 3)

    def test_the_budget_variant_is_the_only_one_with_a_limit(self):
        argv = subject.command("bin", "root", "symbols", [], "text", 7)
        self.assertEqual(argv[1:], ["symbols", "--format", "text", "root", "--max-response", "7"])
        self.assertNotIn("--max-response", subject.command("bin", "root", "types", [], "json", None))


if __name__ == "__main__":
    unittest.main()
