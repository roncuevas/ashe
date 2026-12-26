use super::common::*;
use std::process::{Command, Output};

fn run_program(source: &SourceFile, release: bool) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ashe"));
    command.arg("run").arg(source.path());
    if release {
        command.arg("--release");
    }
    command.output().expect("run integer kind program")
}

#[test]
fn runs_boundary_values_of_every_integer_kind_in_debug_and_release() {
    let source = SourceFile::new(
        r#"fn take(value: Int8, bound: UInt64) -> UInt64 {
    return bound + 1
}
fn main() {
    const big: UInt64 = 18446744073709551615
    print(big)
    const half: UInt = 9223372036854775808
    print(half > 9223372036854775807)
    print(half - 1)
    const low: Int64 = -9223372036854775808
    print(low)
    const byte: UInt8 = 255
    print(byte)
    print(byte > 127)
    const signed: Int8 = -128
    print(signed)
    print(signed < 0)
    print(take(-128, 18446744073709551614))
    print("pixel \(byte) and \(signed)")
}"#,
    );
    let expected = "18446744073709551615\ntrue\n9223372036854775807\n-9223372036854775808\n255\ntrue\n-128\ntrue\n18446744073709551615\npixel 255 and -128\n";
    for release in [false, true] {
        let output = run_program(&source, release);
        assert!(
            output.status.success(),
            "release={release}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            expected,
            "release={release}"
        );
    }
}

#[test]
fn traps_on_narrow_and_unsigned_boundary_violations_in_debug_and_release() {
    let cases = [
        ("Int8 addition", "var a: Int8 = 127\n    print(a + 1)"),
        ("Int8 subtraction", "var a: Int8 = -128\n    print(a - 1)"),
        ("Int8 multiplication", "var a: Int8 = 64\n    print(a * 2)"),
        (
            "Int8 minimum over -1",
            "var a: Int8 = -128\n    var b: Int8 = -1\n    print(a / b)",
        ),
        ("Int8 negated minimum", "var a: Int8 = -128\n    print(-a)"),
        ("UInt8 addition", "var a: UInt8 = 200\n    print(a + 56)"),
        ("UInt64 subtraction", "var a: UInt64 = 0\n    print(a - 1)"),
        (
            "UInt addition",
            "var a: UInt = 18446744073709551615\n    print(a + 1)",
        ),
        (
            "UInt8 division by zero",
            "var a: UInt8 = 9\n    var b: UInt8 = 0\n    print(a / b)",
        ),
    ];
    for (name, body) in cases {
        let source = SourceFile::new(&format!("fn main() {{\n    {body}\n}}"));
        for release in [false, true] {
            let output = run_program(&source, release);
            assert_eq!(
                output.status.code(),
                Some(1),
                "{name} release={release}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(
                output.stdout.is_empty(),
                "{name} release={release} printed before trapping"
            );
        }
    }
}

#[test]
fn reports_out_of_range_literals_and_unsigned_negation_during_check() {
    for (body, message) in [
        (
            "var u: UInt8 = 256",
            "integer literal 256 is out of range for UInt8",
        ),
        (
            "var u: UInt8 = -1",
            "integer literal -1 is out of range for UInt8",
        ),
        (
            "var u: UInt8 = 1\n    print(-u)",
            "operator `-` cannot be applied to UInt8",
        ),
    ] {
        let source = SourceFile::new(&format!("fn main() {{\n    {body}\n}}"));
        let output = run_check(source.path());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{body}");
        assert!(stderr.contains(message), "{body}: {stderr}");
    }
}

#[test]
fn loops_do_not_fold_mutable_integers_from_before_the_loop() {
    let source = SourceFile::new(
        r#"fn main() {
    var total = 0
    for index in 0..<3 {
        const seen = total + 1
        print(seen)
        total = total + index
    }
    print(total)
}"#,
    );
    for release in [false, true] {
        let output = run_program(&source, release);
        assert!(output.status.success(), "release={release}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "1\n1\n2\n3\n",
            "release={release}"
        );
    }
}

