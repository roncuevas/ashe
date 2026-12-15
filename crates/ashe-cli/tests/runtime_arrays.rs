mod common;
use common::*;
use std::fs;
use std::process::Command;
use std::sync::atomic::Ordering;

#[test]
fn runs_read_only_arrays_and_checked_bounds_results() {
    let source = SourceFile::new(
        r#"fn show(result: Result<Int, BoundsError>) {
    switch result {
        case .success(value) { print("success \(value)") }
        case .failure(error) { print("failure \(error)") }
    }
}
fn main() {
    const values: Array<Int> = [10, 20, 30]
    print(values.count)
    show(values.checkedAt(1))
    show(values.checkedAt(3))
    show(values.checkedAt(-1))
    const empty: Array<Int> = []
    print(empty.count)
    show(empty.checkedAt(0))
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run array program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "3\nsuccess 20\nfailure array index out of bounds\nfailure array index out of bounds\n0\nfailure array index out of bounds\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn array_append_grows_geometrically_and_detaches_shared_nested_values() {
    let source = SourceFile::new(
        r#"fn main() {
    var numbers: Array<Int> = []
    for value in 0..<12 { numbers.append(value) }
    var original = numbers
    numbers.append(12)
    print(numbers.count)
    print(numbers)
    print(original.count)
    print(original)

    var inner = [1]
    var groups: Array<Array<Int>> = []
    groups.append(inner)
    inner.append(2)
    groups.append([3])
    groups.append(inner)
    print(groups)
    print(inner)

    var transferred: Array<Array<Int>> = [[8]]
    transferred.append([9])
    print(transferred)
    var sharedNested = [[4]]
    var sharedNestedCopy = sharedNested
    sharedNested.append([5])
    print(sharedNested)
    print(sharedNestedCopy)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run array append program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "13\n[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]\n12\n[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]\n[[1], [3], [1, 2]]\n[1, 2]\n[[8], [9]]\n[[4], [5]]\n[[4]]\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn array_append_rejects_immutable_roots_and_type_mismatches() {
    let immutable = SourceFile::new("fn main() { const values = [1] values.append(2) }");
    let rejected = run_check(immutable.path());
    assert_eq!(rejected.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("immutable"));

    let mismatch = SourceFile::new("fn main() { var values = [1] values.append(true) }");
    let rejected = run_check(mismatch.path());
    assert_eq!(rejected.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("expected type Int"));
}

#[test]
fn array_append_propagates_errors_from_the_value_expression() {
    let source = SourceFile::new(
        r#"fn makeValues(value: Float64) throws ConversionError -> Array<Int> {
    return [try Int(value)]
}
fn main() {
    var groups = [[1]]
    do { groups.append(try makeValues(1.5)) } catch error { print(error) }
    print(groups)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run array append with a throwing value expression");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "conversion error\n[[1]]\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn rejects_heterogeneous_arrays_and_invalid_subscript_types() {
    for source in [
        "fn main() { const values = [1, true] }",
        "fn main() { const values = [] }",
        "fn main() { const values = [1] print(values[true]) }",
    ] {
        let file = SourceFile::new(source);
        let output = run_check(file.path());
        assert_eq!(output.status.code(), Some(1));
        assert!(!String::from_utf8_lossy(&output.stderr).is_empty());
    }
}

#[test]
fn array_element_replacement_is_copy_on_write_and_preserves_nested_values() {
    let source = SourceFile::new(
        r#"struct Box { values: Array<Int> }
enum Payload {
    case values(Array<Int>)
    case empty
}
fn main() {
    var values = [10, 20]
    var copy = values
    values[0] = 90
    values[1] = 80
    print(values)
    print(copy)

    var groups = [[1], [2]]
    var groupsCopy = groups
    groups[0] = [9]
    print(groups)
    print(groupsCopy)

    var boxes = [Box(values: [4])]
    var boxesCopy = boxes
    boxes[0] = Box(values: [8])
    print(boxes[0].values)
    print(boxesCopy[0].values)

    var payloads = [Payload.values([5])]
    var payloadsCopy = payloads
    payloads[0] = Payload.values([6])
    switch payloads[0] {
            case .values(items) { print(items) }
            case .empty { print("empty") }
        }
        switch payloadsCopy[0] {
            case .values(items) { print(items) }
            case .empty { print("empty") }
        }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run array copy-on-write replacement");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "[90, 80]\n[10, 20]\n[[9], [2]]\n[[1], [2]]\n[8]\n[4]\n[6]\n[5]\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn array_element_replacement_rejects_immutable_roots() {
    let immutable = SourceFile::new("fn main() { const values = [1] values[0] = 2 }");
    let rejected = run_check(immutable.path());
    assert_eq!(rejected.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("immutable"));

    let ordinary = SourceFile::new("fn main() { var values = [1] values[0] = 2 }");
    let accepted = run_check(ordinary.path());
    assert!(
        accepted.status.success(),
        "ordinary array writes need no try: {}",
        String::from_utf8_lossy(&accepted.stderr)
    );
}

#[test]
fn array_element_replacement_handles_returned_arrays_branches_loops_and_propagation() {
    let source = SourceFile::new(
        r#"fn makeValues() -> Array<Int> { return [1, 2] }
fn main() {
    var values = makeValues()
    var original = values
    if true {
        values[0] = 7
    }
    for index in 0..<1 {
        values[1] = index
    }
    print(values)
    print(original)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run array mutations through control-flow and error routes");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "[7, 0]\n[1, 2]\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn collection_iteration_uses_stable_snapshots_and_cleans_loop_owners() {
    let source = SourceFile::new(
        r#"fn first(values: Array<Array<Int>>) -> Array<Int> {
    for value in values { return value }
    return []
}
fn makeText() -> String { return "Aé水🙂\(42)" }
fn firstCharacter(text: String) -> Char {
    for character in text { return character }
    return '!'
}
fn makeValues() -> Array<Int> { print("source") return [12, 13] }
fn fail(value: Float64) throws ConversionError -> Int { return try Int(value) }
fn main() {
    const values = [1, 2, 3]
    var sum = 0
    for value in values {
        sum = sum + value
    }
    print(sum)

    var changed = [1, 2, 3]
    for value in changed {
        print(value)
        if value == 2 { changed.append(4) }
    }
    print(changed)

    const empty: Array<Int> = []
    for value in empty { print(value) }

    for value in [5, 6, 7] {
        if value == 5 { continue }
        if value == 6 { break }
        print(value)
    }

    for value in [20] {
        const owned = [value]
        break
    }
    for value in [21] {
        const owned = [value]
        continue
    }

    print(first([[8, 9]]))
    for value in makeValues() { print(value) }
    var text = makeText()
    for character in text {
        print(character)
        if character == 'A' { text = "changed" }
    }
    print(text)
    for character in "" { print(character) }
    const dynamicText = makeText()
    print(firstCharacter(dynamicText))
    for character in dynamicText {
        print(character)
        break
    }
    for character in dynamicText {
        if character == 'A' { continue }
        print(character)
        break
    }
    do {
        for character in makeText() { const ignored = try fail(1.5) }
    } catch error { print(error) }
    for value in [10] {
        do { const ignored = try fail(1.5) } catch error { print(error) }
        print(value)
    }
    do {
        for value in [11] { const ignored = try fail(1.5) }
    } catch error { print(error) }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run collection iteration program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "6\n1\n2\n3\n[1, 2, 3, 4]\n[8, 9]\nsource\n12\n13\nA\né\n水\n🙂\n4\n2\nchanged\nA\nA\né\nconversion error\nconversion error\n10\nconversion error\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn aborts_before_array_and_string_reference_count_overflow() {
    let source = "fn main() {}";
    let ast = ashe_parser::parse(source).expect("parse probe program");
    let analysis = ashe_semantics::analyze(source, &ast).expect("check probe program");
    let program = ashe_ir::lower(&ast, &analysis).expect("lower probe program");
    let llvm_ir = ashe_codegen_llvm::emit(&program).expect("emit probe program");
    let main_call = "  call void @ashe_main()\n";
    let probes = [
        (
            "string",
            "  %test.descriptor = alloca { i64, ptr, i64 }, align 8\n  %test.string.references = getelementptr { i64, ptr, i64 }, ptr %test.descriptor, i32 0, i32 2\n  store i64 9223372036854775807, ptr %test.string.references\n  call void @ashe_string_retain(ptr %test.descriptor)\n",
        ),
        (
            "array",
            "  %test.buffer = alloca [32 x i8], align 8\n  %test.array.data = getelementptr [32 x i8], ptr %test.buffer, i32 0, i32 16\n  %test.array.header = getelementptr i8, ptr %test.array.data, i64 -16\n  store i64 9223372036854775807, ptr %test.array.header\n  call void @ashe_array_retain(ptr %test.array.data)\n",
        ),
    ];

    for (name, probe) in probes {
        let instrumented_ir = llvm_ir.replacen(main_call, &format!("{probe}{main_call}"), 1);
        assert_ne!(instrumented_ir, llvm_ir, "found generated main call");

        let file_id = NEXT_FILE_ID.fetch_add(1, Ordering::Relaxed);
        let stem = std::env::temp_dir().join(format!(
            "ashe-refcount-overflow-{}-{file_id}-{name}",
            std::process::id()
        ));
        let llvm_path = stem.with_extension("ll");
        let executable_path = stem.with_extension(std::env::consts::EXE_EXTENSION);
        fs::write(&llvm_path, instrumented_ir).expect("write overflow probe LLVM IR");

        let compile = Command::new("clang")
            .arg("-Wno-override-module")
            .arg("-x")
            .arg("ir")
            .arg(&llvm_path)
            .arg("-o")
            .arg(&executable_path)
            .output()
            .expect("compile overflow probe with Clang");
        if !compile.status.success() {
            let _ = fs::remove_file(&llvm_path);
            let _ = fs::remove_file(&executable_path);
            panic!("Clang failed: {}", String::from_utf8_lossy(&compile.stderr));
        }

        let output = Command::new("sh")
            .arg("-c")
            .arg("ulimit -c 0; exec \"$1\"")
            .arg("ashe-refcount-overflow")
            .arg(&executable_path)
            .current_dir(std::env::temp_dir())
            .output()
            .expect("run overflow probe");
        let _ = fs::remove_file(&llvm_path);
        let _ = fs::remove_file(&executable_path);

        #[cfg(unix)]
        {
            use std::os::unix::process::ExitStatusExt;
            assert!(
                matches!(output.status.signal(), Some(4 | 6)),
                "{name} retain must terminate through its abort/trap path before the signed counter overflows; signal: {:?}; stdout: {}; stderr: {}",
                output.status.signal(),
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
        #[cfg(not(unix))]
        assert!(
            !output.status.success(),
            "{name} retain must terminate before the signed counter overflows"
        );
    }
}
