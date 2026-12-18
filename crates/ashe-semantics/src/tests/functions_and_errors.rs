use super::*;

#[test]
fn checks_async_calls_as_single_owner_futures_and_await_unwraps_them() {
    let source = "async fn load() -> Int { return 42 } async fn consume() -> Int { const future = load() return await future } fn main() {}";
    let program = ashe_parser::parse(source).expect("async source parses");
    let analysis = super::analyze(source, &program).expect("async types check");
    let consume = &program.functions[1];
    let ashe_ast::Statement::Binding(binding) = &consume.body.statements[0] else {
        panic!("expected future binding");
    };
    assert_eq!(
        analysis.type_of(&binding.initializer),
        Some(Type::Future(Box::new(Type::Int), None))
    );
    let ashe_ast::Statement::Return {
        value: Some(await_expression),
        ..
    } = &consume.body.statements[1]
    else {
        panic!("expected awaited return");
    };
    assert_eq!(analysis.type_of(await_expression), Some(Type::Int));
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

#[test]
fn future_results_are_copyable_or_single_use_by_output_type() {
    let source = "async fn load() -> Int { return 42 } async fn consume() { const future = load() const first = await future const second = await future } fn main() {}";
    analyze_source(source).expect("a Copyable result may be awaited more than once");

    let source = "async fn load<T: Copyable>(value: own T) -> T { return value } async fn consume<T: Copyable>(value: own T) { const future = load(value) const first = await future const second = await future } fn main() {}";
    analyze_source(source).expect("generic Copyable results may be awaited more than once");

    let source = "async fn load<T>(value: own T) -> T { return value } async fn consume<T>(value: own T) { const future = load(value) const first = await future const second = await future } fn main() {}";
    let errors = analyze_source(source).expect_err("unconstrained generic output is not Copyable");
    assert!(errors.iter().any(|error| matches!(
        &error.kind,
        SemanticErrorKind::UseAfterMove(name) if name == "future"
    )));

    let source = "async fn load() -> Int { return 42 } async fn wrap<T>(value: own T) -> T { return value } async fn consume() { const inner = load() const outer = wrap(inner) const first = await outer const second = await outer } fn main() {}";
    let errors = analyze_source(source).expect_err("a non-Copyable result transfers only once");
    assert!(errors.iter().any(|error| matches!(
        &error.kind,
        SemanticErrorKind::UseAfterMove(name) if name == "outer"
    )));

    let source = "enum Failure { case failed } async fn load() throws Failure -> Int { throw Failure.failed() } async fn consume() throws Failure { const future = load() const first = try await future const second = try await future } fn main() {}";
    analyze_source(source).expect("repeat awaits allow Copyable results and failure types");

    let source = "async fn load() -> Int { return 42 } fn main() { taskgroup { async const result = load() const first = await result const second = await result } }";
    analyze_source(source).expect("a Copyable child result may be observed more than once");

    let source = "async fn load() -> Int { return 42 } async fn wrap<T>(value: own T) -> T { return value } fn main() { taskgroup { async const inner = load() async const outer = wrap(inner) const first = await outer const second = await outer } }";
    let errors = analyze_source(source).expect_err("a non-Copyable child result transfers once");
    assert!(errors.iter().any(|error| matches!(
        &error.kind,
        SemanticErrorKind::UseAfterMove(name) if name == "outer"
    )));

    let errors = analyze_source("async fn load() -> Int { return 42 } fn main() { await load() }")
        .expect_err("await outside async must be rejected");
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::AwaitOutsideAsyncFunction))
    );
}

#[test]
fn await_requires_an_async_call_and_async_main_is_rejected() {
    let errors = analyze_source("async fn consume() -> Int { return await 1 } fn main() {}")
        .expect_err("await must consume a future");
    assert!(errors.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::AwaitRequiresFuture(Type::Int)
    )));

    let errors =
        analyze_source("async fn main() {}").expect_err("native entry point remains synchronous");
    assert!(errors.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::InvalidEntryPoint("`main` must remain synchronous")
    )));
}

