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


class SummaryTests(unittest.TestCase):
    def test_bridge_profile_is_unavailable_when_bridge_metrics_are_off(self) -> None:
        report = {
            "owner_span_ns": 10,
            "wake_drain_ns": [],
            "wake_resume_ns": [],
            "provider_start_to_poll_ns": [],
            "bridge_metrics_enabled": False,
            "runtime_diagnostics_enabled": True,
            "profile_metrics": [0] * 7,
            "runtime_metrics": [0] * 20,
            "peak_rss_bytes": 1,
            "process_cpu_ns": 1,
            "operations": 1,
            "completed": 1,
            "admission_rejected": 0,
            "wake_resume_count": 1,
            "wrong_thread_resumes": 0,
            "handles_released": 1,
        }
        row = {
            "mode": "concurrent",
            "operations": 1,
            "consumer_report": report,
            "process_run_ns": 1,
            "ashe_compile_emit_ns": 1,
            "compile_link_ns": 1,
            "archive_bytes": 1,
            "archive_sha256": "test",
            "consumer_sha256": "test",
            "consumer_bytes": 1,
        }

        summary = MODULE.summarize([row])[0]

        self.assertIsNone(summary["bridge_profile_p50"])
        self.assertIsNotNone(summary["runtime_profile_p50"])


if __name__ == "__main__":
    unittest.main()
