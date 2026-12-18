use super::*;

fn analyze_source(source: &str) -> Result<crate::Analysis, Vec<crate::SemanticError>> {
    let program = ashe_parser::parse(source).expect("test source should parse");
    super::analyze(source, &program)
}

#[test]
fn accepts_supported_c_scalar_imports_only_inside_unsafe_blocks() {
    let source = r#"
foreign "C" from "math" {
    fn c_add(lhs: Int, rhs: Int) -> Int
    fn c_scale(value: Float64) -> Float64
    fn c_flush()
}

fn main() {
    const value = unsafe { c_add(20, 22) }
    const scaled = unsafe { c_scale(1.5) }
    unsafe { c_flush() }
    print(value)
    print(scaled)
}
"#;
    analyze_source(source).expect("supported scalar declarations type check");

    let unsafe_call =
        "foreign \"C\" from \"math\" { fn c_add(a: Int, b: Int) -> Int } fn main() { c_add(1, 2) }";
    let errors = analyze_source(unsafe_call).expect_err("foreign call requires unsafe");
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::UnsafeCallRequired(_)))
    );
}

#[test]
fn keeps_string_calls_out_of_public_foreign_c_declarations() {
    let source = r#"
foreign "C" from "adapter" {
    fn normalize(input: String) -> String
}
fn main() {}
"#;
    let errors = analyze_source(source).expect_err("C ABI declarations remain scalar-only");
    assert!(errors.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::UnsupportedForeignDeclaration(_)
    )));
}

#[test]
fn requires_foreign_library_names_to_be_logical_names() {
    for name in [
        "/tmp/libmath.so",
        "../libmath.so",
        "-Wl,anything",
        "math.dylib",
    ] {
        let source = format!(
            "foreign \"C\" from \"{name}\" {{ fn c_sin(value: Float64) -> Float64 }} fn main() {{}}"
        );
        let errors = analyze_source(&source).expect_err("path-like library names are rejected");
        assert!(errors.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::UnsupportedForeignDeclaration(_)
        )));
    }
}

#[test]
fn unsafe_blocks_preserve_type_and_ownership_checks() {
    let type_error = r#"
foreign "C" from "math" { fn c_add(lhs: Int, rhs: Int) -> Int }
fn main() { const invalid: String = unsafe { c_add(1, 2) } }
"#;
    let errors = analyze_source(type_error).expect_err("unsafe does not disable type checking");
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::TypeMismatch { .. }))
    );

    let ownership_error = r#"
fn consume(value: own String) {}
fn main() {
    var value = "owned"
    unsafe { consume(value) }
    print(value)
}
"#;
    let errors = analyze_source(ownership_error).expect_err("unsafe does not disable ownership");
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::UseAfterMove(_))),
        "{errors:?}"
    );
}

#[test]
fn analyzes_unsafe_tail_expressions_once() {
    let source = r#"
foreign "C" from "math" { fn c_add(lhs: Int, rhs: Int) -> Int }
fn main() { unsafe { c_add(1) } }
"#;
    let errors = analyze_source(source).expect_err("the foreign call has the wrong arity");
    let arity_errors = errors
        .iter()
        .filter(|error| matches!(error.kind, SemanticErrorKind::ArgumentCount { .. }))
        .count();
    assert_eq!(arity_errors, 1, "{errors:?}");
}

#[test]
fn empty_unsafe_expression_has_unit_type() {
    let source = "fn main() { unsafe {} }";
    let program = ashe_parser::parse(source).expect("empty unsafe block parses");
    let analysis = analyze_source(source).expect("empty unsafe block type checks");
    let Statement::Expression(expression) = &program.functions[0].body.statements[0] else {
        panic!("expected an unsafe expression statement");
    };
    assert_eq!(analysis.type_of(expression), Some(Type::Unit));
}

#[test]
fn rejects_non_scalar_async_generic_throwing_and_duplicate_ffi_declarations() {
    let source = r#"
struct Point { x: Int }
foreign "C" from "one" {
    fn invalid(value: Bool)
    fn invalid_record(value: Point)
    fn generic<T>(value: T)
    async fn asynchronous(value: Int) -> Int
    fn throwing(value: Int) throws ConversionError -> Int
}
foreign "C" from "two" { fn invalid(value: Int) }
fn main() {}
"#;
    let errors = analyze_source(source).expect_err("unsupported C declarations are rejected");
    assert!(errors.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::UnsupportedForeignDeclaration(_)
    )));
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::DuplicateForeignSymbol(_)))
    );
}

#[test]
fn library_semantic_mode_does_not_require_main() {
    let source = "fn exported() -> Int { return 42 }";
    let program = ashe_parser::parse(source).expect("library source parses");
    super::super::analyze_library(source, &program)
        .expect("library semantic analysis does not require an entry point");
}

#[test]
fn validates_exported_c_scalar_signatures_and_symbol_names() {
    let source = r#"
@export(abi: "C", name: "ashe_sum")
public fn sum(lhs: Int, rhs: Int) -> Int { return lhs + rhs }
@export(abi: "C", name: "ashe_flush")
public fn flush() {}
"#;
    let program = ashe_parser::parse(source).expect("export source parses");
    let analysis = super::super::analyze_library(source, &program)
        .expect("scalar exports are accepted without main");
    assert_eq!(
        analysis.exported_functions.get("sum").map(String::as_str),
        Some("ashe_sum")
    );
    assert_eq!(
        analysis.exported_functions.get("flush").map(String::as_str),
        Some("ashe_flush")
    );

    let source = r#"
struct Point { x: Int }
@export(abi: "C", name: "same") fn first(value: String) -> String { return value }
@export(abi: "C", name: "same") fn second() {}
@export(abi: "C", name: "point") fn position(value: Point) {}
"#;
    let program = ashe_parser::parse(source).expect("invalid export source parses");
    let errors = super::super::analyze_library(source, &program)
        .expect_err("unsupported signatures and duplicate symbols are rejected");
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::InvalidExport(_)))
    );
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::DuplicateExportSymbol(_)))
    );
}

