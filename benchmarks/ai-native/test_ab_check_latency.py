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


class ContextTests(unittest.TestCase):
    def test_context_asks_about_the_same_declaration_with_a_budget(self):
        symbol = {"id": "Hub.main#function:hub"}
        command = ab.query_command("ashe", "context", Path("p"), symbol)
        self.assertEqual(command[-4:], ["--symbol", symbol["id"], "--budget", str(ab.CONTEXT_BUDGET)])

    def test_the_hub_is_declared_first_and_used_by_the_others(self):
        source = ab.hub_project(3)["Sources/main.ashe"]
        self.assertTrue(source.startswith("fn hub("))
        self.assertEqual(source.count("return hub("), 3)


class SameBinaryTests(unittest.TestCase):
    def _binaries(self, directory: str, first: str, second: str) -> dict:
        paths = {"baseline": Path(directory) / "a", "candidate": Path(directory) / "b"}
        paths["baseline"].write_text(first)
        paths["candidate"].write_text(second)
        return paths

    def test_two_different_builds_are_compared(self):
        with tempfile.TemporaryDirectory() as d:
            hashes = ab.binary_hashes(self._binaries(d, "one", "two"), same_binary=False)
            self.assertNotEqual(hashes["baseline"], hashes["candidate"])

    def test_an_undeclared_copy_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            paths = self._binaries(d, "one", "one")
            with self.assertRaises(ValueError):
                ab.binary_hashes(paths, same_binary=False)
            with self.assertRaises(SystemExit):
                ab.main(["--baseline", str(paths["baseline"]), "--candidate", str(paths["candidate"]),
                         "--output", str(Path(d) / "out.json")])
            self.assertFalse((Path(d) / "out.json").exists())

    def test_a_declared_control_must_be_identical(self):
        with tempfile.TemporaryDirectory() as d:
            ab.binary_hashes(self._binaries(d, "one", "one"), same_binary=True)
            with self.assertRaises(ValueError):
                ab.binary_hashes(self._binaries(d, "one", "two"), same_binary=True)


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
