mod common;

use common::SourceFile;
use std::process::Command;

#[test]
fn benchmark_fixtures_produce_their_expected_output() {
    let fixtures = [
        (
            "core",
            include_str!("../../../benchmarks/fixtures/ashe/core.ashe"),
            include_str!("../../../benchmarks/fixtures/ashe/core.stdout"),
        ),
        (
            "collections",
            include_str!("../../../benchmarks/fixtures/ashe/collections.ashe"),
            include_str!("../../../benchmarks/fixtures/ashe/collections.stdout"),
        ),
        (
            "errors",
            include_str!("../../../benchmarks/fixtures/ashe/errors.ashe"),
            include_str!("../../../benchmarks/fixtures/ashe/errors.stdout"),
        ),
        (
            "performance",
            include_str!("../../../benchmarks/fixtures/ashe/performance.ashe"),
            include_str!("../../../benchmarks/fixtures/ashe/performance.stdout"),
        ),
        (
            "async_cold",
            include_str!("../../../benchmarks/fixtures/ashe/async_cold.ashe"),
            include_str!("../../../benchmarks/fixtures/ashe/async_cold.stdout"),
        ),
        (
            "async_cold_sync_baseline",
            include_str!("../../../benchmarks/fixtures/ashe/async_cold_sync_baseline.ashe"),
            include_str!("../../../benchmarks/fixtures/ashe/async_cold_sync_baseline.stdout"),
        ),
        (
            "async_await",
            include_str!("../../../benchmarks/fixtures/ashe/async_await.ashe"),
            include_str!("../../../benchmarks/fixtures/ashe/async_await.stdout"),
        ),
        (
            "async_await_sync_baseline",
            include_str!("../../../benchmarks/fixtures/ashe/async_await_sync_baseline.ashe"),
            include_str!("../../../benchmarks/fixtures/ashe/async_await_sync_baseline.stdout"),
        ),
        (
            "async_taskgroup",
            include_str!("../../../benchmarks/fixtures/ashe/async_taskgroup.ashe"),
            include_str!("../../../benchmarks/fixtures/ashe/async_taskgroup.stdout"),
        ),
        (
            "async_taskgroup_sync_baseline",
            include_str!("../../../benchmarks/fixtures/ashe/async_taskgroup_sync_baseline.ashe"),
            include_str!("../../../benchmarks/fixtures/ashe/async_taskgroup_sync_baseline.stdout"),
        ),
        (
            "async_task",
            include_str!("../../../benchmarks/fixtures/ashe/async_task.ashe"),
            include_str!("../../../benchmarks/fixtures/ashe/async_task.stdout"),
        ),
        (
            "async_task_sync_baseline",
            include_str!("../../../benchmarks/fixtures/ashe/async_task_sync_baseline.ashe"),
            include_str!("../../../benchmarks/fixtures/ashe/async_task_sync_baseline.stdout"),
        ),
        (
            "async_group_return",
            include_str!("../../../benchmarks/fixtures/ashe/async_group_return.ashe"),
            include_str!("../../../benchmarks/fixtures/ashe/async_group_return.stdout"),
        ),
        (
            "async_group_return_sync_baseline",
            include_str!("../../../benchmarks/fixtures/ashe/async_group_return_sync_baseline.ashe"),
            include_str!(
                "../../../benchmarks/fixtures/ashe/async_group_return_sync_baseline.stdout"
            ),
        ),
        (
            "async_group_break",
            include_str!("../../../benchmarks/fixtures/ashe/async_group_break.ashe"),
            include_str!("../../../benchmarks/fixtures/ashe/async_group_break.stdout"),
        ),
        (
            "async_group_break_sync_baseline",
            include_str!("../../../benchmarks/fixtures/ashe/async_group_break_sync_baseline.ashe"),
            include_str!(
                "../../../benchmarks/fixtures/ashe/async_group_break_sync_baseline.stdout"
            ),
        ),
        (
            "async_group_continue",
            include_str!("../../../benchmarks/fixtures/ashe/async_group_continue.ashe"),
            include_str!("../../../benchmarks/fixtures/ashe/async_group_continue.stdout"),
        ),
        (
            "async_group_continue_sync_baseline",
            include_str!(
                "../../../benchmarks/fixtures/ashe/async_group_continue_sync_baseline.ashe"
            ),
            include_str!(
                "../../../benchmarks/fixtures/ashe/async_group_continue_sync_baseline.stdout"
            ),
        ),
        (
            "async_caught_error",
            include_str!("../../../benchmarks/fixtures/ashe/async_caught_error.ashe"),
            include_str!("../../../benchmarks/fixtures/ashe/async_caught_error.stdout"),
        ),
        (
            "async_caught_error_sync_baseline",
            include_str!("../../../benchmarks/fixtures/ashe/async_caught_error_sync_baseline.ashe"),
            include_str!(
                "../../../benchmarks/fixtures/ashe/async_caught_error_sync_baseline.stdout"
            ),
        ),
        (
            "async_replay_failure",
            include_str!("../../../benchmarks/fixtures/ashe/async_replay_failure.ashe"),
            include_str!("../../../benchmarks/fixtures/ashe/async_replay_failure.stdout"),
        ),
        (
            "async_replay_failure_sync_baseline",
            include_str!(
                "../../../benchmarks/fixtures/ashe/async_replay_failure_sync_baseline.ashe"
            ),
            include_str!(
                "../../../benchmarks/fixtures/ashe/async_replay_failure_sync_baseline.stdout"
            ),
        ),
    ];

    for (name, source, expected_stdout) in fixtures {
        let file = SourceFile::new(source);
        let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
            .arg("run")
            .arg(file.path())
            .output()
            .unwrap_or_else(|error| panic!("run {name} benchmark fixture: {error}"));

        assert!(
            output.status.success(),
            "{name} fixture failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            expected_stdout,
            "{name} fixture output changed"
        );
        assert!(
            output.stderr.is_empty(),
            "{name} fixture wrote to stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
