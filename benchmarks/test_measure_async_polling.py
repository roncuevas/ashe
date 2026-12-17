import unittest

from measure_async_polling import generated_source, inject_child_suspension


class AsyncPollingBenchmarkTests(unittest.TestCase):
    def test_generated_fixture_has_requested_fanout_and_exact_group_count(self) -> None:
        source = generated_source(fanout=3, groups=7)

        self.assertIn("while round < 7", source)
        self.assertEqual(source.count("async const child_"), 3)
        self.assertIn("print(round)", source)

    def test_synthetic_suspension_uses_generated_cleanup_and_end_blocks(self) -> None:
        llvm_ir = """define ptr @ashe_work() presplitcoroutine {
entry:
  br label %async.initial.resume.1
async.initial.resume.1:
  ret ptr null
async.destroy.2:
  ret void
async.end.3:
  ret ptr null
}
"""

        suspended = inject_child_suspension(llvm_ir)

        self.assertIn("call i8 @llvm.coro.suspend(token none, i1 false)", suspended)
        self.assertIn("label %async.end.3", suspended)
        self.assertIn("label %async.destroy.2", suspended)
        self.assertIn("benchmark.continue:", suspended)


if __name__ == "__main__":
    unittest.main()
