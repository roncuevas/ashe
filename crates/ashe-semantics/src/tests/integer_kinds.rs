//! Integer kinds beyond `Int`: exhaustive 8-bit constant arithmetic checked
//! against an independent `i128` reference, plus boundary cases for the
//! 64-bit unsigned type and the `Int64`/`UInt64` aliases.

use super::{SemanticErrorKind, analyze_source};
use crate::IntegerKind;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Outcome {
    Ok,
    Overflow,
    DivisionByZero,
}

#[derive(Clone, Copy)]
enum Operator {
    Add,
    Subtract,
    Multiply,
    Divide,
}

impl Operator {
    const ALL: [Operator; 4] = [
        Operator::Add,
        Operator::Subtract,
        Operator::Multiply,
        Operator::Divide,
    ];

    fn symbol(self) -> &'static str {
        match self {
            Operator::Add => "+",
            Operator::Subtract => "-",
            Operator::Multiply => "*",
            Operator::Divide => "/",
        }
    }

    /// Mathematical result, truncated toward zero for division as Ashe defines.
    fn reference(self, left: i128, right: i128) -> Option<i128> {
        match self {
            Operator::Add => Some(left + right),
            Operator::Subtract => Some(left - right),
            Operator::Multiply => Some(left * right),
            Operator::Divide => (right != 0).then(|| left / right),
        }
    }
}

/// Source spelling of a literal; negative values use a parenthesized sign.
fn literal(value: i128) -> String {
    if value < 0 {
        format!("(-{})", -value)
    } else {
        value.to_string()
    }
}

fn reference_outcome(kind: IntegerKind, operator: Operator, left: i128, right: i128) -> Outcome {
    match operator.reference(left, right) {
        None => Outcome::DivisionByZero,
        Some(value) if kind.contains(value) => Outcome::Ok,
        Some(_) => Outcome::Overflow,
    }
}

/// Checks every operand pair of `kind` for `operator`. Each left operand is
/// one program with one source line per right operand, so the analysis stays
/// small and each diagnostic maps back to its pair.
fn check_every_pair(type_name: &str, kind: IntegerKind, operator: Operator) {
    const FIRST_STATEMENT_LINE: usize = 2;
    for left in kind.minimum()..=kind.maximum() {
        let rights: Vec<i128> = (kind.minimum()..=kind.maximum()).collect();
        let mut source = String::from("fn main() {\n");
        for (index, right) in rights.iter().enumerate() {
            source.push_str(&format!(
                "    const c{index}: {type_name} = {} {} {}\n",
                literal(left),
                operator.symbol(),
                literal(*right)
            ));
        }
        source.push_str("}\n");

        let expected: Vec<Outcome> = rights
            .iter()
            .map(|right| reference_outcome(kind, operator, left, *right))
            .collect();
        let mut actual = vec![Outcome::Ok; rights.len()];
        if let Err(errors) = analyze_source(&source) {
            for error in errors {
                let index = error
                    .line
                    .checked_sub(FIRST_STATEMENT_LINE)
                    .filter(|index| *index < actual.len())
                    .unwrap_or_else(|| panic!("diagnostic outside the operand lines: {error:?}"));
                actual[index] = match error.kind {
                    SemanticErrorKind::IntegerOverflow => Outcome::Overflow,
                    SemanticErrorKind::IntegerDivisionByZero => Outcome::DivisionByZero,
                    other => panic!("unexpected diagnostic for {type_name}: {other:?}"),
                };
            }
        }

        if let Some(index) = (0..rights.len()).find(|index| expected[*index] != actual[*index]) {
            panic!(
                "{type_name}: {left} {} {} expected {:?}, analyzer reported {:?}",
                operator.symbol(),
                rights[index],
                expected[index],
                actual[index]
            );
        }
    }
}

#[test]
fn int8_constant_arithmetic_matches_the_reference_for_every_pair() {
    let kind = IntegerKind {
        signed: true,
        bits: 8,
    };
    for operator in Operator::ALL {
        check_every_pair("Int8", kind, operator);
    }
}

#[test]
fn uint8_constant_arithmetic_matches_the_reference_for_every_pair() {
    let kind = IntegerKind {
        signed: false,
        bits: 8,
    };
    for operator in Operator::ALL {
        check_every_pair("UInt8", kind, operator);
    }
}

#[test]
fn unsigned_maximum_and_signed_minimum_are_accepted_at_their_full_width() {
    analyze_source(
        "fn main() { const big: UInt64 = 18446744073709551615 const half: UInt = 9223372036854775808 const low: Int64 = -9223372036854775808 const small: UInt8 = 255 const signed: Int8 = -128 }",
    )
    .expect("boundary literals are representable in their declared kinds");
}

