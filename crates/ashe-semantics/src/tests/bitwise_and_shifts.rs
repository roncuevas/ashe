//! Typing rules for `& | ^ ~ << >>`: operands must be one integer kind, a shift
//! count must be `Int`, and shifted-out bits are not an overflow diagnostic.

use super::{SemanticErrorKind, analyze_source};

fn errors(source: &str) -> Vec<SemanticErrorKind> {
    analyze_source(source)
        .expect_err("source should be rejected")
        .into_iter()
        .map(|error| error.kind)
        .collect()
}

#[test]
fn bitwise_and_shift_results_keep_the_left_operand_kind() {
    analyze_source(
        "fn main() { var a: UInt8 = 200 const shifted: UInt8 = a << 1 const mask: UInt8 = a & 15 | 1 ^ a const flipped: UInt8 = ~a }",
    )
    .expect("results have the left operand's kind");
    analyze_source(
        "fn main() { var s: Int8 = -128 const back: Int8 = s >> 1 const low: Int8 = ~s }",
    )
    .expect("signed results keep Int8");
}

#[test]
fn a_result_of_another_kind_is_a_type_mismatch() {
    let kinds = errors("fn main() { var a: UInt8 = 200 const wrong: Int = a << 1 }");
    assert!(
        kinds
            .iter()
            .any(|kind| matches!(kind, SemanticErrorKind::TypeMismatch { .. })),
        "{kinds:?}"
    );
}

#[test]
fn shift_counts_must_be_int() {
    let kinds = errors("fn main() { var a: UInt8 = 1 var n: UInt8 = 3 const shifted = a << n }");
    assert!(
        kinds
            .iter()
            .any(|kind| matches!(kind, SemanticErrorKind::TypeMismatch { .. })),
        "{kinds:?}"
    );
    analyze_source("fn main() { var a: UInt8 = 1 var n: Int = 3 const shifted: UInt8 = a << n }")
        .expect("an Int count is accepted for a UInt8 value");
}

#[test]
fn bitwise_operators_reject_floats_bools_and_mixed_kinds() {
    for source in [
        "fn main() { var f: Float64 = 1.5 const x = f & 1 }",
        "fn main() { const x = 1.5 & 2.5 }",
        "fn main() { const x = 1.5 | 2.5 }",
        "fn main() { const x = 1.5 ^ 2.5 }",
        "fn main() { var f: Float64 = 1.5 const x = f << 1 }",
        "fn main() { var f: Float64 = 1.5 const x = ~f }",
        "fn main() { var b: Bool = true const x = ~b }",
        "fn main() { var a: UInt8 = 1 var b: Int = 2 const x = a | b }",
        "fn main() { var a: Int8 = 1 var b: UInt8 = 2 const x = a ^ b }",
    ] {
        let kinds = errors(source);
        assert!(
            kinds.iter().any(|kind| matches!(
                kind,
                SemanticErrorKind::InvalidOperands { .. } | SemanticErrorKind::TypeMismatch { .. }
            )),
            "{source}: {kinds:?}"
        );
    }
}

#[test]
fn literals_take_their_width_from_context_and_must_fit() {
    analyze_source("fn main() { const mask: UInt8 = 255 & 15 const bit: UInt8 = 1 << 7 const inverted: UInt8 = ~0 }")
        .expect("literals take UInt8 from context");
    let kinds = errors("fn main() { const mask: UInt8 = 256 & 1 }");
    assert!(
        kinds
            .iter()
            .any(|kind| matches!(kind, SemanticErrorKind::IntegerLiteralOutOfRange { .. })),
        "{kinds:?}"
    );
}

#[test]
fn constant_shifts_are_not_reported_as_overflow() {
    // `200 << 1` is 400, which does not fit UInt8. The defined result drops the
    // shifted-out bit, so it is a value, not an overflow diagnostic.
    analyze_source("fn main() { const wrapped: UInt8 = 200 << 1 const top: Int8 = -1 >> 7 }")
        .expect("shifted-out bits are defined behavior, not a constant overflow");
}