#[test]
fn nil_coalescing_with_narrow_optionals_runs_in_debug_and_release() {
    let source = SourceFile::new(
        "fn main() {\n    const x: UInt8? = 255\n    print(x ?? 0)\n    const y: UInt8? = nil\n    print(y ?? 7)\n}",
    );
    for release in [false, true] {
        let output = run_program(&source, release);
        assert!(output.status.success(), "release={release}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "255\n7\n",
            "release={release}"
        );
    }
}

#[test]
fn loop_forms_keep_mutable_integer_values_across_iterations_in_debug_and_release() {
    let source = SourceFile::new(
        r#"fn main() {
    const items: Array<UInt8> = [3, 4, 5]
    var total: UInt8 = 0
    for item in items {
        const seen = total + 1
        print(seen)
        total = total + item
    }
    print(total)
    var count: Int8 = 0
    do {
        const peek = count + 1
        print(peek)
        count = count + 1
    } while count < 2
    var acc: Int8 = 0
    for index in 0..<4 {
        if index == 1 { continue }
        const doubled = acc + 1
        acc = acc + 1
        if index == 3 { break }
        print(doubled)
    }
    print(acc)
    var outer: UInt8 = 0
    for a in 0..<2 {
        for b in 0..<2 {
            const sum = outer + 1
            outer = outer + 1
            print(sum)
        }
    }
    print(outer)
    const after: Int8 = acc - 1
    print(after)
}"#,
    );
    let expected = "1\n4\n8\n12\n1\n2\n1\n2\n3\n1\n2\n3\n4\n4\n2\n";
    for release in [false, true] {
        let output = run_program(&source, release);
        assert!(output.status.success(), "release={release}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            expected,
            "release={release}"
        );
    }
}

#[test]
fn provable_constant_overflow_inside_loops_is_still_diagnosed() {
    for body in [
        "const top: UInt8 = 255
    for index in 0..<2 {\n        const bad = top + 1\n        print(bad)\n    }",
        "for index in 0..<2 {\n        const bad: Int8 = 127 + 1\n        print(bad)\n    }",
        "var m: UInt8 = 1\n    for index in 0..<2 {\n        m = m + 1\n    }\n    const bad: UInt8 = 255 + 1\n    print(bad)",
        "const top: Int8 = -128\n    var t: Int8 = 0\n    for index in 0..<2 {\n        t = t + 1\n    }\n    print(-top)",
    ] {
        let source = SourceFile::new(&format!("fn main() {{\n    {body}\n}}"));
        let output = run_check(source.path());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{body}");
        assert!(
            stderr.contains("integer overflow in constant expression"),
            "{body}: {stderr}"
        );
    }
}

#[test]
fn integer_families_run_with_the_expected_results_in_debug_and_release() {
    let source = SourceFile::new(
        r#"fn main() {
    const a: UInt8 = 200
    print(a.checkedAdd(55))
    print(a.checkedAdd(56))
    print(a.checkedSubtract(201))
    print(a.checkedMultiply(2))
    print(a.checkedDivide(0))
    print(a.wrappingAdd(100))
    print(a.wrappingSubtract(201))
    print(a.saturatingAdd(100))
    print(a.saturatingSubtract(201))
    print(a.saturatingMultiply(2))
    const b: Int8 = -128
    print(b.saturatingSubtract(1))
    print(b.saturatingMultiply(-1))
    print(b.wrappingMultiply(-1))
    print(b.checkedDivide(-1))
    print(b.checkedDivide(2))
    const c: UInt64 = 18446744073709551615
    print(c.saturatingAdd(1))
    print(c.wrappingAdd(2))
    print(c.checkedDivide(2))
    const d: Int = 9223372036854775807
    print(d.saturatingAdd(1))
    print(d.checkedAdd(1))
}"#,
    );
    let expected = "success(255)\nfailure(overflow)\nfailure(overflow)\nfailure(overflow)\nfailure(divisionByZero)\n44\n255\n255\n0\n255\n-128\n127\n-128\nfailure(overflow)\nsuccess(-64)\n18446744073709551615\n1\nsuccess(9223372036854775807)\n9223372036854775807\nfailure(overflow)\n";
    for release in [false, true] {
        let output = run_program(&source, release);
        assert!(output.status.success(), "release={release}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            expected,
            "release={release}"
        );
    }
}

