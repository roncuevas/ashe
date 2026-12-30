use crate::{FrontendError, parse};

#[test]
fn parses_generic_struct_and_enum_type_parameters() {
    let program = parse(
        "struct Box<T> { value: T } struct Pair<T, U> { first: T, second: U } enum Maybe<T> { case some(T) case none } fn main() {}",
    )
    .expect("generic struct and enum declarations should parse");
    assert_eq!(program.structs[0].type_parameters.len(), 1);
    assert_eq!(program.structs[0].type_parameters[0].name, "T");
    let pair = &program.structs[1].type_parameters;
    assert_eq!(
        pair.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
        ["T", "U"]
    );
    assert_eq!(program.enums[0].name, "Maybe");
    assert_eq!(program.enums[0].type_parameters[0].name, "T");
    assert_eq!(program.enums[0].cases[0].payload_types.len(), 1);
}

#[test]
fn parses_constrained_generic_struct_parameters_with_conformances() {
    let program = parse(
        "protocol Marker {} struct Container<T: Copyable & Marker>: Marker { value: T } enum Choice<T: Marker>: Marker { case one(T) } fn main() {}",
    )
    .expect("constrained generic declarations with conformances should parse");
    let container = &program.structs[0];
    assert_eq!(
        container.type_parameters[0].constraints,
        ["Copyable", "Marker"]
    );
    assert_eq!(container.conformances, ["Marker"]);
    assert_eq!(program.enums[0].type_parameters[0].constraints, ["Marker"]);
    assert_eq!(program.enums[0].conformances, ["Marker"]);
}

#[test]
fn nested_generic_type_arguments_parse_in_generic_fields() {
    let program = parse(
        "struct Box<T> { value: T } struct Outer<T> { inner: Box<Box<T>>, pair: (Box<T>, Int) } fn main() {}",
    )
    .expect("nested generic field types should parse");
    assert_eq!(program.structs[1].fields.len(), 2);
    assert_eq!(program.structs[1].type_parameters[0].name, "T");
}

#[test]
fn non_generic_declarations_have_no_type_parameters() {
    let program = parse("struct Point { x: Int } enum Direction { case north } fn main() {}")
        .expect("non-generic declarations should parse");
    assert!(program.structs[0].type_parameters.is_empty());
    assert!(program.enums[0].type_parameters.is_empty());
}

#[test]
fn generic_declarations_keep_type_parameter_spans_for_diagnostics() {
    let source = "struct Box<T> { value: T } fn main() {}";
    let program = parse(source).expect("generic struct should parse");
    let span = program.structs[0].type_parameters[0].span;
    assert_eq!(&source[span.start..span.end], "T");
}

#[test]
fn rejects_malformed_generic_struct_and_enum_lists() {
    for source in [
        "struct Box<> { value: Int } fn main() {}",
        "struct Box<T { value: T } fn main() {}",
        "struct Box<T,> { value: T } fn main() {}",
        "struct Box<T: > { value: T } fn main() {}",
        "enum Maybe<> { case none } fn main() {}",
        "enum Maybe<T { case none } fn main() {}",
        "enum Maybe<T, { case none } fn main() {}",
    ] {
        let error = parse(source).expect_err(source);
        assert!(
            matches!(error, FrontendError::Syntax(_)),
            "{source}: expected a located parse error, got {error:?}"
        );
    }
}

#[test]
fn generic_function_parameter_rules_are_unchanged() {
    assert!(parse("fn f<>(value: Int) {} fn main() {}").is_err());
    assert!(parse("fn f<T,>(value: T) {} fn main() {}").is_err());
    let program = parse("fn f<T: Equatable & Copyable>(value: T) {} fn main() {}")
        .expect("constrained function parameters should parse");
    assert_eq!(
        program.functions[0].type_parameters[0].constraints,
        ["Equatable", "Copyable"]
    );
}