#[test]
fn async_signatures_compose_with_generic_inference_and_typed_errors() {
    let source = "enum Failure { case failed } async fn identity<T>(value: own T) -> T { return value } async fn load() throws Failure -> Int { throw Failure.failed() } async fn consume() throws Failure -> Int { return try await identity(await load()) } fn main() {}";
    let program = ashe_parser::parse(source).expect("async generic source parses");
    let analysis = super::analyze(source, &program).expect("async generic and error types check");
    let consume = &program.functions[2];
    let ashe_ast::Statement::Return {
        value: Some(result),
        ..
    } = &consume.body.statements[0]
    else {
        panic!("expected awaited generic return");
    };
    assert_eq!(analysis.type_of(result), Some(Type::Int));
    assert_eq!(
        analysis.generic_instances.len(),
        1,
        "targets: {:?}",
        analysis.generic_call_targets
    );

    let source = "enum Failure { case failed } async fn load() throws Failure -> Int { throw Failure.failed() } async fn consume() -> Int { const future = load() return await future } fn main() {}";
    let errors = analyze_source(source).expect_err("unhandled async errors require try");
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::MissingTry))
    );

    let source = "enum Failure { case failed } async fn load() throws Failure -> Int { throw Failure.failed() } async fn consume() throws Failure -> Int { const future = load() return try await future } fn main() {}";
    analyze_source(source).expect("try await handles a stored future's error");
}

#[test]
fn taskgroup_join_error_effects_match_the_enclosing_typed_error() {
    let matching = r#"
enum FirstFailure { case failed }
enum SecondFailure { case failed }
async fn first() throws FirstFailure -> Int { throw FirstFailure.failed() }
async fn second() throws SecondFailure -> Int { throw SecondFailure.failed() }
async fn parent() throws FirstFailure {
    taskgroup {
        async const child = first()
    }
}
fn main() {}
"#;
    analyze_source(matching).expect("an implicit join may propagate its matching throws type");

    let mismatch = matching.replace(
        "throws FirstFailure {\n    taskgroup",
        "throws SecondFailure {\n    taskgroup",
    );
    let errors = analyze_source(&mismatch).expect_err("a mismatched join effect must be rejected");
    assert!(errors.iter().any(|error| {
        error.kind == SemanticErrorKind::UnhandledError(Type::Enum("FirstFailure".into()))
    }));

    let locally_caught = r#"
enum FirstFailure { case failed }
enum SecondFailure { case failed }
async fn first() throws FirstFailure -> Int { throw FirstFailure.failed() }
async fn second() throws SecondFailure -> Int { throw SecondFailure.failed() }
async fn parent() throws FirstFailure {
    taskgroup {
        async const child = first()
        async const locallyHandled = second()
        do {
            const value = try await locallyHandled
            print(value)
        } catch error {}
    }
}
fn main() {}
"#;
    analyze_source(locally_caught)
        .expect("a child with a different error type can be handled locally");

    let mixed_errors_caught_by_group = r#"
enum FirstFailure { case failed }
enum SecondFailure { case failed }
async fn first() throws FirstFailure -> Int { throw FirstFailure.failed() }
async fn second() throws SecondFailure -> Int { throw SecondFailure.failed() }
fn main() {
    do {
        taskgroup {
            async const firstChild = first()
            async const secondChild = second()
        }
    } catch error {}
}
"#;
    analyze_source(mixed_errors_caught_by_group)
        .expect("a surrounding catch may handle multiple child failure types");
}

#[test]
fn future_handles_do_not_satisfy_copyable_generic_parameters() {
    let source = "async fn load() -> Int { return 42 } fn duplicate<T: Copyable>(value: copy T) -> T { return value } fn main() { const future = duplicate(load()) }";
    let errors = analyze_source(source).expect_err("Future handles are single-owner values");
    assert!(errors.iter().any(|error| matches!(
        &error.kind,
        SemanticErrorKind::TypeDoesNotConform { protocol, .. } if protocol == "Copyable"
    )));
}

#[test]
fn async_functions_reject_parameters_that_could_borrow_across_suspension() {
    for (source, expected_parameter) in [
        (
            "async fn pause() {} async fn read(value: borrow String) { await pause() } fn main() {}",
            "value: borrow String",
        ),
        (
            "async fn pause() {} async fn mutate(value: borrow mutable String) { await pause() } fn main() {}",
            "value: borrow mutable String",
        ),
    ] {
        let errors = analyze_source(source)
            .expect_err("a returned future cannot capture an unchecked borrow");
        let error = errors
            .iter()
            .find(|error| {
                matches!(
                    error.kind,
                    SemanticErrorKind::AsyncFunctionRequiresOwnedParameters
                )
            })
            .expect("the borrowed parameter has a dedicated diagnostic");
        assert_eq!(
            &source[error.span.start..error.span.end],
            expected_parameter
        );
    }

    let source = "async fn consume(value: own String) {} fn main() {}";
    analyze_source(source).expect("owned parameters transfer into the future");

    let source = "async fn consume(value: copy Int) -> Int { return value } fn main() {}";
    analyze_source(source).expect("copyable parameters are copied into the future");
}

