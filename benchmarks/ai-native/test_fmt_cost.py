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

class ScheduleTest(unittest.TestCase):
    def test_every_round_holds_all_names_and_fewer_rounds_are_spread(self):
        runs = []

        def variant(name):
            def once():
                runs.append(name)
                return len(runs), 1.0

            return once

        samples = fmt_cost.interleaved(
            {name: variant(name) for name in ("many", "few")},
            {"many": 4, "few": 2},
            lambda: runs.append("round"),
        )
        self.assertEqual([len(samples[n]["ms"]) for n in ("many", "few")], [4, 2])
        rounds = " ".join(runs).split("round")[1:]
        self.assertEqual(len(rounds), fmt_cost.WARMUP + 4)
        self.assertEqual(
            [("few" in r, "many" in r) for r in rounds[fmt_cost.WARMUP :]],
            [(True, True), (False, True), (True, True), (False, True)],
        )


class ValidityTest(unittest.TestCase):
    def report(self, **changes):
        def row(*names):
            return {name: {"ms": [10.0, 10.1, 9.9, 10.0]} for name in names}

        report = {
            "power": [{"ac": True, "low_power": False}] * 2,
            "loads": [2.0, 3.0, 4.0],
            "fixture": row("check", "check-copy"),
            "files": {"a": row("parse", "parse-again", "format", "format-again")},
        }
        report.update(changes)
        return report

    def test_a_quiet_session_is_valid(self):
        self.assertEqual(fmt_cost.invalid_reasons(self.report()), [])

    def test_power_load_a_control_and_spread_each_invalidate(self):
        battery = self.report(power=[{"ac": False, "low_power": True}] * 2)
        loaded = self.report(loads=[2.0, 3.0, 9.0])
        control = self.report()
        control["files"]["a"]["format-again"] = {"ms": [11.0] * 4}
        spread = self.report()
        spread["files"]["a"]["format"] = {"ms": [6.0, 8.0, 12.0, 14.0]}
        spread["files"]["a"]["format-again"] = {"ms": [10.0] * 4}
        for report, expected in (
            (battery, "power"), (loaded, "load"), (control, "A/A"), (spread, "spread"),
        ):
            with self.subTest(expected=expected):
                reasons = fmt_cost.invalid_reasons(report)
                self.assertEqual([r.split(":")[0] for r in reasons], [expected])


if __name__ == "__main__":
    unittest.main()
