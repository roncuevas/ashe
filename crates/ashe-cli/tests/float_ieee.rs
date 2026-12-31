//! CORE-2B-3: IEEE 754 behaviour of `Float32` and `Float64` in Debug and
//! Release (docs/CORE_2_NUMERICS.md §5.5, D18, D19).
//!
//! Every case prints one expression twice: once over `const` operands that
//! the compiler may fold, and once over operands that pass through an external
//! C function (`opaque_identity`) which LLVM cannot see into. Both prints must
//! equal the expected text. The expected text comes from an independent oracle
//! (binary64 hardware arithmetic; binary32 exact rational rounding, ties to
//! even) and is never derived from Ashe or LLVM output.

mod common;

use common::{
    NEXT_FILE_ID, OPAQUE_LIBRARY, Ordering, assert_sanitized_execution, build_opaque_library,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

#[derive(Clone, Copy, Debug)]
enum Width {
    Float64,
    Float32,
}

impl Width {
    const fn type_name(self) -> &'static str {
        match self {
            Width::Float64 => "Float64",
            Width::Float32 => "Float32",
        }
    }
}

/// One expression over operands `a` and `b`. Inputs are decimal literals as
/// written in Ashe; the `*32` inputs are chosen per width where the other width
/// would overflow or underflow.
#[derive(Clone, Copy, Debug)]
struct Case {
    expr: &'static str,
    a64: &'static str,
    b64: &'static str,
    a32: &'static str,
    b32: &'static str,
    expected64: &'static str,
    expected32: &'static str,
}

impl Case {
    #[allow(clippy::too_many_arguments)]
    const fn new(
        expr: &'static str,
        a64: &'static str,
        b64: &'static str,
        a32: &'static str,
        b32: &'static str,
        expected64: &'static str,
        expected32: &'static str,
    ) -> Self {
        Self {
            expr,
            a64,
            b64,
            a32,
            b32,
            expected64,
            expected32,
        }
    }

    fn inputs(self, width: Width) -> (&'static str, &'static str) {
        match width {
            Width::Float64 => (self.a64, self.b64),
            Width::Float32 => (self.a32, self.b32),
        }
    }

    fn expected(self, width: Width) -> &'static str {
        match width {
            Width::Float64 => self.expected64,
            Width::Float32 => self.expected32,
        }
    }
}