#[test]
fn out_of_range_literals_are_rejected_for_their_declared_kind() {
    for source in [
        "fn main() { const x: UInt64 = 18446744073709551616 }",
        "fn main() { const x: UInt8 = 256 }",
        "fn main() { const x: Int8 = 128 }",
        "fn main() { const x: Int64 = 9223372036854775808 }",
        "fn main() { const x: UInt8 = -1 }",
    ] {
        let errors = analyze_source(source).expect_err("the literal is outside its kind");
        assert!(
            errors.iter().any(|error| matches!(
                error.kind,
                SemanticErrorKind::IntegerLiteralOutOfRange { .. }
            )),
            "expected an out-of-range literal diagnostic for {source}, got {errors:?}"
        );
    }
}

#[test]
fn unsigned_negation_is_a_compile_error() {
    let errors = analyze_source("fn main() { var u: UInt8 = 1 const n = -u }")
        .expect_err("unsigned values have no negation");
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::InvalidOperands { .. })),
        "{errors:?}"
    );
}

#[test]
fn int64_and_uint64_are_aliases_of_int_and_uint() {
    analyze_source(
        "fn take(value: Int) -> Int { return value } fn main() { const a: Int64 = 1 const b: Int = take(a) }",
    )
    .expect("Int64 is the same type as Int");
    analyze_source(
        "fn take(value: UInt) -> UInt { return value } fn main() { const a: UInt64 = 1 const b: UInt = take(a) }",
    )
    .expect("UInt64 is the same type as UInt");
}

#[test]
fn a_literal_takes_the_type_of_the_other_operand() {
    analyze_source("fn main() { var u: UInt8 = 200 const v = u + 55 const w = 1 < u }")
        .expect("integer literals adopt the operand type");
    let errors = analyze_source("fn main() { var a: Int8 = 1 var b: Int = 2 const c = a + b }")
        .expect_err("distinct integer kinds do not mix");
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::InvalidOperands { .. })),
        "{errors:?}"
    );
}

#[test]
fn constant_bindings_of_every_kind_are_diagnosed_when_their_arithmetic_overflows() {
    let errors = analyze_source("fn main() { const a: Int8 = 127 const b: Int8 = a + 1 }")
        .expect_err("a known Int8 constant plus one overflows Int8");
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::IntegerOverflow)),
        "{errors:?}"
    );
    analyze_source("fn main() { const a: UInt8 = 200 const b: UInt8 = a + 55 }")
        .expect("a known UInt8 constant that fits is accepted");
}

#[test]
fn optional_integer_context_types_literals_by_the_wrapped_kind() {
    analyze_source("fn main() { const value: UInt8? = 255 const other: Int8? = -128 }")
        .expect("optional contexts take the wrapped integer kind");
    let errors = analyze_source("fn main() { const value: UInt8? = 256 }")
        .expect_err("256 is outside UInt8 even inside an optional");
    assert!(
        errors.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::IntegerLiteralOutOfRange { .. }
        )),
        "{errors:?}"
    );
}

#[test]
fn constant_assignments_are_diagnosed_for_every_integer_kind() {
    for source in [
        "fn main() { var x: Int = 0 x = 9223372036854775807 + 1 }",
        "fn main() { var x: UInt8 = 0 x = 200 + 100 }",
        "fn main() { var x: Int8 = 0 x = -128 - 1 }",
    ] {
        let errors = analyze_source(source).expect_err("the assigned constant overflows its kind");
        assert!(
            errors
                .iter()
                .any(|error| matches!(error.kind, SemanticErrorKind::IntegerOverflow)),
            "{source}: {errors:?}"
        );
    }
}

#[test]
fn nil_coalescing_fallbacks_take_the_wrapped_integer_kind() {
    analyze_source("fn main() { const x: UInt8? = 255 const y = x ?? 0 const z: Int8? = nil const w = z ?? -1 }")
        .expect("the fallback literal is typed by the optional's wrapped kind");
}

#[test]
fn equality_on_every_integer_kind_produces_bool() {
    analyze_source(
        "fn main() { const x: UInt8 = 2 if x == 2 { const same = x != 2 } const y: Int8 = -1 const z = y == -1 }",
    )
    .expect("equality over any integer kind is a Bool comparison");
}

#[test]
fn contexts_that_are_still_int_only_reject_narrow_kinds() {
    for source in [
        "fn main() { const e: Int8 = 3 for i in 0..<e { print(i) } }",
        "fn main() { const n: Int8 = 1 const xs: Array<Int> = [1, 2] print(xs[n]) }",
    ] {
        assert!(
            analyze_source(source).is_err(),
            "{source} should be rejected until CORE-2A-1b"
        );
    }
}