#[test]
fn narrow_integers_cannot_cross_foreign_or_export_boundaries() {
    for (declaration, message) in [
        (
            "foreign \"C\" from \"m\" {\n    fn f(value: UInt8) -> Int\n}",
            "parameters must use `Int` or `Float64`",
        ),
        (
            "foreign \"C\" from \"m\" {\n    fn f(value: Int) -> Int8\n}",
            "results must use `Int`, `Float64`, or be omitted for `Void`",
        ),
        (
            "foreign \"C\" from \"m\" {\n    fn f(value: UInt64) -> Int\n}",
            "parameters must use `Int` or `Float64`",
        ),
        (
            "@export(abi: \"C\", name: \"scale\")\nfn scale(value: UInt16) -> Int {\n    return 1\n}",
            "parameters must use `Int`, `Float64`, or the approved String bridge",
        ),
        (
            "@export(abi: \"C\", name: \"scale\")\nfn scale(value: Int) -> UInt32 {\n    return 1\n}",
            "result must use `Int`, `Float64`, `String`, or `Void`",
        ),
    ] {
        let source = SourceFile::new(&format!("{declaration}\nfn main() {{}}\n"));
        let output = run_check(source.path());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{declaration}");
        assert!(stderr.contains(message), "{declaration}: {stderr}");
    }
}

#[test]
fn int64_alias_is_still_accepted_at_the_foreign_boundary() {
    let source = SourceFile::new(
        "foreign \"C\" from \"m\" {\n    fn f(value: Int64) -> Int\n}\nfn main() {}\n",
    );
    let output = run_check(source.path());
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn family_results_print_and_interpolate_in_debug_and_release() {
    let source = SourceFile::new(
        r#"fn main() {
    const a: UInt64 = 18446744073709551615
    const r = a.checkedAdd(1)
    print("r=\(r) s=\(a.saturatingAdd(1)) w=\(a.wrappingAdd(2))")
    const m: Int64 = -9223372036854775808
    print("min=\(m.saturatingSubtract(1)) div=\(m.checkedDivide(-1))")
    const small: Int16 = -300
    print("\(small.checkedMultiply(100)) \(small.wrappingMultiply(200))")
}"#,
    );
    let expected = "r=failure(overflow) s=18446744073709551615 w=1\nmin=-9223372036854775808 div=failure(overflow)\nsuccess(-30000) 5536\n";
    for release in [false, true] {
        let output = run_program(&source, release);
        assert!(output.status.success(), "release={release}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            expected,
            "release={release}"
        );
    }
}

#[test]
fn ordinary_conversions_at_range_boundaries_run_in_debug_and_release() {
    let source = SourceFile::new(
        r#"fn main() {
    const bytes: Array<UInt8> = [0, 127, 128, 255]
    for i in 0..<4 {
        print(Int16(bytes[i]))
    }
    const signed: Array<Int8> = [-128, -1, 0, 1, 127]
    for i in 0..<5 {
        print(Int8(signed[i]))
    }
    const small: Array<Int8> = [0, 1, 127]
    for i in 0..<3 {
        print(UInt16(small[i]))
    }
    const wide: Array<UInt64> = [9223372036854775808, 18446744073709551615]
    for i in 0..<2 {
        print(UInt(wide[i]))
    }
    const top: Array<UInt64> = [0, 9223372036854775807]
    for i in 0..<2 {
        print(Int64(top[i]))
    }
    const alias: Array<Int64> = [0, 1]
    for i in 0..<2 {
        print(UInt(alias[i]))
    }
    const words: Array<Int32> = [0, 2147483647]
    for i in 0..<2 {
        print(UInt32(words[i]))
    }
}"#,
    );
    let expected = "0\n127\n128\n255\n-128\n-1\n0\n1\n127\n0\n1\n127\n9223372036854775808\n18446744073709551615\n0\n9223372036854775807\n0\n1\n0\n2147483647\n";
    for release in [false, true] {
        let output = run_program(&source, release);
        assert!(output.status.success(), "release={release}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            expected,
            "release={release}"
        );
    }
}

