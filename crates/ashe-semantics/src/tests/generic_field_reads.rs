//! CORE-3c-3.3: field reads on generic struct instances. A scalar field of a concrete
//! instance is read at its substituted type. Every other read reports
//! `semantic.generic_field_unsupported` once, without cascading. Reads never register an
//! already resolved instance nor consume its budget. Design: `docs/CORE_3C3_DESIGN.md` §6.

use super::generic_struct_identity::{real_kinds, registered_instances};
use super::*;
use crate::InstantiationLimit;
use crate::analyzer::analyze_with_substitution_work_limit;

const BOX: &str = "struct Box<T> { value: T }\n";
const PLAIN: &str = "struct Plain { value: Int }\n";

fn program(declarations: &str, body: &str) -> String {
    format!("{declarations}fn main() {{\n{body}\n}}\n")
}

/// The field names of every `generic_field_unsupported` error in `source`.
fn unsupported_fields(source: &str) -> Vec<String> {
    real_kinds(source)
        .into_iter()
        .filter_map(|kind| match kind {
            SemanticErrorKind::GenericFieldUnsupported { field_name, .. } => Some(field_name),
            _ => None,
        })
        .collect()
}

/// The semantic errors other than the boundary and the field diagnostic.
fn other_kinds(source: &str) -> Vec<SemanticErrorKind> {
    real_kinds(source)
        .into_iter()
        .filter(|kind| !matches!(kind, SemanticErrorKind::GenericFieldUnsupported { .. }))
        .collect()
}

fn accepted(source: &str) {
    let kinds = real_kinds(source);
    assert!(kinds.is_empty(), "expected no errors, found {kinds:?}");
}

/// Variant of each error, so that a concrete and a generic program can be compared
/// without their type names.
fn shapes(source: &str) -> Vec<std::mem::Discriminant<SemanticErrorKind>> {
    real_kinds(source)
        .iter()
        .map(std::mem::discriminant)
        .collect()
}

#[test]
fn scalar_fields_read_at_every_integer_width_and_signedness() {
    for name in [
        "Int8", "Int16", "Int32", "Int64", "Int", "UInt8", "UInt16", "UInt32", "UInt64",
    ] {
        accepted(&program(
            BOX,
            &format!("    const b: Box<{name}> = Box(value: 1)\n    const v: {name} = b.value"),
        ));
    }
}

#[test]
fn the_read_type_is_the_substituted_type_not_a_default() {
    let source = program(
        BOX,
        "    const b: Box<Int8> = Box(value: 1)\n    const v: Int = b.value",
    );
    assert!(
        real_kinds(&source)
            .iter()
            .any(|kind| matches!(kind, SemanticErrorKind::TypeMismatch { .. })),
        "Box<Int8>.value is Int8, so binding it to Int must be a type mismatch"
    );
}

#[test]
fn float_bool_and_char_fields_are_scalars() {
    accepted(&program(
        BOX,
        "    const f: Box<Float32> = Box(value: 1.5)\n    const x: Float32 = f.value\n    const d: Box<Float64> = Box(value: 2.5)\n    const y: Float64 = d.value",
    ));
    accepted(&program(
        BOX,
        "    const g = Box(value: true)\n    const h: Bool = g.value\n    const c = Box(value: 'c')\n    const k: Char = c.value",
    ));
}

#[test]
fn a_transparent_alias_of_a_scalar_reads_as_the_scalar() {
    accepted(&program(
        &format!("typealias Count = Int\n{BOX}"),
        "    const b: Box<Count> = Box(value: 1)\n    const v: Int = b.value",
    ));
}

#[test]
fn an_instance_alias_reads_the_same_instance() {
    let alias = program(
        &format!("typealias IntBox = Box<Int>\n{BOX}"),
        "    const a: IntBox = Box(value: 1)\n    const v: Int = a.value",
    );
    let direct = program(
        BOX,
        "    const a: Box<Int> = Box(value: 1)\n    const v: Int = a.value",
    );
    accepted(&alias);
    assert_eq!(registered_instances(&alias), registered_instances(&direct));
}

