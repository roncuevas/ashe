use std::path::PathBuf;
use std::process::Command;

#[test]
fn v0_2_core_language_sample_has_expected_output_and_catches_errors() {
    let sample = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/v0.2/core_language.ashe")
        .canonicalize()
        .expect("v0.2 acceptance sample should exist");
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(sample)
        .output()
        .expect("run v0.2 core language sample");

    assert!(
        output.status.success(),
        "process exited with {}; stderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "id=7\nequal=true\n(users, (2, ready))\nUser(id: 7, name: Ada)\nmissing(99)\n"
    );
    assert!(output.stderr.is_empty());
}