#[test]
fn unrepresentable_ordinary_conversions_trap_in_debug_and_release() {
    for (element_type, value, target) in [
        ("Int8", "-1", "UInt8"),
        ("Int16", "-32768", "UInt8"),
        ("UInt64", "18446744073709551615", "Int64"),
        ("UInt64", "9223372036854775808", "Int"),
        ("Int64", "-1", "UInt64"),
        ("UInt32", "4294967295", "Int32"),
        ("Int32", "-2147483648", "UInt32"),
    ] {
        let source = SourceFile::new(&format!(
            "fn main() {{\n    const values: Array<{element_type}> = [{value}]\n    print({target}(values[0]))\n}}"
        ));
        for release in [false, true] {
            let output = run_program(&source, release);
            assert_eq!(
                output.status.code(),
                Some(1),
                "{element_type} {value} -> {target} release={release}"
            );
            assert!(
                output.stdout.is_empty(),
                "{element_type} {value} -> {target} release={release}"
            );
        }
    }
}

#[test]
fn provably_out_of_range_constant_conversions_are_rejected_during_check() {
    for body in ["print(UInt8(256))", "print(Int8(-129))"] {
        let source = SourceFile::new(&format!("fn main() {{\n    {body}\n}}"));
        let output = run_check(source.path());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{body}");
        assert!(
            stderr.contains("integer overflow in constant expression"),
            "{body}: {stderr}"
        );
    }
    let source = SourceFile::new("fn main() {\n    print(UInt8(255))\n    print(Int8(-128))\n}");
    assert!(run_check(source.path()).status.success());
}

#[test]
fn exactly_conversions_are_accepted_during_check_and_other_labels_are_not() {
    let accepted =
        SourceFile::new("fn main() {\n    const v: Int = 5\n    print(UInt8(exactly: v))\n}");
    let output = run_check(accepted.path());
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let rejected =
        SourceFile::new("fn main() {\n    const v: Int = 5\n    print(UInt8(value: v))\n}");
    let output = run_check(rejected.path());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr.contains("unsupported integer conversion"),
        "{stderr}"
    );
}

#[test]
fn widening_conversions_emit_no_range_check_and_narrowing_emits_only_needed_ones() {
    let source = "fn widenUnsigned(v: UInt8) -> Int16 { return Int16(v) }\n\
fn widenSigned(v: Int8) -> UInt16 { return UInt16(v) }\n\
fn narrowUnsigned(v: UInt64) -> Int64 { return Int64(v) }\n\
fn narrowSigned(v: Int64) -> UInt64 { return UInt64(v) }\n\
fn noop(v: Int) -> Int { return Int(v) }\n\
fn main() {}\n";
    let ast = ashe_parser::parse(source).expect("parse conversion source");
    let analysis = ashe_semantics::analyze(source, &ast).expect("check conversion source");
    let program = ashe_ir::lower(&ast, &analysis).expect("lower conversion source");
    let ir = ashe_codegen_llvm::emit(&program).expect("emit conversion source");

    let body = |name: &str| -> String {
        let start = ir
            .find(&format!("@ashe_{name}("))
            .unwrap_or_else(|| panic!("missing {name}"));
        let rest = &ir[start..];
        rest[..rest.find("\n}\n").expect("function end")].to_owned()
    };
    assert_eq!(body("widenUnsigned").matches("icmp").count(), 0);
    assert!(body("widenUnsigned").contains("zext i8"));
    assert_eq!(body("widenSigned").matches("icmp slt i8").count(), 1);
    assert!(body("widenSigned").contains("sext i8"));
    assert_eq!(body("narrowUnsigned").matches("icmp ugt i64").count(), 1);
    assert_eq!(body("narrowUnsigned").matches("icmp").count(), 1);
    assert_eq!(body("narrowSigned").matches("icmp slt i64").count(), 1);
    assert_eq!(body("narrowSigned").matches("icmp").count(), 1);
    assert_eq!(body("noop").matches("icmp").count(), 0);
    assert_eq!(body("noop").matches("conversion").count(), 0);
}

