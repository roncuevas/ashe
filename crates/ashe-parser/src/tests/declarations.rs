use crate::{FrontendError, parse};
use ashe_ast::*;

#[test]
fn parses_import_paths_before_declarations() {
    let program = parse("import Geometry.Point\nimport Shared.Math\nfn main() {}")
        .expect("module imports parse before declarations");
    assert_eq!(program.imports.len(), 2);
    assert_eq!(program.imports[0].path, ["Geometry", "Point"]);
    assert_eq!(program.imports[1].path, ["Shared", "Math"]);
    assert_eq!(program.functions[0].visibility, Visibility::Private);
}

#[test]
fn parses_foreign_c_prototypes_and_export_annotation() {
    let program = parse(
        r#"foreign "C" from "fixture" {
            fn fixture_add(left: Int, right: Int) -> Int
            async fn future_value<T>(value: T) throws Failure -> T
        }
        @export(abi: "C", name: "ashe_add")
        fn add(left: Int, right: Int) -> Int { return left + right }
        fn main() {}"#,
    )
    .expect("foreign prototypes and exports parse");
    assert_eq!(program.foreign_blocks.len(), 1);
    let block = &program.foreign_blocks[0];
    assert_eq!(block.abi, "C");
    assert_eq!(block.library, "fixture");
    assert_eq!(block.functions.len(), 2);
    assert_eq!(block.functions[1].type_parameters[0].name, "T");
    assert!(block.functions[1].async_span.is_some());
    assert!(block.functions[1].throws_type.is_some());
    assert_eq!(program.functions[0].export.as_ref().unwrap().abi, "C");
    assert_eq!(
        program.functions[0].export.as_ref().unwrap().name,
        "ashe_add"
    );
}

