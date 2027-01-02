import importlib.util
from pathlib import Path
import tempfile
import unittest


RUN_PATH = Path(__file__).with_name("allocations.py")
SPEC = importlib.util.spec_from_file_location("query_allocations", RUN_PATH)
assert SPEC and SPEC.loader
allocations = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(allocations)

class FixtureTests(unittest.TestCase):
    def test_fixture_has_requested_files_and_declarations(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary) / "project"
            digest = allocations.write_fixture(root, 2, 3)
            self.assertEqual(len(digest), 64)
            self.assertEqual(
                (root / "Sources/file00001.ashe").read_text(),
                "".join(
                    f"public fn symbol00001_{item:02}() -> Int {{ return {item} }}\n"
                    for item in range(3)
                ),
            )


class ProbeTests(unittest.TestCase):
    def test_accepts_expected_query_output(self):
        result = allocations.parse_probe(
            0,
            '{"root_matches":true,"operation":"symbols","items":30,"fingerprint":"abc",'
            '"elapsed_ns":10,"allocations":12,"requested_bytes":120,"answer_drop_ns":3,"snapshot_drop_ns":4}\n',
            "",
            {"root_matches": True, "operation": "symbols", "items": 30},
        )
        self.assertEqual(result["allocations"], 12)

    def test_accepts_complete_package_symbol_query_metrics(self):
        result = allocations.parse_probe(
            0,
            '{"root_matches":true,"operation":"package-symbols","items":30,"fingerprint":"abc",'
            '"elapsed_ns":10,"allocations":12,"requested_bytes":120,"answer_drop_ns":3,"snapshot_drop_ns":0}\n',
            "",
            {"root_matches": True, "operation": "package-symbols", "items": 30},
        )
        self.assertEqual(result["snapshot_drop_ns"], 0)

    def test_rejects_changed_query_output_and_stderr(self):
        with self.assertRaisesRegex(RuntimeError, "items mismatch"):
            allocations.parse_probe(
                0,
                '{"root_matches":true,"operation":"symbols","items":29,"elapsed_ns":10,'
                '"allocations":12,"requested_bytes":120,"answer_drop_ns":3,"snapshot_drop_ns":4}',
                "",
                {"items": 30},
            )
        with self.assertRaisesRegex(RuntimeError, "stderr"):
            allocations.parse_probe(0, "{}", "warning", {})

    def test_pairs_baseline_and_candidate_by_pair_id(self):
        samples = []
        for pair, baseline, candidate in ((0, 12, 9), (1, 20, 17)):
            for variant, count in (("baseline", baseline), ("candidate", candidate)):
                samples.append({
                    "pair": pair,
                    "variant": variant,
                    "elapsed_ns": count,
                    "allocations": count,
                    "requested_bytes": count,
                    "answer_drop_ns": count,
                    "snapshot_drop_ns": count,
                    "rss_max_bytes": count,
                })
        self.assertEqual(allocations.paired_deltas(samples)[0]["allocations"], -3)


if __name__ == "__main__":
    unittest.main()