#[test]
fn task_body_has_an_async_void_context_and_checks_capture_safety() {
    let source = "async fn work() {} fn main() { taskgroup { task { await work() } } }";
    analyze_source(source).expect("task body should type-check as an async child");

    let source = "fn main() { var value = 42 taskgroup { task { print(value) } } }";
    let errors = analyze_source(source).expect_err("mutable shared captures are unsafe");
    assert!(errors.iter().any(|error| matches!(
        &error.kind,
        SemanticErrorKind::TaskMutableCapture(name) if name == "value"
    )));

    let source =
        "fn main() { var nested = [[\"value\"]] taskgroup { task { print(nested[0][0]) } } }";
    let errors = analyze_source(source).expect_err("a task cannot share a mutable nested CoW root");
    assert!(errors.iter().any(|error| matches!(
        &error.kind,
        SemanticErrorKind::TaskMutableCapture(name) if name == "nested"
    )));

    let source = "async fn work() {} fn main() { const pending = work() taskgroup { task { await pending } } }";
    analyze_source(source).expect("a non-Copyable Future moves into its last-use task");

    let source = "async fn work() {} fn main() { const pending = work() taskgroup { task { await pending } const result = await pending } }";
    let errors =
        analyze_source(source).expect_err("a moved Future cannot be used after task creation");
    assert!(errors.iter().any(|error| matches!(
        &error.kind,
        SemanticErrorKind::UseAfterMove(name) if name == "pending"
    )));

    let source = "async fn work() {} fn main() { const pending = work() taskgroup { if true { task { await pending } } const result = await pending } }";
    let errors =
        analyze_source(source).expect_err("a conditionally moved Future may be unavailable");
    assert!(errors.iter().any(|error| matches!(
        &error.kind,
        SemanticErrorKind::MaybeMoved(name) if name == "pending"
    )));

    let source = "fn main() { while true { taskgroup { task { break } } } }";
    let errors = analyze_source(source).expect_err("a task cannot break its parent's loop");
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::LoopControlOutsideLoop(_)))
    );

    let source = "enum Failure { case failed } async fn load() throws Failure -> Int { throw Failure.failed() } fn main() { do { taskgroup { task { const result = try await load() } } } catch error {} }";
    analyze_source(source).expect("the enclosing do/catch handles a task failure at join");

    let errors = analyze_source("fn main() { task {} }")
        .expect_err("task must belong to a structured task group");
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::TaskOutsideTaskGroup))
    );
}

#[test]
fn task_blocks_infer_one_typed_failure_for_structured_join() {
    let source = r#"
enum Failure { case failed }
async fn load() throws Failure -> Int { throw Failure.failed() }
async fn parent() throws Failure {
    taskgroup {
        task { const result = try await load() }
    }
}
fn main() {}
"#;
    let program = ashe_parser::parse(source).expect("task error source parses");
    let analysis = super::analyze(source, &program).expect("task error matches parent effect");
    let taskgroup = &program.functions[1].body.statements[0];
    let ashe_ast::Statement::TaskGroup { body, .. } = taskgroup else {
        panic!("expected parent taskgroup");
    };
    let ashe_ast::Statement::Task { span, .. } = &body.statements[0] else {
        panic!("expected task child");
    };
    assert_eq!(
        analysis.task_error_types.get(span),
        Some(&Type::Enum("Failure".into()))
    );

    let source = r#"
enum First { case failed }
enum Second { case failed }
async fn first() throws First -> Int { throw First.failed() }
async fn second() throws Second -> Int { throw Second.failed() }
fn main() {
    do {
        taskgroup {
            task { const value = try await first() }
            task { const value = try await second() }
        }
    } catch error {}
}
"#;
    analyze_source(source).expect("a parent catch handles different child failure types");

    let source = r#"
enum First { case failed }
enum Second { case failed }
async fn first() throws First -> Int { throw First.failed() }
async fn second() throws Second -> Int { throw Second.failed() }
async fn parent() throws Second {
    taskgroup {
        task {
            do { const value = try await first() }
            catch error {}
            const value = try await second()
        }
    }
}
fn main() {}
"#;
    analyze_source(source).expect("a task may catch one effect and propagate another");

    let source = r#"
enum First { case failed }
enum Second { case failed }
async fn first() throws First -> Int { throw First.failed() }
async fn second() throws Second -> Int { throw Second.failed() }
fn main() {
    taskgroup {
        task {
            const a = try await first()
            const b = try await second()
        }
    }
}
"#;
    let errors = analyze_source(source).expect_err("one task has no union failure effect");
    assert!(errors.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::TaskBlockMultipleErrorTypes { .. }
    )));
}

