use super::common::*;
use std::process::{Command, Output};

fn run_program(source: &SourceFile, release: bool) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ashe"));
    command.arg("run").arg(source.path());
    if release {
        command.arg("--release");
    }
    command.output().expect("run Float32 program")
}

fn assert_runs(source: &str, expected: &str) {
    let source = SourceFile::new(source);
    for release in [false, true] {
        let output = run_program(&source, release);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "release={release}: {stderr}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            expected,
            "release={release}"
        );
    }
}

fn assert_rejected(source: &str, message: &str) {
    let source = SourceFile::new(source);
    let output = run_program(&source, false);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains(message), "expected `{message}` in {stderr}");
    assert!(output.stdout.is_empty());
}

#[test]
fn contextual_literals_round_directly_to_binary32() {
    // Double rounding through binary64 would produce 1.0 here; the correctly
    // rounded binary32 value is 1.0000001192092896.
    assert_runs(
        "fn main() {\n    const a: Float32 = 1.000000059604644775400625\n    print(a)\n}",
        "1.0000001\n",
    );
}

#[test]
fn binary32_keeps_subnormals_and_signed_zero() {
    assert_runs(
        "fn main() {\n    const smallest: Float32 = 0.000000000000000000000000000000000000000000001\n    print(smallest)\n    const sub: Float32 = 0.000000000000000000000000000000000000000000009\n    print(sub)\n    const negative: Float32 = -0.0\n    print(negative)\n    print(-0.0 == 0.0)\n}",
        "1e-45\n8e-45\n-0.0\ntrue\n",
    );
}

#[test]
fn literal_that_rounds_to_infinity_is_a_located_diagnostic() {
    let overflow = format!(
        "fn main() {{\n    const big: Float32 = 1{}.0\n    print(big)\n}}",
        "0".repeat(39)
    );
    assert_rejected(&overflow, "out of range for Float32");
}

#[test]
fn binary32_arithmetic_rounds_every_operation() {
    assert_runs(
        "fn main() {\n    const sum: Float32 = 0.1\n    print(sum + 0.2)\n    print(Float32(16777216.0) + 1.0)\n    const third: Float32 = 1.0 / 3.0\n    print(third == 0.33333334)\n    print(0.5 * 3.0 - 1.5)\n}",
        "0.3\n16777216.0\ntrue\n0.0\n",
    );
}

#[test]
fn binary32_comparisons_negation_and_overflow_to_infinity() {
    let big = format!("1{}.0", "0".repeat(30));
    assert_runs(
        &format!(
            "fn main() {{\n    const a: Float32 = 0.1\n    print(a < 0.2)\n    print(a >= 0.2)\n    print(-a)\n    const huge: Float32 = {big}\n    print(huge * huge)\n}}"
        ),
        "true\nfalse\n-0.1\ninf\n",
    );
}

#[test]
fn binary32_widens_exactly_to_float64_and_converts_from_int() {
    assert_runs(
        "fn main() {\n    const a: Float32 = 0.1\n    print(Float64(a))\n    print(Float(a) * 2.0)\n    print(Float32(3))\n    print(Float64(Float32(7)) / 2.0)\n}",
        "0.10000000149011612\n0.20000000298023224\n3.0\n3.5\n",
    );
}

#[test]
fn int_conversion_from_binary32_uses_the_checked_path() {
    assert_runs(
        "fn read(value: Float32) throws ConversionError -> Int {\n    return try Int(value)\n}\nfn main() {\n    do {\n        print(try read(7.0))\n    } catch error {\n        print(error)\n    }\n}",
        "7\n",
    );
}

#[test]
fn binary32_values_pass_through_parameters_returns_and_interpolation() {
    assert_runs(
        "fn half(value: Float32) -> Float32 {\n    return value * 0.5\n}\nfn main() {\n    const a: Float32 = 0.1\n    print(half(3.0))\n    print(\"v=\\(a) w=\\(half(1.0))\")\n}",
        "1.5\nv=0.1 w=0.5\n",
    );
}

#[test]
fn binary32_composes_with_structs_arrays_optionals_and_generics() {
    assert_runs(
        "struct Point {\n    x: Float32,\n    y: Float32,\n}\nfn identity<T>(value: T) -> T {\n    return value\n}\nfn main() {\n    const p = Point(x: 1.5, y: 0.1)\n    print(p)\n    var values: Array<Float32> = [0.1, 0.2]\n    values.append(0.3)\n    print(values)\n    print(values.checkedAt(2))\n    print(identity(0.1))\n}",
        "Point(x: 1.5, y: 0.1)\n[0.1, 0.2, 0.3]\nsuccess(0.3)\n0.1\n",
    );
}

#[test]
fn binary32_value_survives_a_suspension() {
    assert_runs(
        "async fn pause() {}\nfn main() {\n    taskgroup {\n        task {\n            const live: Float32 = 0.1\n            await pause()\n            print(live)\n            print(live + 0.2)\n        }\n    }\n}",
        "0.1\n0.3\n",
    );
}

#[test]
fn implicit_conversion_between_typed_widths_is_rejected() {
    assert_rejected(
        "fn main() {\n    const a: Float32 = 0.5\n    const b: Float64 = a\n    print(b)\n}",
        "expected type Float64, found Float32",
    );
    assert_rejected(
        "fn main() {\n    const a: Float32 = 0.5\n    const b: Float64 = 0.25\n    print(a + b)\n}",
        "cannot be applied to Float32 and Float64",
    );
}

#[test]
fn narrowing_from_float64_is_reported_as_not_available() {
    assert_rejected(
        "fn main() {\n    const wide: Float64 = 0.5\n    print(Float32(wide))\n}",
        "narrowing from Float64 to Float32 is not available yet",
    );
}

#[test]
fn labelled_float_conversions_are_reported_as_not_available() {
    assert_rejected(
        "fn main() {\n    print(Float32(exactly: 0.5))\n}",
        "the `exactly:` form of `Float32(...)` is not available",
    );
}

#[test]
fn float32_is_not_accepted_at_the_c_and_rust_boundaries() {
    assert_rejected(
        "foreign \"C\" from \"m\" {\n    fn scale(value: Float32) -> Float64\n}\nfn main() {\n    print(scale(0.5))\n}",
        "parameters must use `Int` or `Float64`",
    );
}

#[test]
fn float32_is_a_reserved_builtin_name_for_declarations() {
    assert_rejected(
        "typealias Float32 = String\nfn main() {\n    const x: Float32 = 0.1\n    print(x)\n}",
        "type alias `Float32` conflicts with an existing type or alias",
    );
    assert_rejected(
        "struct Float32 {\n    x: Int,\n}\nfn main() {\n    print(1)\n}",
        "struct `Float32` is declared more than once or conflicts with another type",
    );
}