const CASES: &[Case] = &[
    Case::new("a / b", "1.0", "0.0", "1.0", "0.0", "inf", "inf"),
    Case::new("a / b", "-1.0", "0.0", "-1.0", "0.0", "-inf", "-inf"),
    Case::new("a / b", "1.0", "-0.0", "1.0", "-0.0", "-inf", "-inf"),
    Case::new("a / b", "-1.0", "-0.0", "-1.0", "-0.0", "inf", "inf"),
    Case::new("a / b", "0.0", "0.0", "0.0", "0.0", "nan", "nan"),
    Case::new("a / b", "-0.0", "0.0", "-0.0", "0.0", "nan", "nan"),
    Case::new("a / b", "5.0", "0.0", "5.0", "0.0", "inf", "inf"),
    Case::new(
        "(a / b) - (a / b)",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "nan",
        "nan",
    ),
    Case::new("(a / b) * 0.0", "1.0", "0.0", "1.0", "0.0", "nan", "nan"),
    Case::new("(a / b) + a", "1.0", "0.0", "1.0", "0.0", "inf", "inf"),
    Case::new("-(a / b)", "1.0", "0.0", "1.0", "0.0", "-inf", "-inf"),
    Case::new("a / (a / b)", "1.0", "0.0", "1.0", "0.0", "0.0", "0.0"),
    Case::new(
        "(a / b) / (a / b)",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "nan",
        "nan",
    ),
    Case::new(
        "((a / b) * 0.0) == ((a / b) * 0.0)",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "false",
        "false",
    ),
    Case::new("a + b", "-0.0", "-0.0", "-0.0", "-0.0", "-0.0", "-0.0"),
    Case::new("a + b", "-0.0", "0.0", "-0.0", "0.0", "0.0", "0.0"),
    Case::new("a * b", "-1.0", "0.0", "-1.0", "0.0", "-0.0", "-0.0"),
    Case::new("a - b", "0.0", "0.0", "0.0", "0.0", "0.0", "0.0"),
    Case::new("a - a", "-0.0", "0.0", "-0.0", "0.0", "0.0", "0.0"),
    Case::new("-a", "0.0", "0.0", "0.0", "0.0", "-0.0", "-0.0"),
    Case::new(
        "((a / b) - (a / b)) == ((a / b) - (a / b))",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "false",
        "false",
    ),
    Case::new(
        "((a / b) - (a / b)) != ((a / b) - (a / b))",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "true",
        "true",
    ),
    Case::new(
        "((a / b) - (a / b)) < ((a / b) - (a / b))",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "false",
        "false",
    ),
    Case::new(
        "((a / b) - (a / b)) <= ((a / b) - (a / b))",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "false",
        "false",
    ),
    Case::new(
        "((a / b) - (a / b)) > ((a / b) - (a / b))",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "false",
        "false",
    ),
    Case::new(
        "((a / b) - (a / b)) >= ((a / b) - (a / b))",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "false",
        "false",
    ),
    Case::new(
        "((a / b) - (a / b)) == a",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "false",
        "false",
    ),
    Case::new(
        "((a / b) - (a / b)) != a",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "true",
        "true",
    ),
    Case::new(
        "((a / b) - (a / b)) < a",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "false",
        "false",
    ),
    Case::new(
        "((a / b) - (a / b)) <= a",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "false",
        "false",
    ),
    Case::new(
        "((a / b) - (a / b)) > a",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "false",
        "false",
    ),
    Case::new(
        "((a / b) - (a / b)) >= a",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "false",
        "false",
    ),
    Case::new(
        "a == ((a / b) - (a / b))",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "false",
        "false",
    ),
    Case::new(
        "a != ((a / b) - (a / b))",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "true",
        "true",
    ),
    Case::new(
        "a < ((a / b) - (a / b))",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "false",
        "false",
    ),
    Case::new(
        "a <= ((a / b) - (a / b))",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "false",
        "false",
    ),
    Case::new(
        "a > ((a / b) - (a / b))",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "false",
        "false",
    ),
    Case::new(
        "a >= ((a / b) - (a / b))",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "false",
        "false",
    ),
    Case::new(
        "(a / b) == (a / b)",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "true",
        "true",
    ),
    Case::new(
        "(a / b) != (a / b)",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "false",
        "false",
    ),
    Case::new(
        "(a / b) < (a / b)",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "false",
        "false",
    ),
    Case::new(
        "(a / b) <= (a / b)",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "true",
        "true",
    ),
    Case::new(
        "(a / b) > (a / b)",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "false",
        "false",
    ),
    Case::new(
        "(a / b) >= (a / b)",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "true",
        "true",
    ),
    Case::new(
        "(a / b) == (-(a / b))",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "false",
        "false",
    ),
    Case::new(
        "(a / b) != (-(a / b))",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "true",
        "true",
    ),
    Case::new(
        "(a / b) < (-(a / b))",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "false",
        "false",
    ),
    Case::new(
        "(a / b) <= (-(a / b))",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "false",
        "false",
    ),
    Case::new(
        "(a / b) > (-(a / b))",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "true",
        "true",
    ),
    Case::new(
        "(a / b) >= (-(a / b))",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "true",
        "true",
    ),
    Case::new(
        "(-(a / b)) == (a / b)",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "false",
        "false",
    ),
    Case::new(
        "(-(a / b)) != (a / b)",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "true",
        "true",
    ),
    Case::new(
        "(-(a / b)) < (a / b)",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "true",
        "true",
    ),
    Case::new(
        "(-(a / b)) <= (a / b)",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "true",
        "true",
    ),
    Case::new(
        "(-(a / b)) > (a / b)",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "false",
        "false",
    ),
    Case::new(
        "(-(a / b)) >= (a / b)",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "false",
        "false",
    ),
    Case::new("b == (-b)", "1.0", "0.0", "1.0", "0.0", "true", "true"),
    Case::new("b != (-b)", "1.0", "0.0", "1.0", "0.0", "false", "false"),
    Case::new("b < (-b)", "1.0", "0.0", "1.0", "0.0", "false", "false"),
    Case::new("b <= (-b)", "1.0", "0.0", "1.0", "0.0", "true", "true"),
    Case::new("b > (-b)", "1.0", "0.0", "1.0", "0.0", "false", "false"),
    Case::new("b >= (-b)", "1.0", "0.0", "1.0", "0.0", "true", "true"),
    Case::new("a == (a / b)", "1.0", "0.0", "1.0", "0.0", "false", "false"),
    Case::new("a != (a / b)", "1.0", "0.0", "1.0", "0.0", "true", "true"),
    Case::new("a < (a / b)", "1.0", "0.0", "1.0", "0.0", "true", "true"),
    Case::new("a <= (a / b)", "1.0", "0.0", "1.0", "0.0", "true", "true"),
    Case::new("a > (a / b)", "1.0", "0.0", "1.0", "0.0", "false", "false"),
    Case::new("a >= (a / b)", "1.0", "0.0", "1.0", "0.0", "false", "false"),
    Case::new(
        "((a / b) - (a / b)) == b",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "false",
        "false",
    ),
    Case::new(
        "((a / b) - (a / b)) != b",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "true",
        "true",
    ),
    Case::new(
        "((a / b) - (a / b)) < b",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "false",
        "false",
    ),
    Case::new(
        "((a / b) - (a / b)) <= b",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "false",
        "false",
    ),
    Case::new(
        "((a / b) - (a / b)) > b",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "false",
        "false",
    ),
    Case::new(
        "((a / b) - (a / b)) >= b",
        "1.0",
        "0.0",
        "1.0",
        "0.0",
        "false",
        "false",
    ),
    Case::new(
        "a * b",
        "100000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000.0",
        "100000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000.0",
        "1000000000000000000000000000000000000.0",
        "1000000000000000000000000000000000000.0",
        "inf",
        "inf",
    ),
    Case::new(
        "-a * b",
        "100000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000.0",
        "100000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000.0",
        "1000000000000000000000000000000000000.0",
        "1000000000000000000000000000000000000.0",
        "-inf",
        "-inf",
    ),
    Case::new(
        "a + a",
        "179769313486231570000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000.0",
        "179769313486231570000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000.0",
        "340282346638528859811704183484516925440.0",
        "340282346638528859811704183484516925440.0",
        "inf",
        "inf",
    ),
    Case::new(
        "a * 1.0",
        "179769313486231570000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000.0",
        "1.0",
        "340282346638528859811704183484516925440.0",
        "1.0",
        "1.7976931348623157e+308",
        "3.4028235e+38",
    ),
    Case::new(
        "a + a",
        "340282346638528859811704183484516925440.0",
        "340282346638528859811704183484516925440.0",
        "340282346638528859811704183484516925440.0",
        "340282346638528859811704183484516925440.0",
        "6.805646932770577e+38",
        "inf",
    ),
    Case::new(
        "a * b",
        "0.00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000001",
        "0.00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000001",
        "0.0000000000000000000000000000000000000000000014",
        "0.0000000000000000000000000000000000000000000014",
        "0.0",
        "0.0",
    ),
    Case::new(
        "a * 0.5",
        "0.000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000005",
        "0.0",
        "0.0000000000000000000000000000000000000000000014",
        "0.0",
        "0.0",
        "0.0",
    ),
    Case::new(
        "a * 1.5",
        "0.000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000005",
        "0.0",
        "0.0000000000000000000000000000000000000000000014",
        "0.0",
        "1e-323",
        "3e-45",
    ),
    Case::new(
        "-a * 0.5",
        "0.000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000005",
        "0.0",
        "0.0000000000000000000000000000000000000000000014",
        "0.0",
        "-0.0",
        "-0.0",
    ),
    Case::new(
        "a / 2.0",
        "0.000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000022250738585072014",
        "0.0",
        "0.000000000000000000000000000000000000011754944",
        "0.0",
        "1.1125369292536007e-308",
        "5.877472e-39",
    ),
    Case::new(
        "a + b",
        "9007199254740992.0",
        "1.0",
        "16777216.0",
        "1.0",
        "9007199254740992.0",
        "16777216.0",
    ),
    Case::new(
        "a + b",
        "9007199254740992.0",
        "3.0",
        "16777216.0",
        "3.0",
        "9007199254740996.0",
        "16777220.0",
    ),
    Case::new(
        "a / b",
        "1.0",
        "3.0",
        "1.0",
        "3.0",
        "0.3333333333333333",
        "0.33333334",
    ),
    Case::new(
        "a * b",
        "0.1",
        "0.1",
        "0.1",
        "0.1",
        "0.010000000000000002",
        "0.010000001",
    ),
    Case::new(
        "a + b",
        "0.1",
        "0.2",
        "0.1",
        "0.2",
        "0.30000000000000004",
        "0.3",
    ),
];

