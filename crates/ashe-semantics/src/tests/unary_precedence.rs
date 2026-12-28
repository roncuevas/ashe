//! Constant evaluation and literal typing under the approved sign precedence,
//! per docs/research/A1_UNARY_PRECEDENCE_SPEC.md sections 4, 8.2, 8.4, 8.5,
//! and 8.6. Run-time behavior is covered by the CLI `unary_precedence` tests.

use super::{SemanticErrorKind, analyze_source};

/// Signed widths with the magnitude of their minimum.
const WIDTHS: [(&str, u64); 5] = [
    ("Int8", 1 << 7),
    ("Int16", 1 << 15),
    ("Int32", 1 << 31),
    ("Int", 1 << 63),
    ("Int64", 1 << 63),
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Expected {
    Accepted,
    LiteralOutOfRange,
    Overflow,
    DivisionByZero,
    InvalidOperands,
}

fn check(source: &str, expected: Expected) {
    let result = analyze_source(source);
    if expected == Expected::Accepted {
        assert!(result.is_ok(), "{source}: {:?}", result.err());
        return;
    }
    let errors = result.expect_err(source);
    assert!(
        errors.iter().any(|error| {
            let actual = match error.kind {
                SemanticErrorKind::IntegerLiteralOutOfRange { .. } => Expected::LiteralOutOfRange,
                SemanticErrorKind::IntegerOverflow => Expected::Overflow,
                SemanticErrorKind::IntegerDivisionByZero => Expected::DivisionByZero,
                SemanticErrorKind::InvalidOperands { .. } => Expected::InvalidOperands,
                _ => return false,
            };
            actual == expected && error.line > 0
        }),
        "{source}: expected {expected:?}, got {errors:?}"
    );
}

/// Every context of section 4.1 in which a literal takes its type.
fn contexts(ty: &str, literal: &str) -> [String; 13] {
    let main = |body: &str| format!("fn main() {{ {body} }}");
    [
        main(&format!("const x: {ty} = {literal}")),
        main(&format!("const x: {ty}? = {literal}")),
        main(&format!("var x: {ty} = 0 x = {literal}")),
        format!("fn take(value: {ty}) {{}} fn main() {{ take({literal}) }}"),
        format!("fn give() -> {ty} {{ return {literal} }} fn main() {{}}"),
        main(&format!("var z: {ty} = 0 const r = z + {literal}")),
        main(&format!("var z: {ty} = 0 const r = {literal} + z")),
        main(&format!("var z: {ty} = 0 const r = z < {literal}")),
        main(&format!("const r: Array<{ty}> = [{literal}]")),
        format!("struct S {{ value: {ty} }} fn main() {{ const s = S(value: {literal}) }}"),
        main(&format!("const t: ({ty}, Int) = ({literal}, 1)")),
        main(&format!(
            "var z: {ty} = 0 const r = z.checkedAdd({literal})"
        )),
        main(&format!("const x: {ty} = {literal} * 1")),
    ]
}

#[test]
fn signed_minimum_literals_follow_one_rule_in_every_context() {
    for (ty, m) in WIDTHS {
        let below = u128::from(m) + 1;
        let max = m - 1;
        let cases = [
            (format!("-{m}"), Expected::Accepted),
            (format!("-({m})"), Expected::Accepted),
            (format!("-(({m}))"), Expected::Accepted),
            (format!("(-{m})"), Expected::Accepted),
            (format!("+-{m}"), Expected::Accepted),
            (format!("{max}"), Expected::Accepted),
            (format!("--{max}"), Expected::Accepted),
            (format!("-+{m}"), Expected::LiteralOutOfRange),
            (format!("-(+{m})"), Expected::LiteralOutOfRange),
            (format!("{m}"), Expected::LiteralOutOfRange),
            (format!("+{m}"), Expected::LiteralOutOfRange),
            (format!("-{below}"), Expected::LiteralOutOfRange),
            (format!("--{m}"), Expected::Overflow),
            (format!("-(-{m})"), Expected::Overflow),
            (format!("---{m}"), Expected::Overflow),
        ];
        for (literal, expected) in cases {
            for source in contexts(ty, &literal) {
                check(&source, expected);
            }
        }
    }
}

#[test]
fn a_literal_before_multiplication_division_or_remainder_is_the_signed_operand() {
    for (ty, m) in WIDTHS {
        for (expression, expected) in [
            (format!("-{m} / 2"), Expected::Accepted),
            (format!("-{m} * 1"), Expected::Accepted),
            (format!("-{m} % 3"), Expected::Accepted),
            // `MIN % -1` depends on the width, so the run-time guard decides it.
            (format!("-{m} % -1"), Expected::Accepted),
            (format!("(-{m}) % -1"), Expected::Accepted),
            (format!("-{m} % 0"), Expected::DivisionByZero),
            (format!("-{m} / -1"), Expected::Overflow),
        ] {
            check(
                &format!("fn main() {{ const x: {ty} = {expression} }}"),
                expected,
            );
        }
    }
    check("fn main() { const x: Int8 = -64 * 2 }", Expected::Accepted);
    check(
        "fn main() { var x: Int8 = 1 const r = -128 * x const s = x * -128 / 2 }",
        Expected::Accepted,
    );
}

#[test]
fn rejected_programs_stay_rejected_with_a_located_diagnostic() {
    for (source, expected) in [
        (
            "fn main() { var x: Int8 = 1 const r = x - 128 }",
            Expected::LiteralOutOfRange,
        ),
        (
            "fn main() { var x: Int8 = 1 const r = x -128 }",
            Expected::LiteralOutOfRange,
        ),
        ("fn main() { print(-1 / 0) }", Expected::DivisionByZero),
        ("fn main() { print(1 / -0) }", Expected::DivisionByZero),
        ("fn main() { print(12 % -0) }", Expected::DivisionByZero),
        (
            "fn main() { var x: UInt8 = 1 const r = -x }",
            Expected::InvalidOperands,
        ),
        (
            "fn main() { var x: UInt8 = 1 const r = -1 * x }",
            Expected::LiteralOutOfRange,
        ),
        (
            "fn main() { var flag = true const r = !flag * 2 }",
            Expected::InvalidOperands,
        ),
        (
            "fn main() { const r = -5.checkedAdd(1) }",
            Expected::InvalidOperands,
        ),
        (
            "fn main() { const r = -7.checkedRemainder(2) }",
            Expected::InvalidOperands,
        ),
        ("fn main() { print(-Int8(128)) }", Expected::Overflow),
    ] {
        check(source, expected);
    }
}

/// Option K1: a conversion argument keeps `CORE_2_NUMERICS.md` section 14.7.
/// It is evaluated as `Int` unless it is a direct literal.
#[test]
fn conversion_arguments_keep_their_int_evaluation() {
    let narrow = [("Int8", 1u64 << 7), ("Int16", 1 << 15), ("Int32", 1 << 31)];
    for (ty, m) in narrow {
        // L1: typed by context, so every intermediate must fit.
        check(
            &format!("fn main() {{ const x: {ty} = -+{m} }}"),
            Expected::LiteralOutOfRange,
        );
        check(
            &format!("fn main() {{ const x: {ty} = ---{m} }}"),
            Expected::Overflow,
        );
        // L2 and L3: accepted.
        for argument in [
            format!("-+{m}"),
            format!("-(+{m})"),
            format!("---{m}"),
            format!("-{m}"),
            format!("-({m})"),
            format!("+-{m}"),
        ] {
            check(
                &format!(
                    "fn main() {{ print({ty}({argument})) print({ty}(exactly: {argument})) }}"
                ),
                Expected::Accepted,
            );
        }
        // L5: the value does not fit the target.
        for argument in [format!("--{m}"), format!("{m}"), format!("-({m} + 1)")] {
            check(
                &format!("fn main() {{ print({ty}({argument})) }}"),
                Expected::Overflow,
            );
            check(
                &format!("fn main() {{ print({ty}(exactly: {argument})) }}"),
                Expected::Accepted,
            );
        }
    }
    check(
        "fn main() { print(Int8(100 + 100 - 100)) }",
        Expected::Accepted,
    );
    check(
        "fn main() { const x: Int8 = 100 + 100 - 100 }",
        Expected::Overflow,
    );
    // L4: the evaluation itself overflows `Int`.
    for source in [
        "fn main() { print(Int(-+9223372036854775808)) }",
        "fn main() { print(Int(---9223372036854775808)) }",
        "fn main() { print(Int8(-+9223372036854775808)) }",
    ] {
        check(source, Expected::Overflow);
    }
    for argument in [
        "-9223372036854775808",
        "-(9223372036854775808)",
        "+-9223372036854775808",
    ] {
        check(
            &format!("fn main() {{ print(Int({argument})) }}"),
            Expected::Accepted,
        );
    }
}

/// Every pair of `Int8` values for a leading sign, `-a op b`, classified
/// against an `i128` model in which the negation is checked first.
#[test]
fn a_leading_sign_matches_the_reference_for_every_int8_pair() {
    const FIRST_STATEMENT_LINE: usize = 3;
    let range = -128i128..=127;
    let literal = |value: i128| {
        if value < 0 {
            format!("(-{})", -value)
        } else {
            value.to_string()
        }
    };
    let fits = |value: i128| (-128..=127).contains(&value);
    for symbol in ["*", "/", "%"] {
        for left in range.clone() {
            let mut source = format!("fn main() {{\n    const a: Int8 = {}\n", literal(left));
            for (index, right) in range.clone().enumerate() {
                source.push_str(&format!(
                    "    const c{index}: Int8 = -a {symbol} {}\n",
                    literal(right)
                ));
            }
            source.push_str("}\n");

            let expected: Vec<Expected> = range
                .clone()
                .map(|right| {
                    let negated = -left;
                    if !fits(negated) {
                        Expected::Overflow
                    } else if symbol != "*" && right == 0 {
                        Expected::DivisionByZero
                    } else if symbol == "*" && !fits(negated * right)
                        || symbol == "/" && !fits(negated / right)
                    {
                        Expected::Overflow
                    } else {
                        Expected::Accepted
                    }
                })
                .collect();
            let mut actual = vec![Expected::Accepted; expected.len()];
            for error in analyze_source(&source).err().unwrap_or_default() {
                let index = error
                    .line
                    .checked_sub(FIRST_STATEMENT_LINE)
                    .unwrap_or_else(|| panic!("diagnostic outside the operand lines: {error:?}"));
                actual[index] = match error.kind {
                    SemanticErrorKind::IntegerOverflow => Expected::Overflow,
                    SemanticErrorKind::IntegerDivisionByZero => Expected::DivisionByZero,
                    other => panic!("unexpected diagnostic: {other:?}"),
                };
            }
            assert_eq!(actual, expected, "a = {left}, operator {symbol}");
        }
    }
}
