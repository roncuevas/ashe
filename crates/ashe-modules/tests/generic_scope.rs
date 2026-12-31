//! Generic struct and enum parameters live in their declaration's scope: they
//! shadow module symbols inside that declaration and never leak out of it.

use std::collections::BTreeMap;

use ashe_ast::{Program, TypeName, TypeNameKind};
use ashe_modules::{ModuleId, ModuleSource, resolve_package};

fn resolve(source: &str) -> Result<Program, Vec<ashe_modules::ModuleError>> {
    let module = ModuleSource {
        id: ModuleId {
            package: "app".to_owned(),
            logical_path: vec!["main".to_owned()],
        },
        display_path: "app/main".to_owned(),
        source: source.to_owned(),
        program: ashe_parser::parse(source).expect("test module should parse"),
        names: None,
    };
    let dependencies = BTreeMap::from([("app".to_owned(), Vec::new())]);
    resolve_package(vec![module], &dependencies, "app").map(|resolved| resolved.program)
}

fn named(type_name: &TypeName) -> &str {
    match &type_name.kind {
        TypeNameKind::Named { name, .. } => name,
        TypeNameKind::Tuple(_) => panic!("expected a named type"),
    }
}

fn canonical_struct_name(program: &Program, plain: &str) -> String {
    program
        .structs
        .iter()
        .find(|decl| decl.name.ends_with(plain))
        .map(|decl| decl.name.clone())
        .expect("struct should resolve")
}

#[test]
fn struct_parameter_shadows_a_module_struct_of_the_same_name() {
    let program = resolve("struct T { x: Int } struct Box<T> { value: T } fn main() {}")
        .expect("shadowing a module symbol with a generic parameter should resolve");
    let module_t = canonical_struct_name(&program, "T");
    let boxed = program
        .structs
        .iter()
        .find(|decl| decl.name.ends_with("Box"))
        .expect("Box should resolve");
    // The field refers to the parameter, not to the module struct `T`.
    assert_eq!(named(&boxed.fields[0].type_name), "T");
    assert_ne!(named(&boxed.fields[0].type_name), module_t);
}

#[test]
fn enum_payload_parameter_shadows_a_module_struct_of_the_same_name() {
    let program =
        resolve("struct T { x: Int } enum Maybe<T> { case some(T) case none } fn main() {}")
            .expect("enum payload parameter should resolve");
    let maybe = program
        .enums
        .iter()
        .find(|decl| decl.name.ends_with("Maybe"))
        .expect("enum");
    assert_eq!(named(&maybe.cases[0].payload_types[0]), "T");
}

#[test]
fn struct_parameter_does_not_leak_into_a_function_signature() {
    let program = resolve(
        "struct T { x: Int } struct Box<T> { value: T } fn read(value: T) -> Int { return 0 } fn main() {}",
    )
    .expect("a function outside the generic declaration sees the module struct");
    let module_t = canonical_struct_name(&program, "T");
    let read = program
        .functions
        .iter()
        .find(|function| function.name.ends_with("read"))
        .expect("read should resolve");
    assert_eq!(named(&read.parameters[0].type_name), module_t);
}

#[test]
fn struct_parameter_does_not_leak_into_a_sibling_declaration() {
    // `Other` uses `T` without declaring it: the name must resolve as a module
    // symbol there, which here is the struct `T`.
    let program = resolve(
        "struct T { x: Int } struct Box<T> { value: T } struct Other { inner: T } fn main() {}",
    )
    .expect("sibling declaration should resolve against the module scope");
    let module_t = canonical_struct_name(&program, "T");
    let other = program
        .structs
        .iter()
        .find(|decl| decl.name.ends_with("Other"))
        .expect("Other should resolve");
    assert_eq!(named(&other.fields[0].type_name), module_t);
}

#[test]
fn generic_constraints_resolve_as_protocols() {
    let program =
        resolve("protocol Marker {} struct Container<T: Marker> { value: T } fn main() {}")
            .expect("constraint should resolve");
    let container = program
        .structs
        .iter()
        .find(|decl| decl.name.ends_with("Container"))
        .expect("Container should resolve");
    let constraint = &container.type_parameters[0].constraints[0];
    assert!(constraint.ends_with("Marker"), "{constraint}");
    assert_ne!(constraint, "Marker", "protocol name should be canonical");
}

#[test]
fn public_generic_declarations_do_not_report_their_parameters_as_unknown() {
    let result = resolve(
        "public struct Box<T> { value: T } public enum Maybe<U> { case some(U) case none } fn main() {}",
    );
    assert!(
        result.is_ok(),
        "public generic interfaces should resolve: {:?}",
        result.err()
    );
}