struct TempDirectory(PathBuf);

impl TempDirectory {
    fn new() -> Self {
        let id = NEXT_FILE_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("ashe-ieee-{}-{id}", std::process::id()));
        fs::create_dir(&path).expect("create temporary IEEE directory");
        Self(path)
    }
}

impl Drop for TempDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Ashe program for one width: a constant function per case and, when
/// `dynamic` is set, a dynamic function per case; then a `main` that calls
/// them in order. The dynamic variant needs the opaque library.
fn matrix_source(width: Width, cases: &[Case], dynamic: bool) -> String {
    let type_name = width.type_name();
    let mut source = String::new();
    if dynamic {
        source.push_str(&format!(
            "foreign \"C\" from \"{OPAQUE_LIBRARY}\" {{\n    fn opaque_identity(value: Float64) -> Float64\n}}\n"
        ));
    }
    let variants: &[(&str, bool)] = if dynamic {
        &[("constant", false), ("dynamic", true)]
    } else {
        &[("constant", false)]
    };
    for (index, case) in cases.iter().enumerate() {
        let (a, b) = case.inputs(width);
        for &(variant, is_dynamic) in variants {
            source.push_str(&format!("fn case_{index}_{variant}() {{\n"));
            for (name, literal) in [("a", a), ("b", b)] {
                match (is_dynamic, width) {
                    (false, _) => source.push_str(&format!(
                        "    const {name}: {type_name} = {literal}\n"
                    )),
                    (true, Width::Float64) => source.push_str(&format!(
                        "    const {name}: Float64 = unsafe {{ opaque_identity({literal}) }}\n"
                    )),
                    (true, Width::Float32) => source.push_str(&format!(
                        "    const {name}64: Float64 = unsafe {{ opaque_identity({literal}) }}\n    const {name}: Float32 = Float32({name}64)\n"
                    )),
                }
            }
            source.push_str(&format!("    print({})\n}}\n", case.expr));
        }
    }
    source.push_str("fn main() {\n");
    for index in 0..cases.len() {
        for &(variant, _) in variants {
            source.push_str(&format!("    case_{index}_{variant}()\n"));
        }
    }
    source.push_str("}\n");
    source
}