#[test]
fn managed_fields_are_blocked_with_one_diagnostic_each() {
    for (field_type, value) in [("String", "\"Ashe\""), ("Array<Int>", "[1]")] {
        let source = program(
            BOX,
            &format!("    const b: Box<{field_type}> = Box(value: {value})\n    const v = b.value"),
        );
        assert_eq!(unsupported_fields(&source), ["value"], "{field_type}");
        assert!(other_kinds(&source).is_empty(), "{field_type}");
    }
}

#[test]
fn composite_nominal_fields_are_blocked() {
    let source = program(
        &format!("struct Point {{ x: Int }}\n{BOX}"),
        "    const b: Box<Point> = Box(value: Point(x: 1))\n    const v = b.value",
    );
    assert_eq!(unsupported_fields(&source), ["value"]);
    assert!(other_kinds(&source).is_empty());
}

#[test]
fn optional_tuple_and_enum_fields_are_blocked() {
    let holder = "struct Holder<T> { maybe: Int?, pair: (Int, Int), other: T }\n";
    for read in ["maybe", "pair"] {
        let source = program(
            holder,
            &format!(
                "    const h = Holder(maybe: nil, pair: (1, 2), other: 1)\n    const v = h.{read}"
            ),
        );
        assert_eq!(unsupported_fields(&source), [read], "{read}");
        assert!(other_kinds(&source).is_empty(), "{read}");
    }
    let enumerated = program(
        "enum Color { case red case green }\nstruct Tagged<T> { color: Color, value: T }\n",
        "    const t = Tagged(color: Color.red, value: 1)\n    const c = t.color",
    );
    assert_eq!(unsupported_fields(&enumerated), ["color"]);
}

#[test]
fn nested_instances_are_blocked_and_their_scalar_fields_are_reached_through_a_concrete_holder() {
    let outer = format!("struct Outer<T> {{ inner: Box<T> }}\n{BOX}");
    let source = program(
        &outer,
        "    const o = Outer(inner: Box(value: 1))\n    const v: Int = o.inner.value",
    );
    assert_eq!(unsupported_fields(&source), ["inner"]);
    assert!(other_kinds(&source).is_empty());

    accepted(&program(
        &format!("struct Holder {{ b: Box<Int> }}\n{BOX}"),
        "    const h = Holder(b: Box(value: 1))\n    const v: Int = h.b.value",
    ));
}

#[test]
fn generic_body_reads_are_blocked_even_for_scalar_fields() {
    let source = "struct Tagged<T> { count: Int, value: T }\nfn count<T>(tagged: Tagged<T>) -> Int { return tagged.count }\nfn main() {}\n";
    assert_eq!(unsupported_fields(source), ["count"]);
    assert!(other_kinds(source).is_empty());
}

#[test]
fn unknown_fields_keep_the_existing_diagnostic() {
    let source = program(BOX, "    const b = Box(value: 1)\n    const v = b.missing");
    assert!(unsupported_fields(&source).is_empty());
    assert!(
        real_kinds(&source)
            .iter()
            .any(|kind| matches!(kind, SemanticErrorKind::UnknownStructField { .. }))
    );
}

#[test]
fn a_blocked_read_does_not_cascade_into_its_uses() {
    let source = program(
        BOX,
        "    const b = Box(value: \"Ashe\")\n    const v = b.value\n    const w: String = v\n    const n: Int = v",
    );
    assert_eq!(unsupported_fields(&source), ["value"]);
    assert!(other_kinds(&source).is_empty());
}

/// The production substitution budget of one context (`MAX_SUBSTITUTION_WORK`).
const SUBSTITUTION_WORK: usize = 250_000;

/// The smallest substitution budget that admits `source` without a work limit error.
fn required_substitution_work(source: &str) -> usize {
    let program = parse(source).expect("test source should parse");
    let admits = |limit: usize| match analyze_with_substitution_work_limit(source, &program, limit)
    {
        Ok(_) => true,
        Err(errors) => !errors.iter().any(|error| {
            matches!(
                error.kind,
                SemanticErrorKind::InstantiationLimitExceeded {
                    limit: InstantiationLimit::SubstitutionWork(_),
                    ..
                }
            )
        }),
    };
    assert!(
        admits(SUBSTITUTION_WORK),
        "the program must fit the production budget"
    );
    let (mut low, mut high) = (1, SUBSTITUTION_WORK);
    while low < high {
        let middle = low + (high - low) / 2;
        if admits(middle) {
            high = middle;
        } else {
            low = middle + 1;
        }
    }
    low
}

