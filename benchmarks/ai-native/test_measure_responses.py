import unittest

import measure_responses as subject
import response_analysis
import response_oracle


def rows(values):
    return {"samples": [{"wall_ns": value, "peak_rss": value} for value in values]}


def record(name):
    return {"id": f"P.m#function:{name}", "package": "P", "module": "m", "kind": "function",
            "namespace": "value", "name": name, "visibility": "private", "signature": f"fn {name}()",
            "abi": None, "library": None, "file": "Sources/m.ashe",
            "range": {"start": 0, "end": 9}, "location": {"line": 1, "column": 1}}


LISTING = {"schemaVersion": 1, "command": "symbols", "success": True,
           "symbols": [record("a"), record("é")]}


class MeasureResponses(unittest.TestCase):
    def test_comparisons_are_paired_by_round(self):
        timed = {"a": rows([2, 30, 8]), "b": rows([1, 10, 2])}
        result = response_analysis.paired(timed, "a", "b")
        self.assertEqual((result["ratio"], result["delta"]), (3, 6))
        self.assertTrue(2 <= result["ratio_ci95"][0] <= result["ratio_ci95"][1] <= 4)

    def test_an_interval_over_the_limit_is_not_a_verdict(self):
        verdict = lambda low, high: response_analysis.classify([("x", low, [low, high])], 1.05)["met"]
        self.assertEqual([verdict(1.0, 1.04), verdict(1.06, 1.1), verdict(1.0, 1.1)], [True, False, None])

    def test_the_text_of_a_listing_is_the_specified_one(self):
        self.assertEqual(
            response_oracle.text(LISTING),
            "ashe-text 1 symbols 1\n@ P m Sources/m.ashe\n"
            "function a private 0 9 1 1 fn a()\nfunction é private 0 9 1 1 fn é()\n")

    def test_the_oracle_rejects_a_response_that_drops_records(self):
        for fmt in ("json", "json-min", "text"):
            whole = response_oracle.render(fmt, LISTING)
            response_oracle.verify(fmt, LISTING, whole)
            short = response_oracle.budgeted(LISTING, 10_000, 1)
            with self.assertRaises(AssertionError):
                response_oracle.verify(fmt, LISTING, response_oracle.render(fmt, short), 10_000)
            limit = len(response_oracle.render(fmt, response_oracle.budgeted(LISTING, 999, 1)))
            response_oracle.verify(
                fmt, LISTING, response_oracle.render(fmt, response_oracle.budgeted(LISTING, limit, 1)), limit)

    def test_the_budget_variant_is_the_only_one_with_a_limit(self):
        argv = subject.command("bin", "root", "symbols", [], "text", 7)
        self.assertEqual(argv[1:], ["symbols", "--format", "text", "root", "--max-response", "7"])
        self.assertNotIn("--max-response", subject.command("bin", "root", "types", [], "json", None))


if __name__ == "__main__":
    unittest.main()