#[test]
fn integer_families_take_their_kind_from_the_receiver() {
    analyze_source(
        "fn main() { const x: UInt8 = 2 const y: Int8 = -3 const z: UInt64 = 9 const a = x.checkedAdd(255) const b = y.wrappingMultiply(-2) const c = z.saturatingSubtract(10) const d = x.checkedDivide(0) }",
    )
    .expect("families accept literals adopted from the receiver kind");
}

#[test]
fn integer_families_reject_operands_of_another_kind() {
    for source in [
        "fn main() { const x: UInt8 = 2 const y: Int8 = 1 print(x.checkedAdd(y)) }",
        "fn main() { const x: UInt8 = 2 print(x.saturatingAdd(256)) }",
        "fn main() { const x: Int8 = 2 const y: Int = 3 print(x.wrappingSubtract(y)) }",
    ] {
        assert!(
            analyze_source(source).is_err(),
            "{source} should be rejected"
        );
    }
}

#[test]
fn ordinary_conversions_between_every_pair_of_kinds_type_check() {
    let kinds = [
        "Int8", "UInt8", "Int16", "UInt16", "Int32", "UInt32", "Int64", "Int", "UInt64", "UInt",
    ];
    let mut source = String::new();
    for from in kinds {
        for to in kinds {
            source.push_str(&format!(
                "fn convert_{from}_to_{to}(value: {from}) -> {to} {{ return {to}(value) }}\n"
            ));
        }
    }
    source.push_str("fn main() {}\n");
    analyze_source(&source).expect("every ordinary integer conversion type-checks");
}

#[test]
fn ordinary_conversion_rejects_provably_out_of_range_constants() {
    for source in [
        "fn main() { print(UInt8(256)) }",
        "fn main() { print(Int8(-129)) }",
        "fn main() { const big: UInt64 = 18446744073709551615 print(Int64(big)) }",
    ] {
        let errors = analyze_source(source).expect_err(source);
        assert!(
            errors
                .iter()
                .any(|error| error.kind == SemanticErrorKind::IntegerOverflow),
            "{source}"
        );
    }
    analyze_source("fn main() { print(UInt8(255)) print(Int8(-128)) }")
        .expect("boundary constants are representable");
}

#[test]
fn ordinary_conversion_does_not_accept_floats_for_narrow_targets() {
    assert!(analyze_source("fn f(value: Float64) -> UInt8 { return UInt8(value) }").is_err());
}

#[test]
fn int64_alias_keeps_the_failable_float_conversion_of_int() {
    assert!(
        analyze_source("fn main() { const value = Int64(1.5) print(value) }").is_err(),
        "Int64(Float64) needs try, as Int(Float64) does"
    );
    analyze_source(
        "fn read(value: Float64) throws ConversionError -> Int64 { return try Int64(value) }\nfn main() {}",
    )
    .expect("Int64(Float64) with try type-checks as Int");
}

#[test]
fn exactly_conversion_is_accepted_for_integer_and_float_values() {
    analyze_source("fn main() { const v: Int = 5 print(UInt8(exactly: v)) }")
        .expect("integer source is accepted");
    analyze_source("fn main() { const f: Float64 = 2.5 print(Int8(exactly: f)) }")
        .expect("Float64 source is accepted");
    analyze_source("fn main() { const w: UInt64 = 7 print(Int(exactly: w)) }")
        .expect("unsigned source is accepted");
}

#[test]
fn exactly_conversion_rejects_non_numeric_values() {
    let errors = analyze_source("fn main() { const b: Bool = true print(UInt8(exactly: b)) }")
        .expect_err("a Bool is not a numeric source");
    assert!(
        errors.iter().any(|error| matches!(
            &error.kind,
            SemanticErrorKind::UnsupportedIntegerConversion(reason) if reason.contains("exactly:")
        )),
        "{errors:?}"
    );
}

#[test]
fn a_user_function_named_like_a_conversion_keeps_its_labeled_call() {
    analyze_source(
        "fn UInt8(exactly value: Int) -> Int { return value }\nfn main() { print(UInt8(exactly: 5)) }",
    )
    .expect("a user function named UInt8 is an ordinary labeled call");
}

#[test]
fn nested_and_bound_conversions_of_known_values_are_checked_at_compile_time() {
    for source in [
        "fn main() { print(Int8(Int16(128))) }",
        "fn main() { const wide = Int16(128) print(Int8(wide)) }",
    ] {
        let errors = analyze_source(source).expect_err(source);
        assert_eq!(
            errors
                .iter()
                .filter(|error| error.kind == SemanticErrorKind::IntegerOverflow)
                .count(),
            1,
            "{source}: {errors:?}"
        );
    }
    analyze_source("fn main() { print(Int8(Int16(127))) print(UInt8(Int16(200))) }")
        .expect("in-range nested conversions are accepted");
}

