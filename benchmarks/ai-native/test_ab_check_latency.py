import importlib.util
import statistics
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("ab_check_latency", HERE / "ab_check_latency.py")
ab = importlib.util.module_from_spec(spec)
spec.loader.exec_module(ab)


class BootstrapTests(unittest.TestCase):
    def test_interval_brackets_the_median_for_a_shifted_sample(self):
        values = [0.02 + 0.001 * (i % 7) for i in range(60)]
        lo, hi = ab.bootstrap_median_ci(values, iterations=2000)
        self.assertLessEqual(lo, statistics.median(values))
        self.assertGreaterEqual(hi, statistics.median(values))

    def test_interval_excludes_zero_for_a_clear_positive_shift(self):
        values = [1.0 + 0.01 * i for i in range(60)]
        lo, _ = ab.bootstrap_median_ci(values, iterations=2000)
        self.assertGreater(lo, 0)

    def test_interval_is_deterministic_for_the_same_seed(self):
        values = [0.1 * (i % 5) - 0.2 for i in range(60)]
        self.assertEqual(ab.bootstrap_median_ci(values, iterations=500),
                         ab.bootstrap_median_ci(values, iterations=500))


class QueryCommandTests(unittest.TestCase):
    def test_position_points_at_the_name_inside_the_declaration(self):
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / "a.ashe").write_text("// total\nfn total() {}\n")
            symbol = {"id": "P.a#function:total", "name": "total", "file": "a.ashe",
                      "range": {"start": 9, "end": 22}}
            command = ab.query_command("ashe", "references-position", Path(d), symbol)
            self.assertEqual(command[-4:], ["--file", "a.ashe", "--offset", "12"])
            self.assertEqual(ab.query_command("ashe", "references", Path(d), symbol)[-1], symbol["id"])


class ArgumentTests(unittest.TestCase):
    def test_rejects_zero_repeats(self):
        with tempfile.TemporaryDirectory() as d:
            binary = Path(d) / "ashe"
            binary.write_text("")
            with self.assertRaises(SystemExit):
                ab.main(["--baseline", str(binary), "--candidate", str(binary),
                         "--output", str(Path(d) / "out.json"), "--repeats", "0"])

    def test_rejects_missing_binary(self):
        with tempfile.TemporaryDirectory() as d:
            with self.assertRaises(SystemExit):
                ab.main(["--baseline", str(Path(d) / "missing"), "--candidate", str(Path(d) / "missing"),
                         "--output", str(Path(d) / "out.json")])


class HashTests(unittest.TestCase):
    def test_sha256_matches_known_value(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / "f"
            path.write_bytes(b"abc")
            self.assertEqual(ab.sha256_file(path),
                             "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")


if __name__ == "__main__":
    unittest.main()
