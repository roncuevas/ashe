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
