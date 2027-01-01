import importlib.util
from pathlib import Path
import subprocess
import unittest


RUN_PATH = Path(__file__).with_name("run.py")
SPEC = importlib.util.spec_from_file_location("package_probe_run", RUN_PATH)
assert SPEC and SPEC.loader
run = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(run)


class RequireCleanProbeTests(unittest.TestCase):
    def test_accepts_success_without_stderr(self):
        result = subprocess.CompletedProcess([], 0, "output", "")
        run.require_clean_probe(result, "test probe")

    def test_rejects_unexpected_stderr(self):
        result = subprocess.CompletedProcess([], 0, "output", "diagnostic\n")
        with self.assertRaisesRegex(RuntimeError, "wrote to stderr"):
            run.require_clean_probe(result, "test probe")

    def test_reports_probe_failure(self):
        result = subprocess.CompletedProcess([], 2, "partial", "failed\n")
        with self.assertRaisesRegex(RuntimeError, r"failed \(2\)"):
            run.require_clean_probe(result, "test probe")


if __name__ == "__main__":
    unittest.main()
