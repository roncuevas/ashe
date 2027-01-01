//! Concrete aggregate arguments take their declared type as context (Codex P2 on #216): an
//! array or tuple literal passed to a parameter or field of a concrete type takes that type's
//! element types, so `[1]` into `Array<Int8>` is accepted. Generic functions and generic struct
//! constructors share this rule, and a misfit keeps its `type_mismatch` report.

use super::generic_struct_identity::{real_kinds, registered_instances};
use super::*;

/// Declared types with a literal aggregate that fits them.
const FITTING: &[(&str, &str)] = &[
    ("Array<Int8>", "[1]"),
    ("(Int8, Int8)", "(1, 2)"),
    ("Array<Array<Int8>>", "[[1], [2]]"),
    ("Array<Int8?>", "[nil]"),
];

/// Declared types with an aggregate that does not fit. `x` is an `Int` local in each program.
const MISFITTING: &[(&str, &str)] = &[
    ("Array<Int8>", "[x]"),
    ("Array<Int8>", "[\"a\"]"),
    ("(Int8, Int8)", "(1, 2, 3)"),
    ("Array<Int8>?", "[1]"),
];

/// A generic function whose second parameter is the concrete type under test.
fn function_program(parameter: &str, argument: &str) -> String {
    format!(
        "fn pack<T>(value: T, field: {parameter}) -> T {{ return value }}\n\
         fn main() {{ const x = 5 const p = pack(1, {argument}) }}\n"
    )
}

/// A generic struct whose second field is the concrete type under test.
fn constructor_program(field: &str, argument: &str) -> String {
    format!(
        "struct Packet<T> {{ value: T, field: {field} }}\n\
         fn main() {{ const x = 5 const p = Packet(value: 1, field: {argument}) }}\n"
    )
}

#[test]
fn concrete_aggregates_take_their_declared_types_in_functions_and_constructors() {
    for (parameter, argument) in FITTING {
        assert_eq!(
            real_kinds(&function_program(parameter, argument)),
            Vec::new(),
            "function parameter {parameter} with {argument}"
        );
        assert_eq!(
            real_kinds(&constructor_program(parameter, argument)),
            Vec::new(),
            "constructor field {parameter} with {argument}"
        );
    }
}

#[test]
fn misfitting_aggregates_keep_their_type_mismatch_in_functions_and_constructors() {
    for (parameter, argument) in MISFITTING {
        let function = real_kinds(&function_program(parameter, argument));
        let constructor = real_kinds(&constructor_program(parameter, argument));
        for (form, kinds) in [("function", &function), ("constructor", &constructor)] {
            assert!(
                !kinds.is_empty()
                    && kinds
                        .iter()
                        .all(|kind| matches!(kind, SemanticErrorKind::TypeMismatch { .. })),
                "{form} with {parameter} and {argument} must report only type_mismatch, got {kinds:?}"
            );
        }
    }
}

#[test]
fn constructor_and_function_agree_on_the_outcome_of_each_aggregate() {
    for (parameter, argument) in FITTING.iter().chain(MISFITTING) {
        let function_ok = real_kinds(&function_program(parameter, argument)).is_empty();
        let constructor_ok = real_kinds(&constructor_program(parameter, argument)).is_empty();
        assert_eq!(
            function_ok, constructor_ok,
            "function and constructor disagree on {parameter} with {argument}"
        );
    }
}

#[test]
fn context_typed_constructions_register_one_instance_per_distinct_type_argument() {
    let declaration = "struct Packet<T> { value: T, bytes: Array<Int8> }\n";
    let once = format!("{declaration}fn main() {{ const a = Packet(value: 1, bytes: [1]) }}\n");
    let repeated = format!(
        "{declaration}fn main() {{ const a = Packet(value: 1, bytes: [1]) const b = Packet(value: 1, bytes: [2]) }}\n"
    );
    let distinct = format!(
        "{declaration}fn main() {{ const x: Int8 = 1 const a = Packet(value: 1, bytes: [1]) const b = Packet(value: x, bytes: [1]) }}\n"
    );
    assert_eq!(registered_instances(&once), 1);
    assert_eq!(
        registered_instances(&repeated),
        1,
        "the same instance is not registered again when its arguments differ only in value"
    );
    assert_eq!(
        registered_instances(&distinct),
        2,
        "Packet<Int> and Packet<Int8> are distinct instances"
    );
}

// Codex (PR #216, on 812b85a): a tuple field with `nil` elements takes the optional element
// types of its declared tuple, so `(nil, 1)` into `(Int8?, Int8)` is accepted.
#[test]
fn a_tuple_field_with_nil_takes_its_declared_optional_element_types() {
    let source = "struct Pair<T> { value: T, pair: (Int8?, Int8) }\n\
                  fn main() { const p = Pair(value: 1, pair: (nil, 1)) }\n";
    assert_eq!(real_kinds(source), Vec::new());
}

// A concrete component that disagrees is a plain type mismatch. No type parameter is in
// conflict, so it must not be reported as conflicting evidence.
#[test]
fn a_concrete_component_failure_is_a_plain_type_mismatch() {
    let source = "struct Box2<T> { value: T, pair: (Int8, Int8) }\n\
                  fn main() { const p = Box2(value: 1, pair: (1, \"x\")) }\n";
    let found = real_kinds(source);
    assert!(
        !found.is_empty()
            && found
                .iter()
                .all(|kind| matches!(kind, SemanticErrorKind::TypeMismatch { .. })),
        "{found:?}"
    );
}