#[test]
fn task_block_catch_consumes_its_error_effect() {
    let source = r#"
enum Failure { case failed }
async fn load() throws Failure -> Int { throw Failure.failed() }
fn main() {
    taskgroup {
        task {
            do { const value = try await load() }
            catch error { print("recovered") }
        }
    }
}
"#;
    let program = ashe_parser::parse(source).expect("locally caught task source parses");
    let analysis = super::analyze(source, &program).expect("local task catch handles failure");
    let ashe_ast::Statement::TaskGroup { body, .. } = &program.functions[1].body.statements[0]
    else {
        panic!("expected taskgroup");
    };
    let ashe_ast::Statement::Task { span, .. } = &body.statements[0] else {
        panic!("expected task child");
    };
    assert!(!analysis.task_error_types.contains_key(span));
}

#[test]
fn async_const_is_typed_as_a_single_use_child_future_in_a_taskgroup() {
    let source = "async fn load() -> Int { return 42 } fn main() { taskgroup { async const result = load() const value = await result print(value) } }";
    let program = ashe_parser::parse(source).expect("async const source parses");
    let analysis = super::analyze(source, &program).expect("async const is scoped and typed");
    let ashe_ast::Statement::TaskGroup { body, .. } = &program.functions[1].body.statements[0]
    else {
        panic!("expected taskgroup body");
    };
    let ashe_ast::Statement::Binding(child) = &body.statements[0] else {
        panic!("expected async const child declaration");
    };
    assert_eq!(
        analysis.type_of(&child.initializer),
        Some(Type::Future(Box::new(Type::Int), None))
    );
    let ashe_ast::Statement::Binding(result) = &body.statements[1] else {
        panic!("expected awaited result binding");
    };
    assert_eq!(analysis.type_of(&result.initializer), Some(Type::Int));

    let repeated = "async fn load() -> Int { return 42 } fn main() { taskgroup { async const result = load() const first = await result const second = await result } }";
    analyze_source(repeated).expect("a Copyable child result may be read more than once");
}

#[test]
fn async_const_requires_a_group_and_an_async_initializer() {
    let outside = "async fn load() -> Int { return 42 } fn main() { async const result = load() }";
    let errors = analyze_source(outside).expect_err("async const must belong to a taskgroup");
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::AsyncConstOutsideTaskGroup))
    );

    let synchronous =
        "fn load() -> Int { return 42 } fn main() { taskgroup { async const result = load() } }";
    let errors = analyze_source(synchronous)
        .expect_err("async const cannot store the result of a synchronous call");
    assert!(errors.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::AsyncConstRequiresAsyncCall(Type::Int)
    )));
}

#[test]
fn taskgroup_provides_an_await_context_inside_synchronous_main() {
    for group_keyword in ["taskgroup", "concurrent"] {
        let source = format!(
            "async fn load() -> Int {{ return 42 }} fn main() {{ {group_keyword} {{ const value = await load() print(value) }} }}"
        );
        let program = ashe_parser::parse(&source).expect("taskgroup source parses");
        let analysis = super::analyze(&source, &program)
            .expect("await is valid in the taskgroup root context");
        let main = &program.functions[1];
        let ashe_ast::Statement::TaskGroup { body, .. } = &main.body.statements[0] else {
            panic!("expected taskgroup body");
        };
        let ashe_ast::Statement::Binding(binding) = &body.statements[0] else {
            panic!("expected awaited value binding");
        };
        assert_eq!(analysis.type_of(&binding.initializer), Some(Type::Int));
    }
}

