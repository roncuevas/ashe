import importlib.util
import sys
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("uuid_memory", HERE / "uuid_memory.py")
uuid_memory = importlib.util.module_from_spec(spec)
spec.loader.exec_module(uuid_memory)


def python(code: str) -> list[str]:
    return [sys.executable, "-c", code]


@unittest.skipUnless(hasattr(__import__("os"), "wait4"), "needs wait4")
class SampleTests(unittest.TestCase):
    def test_a_sample_with_the_expected_output_counts(self):
        self.assertGreater(uuid_memory.peak_mib(python("print('ok')"), b"ok\n"), 0)

    def test_other_output_stderr_or_failure_are_refused(self):
        for code in (
            "print('less')",
            "import sys; print('ok'); print('warning', file=sys.stderr)",
            "print('ok'); raise SystemExit(1)",
        ):
            with self.subTest(code=code), self.assertRaises(RuntimeError):
                uuid_memory.peak_mib(python(code), b"ok\n")


if __name__ == "__main__":
    unittest.main()
