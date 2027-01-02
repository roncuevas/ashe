//! Statically linked operations shared by the task scheduler and coroutine backend.
//!
//! The `ptr` handle is the existing internal Future ABI. The default LLVM
//! implementation is deliberately small and direct so it can be inlined; the
//! synchronous-only module never emits this interface.

/// Whether a module must be linked with the task runtime: it creates a task
/// queue, parks on one, or has a coroutine `main` that the runtime drives. The
/// interface below only defines helpers, so its mere presence does not count.
pub fn requires_io_runtime(llvm_ir: &str) -> bool {
    [
        "call ptr @ashe_io_queue_create",
        "call i1 @ashe_io_prepare_park(ptr",
        "call i32 @ashe_io_wait_root()",
    ]
    .iter()
    .any(|call| llvm_ir.contains(call))
}

pub(super) const FUTURE_IS_COMPLETE: &str = "@ashe_runtime_future_is_complete";
pub(super) const FUTURE_POLL_ONCE: &str = "@ashe_runtime_future_poll_once";
pub(super) const FUTURE_RESUME: &str = "@ashe_runtime_future_resume";
pub(super) const FUTURE_DESTROY: &str = "@ashe_runtime_future_destroy";

pub(super) fn emit_interface(output: &mut String, uses_io_runtime: bool) {
    output.push_str(
        "declare ptr @ashe_io_queue_create(i32)\ndeclare void @ashe_io_queue_destroy(ptr)\ndeclare void @ashe_io_queue_start(ptr, i32, ptr)\ndeclare void @ashe_io_queue_enter(ptr, i32)\ndeclare i32 @ashe_io_queue_next(ptr)\ndeclare void @ashe_io_queue_finish(ptr, i32, i32)\ndeclare void @ashe_io_queue_finish_current(i32)\ndeclare void @ashe_io_request_cancel_current()\ndeclare void @ashe_io_select_frame_current(ptr)\ndeclare i32 @ashe_io_queue_wait_current()\ndeclare i1 @ashe_io_prepare_park(ptr, ptr)\ndeclare i32 @ashe_io_wait_root()\ndeclare void @ashe_io_queue_finish_frame(ptr, ptr, i32)\ndeclare void @ashe_io_resume_begin(ptr, ptr)\ndeclare void @ashe_io_resume_end(ptr)\ndeclare ptr @ashe_io_current_queue()\n\n",
    );
    output.push_str(
        "define internal i1 @ashe_runtime_future_is_complete(ptr %future) alwaysinline {\nentry:\n  %complete = call i1 @llvm.coro.done(ptr %future)\n  ret i1 %complete\n}\n\n",
    );
    output.push_str(
        "define internal void @ashe_runtime_future_resume(ptr %future) alwaysinline {\nentry:\n  %resume.context = alloca { ptr, ptr, i32, i1, ptr, i32, i1 }, align 8\n  call void @ashe_io_resume_begin(ptr %future, ptr %resume.context)\n  call void @llvm.coro.resume(ptr %future)\n  call void @ashe_io_resume_end(ptr %resume.context)\n  %queue.slot = getelementptr { ptr, ptr, i32, i1, ptr, i32, i1 }, ptr %resume.context, i32 0, i32 4\n  %queue = load ptr, ptr %queue.slot\n  %complete = call i1 @ashe_runtime_future_is_complete(ptr %future)\n  %status = zext i1 %complete to i32\n  call void @ashe_io_queue_finish_frame(ptr %queue, ptr %future, i32 %status)\n  ret void\n}\n\n",
    );
    output.push_str(
        "define internal void @ashe_runtime_future_poll_once(ptr %future, ptr %queue, i32 %slot) alwaysinline {\nentry:\n  %complete = call i1 @ashe_runtime_future_is_complete(ptr %future)\n  br i1 %complete, label %finished, label %resume\nresume:\n  call void @ashe_runtime_future_resume(ptr %future)\n  ret void\nfinished:\n  call void @ashe_io_queue_finish_frame(ptr %queue, ptr %future, i32 1)\n  ret void\n}\n\n",
    );
    output.push_str(
        if uses_io_runtime {
            "declare void @ashe_io_frame_destroying(ptr)\ndefine internal void @ashe_runtime_future_destroy(ptr %future) alwaysinline {\nentry:\n  call void @ashe_io_frame_destroying(ptr %future)\n  call void @llvm.coro.destroy(ptr %future)\n  ret void\n}\n\n"
        } else {
            "define internal void @ashe_runtime_future_destroy(ptr %future) alwaysinline {\nentry:\n  call void @llvm.coro.destroy(ptr %future)\n  ret void\n}\n\n"
        },
    );
}