#[test]
fn taskgroup_await_preserves_recoverable_error_handling_rules() {
    let handled = "enum Failure { case failed } async fn load() throws Failure -> Int { throw Failure.failed() } fn main() { taskgroup { do { const value = try await load() print(value) } catch error { print(0) } } }";
    analyze_source(handled).expect("a locally caught try-await failure is handled in the group");

    let unhandled = "enum Failure { case failed } async fn load() throws Failure -> Int { throw Failure.failed() } fn main() { taskgroup { const value = await load() } }";
    let errors = analyze_source(unhandled)
        .expect_err("an async failure escaping the synchronous group requires handling");
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::MissingTry))
    );
}

#[test]
fn requires_annotations_when_expression_return_type_cannot_be_inferred() {
    let errors = analyze_source("fn unresolved() = unresolved() fn main() {}")
        .expect_err("recursive inference must be diagnosed");
    assert!(errors.iter().any(|error| matches!(
        &error.kind,
        SemanticErrorKind::CannotInferReturnType(name) if name == "unresolved"
    )));

    let errors = analyze_source("fn value() = missing fn main() {}")
        .expect_err("unknown names should retain their direct diagnostic");
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::UnknownName(_)))
    );
    assert!(
        !errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::CannotInferReturnType(_)))
    );

    let errors =
        analyze_source("fn main() = 1").expect_err("the entry point cannot return a value");
    assert!(errors.iter().any(|error| matches!(
        &error.kind,
        SemanticErrorKind::InvalidEntryPoint(reason) if *reason == "`main` must not return a value"
    )));

    let errors = analyze_source("fn value() { return 1 } fn main() {}")
        .expect_err("block bodies retain explicit return annotation requirements");
    assert!(
        errors
            .iter()
            .any(|error| error.kind == SemanticErrorKind::ReturnTypeRequired)
    );
}

#[test]
fn checks_function_arguments_and_return_types() {
    let source = "fn add(left: Int, right: Int) -> Int { return left + right }\nfn main() { const sum = add(1, 2) print(sum) }";
    let program = parse(source).expect("program should parse");
    let analysis = analyze(source, &program).expect("program should type check");
    let Statement::Binding(sum) = &program.functions[1].body.statements[0] else {
        panic!("expected sum binding in do block");
    };
    assert_eq!(analysis.type_of(&sum.initializer), Some(Type::Int));
}

#[test]
fn diagnoses_constant_integer_overflow_and_tracks_const_values() {
    let source = format!(
        "fn main() {{ const limit = {} const overflow = limit + 1 }}",
        i64::MAX
    );
    let errors = analyze_source(&source).expect_err("constant addition should overflow");
    assert_eq!(
        errors
            .iter()
            .filter(|error| error.kind == SemanticErrorKind::IntegerOverflow)
            .count(),
        1
    );
}

#[test]
fn checks_literal_and_operation_overflow_but_accepts_int_min() {
    let literal = format!("fn main() {{ const tooLarge = {} }}", i64::MAX as i128 + 1);
    let errors = analyze_source(&literal).expect_err("literal does not fit Int");
    assert!(
        errors
            .iter()
            .any(|error| { error.kind == SemanticErrorKind::IntegerOverflow })
    );

    let multiplication = format!("fn main() {{ const product = {} * 2 }}", i64::MAX);
    let errors = analyze_source(&multiplication).expect_err("constant product should overflow");
    assert!(
        errors
            .iter()
            .any(|error| { error.kind == SemanticErrorKind::IntegerOverflow })
    );

    for (source, operation) in [
        (
            "fn main() { const minimum = -9223372036854775808 const underflow = minimum - 1 }",
            "constant subtraction",
        ),
        (
            "fn main() { const minimum = -9223372036854775808 const overflow = -minimum }",
            "constant unary negation",
        ),
    ] {
        let errors = analyze_source(source).expect_err(operation);
        assert!(
            errors
                .iter()
                .any(|error| error.kind == SemanticErrorKind::IntegerOverflow),
            "{operation} should report integer overflow: {errors:?}"
        );
    }

    let minimum = format!(
        "fn main() {{ const minimum: Int = -{} }}",
        i64::MAX as i128 + 1
    );
    analyze_source(&minimum).expect("the minimum signed Int value is valid");
}

