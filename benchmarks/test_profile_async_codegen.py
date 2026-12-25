from __future__ import annotations

import unittest

from benchmarks.profile_async_codegen import WORKLOADS, llvm_counts, source_for


class AsyncCodegenFixtureTests(unittest.TestCase):
    def test_each_workload_is_deterministic_and_uses_approved_syntax(self):
        for workload in WORKLOADS:
            with self.subTest(workload=workload):
                first = source_for(2, workload)
                self.assertEqual(first, source_for(2, workload))
                self.assertNotIn("let ", first)
                self.assertNotIn("=>", first)

    def test_taskgroup_fixture_has_one_child_and_await_per_operation(self):
        source = source_for(8, "taskgroup_await_all")
        self.assertEqual(source.count("async const child_"), 8)
        self.assertEqual(source.count("await child_"), 8)

    def test_nested_fixture_scales_depth_without_unrolling_leaf_fanout(self):
        source = source_for(16, "taskgroup_nested")
        self.assertEqual(source.count("async fn nested_"), 17)
        self.assertEqual(source.count("async const child ="), 16)

    def test_loop_fixture_keeps_one_static_await_site(self):
        source = source_for(64, "await_loop")
        self.assertEqual(source.count("await leaf(index)"), 1)
        self.assertIn("while index <= 64", source)

    def test_sequential_fixture_emits_one_await_per_item(self):
        source = source_for(4, "await_sequential")
        self.assertEqual(source.count("await leaf("), 4)
        self.assertIn("return 4", source)

    def test_llvm_counter_recognizes_functions_blocks_and_suspensions(self):
        llvm = b"""define void @f() {\nentry:\n  br label %done\ndone: ; preds = %entry\n  ret void\n}\ndeclare token @llvm.coro.suspend()\n"""
        counts = llvm_counts(llvm)
        self.assertEqual(counts["functions"], 1)
        self.assertEqual(counts["blocks"], 2)
        self.assertEqual(counts["instructions"], 2)
        self.assertEqual(counts["suspend_points"], 1)

    def test_llvm_counter_includes_arithmetic_and_phi_instructions(self):
        llvm = b"""define i32 @f(i32 %x) {
entry:
  %sum = add i32 %x, 2
  br label %done
done:
  %value = phi i32 [ %sum, %entry ]
  ret i32 %value
}
"""
        self.assertEqual(llvm_counts(llvm)["instructions"], 4)


if __name__ == "__main__":
    unittest.main()