/// Expected stdout: one line per printed variant, in call order.
fn expected_output(width: Width, cases: &[Case], dynamic: bool) -> String {
    let text_per_case = if dynamic { 2 } else { 1 };
    cases
        .iter()
        .flat_map(|case| std::iter::repeat_n(format!("{}\n", case.expected(width)), text_per_case))
        .collect()
}

fn run_ashe(directory: &Path, command: &str, source: &Path, release: bool) -> Output {
    let mut process = Command::new(env!("CARGO_BIN_EXE_ashe"));
    process.arg(command).arg(source);
    if release {
        process.arg("--release");
    }
    process
        .current_dir(directory)
        .env("LIBRARY_PATH", directory)
        .env(
            if cfg!(target_os = "macos") {
                "DYLD_LIBRARY_PATH"
            } else {
                "LD_LIBRARY_PATH"
            },
            directory,
        )
        .output()
        .expect("run Ashe for the IEEE matrix")
}

#[test]
fn ieee_matrix_matches_the_oracle_in_debug_and_release() {
    let directory = TempDirectory::new();
    build_opaque_library(&directory.0);
    for width in [Width::Float64, Width::Float32] {
        let source = directory
            .0
            .join(format!("matrix_{}.ashe", width.type_name()));
        fs::write(&source, matrix_source(width, CASES, true)).expect("write IEEE matrix program");
        let expected = expected_output(width, CASES, true);
        for release in [false, true] {
            let output = run_ashe(&directory.0, "run", &source, release);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                output.status.success(),
                "{} release={release}: {stderr}",
                width.type_name()
            );
            assert!(output.stderr.is_empty(), "{stderr}");
            assert_eq!(
                String::from_utf8_lossy(&output.stdout),
                expected,
                "{} release={release}",
                width.type_name()
            );
        }
    }
}