#[test]
fn invalidates_mutable_constant_facts_after_assignments_and_branches() {
    let assigned = format!(
        "fn main() {{ var value = {} value = 0 const next = value + 1 }}",
        i64::MAX
    );
    analyze_source(&assigned).expect("assignment updates the tracked value");

    let branched = format!(
        "fn main() {{ var value = {} if true {{ value = 0 }} const next = value + 1 }}",
        i64::MAX
    );
    analyze_source(&branched).expect("branch mutation invalidates the old value");
}

#[test]
fn ordinary_dynamic_integer_arithmetic_needs_no_error_annotation() {
    analyze_source("fn increment(value: Int) -> Int { return value + 1 } fn main() {}")
        .expect("ordinary arithmetic traps safely without `try` or `throws`");

    let unhandled = analyze_source(
        "fn increment(value: Int) throws OverflowError -> Int { return try value + 1 } fn main() {}",
    )
    .expect_err("ordinary arithmetic cannot be made throwing with `try`");
    assert!(
        unhandled
            .iter()
            .any(|error| error.kind == SemanticErrorKind::UnnecessaryTry)
    );
}

#[test]
fn rejects_unnecessary_try_and_errors_in_the_entry_point_signature() {
    let unnecessary = analyze_source("fn main() { const value = try 1 }")
        .expect_err("try should mark a fallible expression");
    assert!(
        unnecessary
            .iter()
            .any(|error| error.kind == SemanticErrorKind::UnnecessaryTry)
    );

    let throwing_main = analyze_source("fn main() throws OverflowError {}")
        .expect_err("main cannot propagate errors");
    assert!(throwing_main.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::InvalidEntryPoint("`main` cannot throw errors")
    )));

    let unsupported = analyze_source("fn operation() throws String {} fn main() {}")
        .expect_err("the first runtime slice supports only its built-in errors");
    assert!(
        unsupported
            .iter()
            .any(|error| { error.kind == SemanticErrorKind::UnsupportedThrownType(Type::String) })
    );
}

#[test]
fn numeric_conversions_require_try_for_float_to_int() {
    let missing_try = analyze_source(
        "fn toInt(value: Float64) throws ConversionError -> Int { return Int(value) } fn main() {}",
    )
    .expect_err("Float64-to-Int conversion can fail");
    assert!(
        missing_try
            .iter()
            .any(|error| error.kind == SemanticErrorKind::MissingTry)
    );

    analyze_source(
        "fn toInt(value: Float64) throws ConversionError -> Int { return try Int(value) } fn main() { do { const result = try toInt(2.0) } catch error { print(error) } }",
    )
    .expect("conversion errors can be declared, propagated, and caught");

    analyze_source(
        "fn asFloat(value: Int) -> Float { return Float(value) } fn main() { const value: Float64 = Float(0.5) }",
    )
    .expect("Float is a constructor alias for Float64");
}

#[test]
fn integer_division_traps_by_default_and_reports_constant_failures() {
    let division_try = analyze_source(
        "fn divide(left: Int, right: Int) throws DivisionError -> Int { return try left / right } fn main() {}",
    )
    .expect_err("ordinary division cannot be made throwing with `try`");
    assert!(
        division_try
            .iter()
            .any(|error| error.kind == SemanticErrorKind::UnnecessaryTry)
    );

    analyze_source("fn divide(left: Int, right: Int) -> Int { return left / right } fn main() {}")
        .expect("ordinary division traps safely without `try` or `throws`");

    let wrong_error = analyze_source(
        "fn divide(left: Int, right: Int) throws OverflowError -> Int { return try left / right } fn main() {}",
    )
    .expect_err("division error cannot be propagated as overflow error");
    assert!(
        wrong_error
            .iter()
            .any(|error| error.kind == SemanticErrorKind::UnnecessaryTry)
    );

    let zero = analyze_source("fn main() { const result = 1 / 0 }")
        .expect_err("constant division by zero is a compile-time error");
    assert!(
        zero.iter()
            .any(|error| { error.kind == SemanticErrorKind::IntegerDivisionByZero })
    );

    let overflow = analyze_source("fn main() { const result = -9223372036854775808 / -1 }")
        .expect_err("constant division overflow is a compile-time error");
    assert!(
        overflow
            .iter()
            .any(|error| error.kind == SemanticErrorKind::IntegerOverflow)
    );
}