#[test]
fn rejects_bodies_in_foreign_function_declarations() {
    assert!(parse(r#"foreign "C" from "fixture" { fn imported() {} } fn main() {}"#).is_err());
}

#[test]
fn rejects_malformed_export_annotation() {
    assert!(parse("@export(name: \"ashe_add\", abi: \"C\") fn add() {} fn main() {}").is_err());
    assert!(parse("@other(abi: \"C\", name: \"ashe_add\") fn add() {} fn main() {}").is_err());
}

#[test]
fn parses_visibility_modifiers_for_all_top_level_declarations() {
    let program = parse(
        "public typealias Count = Int package protocol Measured {} private enum State { case ready } public struct Point { x: Int } package async fn measure() {} fn main() {}",
    )
    .expect("visibility modifiers are accepted before declarations");
    assert_eq!(program.type_aliases[0].visibility, Visibility::Public);
    assert_eq!(program.protocols[0].visibility, Visibility::Package);
    assert_eq!(program.enums[0].visibility, Visibility::Private);
    assert_eq!(program.structs[0].visibility, Visibility::Public);
    assert_eq!(program.functions[0].visibility, Visibility::Package);
}

#[test]
fn rejects_imports_after_the_first_declaration() {
    let FrontendError::Syntax(error) = parse("fn main() {}\nimport Geometry.Point")
        .expect_err("imports must remain a file prefix")
    else {
        panic!("expected syntax error");
    };
    assert_eq!(error.kind, crate::ParseErrorKind::ImportAfterDeclaration);
}

#[test]
fn parses_file_level_type_aliases_for_composed_types() {
    let program = parse(
            "typealias UserId = Int typealias UserIds = Array<UserId>? typealias UserLabel = (String, UserId) fn main() {}",
        )
        .expect("type aliases should parse before other declarations");
    assert_eq!(program.type_aliases.len(), 3);
    assert_eq!(program.type_aliases[0].name, "UserId");
    let TypeNameKind::Named { name, arguments } = &program.type_aliases[1].type_name.kind else {
        panic!("expected a named generic alias target");
    };
    assert_eq!(name, "Array");
    assert!(program.type_aliases[1].type_name.optional);
    assert_eq!(arguments.len(), 1);
    assert!(matches!(
        program.type_aliases[2].type_name.kind,
        TypeNameKind::Tuple(_)
    ));
}
#[test]
fn parses_the_initial_program_shape() {
    let program = parse(
            "fn main() {\n    const language = \"Ashe\"\n    const version: Float64 = 0.1\n    print(\"Hello, \\(language)!\")\n    print(version)\n}",
        )
        .expect("sample program should parse");
    assert_eq!(program.functions.len(), 1);
    let main = &program.functions[0];
    assert_eq!(main.name, "main");
    assert_eq!(main.body.statements.len(), 4);
    let Statement::Binding(version) = &main.body.statements[1] else {
        panic!("expected version binding");
    };
    assert!(matches!(
        &version.type_annotation.as_ref().unwrap().kind,
        TypeNameKind::Named { name, .. } if name == "Float64"
    ));
}
#[test]
fn parses_mixed_external_and_positional_argument_labels() {
    let program = parse(
            "fn combine(first left: Int, _ middle: Int, last: Int) {} fn main() { combine(first: 1, 2, last: 3) }",
        )
        .expect("argument labels should parse");
    let parameters = &program.functions[0].parameters;
    assert_eq!(parameters[0].external_label.as_deref(), Some("first"));
    assert_eq!(parameters[1].external_label, None);
    assert_eq!(parameters[2].external_label, None);
    let Statement::Expression(call) = &program.functions[1].body.statements[0] else {
        panic!("expected a function call");
    };
    let ExpressionKind::LabeledCall { arguments, .. } = &call.kind else {
        panic!("expected labeled call syntax");
    };
    assert_eq!(
        arguments
            .iter()
            .map(|arg| arg.label.as_deref())
            .collect::<Vec<_>>(),
        [Some("first"), None, Some("last")]
    );
}

#[test]
fn parses_parameter_ownership_modes_with_external_labels() {
    let program = parse(
        "fn use(_ value: own String, borrowed item: borrow mutable Array<Int>, item: copy Int) {} fn main() {}",
    )
    .expect("ownership modes should parse");
    let parameters = &program.functions[0].parameters;
    assert_eq!(parameters[0].ownership, ParameterOwnership::Own);
    assert_eq!(parameters[1].ownership, ParameterOwnership::BorrowMutable);
    assert_eq!(parameters[2].ownership, ParameterOwnership::Copy);
    assert_eq!(parameters[0].external_label, None);
    assert_eq!(parameters[1].external_label.as_deref(), Some("borrowed"));
}
#[test]
fn parses_expression_bodied_functions() {
    let program = parse("fn triple(value: Int) = value * 3 fn main() { print(triple(4)) }")
        .expect("expression-bodied function should parse");
    let function = &program.functions[0];
    assert!(function.expression_body);
    assert!(function.return_type.is_none());
    let Statement::Return {
        value: Some(expression),
        ..
    } = &function.body.statements[0]
    else {
        panic!("expression body should lower to a return statement");
    };
    assert!(matches!(expression.kind, ExpressionKind::Binary { .. }));
}

#[test]
fn parses_async_function_modifier_with_source_span() {
    let program = parse("async fn load() {} fn main() {}").expect("async declaration parses");
    let async_function = &program.functions[0];
    assert_eq!(async_function.name, "load");
    let modifier = async_function
        .async_span
        .expect("async modifier span should be preserved");
    assert_eq!(
        &"async fn load() {} fn main() {}"[modifier.start..modifier.end],
        "async"
    );
    assert_eq!(async_function.span.start, modifier.start);
    assert_eq!(program.functions[1].async_span, None);
}
#[test]
fn parses_unconstrained_generic_function_parameters() {
    let program = parse(
            "fn identity<T>(value: T) -> T { return value } fn pair<A, B>(left: A, right: B) -> (A, B) { return (left, right) } fn main() {}",
        )
        .expect("generic function syntax should parse");
    assert_eq!(program.functions[0].type_parameters[0].name, "T");
    assert_eq!(program.functions[1].type_parameters.len(), 2);
    assert_eq!(program.functions[1].type_parameters[0].name, "A");
    assert_eq!(program.functions[1].type_parameters[1].name, "B");
}
#[test]
fn parses_empty_user_protocol_declarations() {
    let program =
        parse("protocol Sendable {} struct Message: Sendable { text: String } fn main() {}")
            .expect("empty protocol declaration should parse");
    assert_eq!(program.protocols.len(), 1);
    assert_eq!(program.protocols[0].name, "Sendable");
    assert_eq!(program.structs[0].conformances, ["Sendable"]);
}
#[test]
fn parses_get_only_protocol_property_requirements() {
    let program = parse(
            "protocol Identifiable { var id: Int { get } } struct User: Identifiable { id: Int } fn main() {}",
        )
        .expect("get-only protocol property should parse");
    assert_eq!(program.protocols[0].properties.len(), 1);
    assert_eq!(program.protocols[0].properties[0].name, "id");

    assert!(parse("protocol Identifiable { var id: Int { get set } } fn main() {}").is_err());
}
#[test]
fn parses_protocol_constrained_generic_parameters() {
    let program = parse(
        "fn same<T: Equatable>(left: T, right: T) -> Bool { return left == right } fn main() {}",
    )
    .expect("protocol constraints should parse");
    assert_eq!(program.functions[0].type_parameters[0].name, "T");
    assert_eq!(
        program.functions[0].type_parameters[0].constraints,
        ["Equatable"]
    );
}
#[test]
fn parses_composed_generic_protocol_constraints() {
    let program = parse(
            "protocol Marker {} fn equal<T: Equatable & Marker>(left: T, right: T) -> Bool { return left == right } fn main() {}",
        )
        .expect("composed protocol constraints should parse");
    assert_eq!(
        program.functions[0].type_parameters[0].constraints,
        ["Equatable", "Marker"]
    );
}
#[test]
fn parses_explicit_builtin_protocol_conformances() {
    let program = parse(
            "struct Point: Equatable { x: Int } enum Direction: Equatable { case north case south } fn main() {}",
        )
        .expect("explicit protocol conformances should parse");
    assert_eq!(program.structs[0].conformances, ["Equatable"]);
    assert_eq!(program.enums[0].conformances, ["Equatable"]);
}
#[test]
fn parses_nested_tuple_binding_patterns_and_annotations() {
    let program =
        parse("fn main() { const (status, (payload, code)): (Int, (String, Int)) = result }")
            .expect("nested tuple binding should parse");
    let Statement::Binding(binding) = &program.functions[0].body.statements[0] else {
        panic!("expected binding");
    };
    let BindingPattern::Tuple { elements, .. } = &binding.pattern else {
        panic!("expected a tuple binding pattern");
    };
    assert_eq!(elements.len(), 2);
    assert!(matches!(
        &elements[1],
        BindingPattern::Tuple { elements, .. }
            if elements.len() == 2
                && matches!(&elements[0], BindingPattern::Name { name, .. } if name == "payload")
    ));
    assert!(binding.type_annotation.is_some());
}
#[test]
fn parses_stored_struct_fields_named_initializers_and_access() {
    let program = parse(
            "struct Point { x: Int, y: Int, } fn main() { var point = Point(y: 2, x: 1) point.x = 3 print(point.x) }",
        )
        .expect("struct syntax should parse");
    assert_eq!(program.structs.len(), 1);
    assert_eq!(program.structs[0].name, "Point");
    assert_eq!(program.structs[0].fields.len(), 2);
    let Statement::Binding(point) = &program.functions[0].body.statements[0] else {
        panic!("expected struct value binding");
    };
    let ExpressionKind::StructLiteral { name, fields } = &point.initializer.kind else {
        panic!("expected named struct initializer");
    };
    assert_eq!(name, "Point");
    assert_eq!(
        fields
            .iter()
            .map(|field| field.name.as_str())
            .collect::<Vec<_>>(),
        ["y", "x"]
    );
    let Statement::Assignment(assignment) = &program.functions[0].body.statements[1] else {
        panic!("expected field assignment");
    };
    assert!(matches!(
        &assignment.target.kind,
        ExpressionKind::MemberAccess { .. }
    ));
    let Statement::Expression(print) = &program.functions[0].body.statements[2] else {
        panic!("expected member access expression");
    };
    let ExpressionKind::Call { arguments, .. } = &print.kind else {
        panic!("expected print call");
    };
    assert!(matches!(
        arguments[0].kind,
        ExpressionKind::MemberAccess { .. }
    ));
}
#[test]
fn parses_payload_free_enums_and_exhaustive_switch_branches() {
    let program = parse("enum Direction { case north case south } fn main() { const direction = Direction.north switch direction { case .north { print(1) } case .south { print(2) } } }")
            .expect("enum and switch syntax should parse");
    assert_eq!(program.enums[0].name, "Direction");
    assert_eq!(
        program.enums[0]
            .cases
            .iter()
            .map(|case| case.name.as_str())
            .collect::<Vec<_>>(),
        ["north", "south"]
    );
    let Statement::Switch { value, cases, .. } = &program.functions[0].body.statements[1] else {
        panic!("expected switch statement");
    };
    assert!(matches!(value.kind, ExpressionKind::Identifier(ref name) if name == "direction"));
    assert_eq!(
        cases
            .iter()
            .map(|case| case.case_name.as_deref())
            .collect::<Vec<_>>(),
        [Some("north"), Some("south")]
    );
}
#[test]
fn parses_associated_enum_values_and_case_bindings() {
    let program = parse(
            "enum Outcome { case success(String,) case failure(Int) } fn main() { const result = Outcome.success(\"ok\") switch result { case .success(value) { print(value) } case .failure(code) { print(code) } } }",
        )
        .expect("associated enum payloads should parse");
    assert_eq!(program.enums[0].cases[0].payload_types.len(), 1);
    assert_eq!(program.enums[0].cases[1].payload_types.len(), 1);
    let Statement::Switch { cases, .. } = &program.functions[0].body.statements[1] else {
        panic!("expected switch statement");
    };
    assert!(matches!(
        &cases[0].payload_bindings[0],
        BindingPattern::Name { name, .. } if name == "value"
    ));
    assert!(matches!(
        &cases[1].payload_bindings[0],
        BindingPattern::Name { name, .. } if name == "code"
    ));
}
#[test]
fn parses_provisional_wildcard_switch_branch() {
    let program = parse(
            "enum Outcome { case success(String) case failure(Int) } fn main() { const result = Outcome.success(\"ok\") switch result { case .success(value) { print(value) } case _ { print(\"other\") } } }",
        )
        .expect("wildcard switch branch should parse");
    let Statement::Switch { cases, .. } = &program.functions[0].body.statements[1] else {
        panic!("expected switch statement");
    };
    assert_eq!(cases[0].case_name.as_deref(), Some("success"));
    assert_eq!(cases[1].case_name, None);
    assert!(cases[1].payload_bindings.is_empty());
}
#[test]
fn parses_discarded_enum_payloads() {
    let program = parse(
            "enum Response { case value(String, Int) } fn main() { const result = Response.value(\"ok\", 201) switch result { case .value(_, status) { print(status) } } }",
        )
        .expect("discarded enum payload should parse");
    let Statement::Switch { cases, .. } = &program.functions[0].body.statements[1] else {
        panic!("expected switch statement");
    };
    assert!(matches!(
        cases[0].payload_bindings[0],
        BindingPattern::Discard { .. }
    ));
    assert!(matches!(
        &cases[0].payload_bindings[1],
        BindingPattern::Name { name, .. } if name == "status"
    ));
}
#[test]
fn parses_nested_tuple_patterns_in_enum_payloads() {
    let program = parse(
            "enum Event { case record((String, (Int, Bool))) case empty } fn main() { const event = Event.record((\"item\", (3, true))) switch event { case .record((name, (count, _))) { print(name) print(count) } case .empty {} } }",
        )
        .expect("nested tuple payload patterns should parse");
    let Statement::Switch { cases, .. } = &program.functions[0].body.statements[1] else {
        panic!("expected switch statement");
    };
    let BindingPattern::Tuple { elements, .. } = &cases[0].payload_bindings[0] else {
        panic!("expected outer tuple pattern");
    };
    assert!(matches!(
        &elements[0],
        BindingPattern::Name { name, .. } if name == "name"
    ));
    let BindingPattern::Tuple { elements, .. } = &elements[1] else {
        panic!("expected nested tuple pattern");
    };
    assert!(matches!(
        &elements[0],
        BindingPattern::Name { name, .. } if name == "count"
    ));
    assert!(matches!(elements[1], BindingPattern::Discard { .. }));
}
#[test]
fn rejects_empty_enums_and_switches() {
    assert!(parse("enum Empty {} fn main() {}").is_err());
    assert!(parse("fn main() { switch value {} }").is_err());
}