#[test]
fn user_function_named_like_an_integer_conversion_is_not_folded() {
    let source = SourceFile::new(
        "fn Int(v: Int) -> Int {\n    print(v)\n    return 7\n}\nfn main() {\n    const n = Int(128)\n    print(n + 1)\n}",
    );
    for release in [false, true] {
        let output = run_program(&source, release);
        assert!(output.status.success(), "release={release}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "128\n8\n",
            "release={release}"
        );
    }
}

#[test]
fn foreign_function_named_like_an_integer_conversion_is_called_not_converted() {
    let source = "foreign \"C\" from \"helper\" {\n    fn Int8(v: Int) -> Int\n}\nfn main() {\n    print(unsafe { Int8(42) })\n}\n";
    let ast = ashe_parser::parse(source).expect("parse foreign shadow program");
    let analysis = ashe_semantics::analyze(source, &ast).expect("check foreign shadow program");
    let program = ashe_ir::lower(&ast, &analysis).expect("lower foreign shadow program");
    let ir = ashe_codegen_llvm::emit(&program).expect("emit foreign shadow program");
    assert!(ir.contains("@Int8("), "{ir}");
    assert!(!ir.contains("trunc i64"), "{ir}");
}

#[test]
fn user_function_named_int64_keeps_its_declared_error_type() {
    let source = SourceFile::new(
        "enum Failure { case failed }\nfn Int64(v: Float64) throws Failure -> Int64 { throw Failure.failed() }\nfn f() throws Failure -> Int64 { return try Int64(1.5) }\nfn main() {}",
    );
    let output = run_check(source.path());
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn conversion_error_cases_share_the_legacy_text_when_thrown_and_printed() {
    let source = SourceFile::new(
        "fn fail() throws ConversionError -> Int {\n    throw ConversionError.nonFinite()\n}\nfn main() {\n    print(ConversionError.fractional())\n    do {\n        print(try fail())\n    } catch error {\n        print(error)\n    }\n}",
    );
    for release in [false, true] {
        let output = run_program(&source, release);
        assert!(output.status.success(), "release={release}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "conversion error\nconversion error\n",
            "release={release}"
        );
    }
}

#[test]
fn switch_distinguishes_every_conversion_error_case_in_debug_and_release() {
    let source = SourceFile::new(
        "fn describe(error: ConversionError) -> String {\n    switch error {\n    case .outOfRange: return \"range\"\n    case .fractional: return \"fraction\"\n    case .nonFinite: return \"finite\"\n    }\n}\nfn main() {\n    print(describe(ConversionError.outOfRange()))\n    print(describe(ConversionError.fractional()))\n    print(describe(ConversionError.nonFinite()))\n}",
    );
    for release in [false, true] {
        let output = run_program(&source, release);
        assert!(output.status.success(), "release={release}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "range\nfraction\nfinite\n",
            "release={release}"
        );
    }
}

#[test]
fn repeated_awaits_of_a_conversion_error_future_run_in_debug_and_release() {
    let source = SourceFile::new(
        "async fn load(value: copy Float64) throws ConversionError -> Int {\n    return try Int(value)\n}\nasync fn consume() {\n    const future = load(2.0)\n    do {\n        const first = try await future\n        const second = try await future\n        print(first + second)\n    } catch error {\n        print(error)\n    }\n}\nfn main() {\n    taskgroup {\n        async const done = consume()\n        await done\n    }\n}",
    );
    for release in [false, true] {
        let output = run_program(&source, release);
        assert!(
            output.status.success(),
            "release={release}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "4\n",
            "release={release}"
        );
    }
}

/// `T(exactly: value)` over a boundary matrix of integer and Float64 sources.
/// The fixture's expected output was computed independently of the compiler.
#[test]
fn exactly_matrix_matches_the_independent_oracle_in_debug_and_release() {
    let source = SourceFile::new(include_str!("../fixtures/exactly_matrix.ashe"));
    let expected = include_str!("../fixtures/exactly_matrix.stdout");
    for release in [false, true] {
        let output = run_program(&source, release);
        assert!(output.status.success(), "release={release}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            expected,
            "release={release}"
        );
        assert!(output.stderr.is_empty(), "release={release}");
    }
}

/// Every `Int8` and `UInt8` value converts through `exactly:` with the expected
/// success count, sum, and failure count, in Debug and Release.
#[test]
fn exhaustive_int8_and_uint8_exactly_conversions_run_in_debug_and_release() {
    let source = SourceFile::new(
        r#"fn main() {
    var ok = 0
    var sum = 0
    var bad = 0
    for i in 0..<256 {
        const v: Int8 = Int8(i - 128)
        switch UInt8(exactly: v) {
        case .success(value):
            ok = ok + 1
            sum = sum + Int(value)
        case .failure(error):
            bad = bad + 1
        }
    }
    print("Int8->UInt8 \(ok) \(sum) \(bad)")
    ok = 0
    sum = 0
    bad = 0
    for i in 0..<256 {
        const u: UInt8 = UInt8(i)
        switch Int8(exactly: u) {
        case .success(value):
            ok = ok + 1
            sum = sum + Int(value)
        case .failure(error):
            bad = bad + 1
        }
    }
    print("UInt8->Int8 \(ok) \(sum) \(bad)")
    ok = 0
    sum = 0
    bad = 0
    for i in 0..<256 {
        const v: Int8 = Int8(i - 128)
        switch Int8(exactly: v) {
        case .success(value):
            ok = ok + 1
            sum = sum + Int(value)
        case .failure(error):
            bad = bad + 1
        }
    }
    print("Int8->Int8 \(ok) \(sum) \(bad)")
    ok = 0
    sum = 0
    bad = 0
    for i in 0..<256 {
        const u: UInt8 = UInt8(i)
        switch UInt8(exactly: u) {
        case .success(value):
            ok = ok + 1
            sum = sum + Int(value)
        case .failure(error):
            bad = bad + 1
        }
    }
    print("UInt8->UInt8 \(ok) \(sum) \(bad)")
}"#,
    );
    let expected = "Int8->UInt8 128 8128 128\nUInt8->Int8 128 8128 128\nInt8->Int8 256 -128 0\nUInt8->UInt8 256 32640 0\n";
    for release in [false, true] {
        let output = run_program(&source, release);
        assert!(output.status.success(), "release={release}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            expected,
            "release={release}"
        );
    }
}