#[test]
fn requires_the_confirmed_main_entry_point_shape() {
    let missing = analyze_source("fn helper() {}").expect_err("main is required");
    assert!(
        missing
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::MissingEntryPoint))
    );

    let parameterized =
        analyze_source("fn main(value: Int) {}").expect_err("main cannot take parameters");
    assert!(parameterized.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::InvalidEntryPoint("`main` must not declare parameters")
    )));

    let returning =
        analyze_source("fn main() -> Int { return 0 }").expect_err("main cannot return a value");
    assert!(returning.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::InvalidEntryPoint("`main` must not declare a return type")
    )));
}

#[test]
fn locates_a_missing_return_value_at_the_return_statement() {
    let source = "fn value() -> Int {\n  return\n}\nfn main() {}";
    let errors = analyze_source(source).expect_err("return requires a value");
    let error = errors
        .iter()
        .find(|error| matches!(error.kind, SemanticErrorKind::MissingReturnValue))
        .expect("missing value diagnostic");
    assert_eq!((error.line, error.column), (2, 3));
}

#[test]
fn accepts_functions_that_return_from_every_if_branch() {
    analyze_source(
        "fn describe(value: Int) -> String { if value > 0 { return \"positive\" } else { return \"zero or negative\" } } fn main() {}",
    )
    .expect("both if branches return a value");

    analyze_source(
        "fn unwrap(value: String?) -> String { if const text = value { return text } else { return \"missing\" } } fn main() {}",
    )
    .expect("both optional binding branches return a value");
}

#[test]
fn avoids_cascading_unknown_name_errors_after_an_unknown_type() {
    let errors = analyze_source("fn main() { const value: Custom = 1 print(value) }")
        .expect_err("unknown type should fail");
    assert_eq!(errors.len(), 1);
    assert!(matches!(errors[0].kind, SemanticErrorKind::UnknownType(_)));
}

#[test]
fn diagnoses_calls_on_local_values_as_not_callable() {
    let errors = analyze_source("fn main() { const value = 1 value() }")
        .expect_err("integer value is not callable");
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::NotCallable))
    );
    assert!(
        !errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::UnknownFunction(_)))
    );
}

#[test]
fn checks_call_arity_and_argument_types() {
    let errors = analyze_source(
        "fn take(value: Int) -> Int { return value }\nfn main() { take() take(\"wrong\") }",
    )
    .expect_err("wrong calls should fail");
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::ArgumentCount { .. }))
    );
    assert!(errors.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::TypeMismatch {
            expected: Type::Int,
            actual: Type::String
        }
    )));
}

#[test]
fn requires_value_return_for_annotated_functions() {
    let errors = analyze_source("fn value() -> Int { const result = 1 }\nfn main() {}")
        .expect_err("annotated function has no return");
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::MissingReturn))
    );
}

#[test]
fn validates_assignment_mutability_and_type() {
    let source = "fn main() { const fixed = 1 var attempts = 0 attempts = attempts + 1 fixed = 2 attempts = \"bad\" missing = 3 }";
    let errors = analyze_source(source).expect_err("invalid assignments should fail");
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::ImmutableAssignment(_)))
    );
    assert!(errors.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::TypeMismatch {
            expected: Type::Int,
            actual: Type::String
        }
    )));
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::UnknownName(_)))
    );
}

#[test]
fn reports_unknown_names_and_type_mismatches() {
    let source = "fn main() { const value: Int = \"no\" print(missing) }";
    let errors = analyze_source(source).expect_err("invalid program should fail");
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::TypeMismatch { .. }))
    );
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::UnknownName(_)))
    );
    assert!(errors.iter().all(|error| error.line == 1));
}

#[test]
fn enforces_numeric_operand_types_and_return_annotations() {
    let errors = analyze_source("fn bad() { return 1 }\nfn main() { const value = true + 2 }")
        .expect_err("invalid returns and operands should fail");
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::ReturnTypeRequired))
    );
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::InvalidOperands { .. }))
    );
}

#[test]
fn does_not_confuse_literal_values_with_expression_nodes() {
    let source = "fn main() { const value = 7 }";
    let program = parse(source).expect("program should parse");
    let analysis = analyze(source, &program).expect("program should type check");
    let Statement::Binding(binding) = &program.functions[0].body.statements[0] else {
        panic!("expected binding");
    };
    assert!(matches!(
        binding.initializer.kind,
        ExpressionKind::IntegerLiteral(_)
    ));
    assert_eq!(analysis.type_of(&binding.initializer), Some(Type::Int));
}