#[test]
fn other_labels_on_integer_conversions_are_still_rejected() {
    let errors = analyze_source("fn main() { const f: Float64 = 1.5 print(Int(value: f)) }")
        .expect_err("only exactly: is implemented");
    assert!(
        errors.iter().any(|error| matches!(
            &error.kind,
            SemanticErrorKind::UnsupportedIntegerConversion(_)
        )),
        "{errors:?}"
    );
}

/// `T(literal)` types the literal as `T` when `T` holds it, so the full
/// `UInt64` range and the `Int8` minimum are accepted without a suffix.
#[test]
fn a_literal_conversion_argument_takes_the_target_kind_when_it_fits() {
    analyze_source(
        "fn main() { print(UInt64(18446744073709551615)) print(Int8(-128)) print(Int8(127)) }",
    )
    .expect("literals that fit the target are accepted");
}

/// A literal outside the target is still a constant overflow of the
/// conversion, as before: `Int8(200)` and `UInt8(-1)` are compile errors.
#[test]
fn a_literal_outside_the_conversion_target_is_a_constant_overflow() {
    for source in [
        "fn main() { print(Int8(200)) }",
        "fn main() { print(UInt8(-1)) }",
    ] {
        let errors = analyze_source(source).expect_err(source);
        assert!(
            errors
                .iter()
                .any(|error| matches!(error.kind, SemanticErrorKind::IntegerOverflow)),
            "{source}: {errors:?}"
        );
    }
}

/// `exactly:` types a literal outside the target as `Int` or `UInt64`, so the
/// conversion reports `failure` at run time rather than rejecting the literal.
#[test]
fn an_exactly_literal_outside_the_target_is_typed_for_failure() {
    analyze_source(
        "fn main() { print(UInt8(exactly: 300)) print(UInt8(exactly: 18446744073709551615)) }",
    )
    .expect("the literal is representable in a supported type");
}

/// Compound literal arithmetic keeps its `Int` evaluation, so an intermediate
/// value above the target does not turn an accepted conversion into an error.
#[test]
fn compound_literal_arithmetic_inside_a_conversion_keeps_int_evaluation() {
    analyze_source("fn main() { print(UInt8(200 + 100 - 100)) }")
        .expect("the compound constant is 200 and fits UInt8");
}

/// A negation under an unsigned target keeps its ordinary `Int` typing, and a
/// nested sign is never retyped, so these conversions still analyze as before.
#[test]
fn signed_literals_under_a_conversion_keep_their_ordinary_typing() {
    analyze_source("fn main() { print(UInt8(-0)) print(Int8(-(+128))) print(UInt8(exactly: -0)) }")
        .expect("these conversions were accepted before contextual literals");
}

/// A directly positive literal takes the target kind like a bare literal, so
/// `+` does not change the outcome of the conversion.
#[test]
fn directly_positive_literals_take_the_conversion_target() {
    analyze_source(
        "fn main() { print(UInt64(+18446744073709551615)) print(Int8(exactly: +18446744073709551615)) }",
    )
    .expect("a directly positive literal is typed like a bare literal");
}

/// A literal that no supported source type holds is a constant overflow at the
/// literal, for a negative, a positive, and a compound form. `exactly:` does not
/// turn it into `failure`, because there is no source type to convert from.
#[test]
fn exactly_literal_outside_every_source_type_is_a_constant_overflow() {
    for source in [
        "fn main() { print(UInt8(exactly: -9223372036854775809)) }",
        "fn main() { print(UInt8(exactly: 18446744073709551616)) }",
        "fn main() { print(UInt8(exactly: 18446744073709551616 - 1)) }",
    ] {
        let errors = analyze_source(source).expect_err(source);
        assert!(
            errors
                .iter()
                .any(|error| matches!(error.kind, SemanticErrorKind::IntegerOverflow)),
            "{source}: {errors:?}"
        );
    }
}

/// Compound literal arithmetic inside `exactly:` keeps its `Int` evaluation, so
/// the same expression as before is accepted, and its failure cases still fail.
#[test]
fn exactly_compound_literal_arithmetic_keeps_int_evaluation() {
    analyze_source(
        "fn main() { print(UInt8(exactly: 200 + 100 - 100)) print(UInt8(exactly: 200 + 100)) }",
    )
    .expect("compound constants keep the Int evaluation of exactly:");
}
