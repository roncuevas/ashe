//! Statically linked operations shared by the task scheduler and coroutine backend.
//!
//! The `ptr` handle is the existing internal Future ABI. The default LLVM
//! implementation is deliberately small and direct so it can be inlined; the
//! synchronous-only module never emits this interface.

pub(super) const FUTURE_IS_COMPLETE: &str = "@ashe_runtime_future_is_complete";
pub(super) const FUTURE_POLL_ONCE: &str = "@ashe_runtime_future_poll_once";
pub(super) const FUTURE_RESUME: &str = "@ashe_runtime_future_resume";
pub(super) const FUTURE_DESTROY: &str = "@ashe_runtime_future_destroy";

pub(super) fn emit_interface(output: &mut String) {
    output.push_str(
        "define internal i1 @ashe_runtime_future_is_complete(ptr %future) alwaysinline {\nentry:\n  %complete = call i1 @llvm.coro.done(ptr %future)\n  ret i1 %complete\n}\n\n",
    );
    output.push_str(
        "define internal void @ashe_runtime_future_resume(ptr %future) alwaysinline {\nentry:\n  call void @llvm.coro.resume(ptr %future)\n  ret void\n}\n\n",
    );
    output.push_str(
        "define internal void @ashe_runtime_future_poll_once(ptr %future, ptr %group_pending) alwaysinline {\nentry:\n  %complete = call i1 @ashe_runtime_future_is_complete(ptr %future)\n  br i1 %complete, label %finished, label %resume\nresume:\n  call void @ashe_runtime_future_resume(ptr %future)\n  store i1 true, ptr %group_pending\n  ret void\nfinished:\n  ret void\n}\n\n",
    );
    output.push_str(
        "define internal void @ashe_runtime_future_destroy(ptr %future) alwaysinline {\nentry:\n  call void @llvm.coro.destroy(ptr %future)\n  ret void\n}\n\n",
    );
}
