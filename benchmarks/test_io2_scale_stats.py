from __future__ import annotations

import importlib.util
from pathlib import Path
import unittest


MODULE_PATH = Path(__file__).parent / "io2-tokio-scale" / "run_ashe_e2e.py"
SPEC = importlib.util.spec_from_file_location("io2_scale_stats", MODULE_PATH)
assert SPEC is not None and SPEC.loader is not None
MODULE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MODULE)


class PercentileTests(unittest.TestCase):
    def test_bootstrap_interval_uses_central_95_percent_quantiles(self) -> None:
        values = list(range(200))
        self.assertEqual(MODULE.pct(values, 2.5), 5)
        self.assertEqual(MODULE.pct(values, 97.5), 194)


if __name__ == "__main__":
    unittest.main()
