import argparse
from pathlib import Path
import random
import unittest

from compare_generic_index import (
    paired_differences,
    paired_median_interval,
    parse_binary_spec,
    parse_source_hash,
)


class GenericIndexComparisonTests(unittest.TestCase):
    def test_binary_spec_requires_a_name_and_path(self):
        name, path = parse_binary_spec("vector=/tmp/ashe")
        self.assertEqual(name, "vector")
        self.assertEqual(path, Path("/tmp/ashe").resolve())
        with self.assertRaises(argparse.ArgumentTypeError):
            parse_binary_spec("/tmp/ashe")

    def test_source_hash_requires_exact_hex_digest(self):
        digest = "a" * 64
        self.assertEqual(parse_source_hash(f"vector={digest}"), ("vector", digest))
        with self.assertRaises(argparse.ArgumentTypeError):
            parse_source_hash("vector=bad")

    def test_paired_bootstrap_preserves_constant_delta(self):
        median, low, high = paired_median_interval(
            [0.01, 0.01, 0.01], random.Random(3), resamples=100
        )
        self.assertEqual((median, low, high), (0.01, 0.01, 0.01))

    def test_paired_differences_follow_round_identity_not_variant_order(self):
        rounds = [
            {"order": ["vector", "adaptive"], "seconds": {"vector": 1.0, "adaptive": 3.0}},
            {"order": ["adaptive", "vector"], "seconds": {"adaptive": 10.0, "vector": 9.0}},
        ]
        self.assertEqual(paired_differences(rounds, "vector", "adaptive"), [2.0, 1.0])


if __name__ == "__main__":
    unittest.main()
