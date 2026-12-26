"""Tests for the canonical-to-compact reduction decomposition."""

import unittest

import savings_analysis as sa


def rec(task, variant, count, language="ashe", tokenizer="tiktoken:0.14.0:cl100k_base:x"):
    return {"tokenizer_id": tokenizer, "language": language, "task": task,
            "variant": variant, "token_count": count}


class ReductionMathTests(unittest.TestCase):
    def test_reduction_is_fractional_saving(self):
        self.assertAlmostEqual(sa.reduction(100, 80), 0.20)

    def test_zero_canonical_is_rejected(self):
        with self.assertRaises(ValueError):
            sa.reduction(0, 5)

    def test_unweighted_mean_differs_from_token_weighted(self):
        records = []
        # Five tasks: one large task saves little, four small ones save a lot.
        counts = {"summary": (1000, 990), "invoice": (10, 5), "generics": (10, 5),
                  "array_copy": (10, 5), "protocols": (10, 5)}
        for task, (canonical, compact) in counts.items():
            records += [rec(task, "canonical", canonical), rec(task, "compact", compact)]
        table = sa.index(records)
        result = sa.aggregations(table, "tiktoken:0.14.0:cl100k_base:x", "ashe")
        self.assertAlmostEqual(result["unweighted_mean"], (0.01 + 4 * 0.5) / 5)
        self.assertAlmostEqual(result["token_weighted"], 1 - 1010 / 1040)
        self.assertNotAlmostEqual(result["unweighted_mean"], result["token_weighted"])

    def test_duplicate_record_is_rejected(self):
        with self.assertRaises(ValueError):
            sa.index([rec("summary", "canonical", 1), rec("summary", "canonical", 2)])


class CommittedSnapshotTests(unittest.TestCase):
    """Positive check of the headline figure against the committed snapshot."""

    @classmethod
    def setUpClass(cls):
        import json
        records = json.loads(sa.SNAPSHOT.read_text(encoding="utf-8"))["records"]
        cls.table = sa.index(records)
        cls.headline = next(k[0] for k in cls.table if sa.tokenizer_label(k[0]) == "cl100k_base")

    def test_headline_is_17_6_percent(self):
        value = sa.aggregations(self.table, self.headline, "ashe")["unweighted_mean"]
        self.assertAlmostEqual(value * 100, 17.56, places=1)

    def test_token_weighted_value_is_reported_separately(self):
        value = sa.aggregations(self.table, self.headline, "ashe")["token_weighted"]
        self.assertAlmostEqual(value * 100, 15.7, places=1)

    def test_ashe_has_largest_mean_of_all_languages(self):
        means = {lang: sa.aggregations(self.table, self.headline, lang)["unweighted_mean"]
                 for lang in {k[1] for k in self.table}}
        self.assertEqual(max(means, key=means.get), "ashe")


if __name__ == "__main__":
    unittest.main()
