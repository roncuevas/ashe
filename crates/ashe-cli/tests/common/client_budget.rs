//! Launch budget for real-bridge client executions. Compilation happens before
//! launch and is never counted against the budget.

use std::process::{Command, Output};

/// Upper bound for one client execution, measured from its launch. Compilation
/// happens before launch and is excluded.
pub(crate) const CLIENT_BUDGET: std::time::Duration = std::time::Duration::from_secs(120);

/// Runs a real-bridge client under `CLIENT_BUDGET`, measured from its launch.
pub(crate) fn run_client(command: Command) -> std::io::Result<Output> {
    output_within_budget(command, CLIENT_BUDGET)
}

/// Runs `command` to completion, killing it if it exceeds `budget` from launch.
/// The kill is sent to the process id, and the waiting thread is always joined,
/// so a hung client cannot block the caller indefinitely.
pub(crate) fn output_within_budget(
    mut command: Command,
    budget: std::time::Duration,
) -> std::io::Result<Output> {
    use std::sync::mpsc::{self, RecvTimeoutError};
    let child = command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    let pid = child.id();
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(child.wait_with_output());
    });
    match receiver.recv_timeout(budget) {
        Ok(output) => output,
        Err(RecvTimeoutError::Timeout) => {
            let _ = Command::new("kill")
                .args(["-KILL", &pid.to_string()])
                .status();
            // The waiter is bounded too: a grandchild holding stdout open must not
            // block the caller. An abandoned waiter ends with the test process.
            let _ = receiver.recv_timeout(std::time::Duration::from_secs(5));
            Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                format!("client exceeded its {budget:?} budget and was killed"),
            ))
        }
        Err(RecvTimeoutError::Disconnected) => Err(std::io::Error::other(
            "client waiter ended without reporting its output",
        )),
    }
}

#[cfg(test)]
mod client_budget_tests {
    use super::*;

    /// A client that outlives its launch budget is killed and reported as timed
    /// out, without waiting for the process to finish on its own.
    #[test]
    fn client_exceeding_its_budget_is_killed_and_reported() {
        let mut command = Command::new("sleep");
        command.arg("30");
        let started = std::time::Instant::now();
        let error = output_within_budget(command, std::time::Duration::from_millis(200))
            .expect_err("a 30 s client must exceed a 200 ms budget");
        assert_eq!(error.kind(), std::io::ErrorKind::TimedOut, "{error}");
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
    }

    /// A client that finishes within its budget returns its output.
    #[test]
    fn client_within_its_budget_returns_output() {
        let mut command = Command::new("sh");
        command.args(["-c", "printf ok"]);
        let output = output_within_budget(command, std::time::Duration::from_secs(10))
            .expect("a fast client finishes within its budget");
        assert_eq!(output.stdout, b"ok");
        assert!(output.status.success());
    }
}
