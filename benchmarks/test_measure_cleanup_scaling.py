import unittest

from benchmarks.cleanup_fixtures import calls, drop_sites_by_path
from benchmarks.measure_cleanup_scaling import classify, summarize, time_report


class CleanupScalingTests(unittest.TestCase):
    def test_factorial_fixtures_differ_only_in_the_requested_factor(self):
        owned = calls(3, is_async=True, throws=True, owned=True)
        control = calls(3, is_async=True, throws=True, owned=False)
        self.assertEqual(owned.count("try await g("), 3)
        self.assertEqual(owned.replace("Array<Int>", "Int").replace("return [i]", "return i"), control)
        self.assertNotIn("throw", calls(3, is_async=True, throws=False, owned=True))
        self.assertEqual(calls(2, is_async=True, throws=False, owned=False, live=4).count("= v("), 4)

    def test_drop_sites_are_attributed_past_drop_guards(self):
        ir = "define void @f() {\nawait.cleanup.3:\ndrop.live.4:\n  call void @ashe_drop_0(ptr %v)\n}\n"
        self.assertEqual(drop_sites_by_path(ir), {"await.cleanup": 1})

    def test_limits_are_classified_apart_from_vm_oom(self):
        none = {"oom": 0, "oom_kill": 0}
        self.assertEqual(classify(124, "", none, none), "censored_time")
        self.assertEqual(classify(1, "", none, {"oom": 1, "oom_kill": 1}), "censored_container_memory")
        self.assertEqual(classify(1, "", none, {"oom": 0, "oom_kill": 1}), "vm_global_oom")
        self.assertEqual(classify(1, "LLVM ERROR: out of memory", none, none), "censored_process_memory")
        self.assertEqual(classify(1, "syntax error", none, none), "failed")

    def test_summary_excludes_censored_samples(self):
        def sample(seconds, status="ok"):
            return {"type": "sample", "case": 0, "status": status, "build_seconds": seconds,
                    "build_peak_rss_bytes": 1, "run_seconds": 1, "run_peak_rss_bytes": 1,
                    "stages_ns": {"parse": seconds * 10}}

        summary = summarize([sample(3), sample(1), sample(2), sample(999, "censored_time")])[0]
        self.assertEqual((summary["n"], summary["not_ok"]), (3, 1))
        self.assertEqual(summary["build_seconds"], (2, 3))
        self.assertEqual(summary["parse_ns"][0], 20)

    def test_time_report_reads_the_wall_column_of_the_first_job(self):
        text = ("   0.1000 ( 5.0%)   0.2000 ( 9.0%)  CoroSplitPass\n  Clang time report\n"
                "   9.0000 ( 5.0%)   9.0000 ( 9.0%)  OtherJobPass\n")
        self.assertEqual(time_report(text), {"CoroSplitPass": 0.2})


if __name__ == "__main__":
    unittest.main()
