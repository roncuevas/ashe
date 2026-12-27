//! Float64 text policy (docs/FLOAT64_TEXT_FORMAT.md) observed through `ashe run`.

use super::common::*;
use std::process::Command;

fn run_source(source: &str) -> String {
    let source = SourceFile::new(source);
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run Float64 text program");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn float_special() {
    let stdout = run_source(
        "fn main() {\n    print(-0.0)\n    print(0.0)\n    print(0.0 / 0.0)\n    print(1.0 / 0.0)\n    print(-1.0 / 0.0)\n}\n",
    );
    assert_eq!(stdout, "-0.0\n0.0\nnan\ninf\n-inf\n");
}

#[test]
fn int_to_float_precision() {
    // 2^53 + 1 is not representable; conversion rounds to nearest even.
    let stdout = run_source(
        "fn main() {\n    print(Float(9007199254740992))\n    print(Float(9007199254740993))\n    print(Float(9007199254740994))\n}\n",
    );
    assert_eq!(
        stdout,
        "9007199254740992.0\n9007199254740992.0\n9007199254740994.0\n"
    );
}

#[test]
fn float_text_notation_thresholds() {
    // Fixed notation for decimal exponents -4..=15; scientific at 16 and above, and below -4.
    let stdout = run_source(
        "fn main() {\n    print(1000000000000000.0)\n    print(10000000000000000.0)\n    print(0.0001)\n    print(0.00001)\n    print(0.000000125)\n}\n",
    );
    assert_eq!(
        stdout,
        "1000000000000000.0\n1e+16\n0.0001\n1e-05\n1.25e-07\n"
    );
}

#[test]
fn float_text_shortest_round_trip() {
    let stdout = run_source(
        "fn main() {\n    print(42.0)\n    print(2.5)\n    print(0.1 + 0.2)\n    print(1.0 / 3.0)\n    print(-2.5)\n}\n",
    );
    assert_eq!(
        stdout,
        "42.0\n2.5\n0.30000000000000004\n0.3333333333333333\n-2.5\n"
    );
}

#[test]
fn float_text_equally_close_candidates_choose_even_digit() {
    // Exactly -1923784254117764.25: two 17-digit candidates are equally close
    // (.2 and .3). The policy chooses the even last digit.
    let stdout = run_source("fn main() {\n    print(-1923784254117764.25)\n}\n");
    assert_eq!(stdout, "-1923784254117764.2\n");
}

#[test]
fn float_text_interpolation_uses_same_layout() {
    let stdout = run_source(
        "fn main() {\n    var text = \"a=\\(42.0) b=\\(-0.0) c=\\(0.1 + 0.2) d=\\(1.0 / 0.0)\"\n    print(text)\n}\n",
    );
    assert_eq!(stdout, "a=42.0 b=-0.0 c=0.30000000000000004 d=inf\n");
}

#[test]
fn float_text_subnormal_minimum_and_maximum() {
    // Decimal expansions that parse back exactly to the extreme finite values.
    let minimum = format!("{:.400}", f64::from_bits(1));
    let maximum = format!("{:.1}", f64::MAX);
    let stdout = run_source(&format!(
        "fn main() {{\n    print({minimum})\n    print({maximum})\n}}\n"
    ));
    assert_eq!(stdout, "5e-324\n1.7976931348623157e+308\n");
}
