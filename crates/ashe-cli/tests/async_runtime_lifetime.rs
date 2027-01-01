//! The IO runtime keeps a waiter's group alive while an external producer wakes it
//! (#129, #214). The C fixture drives the runtime directly, so each order is forced.

use std::path::PathBuf;
use std::process::Command;

const RUNTIME: &str = include_str!("../src/commands/io_runtime.c");
const FIXTURE: &str = include_str!("fixtures/runtime_lifetime.c");

const SCENARIOS: [&str; 8] = [
    "destroy_during_wake",
    "destroy_before_wake",
    "destroy_after_waiting_again",
    "cancel_waiter_during_wake",
    "cancel_callback_joins_during_wake",
    "independent_runtimes",
    "stress",
    "stress_runtimes",
];

struct Built(PathBuf);

impl Drop for Built {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn run_all(sanitizer: &str, optimization: &str) {
    let tag = format!(
        "ashe-lifetime-{}-{}{optimization}",
        std::process::id(),
        sanitizer.replace(',', "-")
    );
    let source = Built(std::env::temp_dir().join(format!("{tag}.c")));
    let binary = Built(std::env::temp_dir().join(format!("{tag}.bin")));
    std::fs::write(&source.0, format!("{RUNTIME}\n{FIXTURE}")).expect("write C source");
    let build = Command::new("clang")
        .args(["-g", "-DASHE_IO_TESTING", "-pthread", optimization])
        .arg(format!("-fsanitize={sanitizer}"))
        .args(["-fno-sanitize-recover=all", "-fno-omit-frame-pointer"])
        .arg(&source.0)
        .arg("-o")
        .arg(&binary.0)
        .output()
        .expect("run clang");
    assert!(
        build.status.success(),
        "{sanitizer} {optimization} build failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    // The fixture arms an alarm, so a deadlock or a lost wake ends the process.
    let rounds = std::env::var("ASHE_STRESS_ROUNDS").unwrap_or_else(|_| "50".into());
    for scenario in SCENARIOS {
        let run = Command::new(&binary.0)
            .args([scenario, &rounds])
            .env("TSAN_OPTIONS", "halt_on_error=1:second_deadlock_stack=1")
            .output()
            .expect("run runtime lifetime scenario");
        assert!(
            run.status.success() && run.stdout == b"ok\n" && run.stderr.is_empty(),
            "{scenario} under {sanitizer} {optimization}: {}\n{}",
            run.status,
            String::from_utf8_lossy(&run.stderr)
        );
    }
}

#[test]
fn waiter_lifetime_is_address_and_undefined_behavior_clean() {
    run_all("address,undefined", "-O0");
    run_all("address,undefined", "-O2");
}

#[test]
fn waiter_lifetime_is_thread_sanitizer_clean() {
    run_all("thread", "-O0");
    run_all("thread", "-O2");
}
