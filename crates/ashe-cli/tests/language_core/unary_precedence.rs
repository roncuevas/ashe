//! Run-time behavior of the approved sign precedence in Debug and Release, per
//! docs/research/A1_UNARY_PRECEDENCE_SPEC.md section 8. Operands pass through
//! function parameters so the run-time checks, not the constant folder, decide.

use super::common::*;
use std::process::{Command, Output};

const INT_MIN: &str = "-9223372036854775808";
/// 2^62.
const HALF: &str = "4611686018427387904";

/// Signed widths with the magnitude of their minimum.
const WIDTHS: [(&str, u64); 4] = [
    ("Int8", 1 << 7),
    ("Int16", 1 << 15),
    ("Int32", 1 << 31),
    ("Int", 1 << 63),
];

fn ashe(subcommand: &str, source: &SourceFile, release: bool) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ashe"));
    command.arg(subcommand).arg(source.path());
    if release {
        command.arg("--release");
    }
    command.output().expect("run ashe")
}

fn assert_prints(program: &str, expected: &[String]) {
    let source = SourceFile::new(program);
    let expected: String = expected.iter().map(|line| format!("{line}\n")).collect();
    for release in [false, true] {
        let output = ashe("run", &source, release);
        assert!(
            output.status.success(),
            "release={release}: {}\n{program}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            expected,
            "release={release}\n{program}"
        );
    }
}

/// The program must compile, then trap without printing in both profiles.
fn assert_traps(program: &str) {
    let source = SourceFile::new(program);
    let checked = ashe("check", &source, false);
    assert!(
        checked.status.success(),
        "a trap case must compile: {}\n{program}",
        String::from_utf8_lossy(&checked.stderr)
    );
    for release in [false, true] {
        let output = ashe("run", &source, release);
        assert_eq!(
            output.status.code(),
            Some(1),
            "release={release}: {}\n{program}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            output.stdout.is_empty(),
            "release={release} printed before trapping\n{program}"
        );
    }
}

/// `fn f(a: T, b: T, c: T) { body }` called once with `arguments`.
fn with_operands(ty: &str, body: &str, arguments: [&str; 3]) -> String {
    format!(
        "fn f(a: {ty}, b: {ty}, c: {ty}) {{\n    {body}\n}}\nfn main() {{\n    f({})\n}}\n",
        arguments.join(", ")
    )
}

/// Collects `(function body, arguments, output)` rows into one program.
#[derive(Default)]
struct Rows {
    functions: String,
    calls: String,
    expected: Vec<String>,
}

impl Rows {
    fn add(&mut self, ty: &str, expression: &str, arguments: [&str; 3], output: &str) {
        let index = self.expected.len();
        self.functions.push_str(&format!(
            "fn row{index}(a: {ty}, b: {ty}, c: {ty}) {{\n    print({expression})\n}}\n"
        ));
        self.calls
            .push_str(&format!("    row{index}({})\n", arguments.join(", ")));
        self.expected.push(output.to_owned());
    }

    fn run(self) {
        assert_prints(
            &format!("{}fn main() {{\n{}}}\n", self.functions, self.calls),
            &self.expected,
        );
    }
}

#[test]
fn changed_groupings_give_the_approved_values_at_run_time() {
    let mut rows = Rows::default();
    // R1 and R5 to R9.
    rows.add("Int", "a / -b * c", ["12", "2", "3"], "-18");
    rows.add("Int", "a * -b / c", ["7", "3", "2"], "-10");
    rows.add("Int", "a / -b / c", ["100", "10", "2"], "-5");
    rows.add("Int", "a / -b / c", ["12", "1", "2"], "-6");
    rows.add("Int", "~-a * b", ["5", "3", "0"], "12");
    rows.add("Int", "a / +b * c", ["12", "2", "3"], "18");
    // R2: the product fits although `a * b` would not.
    rows.add("Int", "-a * b", [HALF, "2", "0"], INT_MIN);
    // M1 to M3 and M5.
    rows.add("Int", "a / -b % c", ["12", "5", "3"], "-2");
    rows.add("Int", "a % -b * c", ["7", "5", "3"], "6");
    rows.add("Int", "a * -b % c", ["7", "5", "3"], "-2");
    rows.add("Int", "a % -b % c", ["17", "5", "3"], "2");
    // M6: parentheses keep the old meaning.
    rows.add("Int", "a / -(b % c)", ["12", "5", "3"], "-6");
    rows.add("Int", "a % -(b * c)", ["7", "5", "3"], "7");
    rows.add("Int", "a * -(b % c)", ["7", "5", "3"], "-14");
    rows.add("Int", "-(a % b)", [INT_MIN, "2", "0"], "0");
    // Leading signs that keep their value.
    rows.add(
        "Int",
        "-a * b",
        ["9223372036854775807", "1", "0"],
        "-9223372036854775807",
    );
    rows.add(
        "Int",
        "-a * b",
        ["9223372036854775807", "-1", "0"],
        "9223372036854775807",
    );
    rows.add(
        "Int",
        "-a / b",
        ["9223372036854775807", "-1", "0"],
        "9223372036854775807",
    );
    rows.add("Int", "-a - b", ["9223372036854775807", "1", "0"], INT_MIN);
    rows.add("Int", "-a / b", ["7", "2", "0"], "-3");
    // Signs around conversions.
    rows.add("Int8", "-Int8(a) * b", ["64", "2", "0"], "-128");
    rows.add("Int", "Int8(-a) * Int8(b)", ["128", "1", "0"], "-128");
    // R10.
    rows.add("Float64", "a / -b * c", ["12.0", "2.0", "3.0"], "-18.0");
    rows.run();

    // The constant forms of the same regressions.
    assert_prints(
        "fn main() {\n    print(12 / -2 * 3)\n    print(7 * -3 / 2)\n    print(100 / -10 / 2)\n    print(12 / -1 / 2)\n    print(~-5 * 3)\n    print(12 / +2 * 3)\n    print(12.0 / -2.0 * 3.0)\n    print(12 / -5 % 3)\n    print(7 % -5 * 3)\n    print(7 * -5 % 3)\n    print(-7 / 2)\n}\n",
        &[
            "-18", "-10", "-5", "-6", "12", "18", "-18.0", "-2", "6", "-2", "-3",
        ]
        .map(String::from),
    );
}

