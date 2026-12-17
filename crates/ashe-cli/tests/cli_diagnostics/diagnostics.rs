use super::common::*;
use std::process::Command;

#[test]
fn reports_machine_readable_missing_struct_fields() {
    let source =
        SourceFile::new("struct Point { x: Int, y: Int } fn main() { const point = Point(x: 1) }");
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(source.path())
        .arg("--diagnostics")
        .arg("json")
        .output()
        .expect("run ashe check");
    assert!(!output.status.success());
    let diagnostics = String::from_utf8_lossy(&output.stderr);
    assert!(diagnostics.contains("\"code\":\"semantic.missing_struct_fields\""));
    assert!(diagnostics.contains("\"range\":{"));
}
#[test]
fn reports_machine_readable_invalid_assignment_target() {
    let source = SourceFile::new("fn main() { var values = [1] values.count = 2 }");
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(source.path())
        .arg("--diagnostics")
        .arg("json")
        .output()
        .expect("run ashe check");
    assert!(!output.status.success());
    let diagnostics = String::from_utf8_lossy(&output.stderr);
    assert!(diagnostics.contains("\"code\":\"semantic.invalid_assignment_target\""));
}

#[test]
fn reports_machine_readable_mutable_borrow_errors() {
    for (source_text, code) in [
        (
            "struct Counter { value: Int } fn update(value: borrow mutable Counter) {} fn main() { const counter = Counter(value: 0) update(counter) }",
            "semantic.mutable_borrow_requires_mutable_binding",
        ),
        (
            "struct Counter { value: Int } fn update(value: borrow mutable Counter) {} fn main() { update(Counter(value: 0)) }",
            "semantic.mutable_borrow_requires_whole_binding",
        ),
        (
            "struct Counter { value: Int } fn update(value: borrow mutable Counter, other: Counter) {} fn main() { var counter = Counter(value: 0) update(counter, counter) }",
            "semantic.overlapping_mutable_borrow",
        ),
    ] {
        let source = SourceFile::new(source_text);
        let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
            .arg("check")
            .arg(source.path())
            .arg("--diagnostics")
            .arg("json")
            .output()
            .expect("run check with JSON diagnostics");
        assert!(!output.status.success());
        let diagnostics = String::from_utf8_lossy(&output.stderr);
        assert!(
            diagnostics.contains(&format!("\"code\":\"{code}\"")),
            "{diagnostics}"
        );
    }
}

#[test]
fn reports_borrowed_async_parameters_with_the_parameter_range() {
    let text =
        "async fn pause() {} async fn inspect(value: borrow String) { await pause() } fn main() {}";
    let source = SourceFile::new(text);
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(source.path())
        .arg("--diagnostics")
        .arg("json")
        .output()
        .expect("run check with JSON diagnostics");

    assert!(!output.status.success());
    let diagnostics = String::from_utf8_lossy(&output.stderr);
    assert!(diagnostics.contains("\"code\":\"semantic.async_borrowed_parameter\""));
    assert!(diagnostics.contains("\"message\":\"async functions cannot accept borrowed parameters until borrow lifetimes across suspension are checked; use `own` or a valid `copy` parameter\""));
    assert!(diagnostics.contains("\"range\":{\"start\":"));
}

#[test]
fn reports_machine_readable_copyable_constraint_error() {
    let source_text = "fn duplicate<T>(value: copy T) -> T { return value } fn main() {}";
    let source = SourceFile::new(source_text);
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(source.path())
        .arg("--diagnostics")
        .arg("json")
        .output()
        .expect("run check with JSON diagnostics");

    assert_eq!(output.status.code(), Some(1));
    let diagnostic = String::from_utf8_lossy(&output.stderr);
    let parameter_start = source_text
        .find("value: copy T")
        .expect("copy parameter is present");
    let parameter_end = parameter_start + "value: copy T".len();
    assert!(diagnostic.contains(
        "\"code\":\"semantic.type_does_not_conform\",\"message\":\"type `T` does not conform to `Copyable`\""
    ), "{diagnostic}");
    assert!(
        diagnostic.contains(&format!(
            "\"range\":{{\"start\":{parameter_start},\"end\":{parameter_end}}}"
        )),
        "{diagnostic}"
    );
}

