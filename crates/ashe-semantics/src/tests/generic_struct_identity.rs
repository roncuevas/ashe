//! CORE-3c-3.2: identity and deduplication of generic struct instances, and the
//! `nil` context rules of constructors. The registry is not public, so identity is
//! observed through the existing unique-instance limit hook: the smallest limit that
//! admits a program is the number of distinct instances it registers.

use super::*;
use crate::InstantiationLimit;
use crate::analyzer::analyze_with_unique_instance_limit;

const BOX: &str = "struct Box<T> { value: T }\n";
const PAIR: &str = "struct Pair<T, U> { first: T, second: U }\n";
const PLAIN: &str = "struct Plain { value: Int }\n";

fn program(declarations: &str, body: &str) -> String {
    format!("{declarations}fn main() {{\n{body}\n}}\n")
}

/// The semantic errors other than the temporary generic boundary.
pub(super) fn real_kinds(source: &str) -> Vec<SemanticErrorKind> {
    match analyze_source(source) {
        Ok(_) => Vec::new(),
        Err(errors) => errors
            .into_iter()
            .map(|error| error.kind)
            .filter(|kind| {
                !matches!(
                    kind,
                    SemanticErrorKind::UnsupportedGenericDeclaration { .. }
                )
            })
            .collect(),
    }
}

/// Unique-instance limit errors that `source` reports under `limit`.
fn unique_limit_errors(source: &str, limit: usize) -> usize {
    let program = parse(source).expect("test source should parse");
    match analyze_with_unique_instance_limit(source, &program, limit) {
        Ok(_) => 0,
        Err(errors) => errors
            .iter()
            .filter(|error| {
                matches!(
                    error.kind,
                    SemanticErrorKind::InstantiationLimitExceeded {
                        limit: InstantiationLimit::UniqueInstances(_),
                        ..
                    }
                )
            })
            .count(),
    }
}

/// The number of distinct instances `source` registers: the smallest limit that admits it.
pub(super) fn registered_instances(source: &str) -> usize {
    (1..=32)
        .find(|&limit| unique_limit_errors(source, limit) == 0)
        .expect("the program registers at most 32 instances")
}

// Constructions of one instance, repeated or annotated, register that instance once.
#[test]
fn repeated_constructions_of_one_instance_register_it_once() {
    let one = program(BOX, "    const a = Box(value: 1)");
    let repeated = program(
        BOX,
        "    const a = Box(value: 1)\n    const b = Box(value: 2)\n    const c: Box<Int> = Box(value: 3)",
    );
    assert_eq!(registered_instances(&repeated), registered_instances(&one));
}

// Different arguments are different instances of the same declaration.
#[test]
fn different_arguments_register_different_instances() {
    let one = program(BOX, "    const a = Box(value: 1)");
    let two = program(
        BOX,
        "    const a = Box(value: 1)\n    const b = Box(value: \"x\")",
    );
    assert_eq!(registered_instances(&two), registered_instances(&one) + 1);
}

// The order in which the fields are written does not change the instance.
#[test]
fn field_label_order_does_not_register_a_second_instance() {
    let forward = program(PAIR, "    const p = Pair(first: 1, second: \"x\")");
    let reversed = program(PAIR, "    const p = Pair(second: \"x\", first: 1)");
    let both = program(
        PAIR,
        "    const p = Pair(first: 1, second: \"x\")\n    const q = Pair(second: \"x\", first: 1)",
    );
    assert_eq!(real_kinds(&reversed), Vec::new());
    assert_eq!(registered_instances(&both), registered_instances(&forward));
    assert_eq!(
        registered_instances(&reversed),
        registered_instances(&forward)
    );
}

// Swapping the arguments of two parameters gives a different instance, not the same one:
// alone each form registers one instance, together they register two.
#[test]
fn swapped_arguments_register_a_different_instance() {
    let forward = program(PAIR, "    const p = Pair(first: 1, second: \"x\")");
    let swapped = program(PAIR, "    const p = Pair(first: \"x\", second: 1)");
    let both = program(
        PAIR,
        "    const p = Pair(first: 1, second: \"x\")\n    const q = Pair(first: \"x\", second: 1)",
    );
    assert_eq!(
        registered_instances(&both),
        registered_instances(&forward) + 1
    );
    assert_eq!(
        registered_instances(&swapped),
        registered_instances(&forward)
    );
}

// A transparent alias denotes the same instance, so it adds no registration.
#[test]
fn a_transparent_alias_does_not_register_a_redundant_instance() {
    let direct = program(BOX, "    const a: Box<Int> = Box(value: 1)");
    let aliased = program(
        &format!("{BOX}typealias IntBox = Box<Int>\n"),
        "    const a: IntBox = Box(value: 1)\n    const b: Box<Int> = Box(value: 2)",
    );
    assert_eq!(real_kinds(&aliased), Vec::new());
    assert_eq!(
        registered_instances(&aliased),
        registered_instances(&direct)
    );
}

// Nested instances are distinct from their arguments: `Box<Box<Int>>` is not `Box<Int>`.
#[test]
fn nested_instances_are_distinct_from_their_arguments() {
    let inner = program(BOX, "    const a = Box(value: 1)");
    let nested = program(
        BOX,
        "    const a = Box(value: 1)\n    const b = Box(value: Box(value: 1))",
    );
    assert_eq!(
        registered_instances(&nested),
        registered_instances(&inner) + 1
    );
}

// Each distinct body instance adds exactly one registration.
#[test]
fn body_constructions_are_counted_per_distinct_instance() {
    let one = program(BOX, "    const a = Box(value: 1)");
    let four = program(
        BOX,
        "    const a = Box(value: 1)\n    const b = Box(value: \"x\")\n    const c = Box(value: true)\n    const d = Box(value: 'c')",
    );
    assert_eq!(registered_instances(&four), registered_instances(&one) + 3);
}

// A fresh instance beyond the limit is reported.
#[test]
fn body_constructions_exceeding_the_unique_instance_limit_are_reported() {
    let source = program(
        BOX,
        "    const a = Box(value: 1)\n    const b = Box(value: \"x\")\n    const c = Box(value: true)\n    const d = Box(value: 'c')",
    );
    let ast = parse(&source).expect("test source should parse");
    let errors = analyze_with_unique_instance_limit(&source, &ast, 3)
        .expect_err("four distinct instances exceed a limit of three");
    assert!(
        errors.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::InstantiationLimitExceeded { .. }
        )),
        "{errors:?}"
    );
}

// An optional context gives `nil` its type, through the instance's own parameter.
#[test]
fn an_optional_context_infers_nil_for_the_parameter() {
    assert_eq!(
        real_kinds(&program(BOX, "    const b: Box<Int?> = Box(value: nil)")),
        Vec::new()
    );
    assert_eq!(
        real_kinds(&program(BOX, "    const b: Box<Int?>? = Box(value: nil)")),
        Vec::new()
    );
}

// Without a suitable context `nil` is `cannot_infer_nil`, as for a non-generic struct.
#[test]
fn nil_without_an_optional_parameter_matches_the_non_generic_diagnostic() {
    let generic = real_kinds(&program(BOX, "    const b: Box<Int> = Box(value: nil)"));
    let concrete = real_kinds(&program(PLAIN, "    const b: Plain = Plain(value: nil)"));
    assert_eq!(generic.len(), 1, "{generic:?}");
    assert!(
        matches!(generic[0], SemanticErrorKind::CannotInferNil),
        "{generic:?}"
    );
    assert_eq!(generic, concrete);
}
