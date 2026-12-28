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

#[test]
fn explicit_float64_to_float32_matches_an_exact_binary32_oracle() {
    // Each row: Float64 literal (its exact binary64 value), expected Float32 text
    // from an exact oracle that never routes through binary64. Covers exact
    // values, non-representable values, ties to even, the rounding boundary,
    // overflow to infinity, subnormals, and underflow to signed zero.
    let cases: &[(&str, &str, &str)] = &[
        ("half", "0.5", "0.5"),
        (
            "tenth",
            "0.1000000000000000055511151231257827021181583404541015625",
            "0.1",
        ),
        (
            "pi",
            "3.141592653589793115997963468544185161590576171875",
            "3.1415927",
        ),
        ("two24", "16777216.0", "16777216.0"),
        ("tie_even", "1.000000059604644775390625", "1.0"),
        (
            "above_tie",
            "1.0000000596046449974352299250313080847263336181640625",
            "1.0000001",
        ),
        ("odd_tie_17", "16777217.0", "16777216.0"),
        ("odd_tie_19", "16777219.0", "16777220.0"),
        (
            "max",
            "340282346638528859811704183484516925440.0",
            "3.4028235e+38",
        ),
        (
            "overflow_pos",
            "1000000000000000000000000000000000000000.0",
            "inf",
        ),
        (
            "overflow_neg",
            "-1000000000000000000000000000000000000000.0",
            "-inf",
        ),
        (
            "smallest",
            "0.00000000000000000000000000000000000000000000140129846432481707092372958328991613128026194187651577175706828388979108268586060148663818836212158203125",
            "1e-45",
        ),
        (
            "half_smallest",
            "0.000000000000000000000000000000000000000000000700649232162408535461864791644958065640130970938257885878534141944895541342930300743319094181060791015625",
            "0.0",
        ),
        (
            "above_half",
            "0.0000000000000000000000000000000000000000000007006492321624086910372467381735007442417323154413639006348383599740738688708456704857899450656468206142455781428404239241647388780620531179010868072509765625",
            "1e-45",
        ),
        (
            "underflow",
            "0.000000000000000000000000000000000000000000000000010000000000000000076162237057823428575993091641927138989513847283709538948144790065143893595321174669124552225337349106179808916165796528474629667471162974834442138671875",
            "0.0",
        ),
        (
            "neg_underflow",
            "-0.000000000000000000000000000000000000000000000000010000000000000000076162237057823428575993091641927138989513847283709538948144790065143893595321174669124552225337349106179808916165796528474629667471162974834442138671875",
            "-0.0",
        ),
    ];
    for (_name, literal, expected) in cases {
        let source =
            format!("fn main() {{\n    const x: Float64 = {literal}\n    print(Float32(x))\n}}");
        assert_runs(&source, &format!("{expected}\n"));
    }
}

#[test]
fn explicit_float64_conversion_keeps_nan_infinity_and_signed_zero() {
    assert_runs(
        "fn main() {\n    const zero: Float64 = 0.0\n    print(Float32(0.0 / zero))\n    print(Float32(1.0 / zero))\n    print(Float32(-1.0 / zero))\n    print(Float32(-0.0))\n    print(Float32(zero))\n}",
        "nan\ninf\n-inf\n-0.0\n0.0\n",
    );
}

#[test]
fn widening_float32_to_float64_is_exact_for_finite_values() {
    assert_runs(
        "fn main() {\n    const a: Float32 = 0.1\n    print(Float64(a))\n    const b: Float32 = 16777217.0\n    print(Float64(b))\n    const c: Float32 = 0.000000000000000000000000000000000000000000001400000000000000071092506322110639229558746633362094787994165184876665218144790470755953483168542669764206193340505025857201104599880636669695377349853515625\n    print(Float64(c))\n    print(Float32(Float64(a)) == a)\n}",
        "0.10000000149011612\n16777216.0\n1.401298464324817e-45\ntrue\n",
    );
}

#[test]
fn implicit_float64_to_float32_is_rejected_everywhere_it_could_appear() {
    assert_rejected(
        "fn main() {\n    const wide: Float64 = 0.5\n    const narrow: Float32 = wide\n    print(narrow)\n}",
        "expected type Float32, found Float64",
    );
    assert_rejected(
        "fn take(value: Float32) -> Float32 {\n    return value\n}\nfn main() {\n    const wide: Float64 = 0.5\n    print(take(wide))\n}",
        "expected type Float32, found Float64",
    );
    assert_rejected(
        "fn wide() -> Float64 {\n    return 0.5\n}\nfn main() {\n    const narrow: Float32 = wide()\n    print(narrow)\n}",
        "expected type Float32, found Float64",
    );
}

#[test]
fn float32_is_rejected_at_c_export_boundaries_including_composites() {
    assert_rejected(
        "@export(abi: \"C\", name: \"ashe_scale\")\nfn scale(value: Float32) -> Int {\n    return 1\n}\nfn main() {\n    print(1)\n}",
        "invalid C export: parameters must use `Int`, `Float64`, or the approved String bridge",
    );
    assert_rejected(
        "struct Pair {\n    a: Float32,\n    b: Int,\n}\n@export(abi: \"C\", name: \"ashe_make\")\nfn make(value: Int) -> Pair {\n    return Pair(a: 0.5, b: value)\n}\nfn main() {\n    print(1)\n}",
        "invalid C export: result must use `Int`, `Float64`, `String`, or `Void`",
    );
    assert_rejected(
        "struct Pair {\n    a: Float32,\n    b: Int,\n}\n@export(abi: \"C\", name: \"ashe_take\")\nfn take(value: Pair) -> Int {\n    return value.b\n}\nfn main() {\n    print(1)\n}",
        "invalid C export: parameters must use `Int`, `Float64`, or the approved String bridge",
    );
}

#[test]
fn float32_is_rejected_by_c_module_emission() {
    let source = SourceFile::new(
        "struct Pair {\n    a: Float32,\n    b: Int,\n}\n@export(abi: \"C\", name: \"ashe_make\")\nfn make(value: Int) -> Pair {\n    return Pair(a: 0.5, b: value)\n}\nfn main() {\n    print(1)\n}",
    );
    let directory = std::env::temp_dir().join(format!("ashe_f32_c_module_{}", std::process::id()));
    std::fs::create_dir_all(&directory).expect("create C module directory");
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("build")
        .arg(source.path())
        .arg("--library")
        .arg("--emit-c-module")
        .arg(&directory)
        .output()
        .expect("run C module emission");
    let _ = std::fs::remove_dir_all(&directory);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("invalid C export"), "{stderr}");
}