/// The three `ConversionError` cases are distinguishable through `exactly:`:
/// NaN and infinities are `nonFinite`, fractions are `fractional`, and values
/// outside the target are `outOfRange`. Negative zero converts to `0`.
#[test]
fn exactly_failures_carry_the_case_that_explains_them() {
    let source = SourceFile::new(
        r#"fn name(result: Result<Int8, ConversionError>) -> String {
    switch result {
    case .success(value): return "ok \(value)"
    case .failure(error):
        switch error {
        case .outOfRange: return "outOfRange"
        case .fractional: return "fractional"
        case .nonFinite: return "nonFinite"
        }
    }
}
fn main() {
    const zero: Float64 = 0.0
    const nan: Float64 = zero / zero
    const inf: Float64 = 1.0 / zero
    print(name(Int8(exactly: nan)))
    print(name(Int8(exactly: inf)))
    print(name(Int8(exactly: 0.0 - inf)))
    print(name(Int8(exactly: 2.5)))
    print(name(Int8(exactly: -0.5)))
    print(name(Int8(exactly: 200.0)))
    print(name(Int8(exactly: 1000)))
    print(name(Int8(exactly: -0.0)))
    print(name(Int8(exactly: 127.0)))
    print(name(Int8(exactly: -128.0)))
    print(name(Int8(exactly: 127.5)))
    print(name(Int8(exactly: 128.5)))
    print(name(Int8(exactly: -128.5)))
    print(nameUInt8(UInt8(exactly: -0.5)))
    print(nameUInt8(UInt8(exactly: 255.5)))
    print(nameUInt8(UInt8(exactly: 256.5)))
}
fn nameUInt8(result: Result<UInt8, ConversionError>) -> String {
    switch result {
    case .success(value): return "ok \(value)"
    case .failure(error):
        switch error {
        case .outOfRange: return "outOfRange"
        case .fractional: return "fractional"
        case .nonFinite: return "nonFinite"
        }
    }
}"#,
    );
    let expected = "nonFinite\nnonFinite\nnonFinite\nfractional\nfractional\noutOfRange\noutOfRange\nok 0\nok 127\nok -128\nfractional\noutOfRange\noutOfRange\noutOfRange\nfractional\noutOfRange\n";
    for release in [false, true] {
        let output = run_program(&source, release);
        assert!(output.status.success(), "release={release}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            expected,
            "release={release}"
        );
    }
}

