import unittest
import argparse

from profile_scaling import generic_fixture, parse_sizes, parse_workloads, scaling_fixture


class ProfileScalingTests(unittest.TestCase):
    def test_fixture_scales_source_and_expected_result(self):
        small_source, small_output = scaling_fixture(4)
        large_source, large_output = scaling_fixture(16)

        self.assertLess(len(small_source), len(large_source))
        self.assertEqual(small_output, "6\n")
        self.assertEqual(large_output, "120\n")
        self.assertEqual(small_source.count("total = total + value_"), 4)
        self.assertEqual(large_source.count("total = total + value_"), 16)

    def test_sizes_must_increase_without_duplicates(self):
        self.assertEqual(parse_sizes("16,64,256"), (16, 64, 256))
        with self.assertRaises(argparse.ArgumentTypeError):
            parse_sizes("64,16")
        with self.assertRaises(argparse.ArgumentTypeError):
            parse_sizes("16,16")

    def test_generic_fixture_creates_distinct_type_specializations(self):
        source, expected = scaling_fixture(4, "generic_specializations")

        self.assertEqual(source.count("struct Value_"), 4)
        self.assertEqual(source.count("identity(Value_"), 4)
        self.assertEqual(expected, "generic=4\n")

    def test_generic_fixtures_cover_unique_and_reused_specializations(self):
        unique, _ = generic_fixture(20, "generic_unique")
        one_type, _ = generic_fixture(20, "generic_reuse_one")
        mixed, _ = generic_fixture(20, "generic_reuse_ten_percent")

        self.assertEqual(unique.count("struct Value_"), 20)
        self.assertEqual(unique.count("identity(Value_"), 20)
        self.assertEqual(one_type.count("struct Value_"), 1)
        self.assertEqual(one_type.count("identity(Value_"), 20)
        self.assertEqual(mixed.count("struct Value_"), 2)
        self.assertEqual(mixed.count("identity(Value_"), 20)

    def test_workload_names_are_checked(self):
        self.assertEqual(parse_workloads("generic_unique,generic_reuse_one"), (
            "generic_unique",
            "generic_reuse_one",
        ))
        with self.assertRaises(argparse.ArgumentTypeError):
            parse_workloads("generic_unique,unknown")


if __name__ == "__main__":
    unittest.main()