/// Emits the Float64 matrix as LLVM IR. The emitter is the compiler's own; no
/// public API is involved.
fn emit_matrix_ir(source: &str) -> String {
    let ast = ashe_parser::parse(source).expect("IEEE matrix parses");
    let analysis = ashe_semantics::analyze(source, &ast).expect("IEEE matrix checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("IEEE matrix lowers");
    ashe_codegen_llvm::emit_with_allocation_tracking(&program).expect("IEEE matrix emits")
}

fn opaque_calls(ir: &str) -> usize {
    ir.lines()
        .filter(|line| line.contains("call") && line.contains("@opaque_identity("))
        .count()
}

#[test]
fn ieee_constant_matrix_is_clean_under_address_and_undefined_sanitizers() {
    for width in [Width::Float64, Width::Float32] {
        let source = matrix_source(width, CASES, false);
        let llvm_ir = emit_matrix_ir(&source);
        assert_sanitized_execution(&llvm_ir, &expected_output(width, CASES, false));
    }
}

#[test]
fn emitted_ir_has_no_fast_math_flags_and_the_optimizer_keeps_dynamic_inputs() {
    const FAST_MATH_FLAGS: [&str; 8] = [
        "fast", "nnan", "ninf", "nsz", "arcp", "contract", "afn", "reassoc",
    ];
    const FLOAT_OPCODES: [&str; 9] = [
        "fadd", "fsub", "fmul", "fdiv", "frem", "fneg", "fcmp", "fptrunc", "fpext",
    ];
    let source = matrix_source(Width::Float32, CASES, true);
    let ir = emit_matrix_ir(&source);

    let float_lines: Vec<&str> = ir
        .lines()
        .filter(|line| {
            line.split_whitespace()
                .any(|token| FLOAT_OPCODES.contains(&token))
        })
        .collect();
    assert!(
        !float_lines.is_empty(),
        "matrix IR contains no float operations"
    );
    for line in &float_lines {
        for token in line.split_whitespace() {
            assert!(
                !FAST_MATH_FLAGS.contains(&token),
                "fast-math flag `{token}` in `{line}`"
            );
        }
    }

    // The dynamic variant of every case makes two calls into the opaque
    // library. The optimizer may not remove or fold them. Inlining copies the
    // calls into `main` while the callees remain, so the optimized count may
    // be larger; it must never be smaller.
    let directory = TempDirectory::new();
    let before = opaque_calls(&ir);
    assert_eq!(before, 2 * CASES.len(), "two dynamic inputs per case");
    let unoptimized = directory.0.join("matrix.ll");
    let optimized = directory.0.join("matrix-O2.ll");
    fs::write(&unoptimized, &ir).expect("write matrix IR");
    let compile = Command::new("clang")
        .args(["-O2", "-S", "-emit-llvm", "-Wno-override-module"])
        .arg(&unoptimized)
        .arg("-o")
        .arg(&optimized)
        .output()
        .expect("run Clang -O2 on the matrix IR");
    assert!(
        compile.status.success(),
        "optimizer failed:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let optimized_ir = fs::read_to_string(&optimized).expect("read optimized matrix IR");
    assert!(
        opaque_calls(&optimized_ir) >= before,
        "optimizer removed dynamic calls: {} before, {} after",
        before,
        opaque_calls(&optimized_ir)
    );
}

#[test]
fn float64_literal_overflow_is_a_located_error_in_check_build_and_run() {
    let directory = TempDirectory::new();
    let source = directory.0.join("overflow.ashe");
    fs::write(
        &source,
        format!(
            "fn main() {{\n    const big: Float64 = 1{}.0\n    print(big)\n}}\n",
            "0".repeat(309)
        ),
    )
    .expect("write overflow program");
    for command in ["check", "build", "run"] {
        let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
            .arg(command)
            .arg(&source)
            .args(["--diagnostics", "json"])
            .current_dir(&directory.0)
            .output()
            .expect("run Ashe on the overflowing literal");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{command}: {stderr}");
        assert!(
            stderr.contains("semantic.float_literal_out_of_range"),
            "{command}: {stderr}"
        );
        assert!(
            stderr.contains("out of range for Float64"),
            "{command}: {stderr}"
        );
        assert!(!stderr.contains("code generation"), "{command}: {stderr}");
        assert!(output.stdout.is_empty(), "{command}");
    }
}

#[test]
fn checked_int_conversion_rejects_nan_and_infinity_and_accepts_signed_zero() {
    let directory = TempDirectory::new();
    build_opaque_library(&directory.0);
    let source = directory.0.join("checked_int.ashe");
    fs::write(
        &source,
        format!(
            "foreign \"C\" from \"{OPAQUE_LIBRARY}\" {{\n    fn opaque_identity(value: Float64) -> Float64\n}}\n\
fn toInteger(value: Float64) throws ConversionError -> Int {{\n    return try Int(value)\n}}\n\
fn toIntegerFromFloat32(value: Float32) throws ConversionError -> Int {{\n    return try Int(value)\n}}\n\
fn main() {{\n\
    const nan: Float64 = unsafe {{ opaque_identity(0.0 / 0.0) }}\n\
    const inf: Float64 = unsafe {{ opaque_identity(1.0 / 0.0) }}\n\
    const negInf: Float64 = unsafe {{ opaque_identity(-1.0 / 0.0) }}\n\
    const negZero: Float64 = unsafe {{ opaque_identity(-0.0) }}\n\
    do {{ print(try toInteger(nan)) }} catch error {{ print(error) }}\n\
    do {{ print(try toInteger(inf)) }} catch error {{ print(error) }}\n\
    do {{ print(try toInteger(negInf)) }} catch error {{ print(error) }}\n\
    do {{ print(try toInteger(negZero)) }} catch error {{ print(error) }}\n\
    const nan32: Float32 = Float32(nan)\n\
    const inf32: Float32 = Float32(inf)\n\
    do {{ print(try toIntegerFromFloat32(nan32)) }} catch error {{ print(error) }}\n\
    do {{ print(try toIntegerFromFloat32(inf32)) }} catch error {{ print(error) }}\n\
}}\n"
        ),
    )
    .expect("write checked Int program");
    for release in [false, true] {
        let output = run_ashe(&directory.0, "run", &source, release);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "release={release}: {stderr}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "conversion error\nconversion error\nconversion error\n0\nconversion error\nconversion error\n",
            "release={release}"
        );
    }
}

// CORE-3c-3.1: a literal contextualized through a generic function call keeps CORE-2's direct
// Float32 rounding. The value is parsed to Float32 directly, not through Float64 (the same
// expected output as the non-generic literal in sanitizers_float_text.rs).
#[test]
fn generic_call_float32_literal_rounds_directly_in_debug_and_release() {
    let directory = TempDirectory::new();
    let source = directory.0.join("generic_float32_literal.ashe");
    fs::write(
        &source,
        "fn identity<T>(value: T) -> T {\n    return value\n}\nfn main() {\n    const direct: Float32 = identity(1.000000059604644775400625)\n    print(direct)\n    const sum: Float32 = identity(0.1)\n    print(sum)\n}\n",
    )
    .expect("write generic Float32 program");
    for release in [false, true] {
        let output = run_ashe(&directory.0, "run", &source, release);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "release={release}: {stderr}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "1.0000001\n0.1\n",
            "release={release}"
        );
    }
}