/// A user function whose name matches the internal builtin spelling is an
/// ordinary call, in Debug and Release, and does not change `exactly:`.
#[test]
fn user_functions_named_like_the_exactly_builtin_are_ordinary_calls() {
    let source = SourceFile::new(
        "fn __ashe_exactly_Int(value: Int) -> Int { return value + 1 }\nfn main() {\n    print(__ashe_exactly_Int(5))\n    print(Int(exactly: 5))\n}",
    );
    for release in [false, true] {
        let output = run_program(&source, release);
        assert!(
            output.status.success(),
            "release={release}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "6\nsuccess(5)\n",
            "release={release}"
        );
    }
}

/// Contextual literals in conversions run the same in Debug and Release: the
/// `UInt64` maximum keeps its bit pattern, and an `exactly:` literal outside
/// the target reports `failure` rather than being rejected.
#[test]
fn contextual_literal_conversions_run_in_debug_and_release() {
    let source = SourceFile::new(
        "fn main() {\n    print(UInt64(18446744073709551615))\n    print(Int8(-128))\n    print(Int8(127))\n    print(UInt8(200 + 100 - 100))\n    print(Int64(-9223372036854775808))\n    print(UInt64(exactly: 18446744073709551615))\n    print(UInt8(exactly: 300))\n    print(UInt8(-0))\n    print(Int8(-(+128)))\n    print(UInt8(exactly: -0))\n    print(UInt64(+18446744073709551615))\n}",
    );
    let expected = "18446744073709551615\n-128\n127\n200\n-9223372036854775808\nsuccess(18446744073709551615)\nfailure(conversion error)\n0\n-128\nsuccess(0)\n18446744073709551615\n";
    for release in [false, true] {
        let output = run_program(&source, release);
        assert!(output.status.success(), "release={release}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            expected,
            "release={release}"
        );
    }
}

/// Literal boundaries and compound arithmetic in `exactly:` run the same in
/// Debug and Release: a literal outside `Int` but inside `UInt64` reports
/// `failure`, and a compound constant keeps its `Int` evaluation.
#[test]
fn exactly_literal_boundaries_and_compound_arithmetic_run_in_debug_and_release() {
    let source = SourceFile::new(
        "fn main() {\n    print(UInt8(exactly: 18446744073709551615))\n    print(UInt8(exactly: 200 + 100 - 100))\n    print(UInt8(exactly: 200 + 100))\n    print(Int8(exactly: -9223372036854775808))\n}",
    );
    let expected = "failure(conversion error)\nsuccess(200)\nfailure(conversion error)\nfailure(conversion error)\n";
    for release in [false, true] {
        let output = run_program(&source, release);
        assert!(output.status.success(), "release={release}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            expected,
            "release={release}"
        );
    }
}
