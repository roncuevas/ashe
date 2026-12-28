import unittest

from benchmarks.cleanup_fixtures import calls, drop_sites_by_path
from benchmarks.measure_cleanup_scaling import classify, summarize, time_report
from benchmarks.tabulate_cleanup import tables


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

    def test_tables_report_censored_and_unattempted_cases(self):
        def case(number, size, status, **extra):
            return {"type": "diagnostic", "case": number, "workload": "w", "size": size,
                    "live": 0, "profile": "debug", "status": status, **extra}

        ir = {"bytes": 1, "blocks": 1, "instructions": 1, "suspend_points": 0,
              "drop_sites": 1, "drop_sites_by_path": {}}
        text = tables([
            case(0, 100, "censored_process_memory", llvm=ir),
            case(1, 200, "not_attempted_after_censored_smaller_size"),
        ])
        self.assertIn("n=100 live=0 debug: censored_process_memory", text)
        self.assertIn("n=200 live=0 debug: not_attempted_after_censored_smaller_size", text)
        self.assertIn("| w | debug | — | — | — | — |", text)

    def test_follow_up_tables_keep_censored_results(self):
        def build(kind, status, **extra):
            return {"type": kind, "workload": "w", "size": 400, "status": status,
                    "build_seconds": 2.0, "build_peak_rss_bytes": 2**20, **extra}

        extended = tables([build("extended", "censored_time", profile="release",
                                 llvm={"drop_sites": 7})])
        self.assertIn("| w | 400 | release | censored_time | 2.0 | 1 | 7 |", extended)
        compiled = tables([
            {"type": "variant", "workload": "w", "size": 400, "variant": "v", "drop_sites": 7, "bytes": 1024},
            build("compile", "censored_process_memory", optimization="-O0", variant="v"),
        ])
        self.assertIn("| 0 | censored_process_memory | censored_process_memory | 7 | 1 |", compiled)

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