#[test]
fn accepts_only_the_approved_synchronous_string_export_shape() {
    let source = r#"
@export(abi: "C", name: "ashe_transform")
public fn transform(input: borrow String) -> String { return input }
"#;
    let program = ashe_parser::parse(source).expect("String export source parses");
    let analysis = super::super::analyze_library(source, &program)
        .expect("one borrowed String parameter and String result are supported");
    assert_eq!(
        analysis
            .exported_functions
            .get("transform")
            .map(String::as_str),
        Some("ashe_transform")
    );

    for signature in [
        "fn no_result(input: borrow String) { }",
        "fn no_input() -> String { return \"text\" }",
        "fn scalar_result(input: borrow String) -> Int { return 1 }",
        "fn multiple_inputs(input: borrow String, extra: Int) -> String { return input }",
    ] {
        let source = format!("@export(abi: \"C\", name: \"invalid\") {signature}");
        let program = ashe_parser::parse(&source).expect("invalid bridge shape parses");
        let errors = super::super::analyze_library(&source, &program)
            .expect_err("only the exact initial String bridge shape is supported");
        assert!(
            errors.iter().any(|error| matches!(
                &error.kind,
                SemanticErrorKind::InvalidExport(message)
                    if message.contains("initial String bridge")
            )),
            "{signature}: {errors:?}"
        );
    }
}

#[test]
fn rejects_generated_string_release_symbol_collisions() {
    let source = r#"
@export(abi: "C", name: "ashe_transform") fn transform(input: String) -> String { return input }
@export(abi: "C", name: "ashe_transform_release") fn other() -> Int { return 1 }
"#;
    let program = ashe_parser::parse(source).expect("colliding String exports parse");
    let errors = super::super::analyze_library(source, &program)
        .expect_err("generated release symbol must not collide with a user export");
    assert!(errors.iter().any(|error| matches!(
        &error.kind,
        SemanticErrorKind::DuplicateExportSymbol(symbol) if symbol == "ashe_transform_release"
    )));
}

#[test]
fn rejects_c_keywords_and_reserved_external_symbol_names() {
    let invalid_symbols = [
        "int",           // C90 keyword
        "restrict",      // C99 keyword
        "_Atomic",       // C11 keyword and reserved external identifier
        "nullptr",       // C23 keyword
        "typeof_unqual", // C23 keyword
        "_ashe_private", // reserved external identifier namespace
    ];
    let mut source = String::new();
    for (index, symbol) in invalid_symbols.iter().enumerate() {
        source.push_str(&format!(
            "@export(abi: \"C\", name: \"{symbol}\") fn export_{index}() -> Int {{ return {index} }}\n"
        ));
    }
    source.push_str("@export(abi: \"C\", name: \"ashe_valid\") fn valid() -> Int { return 0 }\n");

    let program = ashe_parser::parse(&source).expect("export source parses");
    let errors = super::super::analyze_library(&source, &program)
        .expect_err("C keywords and reserved external names are rejected");
    let invalid_name_errors = errors
        .iter()
        .filter(|error| {
            matches!(
                &error.kind,
                SemanticErrorKind::InvalidExport(message)
                    if message.contains("portable C identifier")
            )
        })
        .count();

    assert_eq!(invalid_name_errors, invalid_symbols.len(), "{errors:?}");
    assert_eq!(errors.len(), invalid_symbols.len(), "{errors:?}");
}

#[test]
fn rejects_generic_async_and_throwing_c_exports() {
    let source = r#"
enum Failure { case failed }
@export(abi: "C", name: "generic") fn generic<T>(value: T) -> T { return value }
@export(abi: "C", name: "asynchronous") async fn asynchronous() -> Int { return 1 }
@export(abi: "C", name: "throwing") fn throwing() throws Failure -> Int { throw Failure.failed() }
"#;
    let program = ashe_parser::parse(source).expect("unsupported export source parses");
    let errors = super::super::analyze_library(source, &program)
        .expect_err("generic, async, and throwing exports are rejected");
    let signature_rejections = errors
        .iter()
        .filter(|error| {
            matches!(
                &error.kind,
                SemanticErrorKind::InvalidExport(message)
                    if message == "async and generic functions are not supported"
            )
        })
        .count();
    let throwing_rejections = errors
        .iter()
        .filter(|error| {
            matches!(
                &error.kind,
                SemanticErrorKind::InvalidExport(message)
                    if message == "throwing functions are not supported"
            )
        })
        .count();
    assert_eq!(signature_rejections, 2, "{errors:?}");
    assert_eq!(throwing_rejections, 1, "{errors:?}");
}

#[test]
fn rejects_symbol_collisions_between_c_imports_and_exports() {
    let source = r#"
foreign "C" from "math" { fn imported(value: Int) -> Int }
@export(abi: "C", name: "imported") fn exported(value: Int) -> Int { return value }
"#;
    let program = ashe_parser::parse(source).expect("colliding FFI declarations parse");
    let errors = super::super::analyze_library(source, &program)
        .expect_err("one C symbol cannot name both an import and an export");
    assert!(errors.iter().any(|error| matches!(
        &error.kind,
        SemanticErrorKind::DuplicateExportSymbol(symbol) if symbol == "imported"
    )));
}
