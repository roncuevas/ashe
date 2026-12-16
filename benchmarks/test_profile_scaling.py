import unittest
import argparse

from profile_scaling import parse_sizes, scaling_fixture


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


if __name__ == "__main__":
    unittest.main()