#[test]
fn signed_minimum_literals_evaluate_to_the_minimum_at_every_width() {
    let mut program = String::from("fn main() {\n");
    let mut expected = Vec::new();
    for (index, (ty, m)) in WIDTHS.into_iter().enumerate() {
        let min = format!("-{m}");
        for literal in [
            format!("-{m}"),
            format!("-({m})"),
            format!("-(({m}))"),
            format!("(-{m})"),
            format!("+-{m}"),
        ] {
            let name = format!("v{index}_{}", expected.len());
            program.push_str(&format!(
                "    const {name}: {ty} = {literal}\n    print({name})\n"
            ));
            expected.push(min.clone());
        }
        program.push_str(&format!(
            "    const half{index}: {ty} = -{m} / 2\n    print(half{index})\n    const one{index}: {ty} = -{m} * 1\n    print(one{index})\n    const rest{index}: {ty} = -{m} % 3\n    print(rest{index})\n    var x{index}: {ty} = 1\n    print(-{m} * x{index})\n    print(-{m} / x{index})\n    print(x{index} * -{m})\n    const top{index}: {ty} = --{}\n    print(top{index})\n",
            m - 1
        ));
        expected.extend([
            format!("-{}", m / 2),
            min.clone(),
            format!("-{}", m % 3),
            min.clone(),
            min.clone(),
            min,
            (m - 1).to_string(),
        ]);
    }
    program.push_str("}\n");
    assert_prints(&program, &expected);
}

/// Every `Int8` pair whose leading-sign expression does not trap. The trapping
/// pairs are classified for every pair by the semantic tests.
#[test]
fn a_leading_sign_matches_the_reference_for_every_non_trapping_int8_pair() {
    let program = r#"fn row(a: Int, b: Int) {
    const x: Int8 = Int8(a)
    const y: Int8 = Int8(b)
    const product: Int = (0 - a) * b
    if product >= -128 && product <= 127 {
        print(-x * y)
    }
    if b != 0 {
        const quotient: Int = (0 - a) / b
        if quotient >= -128 && quotient <= 127 {
            print(-x / y)
        }
        print(-x % y)
    }
}
fn main() {
    for a in -127..<128 {
        for b in -128..<128 {
            row(a, b)
        }
    }
}
"#;
    let mut expected = Vec::new();
    for a in -127i32..128 {
        for b in -128i32..128 {
            if (-128..=127).contains(&(-a * b)) {
                expected.push((-a * b).to_string());
            }
            if b != 0 {
                if (-128..=127).contains(&(-a / b)) {
                    expected.push((-a / b).to_string());
                }
                expected.push((-a % b).to_string());
            }
        }
    }
    assert_prints(program, &expected);
}

#[test]
fn checked_methods_keep_their_contract_around_signs() {
    let program = format!(
        "fn main() {{\n    print((-5).checkedAdd(1))\n    const m: Int = {INT_MIN}\n    print(0.checkedSubtract(m))\n    print(m.checkedDivide(-1))\n    print(m.checkedRemainder(-1))\n    print(m.checkedRemainder(0))\n    print((-7).checkedRemainder(2))\n    args(0, {HALF}, 2)\n}}\nfn args(a: Int, b: Int, c: Int) {{\n    print(a.checkedAdd(-b * c))\n}}\n"
    );
    assert_prints(
        &program,
        &[
            "success(-4)".to_owned(),
            "failure(overflow)".to_owned(),
            "failure(overflow)".to_owned(),
            "failure(overflow)".to_owned(),
            "failure(divisionByZero)".to_owned(),
            "success(-1)".to_owned(),
            format!("success({INT_MIN})"),
        ],
    );
}