#[test]
fn accepts_awaiting_async_function_for_native_codegen() {
    let source_text = "async fn load() -> Int { return 40 } async fn compute() -> Int { const value = await load() return value + 2 } fn main() {}";
    let source = SourceFile::new(source_text);
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(source.path())
        .arg("--diagnostics")
        .arg("json")
        .output()
        .expect("run check with JSON diagnostics");

    assert!(
        output.status.success(),
        "await in async functions should lower to a coroutine: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn reports_unhandled_taskgroup_join_errors_at_the_binding() {
    let source_text = "enum Failure { case failed } async fn load() throws Failure -> Int { throw Failure.failed() } fn main() { taskgroup { async const pending = load() } }";
    let source = SourceFile::new(source_text);
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(source.path())
        .arg("--diagnostics")
        .arg("json")
        .output()
        .expect("run unjoined async child diagnostic check");

    assert_eq!(output.status.code(), Some(1));
    let diagnostic = String::from_utf8_lossy(&output.stderr);
    let binding_start = source_text
        .find("async const pending")
        .expect("failing async child is present");
    let binding_end = source_text
        .get(binding_start..)
        .and_then(|after_binding| after_binding.find(" } }"))
        .map(|offset| binding_start + offset)
        .expect("child binding ends before the taskgroup braces");
    assert!(diagnostic.contains(
        "\"code\":\"semantic.unhandled_error\",\"message\":\"error `Failure` must be caught or declared with `throws`\""
    ), "{diagnostic}");
    assert!(
        diagnostic.contains(&format!(
            "\"range\":{{\"start\":{binding_start},\"end\":{binding_end}}}"
        )),
        "{diagnostic}"
    );
}

#[test]
fn reports_await_outside_async_with_expression_range() {
    let source_text = "fn main() { await read() }";
    let source = SourceFile::new(source_text);
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(source.path())
        .arg("--diagnostics")
        .arg("json")
        .output()
        .expect("run check with JSON diagnostics");

    assert_eq!(output.status.code(), Some(1));
    let diagnostic = String::from_utf8_lossy(&output.stderr);
    assert!(diagnostic.contains("\"code\":\"semantic.await_outside_async_function\""));
    let start = source_text
        .find("await read()")
        .expect("await expression is present");
    assert!(diagnostic.contains(&format!(
        "\"range\":{{\"start\":{start},\"end\":{}}}",
        start + "await read()".len()
    )));
}

#[test]
fn reports_task_blocks_with_multiple_unhandled_error_types() {
    let source_text = r#"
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
    let source = SourceFile::new(source_text);
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(source.path())
        .arg("--diagnostics")
        .arg("json")
        .output()
        .expect("run task error effect diagnostic check");

    assert_eq!(output.status.code(), Some(1));
    let diagnostic = String::from_utf8_lossy(&output.stderr);
    assert!(
        diagnostic.contains("\"code\":\"semantic.task_multiple_error_types\""),
        "{diagnostic}"
    );
}

#[test]
fn accepts_empty_task_group_without_codegen_diagnostic() {
    let source_text = "fn main() { taskgroup {} }";
    let source = SourceFile::new(source_text);
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(source.path())
        .arg("--diagnostics")
        .arg("json")
        .output()
        .expect("run check with JSON diagnostics");

    assert_eq!(output.status.code(), Some(0));
    let diagnostic = String::from_utf8_lossy(&output.stderr);
    assert!(diagnostic.is_empty(), "{diagnostic}");
}

#[test]
fn accepts_and_emits_await_in_taskgroup() {
    let source_text = "async fn load() -> Int { return 42 } fn main() { taskgroup { const value = await load() print(value) } }";
    let source = SourceFile::new(source_text);
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(source.path())
        .arg("--diagnostics")
        .arg("json")
        .output()
        .expect("run check with JSON diagnostics");

    assert_eq!(output.status.code(), Some(0));
    let diagnostic = String::from_utf8_lossy(&output.stderr);
    assert!(diagnostic.is_empty(), "{diagnostic}");
    assert!(!diagnostic.contains("await_outside_async_function"));
}

#[test]
fn reports_async_const_scope_and_initializer_diagnostics() {
    for (source_text, expected_code) in [
        (
            "async fn load() -> Int { return 42 } fn main() { async const result = load() }",
            "semantic.async_const_outside_taskgroup",
        ),
        (
            "fn load() -> Int { return 42 } fn main() { taskgroup { async const result = load() } }",
            "semantic.async_const_requires_async_call",
        ),
    ] {
        let source = SourceFile::new(source_text);
        let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
            .arg("check")
            .arg(source.path())
            .arg("--diagnostics")
            .arg("json")
            .output()
            .expect("run check with JSON diagnostics");

        assert_eq!(output.status.code(), Some(1));
        let diagnostic = String::from_utf8_lossy(&output.stderr);
        assert!(diagnostic.contains(&format!("\"code\":\"{expected_code}\"")));
    }
}

#[test]
fn reports_task_group_scope_and_capture_restrictions() {
    for (source_text, expected_code, expected_range_text) in [
        (
            "fn main() { task {} }",
            "semantic.task_outside_taskgroup",
            "task {}",
        ),
        (
            "fn main() { var value = 3 taskgroup { task { print(value) } } }",
            "semantic.task_mutable_capture",
            "value",
        ),
        (
            "async fn work() {} fn main() { const pending = work() taskgroup { task { await pending } const result = await pending } }",
            "semantic.use_after_move",
            "pending",
        ),
    ] {
        let source = SourceFile::new(source_text);
        let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
            .arg("check")
            .arg(source.path())
            .arg("--diagnostics")
            .arg("json")
            .output()
            .expect("run check with JSON diagnostics");

        assert_eq!(output.status.code(), Some(1));
        let diagnostic = String::from_utf8_lossy(&output.stderr);
        assert!(diagnostic.contains(&format!("\"code\":\"{expected_code}\"")));
        let start = source_text
            .rfind(expected_range_text)
            .expect("diagnostic source text exists");
        assert!(
            diagnostic.contains(&format!(
                "\"range\":{{\"start\":{start},\"end\":{}}}",
                start + expected_range_text.len()
            )),
            "{diagnostic}"
        );
    }
}

#[test]
fn accepts_async_const_and_await_in_concurrent_alias() {
    let source_text = "async fn load() -> Int { return 42 } fn main() { concurrent { async const result = load() const value = await result print(value) } }";
    let source = SourceFile::new(source_text);
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(source.path())
        .arg("--diagnostics")
        .arg("json")
        .output()
        .expect("run check with JSON diagnostics");

    assert_eq!(output.status.code(), Some(0));
    let diagnostic = String::from_utf8_lossy(&output.stderr);
    assert!(diagnostic.is_empty(), "{diagnostic}");
    assert!(!diagnostic.contains("semantic.async_const_"));
}

#[test]
fn validates_representative_benchmark_fixtures() {
    for source in [
        include_str!("../../../../benchmarks/fixtures/ashe/core.ashe"),
        include_str!("../../../../benchmarks/fixtures/ashe/collections.ashe"),
        include_str!("../../../../benchmarks/fixtures/ashe/errors.ashe"),
        include_str!("../../../../benchmarks/fixtures/ashe/performance.ashe"),
        include_str!("../../../../benchmarks/fixtures/performance/ashe/checked_sum.ashe"),
        include_str!("../../../../benchmarks/fixtures/tokenizer/ashe/invoice.canonical.ashe"),
    ] {
        let file = SourceFile::new(source);
        let output = run_check(file.path());
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
#[test]
fn emits_structured_json_diagnostics_with_stable_codes_and_ranges() {
    let source_text = "fn main() {\n    const value = missing\n}";
    let source = SourceFile::new(source_text);
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(source.path())
        .arg("--diagnostics")
        .arg("json")
        .output()
        .expect("run check with JSON diagnostics");

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.starts_with("{\"schemaVersion\":1,\"command\":\"check\",\"success\":false"));
    assert!(stderr.contains("\"code\":\"semantic.unknown_name\""));
    assert!(stderr.contains(&format!("\"file\":\"{}\"", source.path().display())));
    assert!(stderr.contains("unknown name `missing`"));
    let start = source_text.find("missing").unwrap();
    assert!(stderr.contains(&format!(
        "\"range\":{{\"start\":{start},\"end\":{}}}",
        start + 7
    )));
    assert!(stderr.contains("\"location\":{\"line\":2,\"column\":19}"));
    assert_eq!(stderr.lines().count(), 1);
}
#[test]
fn reports_invalid_utf8_source_with_a_byte_range_for_all_compile_commands() {
    for (bytes, range) in [
        (
            b"fn main() {\n  \xFF\n}".as_slice(),
            "\"start\":14,\"end\":15",
        ),
        (
            b"fn main() {\n  \xE2\x82".as_slice(),
            "\"start\":14,\"end\":16",
        ),
    ] {
        let source = SourceFile::new_bytes(bytes);
        for command in ["check", "build", "run"] {
            let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
                .arg(command)
                .arg(source.path())
                .arg("--diagnostics")
                .arg("json")
                .output()
                .expect("run command with invalid UTF-8 source");

            assert_eq!(output.status.code(), Some(1), "{command}");
            assert!(output.stdout.is_empty(), "{command}");
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                stderr.contains("\"code\":\"source.invalid_utf8\""),
                "{stderr}"
            );
            assert!(
                stderr.contains(&format!("\"range\":{{{range}}}")),
                "{stderr}"
            );
            assert!(
                stderr.contains("\"location\":{\"line\":2,\"column\":3}"),
                "{stderr}"
            );
        }
    }

    let source = SourceFile::new_bytes(b"fn main() {\n  \xFF\n}");
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(source.path())
        .output()
        .expect("run check with invalid UTF-8 source and text diagnostics");
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(":2:3: source is not valid UTF-8"),
        "{stderr}"
    );
}
#[test]
fn reports_compiler_failures_with_json_codes() {
    for (source_text, code) in [
        ("fn main() { § }", "lexer.unexpected_character"),
        ("fn main( { }", "parser.unexpected_token"),
        ("fn helper() {}", "semantic.missing_entry_point"),
        ("fn main(value: Int) {}", "semantic.invalid_entry_point"),
        ("fn main<T>() {}", "semantic.invalid_entry_point"),
        (
            "fn main() -> Int { return 1 }",
            "semantic.invalid_entry_point",
        ),
        ("fn main() = 1", "semantic.invalid_entry_point"),
        (
            "enum Failure { case stopped } fn main() throws Failure {}",
            "semantic.invalid_entry_point",
        ),
    ] {
        let source = SourceFile::new(source_text);
        let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
            .arg("check")
            .arg(source.path())
            .arg("--diagnostics")
            .arg("json")
            .output()
            .expect("run check with JSON diagnostics");
        assert_eq!(output.status.code(), Some(1));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(&format!("\"code\":\"{code}\"")), "{stderr}");
        assert!(stderr.starts_with("{\"schemaVersion\":1"), "{stderr}");
    }
}
#[test]
fn builds_integer_division_with_json_diagnostics_enabled() {
    let source = SourceFile::new("fn main() { print(10 / 2) }");
    let output_path = source.path().with_extension("native");
    let output_file = BuiltFile(output_path.clone());
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("build")
        .arg(source.path())
        .arg("-o")
        .arg(&output_path)
        .arg("--diagnostics")
        .arg("json")
        .output()
        .expect("build with JSON diagnostics");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
    assert!(output.stderr.is_empty());
    let run = Command::new(&output_file.0)
        .output()
        .expect("run integer division output");
    assert!(run.status.success());
    assert_eq!(String::from_utf8_lossy(&run.stdout), "5\n");
}
#[test]
fn reports_lexical_errors_with_the_path_and_location() {
    let source = SourceFile::new("fn main() {\n  §\n}");
    let output = run_check(source.path());
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(1));
    assert!(stderr.contains(&format!("{}:2:3:", source.path().display())));
    assert!(stderr.contains("lexical error"));
}
#[test]
fn reports_syntax_errors_with_the_path_and_location() {
    let source = SourceFile::new("fn main() {\n  const value = }\n");
    let output = run_check(source.path());
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(1));
    assert!(stderr.contains(&format!("{}:2:", source.path().display())));
    assert!(stderr.contains("expected an expression"));
}
#[test]
fn reports_semantic_errors_with_the_path_and_location() {
    let source = SourceFile::new("fn main() {\n  print(missing)\n}");
    let output = run_check(source.path());
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(1));
    assert!(stderr.contains(&format!("{}:2:", source.path().display())));
    assert!(stderr.contains("unknown name `missing`"));
}
#[test]
fn missing_files_fail_with_a_path_and_read_error() {
    let file_id = NEXT_FILE_ID.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "ashe-cli-missing-{}-{file_id}.ashe",
        std::process::id()
    ));
    let output = run_check(&path);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(1));
    assert!(stderr.contains(&path.display().to_string()));
    assert!(stderr.contains("error reading source"));
}
#[test]
fn reports_machine_readable_semantic_diagnostics() {
    for (source, expected_code) in [
        (
            "typealias Missing = NotAType fn main() {}",
            "semantic.unknown_type",
        ),
        (
            "typealias Value = Int typealias Value = String fn main() {}",
            "semantic.duplicate_type_alias",
        ),
        (
            "typealias First = Second typealias Second = First fn main() {}",
            "semantic.recursive_type_alias",
        ),
        (
            "fn identity<T, T>(value: T) -> T { return value } fn main() {}",
            "semantic.duplicate_type_parameter",
        ),
        (
            "protocol Marker {} fn identity<T: Marker & Marker>(value: T) -> T { return value } fn main() {}",
            "semantic.duplicate_protocol_constraint",
        ),
        (
            "fn empty<T>() -> T { return nil } fn main() { const value = empty() }",
            "semantic.cannot_infer_type_parameter",
        ),
        (
            "fn unresolved() = unresolved() fn main() {}",
            "semantic.cannot_infer_return_type",
        ),
        (
            "fn grow<T>(value: T) { grow((value, 0)) } fn main() { grow(1) }",
            "semantic.recursive_generic_instantiation",
        ),
        (
            "fn identity<T: Printable>(value: T) -> T { return value } fn main() {}",
            "semantic.unsupported_type_parameter_constraint",
        ),
        (
            "struct Counter { value: Int } fn take(value: borrow mutable Counter) {} fn main() { const counter = Counter(value: 0) take(counter) }",
            "semantic.mutable_borrow_requires_mutable_binding",
        ),
        (
            "fn take(value: own String) {} fn relay(value: String) { take(value) } fn main() {}",
            "semantic.cannot_move_borrowed",
        ),
        (
            "fn take(value: own String) {} fn main() { const value = \"moved\" take(value) print(value) }",
            "semantic.use_after_move",
        ),
        (
            "fn take(value: own String) {} fn main() { const value = \"maybe\" if true { take(value) } print(value) }",
            "semantic.maybe_moved",
        ),
        (
            "fn take(value: own String) {} fn main() { const pair = (\"a\", \"b\") take(pair.0) }",
            "semantic.partial_move_unsupported",
        ),
        (
            "struct Point: Printable { x: Int } fn main() {}",
            "semantic.unsupported_protocol",
        ),
        (
            "struct Point: Equatable, Equatable { x: Int } fn main() {}",
            "semantic.duplicate_protocol_conformance",
        ),
        (
            "protocol Named { var name: String { get } var name: String { get } } fn main() {}",
            "semantic.duplicate_protocol_property",
        ),
        (
            "protocol Named {} fn read<T: Named>(value: T) -> String { return value.name } fn main() {}",
            "semantic.unknown_protocol_property",
        ),
        (
            "protocol Left { var value: Int { get } } protocol Right { var value: String { get } } fn read<T: Left & Right>(value: T) -> Int { return value.value } fn main() {}",
            "semantic.conflicting_protocol_property",
        ),
        (
            "protocol Named { var name: String { get } var name: String { get } } fn main() {}",
            "semantic.duplicate_protocol_property",
        ),
        (
            "protocol Named {} fn read<T: Named>(value: T) -> String { return value.name } fn main() {}",
            "semantic.unknown_protocol_property",
        ),
        (
            "protocol Left { var value: Int { get } } protocol Right { var value: String { get } } fn read<T: Left & Right>(value: T) -> Int { return value.value } fn main() {}",
            "semantic.conflicting_protocol_property",
        ),
        (
            "protocol PacketMarker {} protocol PacketMarker {} fn main() {}",
            "semantic.duplicate_protocol_declaration",
        ),
        (
            "struct Point: PacketMarker { x: Int } fn main() {}",
            "semantic.unsupported_protocol",
        ),
        (
            "protocol PacketMarker {} fn send<T: PacketMarker>(value: T) -> T { return value } fn main() { const value = send(1) }",
            "semantic.type_does_not_conform",
        ),
        (
            "fn same<T: Equatable>(left: T, right: T) -> Bool { return left == right } fn main() { const result = same([1], [1]) }",
            "semantic.type_does_not_conform",
        ),
        (
            "fn main() { const values = [] }",
            "semantic.cannot_infer_array",
        ),
        ("fn main() { break }", "semantic.loop_control_outside_loop"),
        (
            "fn main() { for value in 1 { print(value) } }",
            "semantic.for_in_requires_iterable",
        ),
        (
            "fn main() { const values = [1] print(values[true]) }",
            "semantic.type_mismatch",
        ),
        (
            "fn main() { const result = 1 / 0 }",
            "semantic.integer_division_by_zero",
        ),
        (
            "fn main() { const (left, right) = 42 }",
            "semantic.invalid_tuple_pattern",
        ),
        (
            "fn main() { const (left, right) = (1, 2, 3) }",
            "semantic.invalid_tuple_pattern",
        ),
        (
            "fn main() { const (left, (middle, right)) = (1, 2) }",
            "semantic.invalid_tuple_pattern",
        ),
        (
            "fn main() { const (value, (value, other)) = (1, (2, 3)) }",
            "semantic.duplicate_name",
        ),
        (
            "fn main() { const (left, right) = (1, 2) left = 3 }",
            "semantic.immutable_assignment",
        ),
        (
            "enum Direction { case north case south } fn main() { switch Direction.north { case .north {} } }",
            "semantic.missing_switch_cases",
        ),
        (
            "enum Direction { case north case south } fn main() { switch Direction.north { case .north {} case .north {} case .south {} } }",
            "semantic.duplicate_switch_case",
        ),
        (
            "enum Direction { case north } enum Direction { case south } fn main() {}",
            "semantic.duplicate_enum",
        ),
        (
            "enum Direction { case north case north } fn main() {}",
            "semantic.duplicate_enum_case",
        ),
        (
            "enum Response { case value(String, Int) } fn main() { const result = Response.value(\"ok\") }",
            "semantic.enum_payload_arity",
        ),
        (
            "enum Node { case next(Node) } fn main() {}",
            "semantic.recursive_value_type",
        ),
        (
            "enum Direction { case north } fn main() { const direction = Direction.east }",
            "semantic.unknown_enum_case",
        ),
        (
            "enum Direction { case north } fn main() { switch Direction.north { case .east {} } }",
            "semantic.unknown_enum_case",
        ),
        (
            "fn main() { switch 42 { case .value {} } }",
            "semantic.switch_requires_enum",
        ),
    ] {
        let file = SourceFile::new(source);
        let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
            .arg("check")
            .arg(file.path())
            .arg("--diagnostics")
            .arg("json")
            .output()
            .expect("check array diagnostics");
        assert_eq!(output.status.code(), Some(1));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains(&format!("\"code\":\"{expected_code}\"")),
            "{stderr}"
        );
        assert_eq!(stderr.lines().count(), 1);
    }
}