#[test]
fn repeated_reads_of_a_resolved_instance_take_no_instance_and_no_budget() {
    let none = program(BOX, "    const b = Box(value: 1)");
    let mut body = String::from("    const b = Box(value: 1)\n");
    for index in 0..500 {
        body.push_str(&format!("    const v{index}: Int = b.value\n"));
    }
    let many = program(BOX, &body);
    accepted(&many);
    assert_eq!(registered_instances(&none), registered_instances(&many));
    assert_eq!(
        required_substitution_work(&none),
        required_substitution_work(&many),
        "reads of a resolved instance must not consume the substitution budget"
    );
}

#[test]
fn a_scalar_read_does_not_move_the_root_instance() {
    let declarations = format!("{BOX}fn take(b: own Box<Int>) {{}}\n");
    accepted(&program(
        &declarations,
        "    const b = Box(value: 1)\n    const v: Int = b.value\n    const w: Int = b.value\n    take(b)",
    ));
}

#[test]
fn a_scalar_read_passed_by_value_keeps_the_root_usable() {
    accepted(&format!(
        "{BOX}fn show(x: Int) {{}}\nfn main() {{\n    const b = Box(value: 1)\n    show(b.value)\n    show(b.value)\n    const v: Int = b.value\n}}\n"
    ));
}

#[test]
fn a_root_moved_before_a_read_still_reports_its_move() {
    let source = format!(
        "{BOX}fn take(b: own Box<Int>) {{}}\nfn main() {{\n    const b = Box(value: 1)\n    take(b)\n    const v: Int = b.value\n}}\n"
    );
    assert!(
        !other_kinds(&source).is_empty(),
        "reading a moved instance must keep reporting the move"
    );
}

#[test]
fn a_scalar_field_passed_as_an_owned_value_matches_a_concrete_struct() {
    let generic = program(BOX, "    const b = Box(value: 1)\n    show(b.value)");
    let concrete = program(PLAIN, "    const b = Plain(value: 1)\n    show(b.value)");
    let helper = "fn show(x: own Int) {}\n";
    let generic = generic.replacen("fn main() {", &format!("{helper}fn main() {{"), 1);
    let concrete = concrete.replacen("fn main() {", &format!("{helper}fn main() {{"), 1);
    assert_eq!(shapes(&generic), shapes(&concrete));
}

#[test]
fn a_task_reads_a_scalar_field_under_the_same_capture_rules_as_a_concrete_struct() {
    let generic = program(
        BOX,
        "    const b = Box(value: 1)\n    taskgroup {\n        task {\n            const v: Int = b.value\n        }\n    }",
    );
    let concrete = program(
        PLAIN,
        "    const b = Plain(value: 1)\n    taskgroup {\n        task {\n            const v: Int = b.value\n        }\n    }",
    );
    assert_eq!(shapes(&generic), shapes(&concrete));
}

#[test]
fn a_read_of_an_invalid_instance_reports_only_its_own_error() {
    let source = program(
        BOX,
        "    const b: Box<Int8> = Box(value: 1000)\n    const v: Int8 = b.value",
    );
    assert!(unsupported_fields(&source).is_empty());
    assert!(
        real_kinds(&source)
            .iter()
            .any(|kind| matches!(kind, SemanticErrorKind::IntegerLiteralOutOfRange { .. }))
    );
}

#[test]
fn a_parameter_instance_is_validated_and_registered_by_its_first_read() {
    let source = format!("{BOX}fn read(b: Box<Int>) -> Int {{ return b.value }}\nfn main() {{}}\n");
    accepted(&source);
    assert_eq!(registered_instances(&source), 1);
}

#[test]
fn the_boundary_still_reports_the_generic_declaration_once() {
    let source = program(
        BOX,
        "    const b = Box(value: 1)\n    const v: Int = b.value",
    );
    let boundaries = match analyze_source(&source) {
        Ok(_) => 0,
        Err(errors) => errors
            .iter()
            .filter(|error| {
                matches!(
                    error.kind,
                    SemanticErrorKind::UnsupportedGenericDeclaration { .. }
                )
            })
            .count(),
    };
    assert_eq!(boundaries, 1);
}