#[test]
fn a_leading_sign_satisfies_the_division_identity() {
    let mut rows = Rows::default();
    for (a, b) in [
        ("7", "2"),
        ("-7", "2"),
        ("7", "-2"),
        ("127", "-5"),
        ("-127", "7"),
    ] {
        rows.add("Int8", "-a == (-a / b) * b + -a % b", [a, b, "0"], "true");
    }
    rows.run();
}

#[test]
fn negating_the_minimum_traps_at_every_signed_width() {
    for (ty, m) in WIDTHS {
        let min = format!("-{m}");
        for body in [
            "print(-a)",
            "print(--a)",
            "print(-a * b)",
            "print(b * -a)",
            "print(-a / c)",
            "print(-a + a)",
            "print(--a * b)",
            "const u = -a\n    print(b)",
            "const u = -a % c\n    print(b)",
            "print(-a % c)",
            "print(-a % a)",
        ] {
            // `b` is zero and `c` is one, so an eliminated negation would print.
            assert_traps(&with_operands(ty, body, [&min, "0", "1"]));
        }
    }
}

#[test]
fn intermediate_overflow_and_zero_divisors_trap() {
    let max = "9223372036854775807";
    for (expression, arguments) in [
        // R3 and M4.
        ("-a / b", [INT_MIN, "2", "0"]),
        ("-a % b", [INT_MIN, "2", "0"]),
        ("a * -b * c", [HALF, "4", "0"]),
        ("-a * b / c", [HALF, "4", "4"]),
        ("a * -b % c", [HALF, "4", "3"]),
        ("-a * b", [max, "2", "0"]),
        ("-a * b", [INT_MIN, "0", "0"]),
        ("-a / b", [INT_MIN, "-1", "0"]),
        ("-a % b", [INT_MIN, "-1", "0"]),
        ("a / -b", [INT_MIN, "1", "0"]),
        ("a % -b", [INT_MIN, "1", "0"]),
        ("a * -b", ["0", INT_MIN, "0"]),
        ("-a / b", ["5", "0", "0"]),
        ("a / -b", ["5", "0", "0"]),
        ("-a % b", ["5", "0", "0"]),
        ("a % -b", ["5", "0", "0"]),
        ("a.checkedMultiply(-b)", ["0", INT_MIN, "0"]),
        ("a.checkedRemainder(-b)", ["0", INT_MIN, "0"]),
        // K1-11.
        ("Int8(-a * b)", [INT_MIN, "0", "0"]),
    ] {
        assert_traps(&with_operands(
            "Int",
            &format!("print({expression})"),
            arguments,
        ));
    }
    assert_traps(&with_operands("Int8", "print(-128 / a)", ["-1", "0", "0"]));
}

/// A signed minimum literal before `% -1` is now accepted and traps when run,
/// like its parenthesized spelling. `checkedRemainder` reports the overflow.
#[test]
fn minimum_literal_remainder_by_negative_one_traps_and_checked_remainder_fails() {
    for (ty, m) in WIDTHS {
        for expression in [format!("-{m} % -1"), format!("(-{m}) % -1")] {
            assert_traps(&format!(
                "fn main() {{\n    const x: {ty} = {expression}\n    print(x)\n}}\n"
            ));
        }
        assert_prints(
            &format!(
                "fn main() {{\n    const min: {ty} = -{m}\n    print(min.checkedRemainder(-1))\n    const grouped: {ty} = (-{m})\n    print(grouped.checkedRemainder(-1))\n}}\n"
            ),
            &[
                "failure(overflow)".to_owned(),
                "failure(overflow)".to_owned(),
            ],
        );
    }
}

/// Option K1: conversion arguments are evaluated as before.
#[test]
fn conversion_arguments_keep_their_run_time_behavior() {
    let mut program = String::from("fn main() {\n");
    let mut expected = Vec::new();
    for (ty, m) in &WIDTHS[..3] {
        for argument in [
            format!("-+{m}"),
            format!("-(+{m})"),
            format!("---{m}"),
            format!("-{m}"),
            format!("+-{m}"),
        ] {
            program.push_str(&format!(
                "    print({ty}({argument}))\n    print({ty}(exactly: {argument}))\n"
            ));
            expected.extend([format!("-{m}"), format!("success(-{m})")]);
        }
        for argument in [format!("--{m}"), format!("{m}"), format!("-({m} + 1)")] {
            program.push_str(&format!("    print({ty}(exactly: {argument}))\n"));
            expected.push("failure(conversion error)".to_owned());
        }
    }
    program.push_str(
        "    print(Int8(100 + 100 - 100))\n    print(Int8(12 / -2 * 3))\n    run(200, 128)\n}\nfn run(wide: Int, edge: Int) {\n    print(Int8(exactly: wide))\n    print(Int8(-edge))\n}\n",
    );
    expected.extend(["100", "-18", "failure(conversion error)", "-128"].map(String::from));
    assert_prints(&program, &expected);

    // L5 traps out of range; L4 traps even under `exactly:`.
    assert_traps(&with_operands("Int", "print(Int8(a))", ["200", "0", "0"]));
    for body in ["print(Int8(-a))", "print(Int8(exactly: -a))"] {
        assert_traps(&with_operands("Int", body, [INT_MIN, "0", "0"]));
    }
}
