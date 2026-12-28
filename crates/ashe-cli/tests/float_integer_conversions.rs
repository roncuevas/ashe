//! CORE-2C: float-to-integer conversions for every integer target, from
//! `Float32` and `Float64` (docs/CORE_2_NUMERICS.md §4.4, §14.6, D5, D17).
//!
//! `try T(value)` traps through the legacy `conversion error` text. `T(exactly:
//! value)` returns `Result<T, ConversionError>` and never traps. Each row of
//! `fixtures/float_integer_matrix.tsv` is one value and one target. Its
//! expected columns come from the independent exact-rational oracle in
//! `fixtures/float_integer_oracle.py`, never from Ashe or LLVM output.
//!
//! Every row runs two variants: a constant, which the compiler may fold, and a
//! dynamic one that passes through an external C identity function LLVM cannot
//! see into. Both must equal the oracle in Debug and Release.

mod common;

use common::{
    NEXT_FILE_ID, OPAQUE_LIBRARY, Ordering, assert_sanitized_execution, build_opaque_library,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const MATRIX: &str = include_str!("fixtures/float_integer_matrix.tsv");
const WIDTHS: [&str; 2] = ["Float32", "Float64"];

/// One table row: a value and its expected output for each variant.
struct Row<'a> {
    width: &'a str,
    kind: &'a str,
    literal: &'a str,
    const_try: &'a str,
    const_exact: &'a str,
    dyn_try: &'a str,
    dyn_exact: &'a str,
}

fn rows() -> Vec<Row<'static>> {
    MATRIX
        .lines()
        .skip(1)
        .map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            assert_eq!(fields.len(), 7, "malformed matrix row: {line}");
            Row {
                width: fields[0],
                kind: fields[1],
                literal: fields[2],
                const_try: fields[3],
                const_exact: fields[4],
                dyn_try: fields[5],
                dyn_exact: fields[6],
            }
        })
        .collect()
}

/// Ashe source for a table literal. Non-finite entries are IEEE operations, not
/// literals, so they are written as the operation that produces them.
fn ashe_expression(literal: &str) -> &str {
    match literal {
        "NAN" => "0.0 / 0.0",
        "PINF" => "1.0 / 0.0",
        "NINF" => "-1.0 / 0.0",
        other => other,
    }
}

/// Rows of one width, in table order.
fn rows_of(width: &str) -> Vec<Row<'static>> {
    rows()
        .into_iter()
        .filter(|row| row.width == width)
        .collect()
}

/// One program per width: the conversion functions of every target, then a
/// `main` that prints every row. With `dynamic`, each row also has a variant
/// whose operand goes through the opaque library.
fn program(width: &str, dynamic: bool) -> String {
    let rows = rows_of(width);
    let mut source = String::new();
    if dynamic {
        source.push_str(&format!(
            "foreign \"C\" from \"{OPAQUE_LIBRARY}\" {{\n    fn opaque_identity(value: Float64) -> Float64\n}}\n"
        ));
    }
    let mut kinds: Vec<&str> = Vec::new();
    for row in &rows {
        if !kinds.contains(&row.kind) {
            kinds.push(row.kind);
        }
    }
    for kind in kinds {
        source.push_str(&format!(
            "fn trap_{kind}(_ value: {width}) throws ConversionError -> {kind} {{ return try {kind}(value) }}\n\
             fn exact_{kind}(_ value: {width}) -> Result<{kind}, ConversionError> {{ return {kind}(exactly: value) }}\n\
             fn label_{kind}(_ result: Result<{kind}, ConversionError>) -> String {{\n\
             \x20   switch result {{\n\
             \x20   case .success(value):\n\
             \x20       return \"ok \\(value)\"\n\
             \x20   case .failure(error):\n\
             \x20       switch error {{\n\
             \x20       case .outOfRange:\n\
             \x20           return \"out\"\n\
             \x20       case .fractional:\n\
             \x20           return \"frac\"\n\
             \x20       case .nonFinite:\n\
             \x20           return \"nonfinite\"\n\
             \x20       }}\n\
             \x20   }}\n\
             }}\n"
        ));
    }
    source.push_str("fn main() {\n");
    for (index, row) in rows.iter().enumerate() {
        let kind = row.kind;
        let expression = ashe_expression(row.literal);
        source.push_str(&format!("    const c{index}: {width} = {expression}\n"));
        source.push_str(&format!(
            "    do {{ print(try trap_{kind}(c{index})) }} catch error {{ print(error) }}\n"
        ));
        source.push_str(&format!(
            "    print(label_{kind}(exact_{kind}(c{index})))\n"
        ));
        if dynamic {
            if width == "Float64" {
                source.push_str(&format!(
                    "    const d{index}: Float64 = unsafe {{ opaque_identity({expression}) }}\n"
                ));
            } else {
                source.push_str(&format!(
                    "    const raw{index}: Float64 = unsafe {{ opaque_identity({expression}) }}\n\
                     \x20   const d{index}: Float32 = Float32(raw{index})\n"
                ));
            }
            source.push_str(&format!(
                "    do {{ print(try trap_{kind}(d{index})) }} catch error {{ print(error) }}\n"
            ));
            source.push_str(&format!(
                "    print(label_{kind}(exact_{kind}(d{index})))\n"
            ));
        }
    }
    source.push_str("}\n");
    source
}

/// Expected stdout for `program(width, dynamic)`: four lines per row when
/// dynamic, two otherwise, in the order `program` prints them.
fn expected(width: &str, dynamic: bool) -> String {
    rows_of(width)
        .iter()
        .flat_map(|row| {
            let mut lines = vec![row.const_try, row.const_exact];
            if dynamic {
                lines.extend([row.dyn_try, row.dyn_exact]);
            }
            lines.into_iter().map(|line| format!("{line}\n"))
        })
        .collect()
}

struct TempDirectory(PathBuf);

impl TempDirectory {
    fn new() -> Self {
        let id = NEXT_FILE_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "ashe-integer-conversions-{}-{id}",
            std::process::id()
        ));
        fs::create_dir(&path).expect("create temporary conversion directory");
        Self(path)
    }
}

impl Drop for TempDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run_ashe(directory: &Path, source: &Path, release: bool) -> Output {
    let mut process = Command::new(env!("CARGO_BIN_EXE_ashe"));
    process.arg("run").arg(source);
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
        .expect("run Ashe for the integer conversion matrix")
}

#[test]
fn float_integer_conversions_match_the_oracle_in_debug_and_release() {
    let directory = TempDirectory::new();
    build_opaque_library(&directory.0);
    for width in WIDTHS {
        let source = directory.0.join(format!("conversions_{width}.ashe"));
        fs::write(&source, program(width, true)).expect("write conversion matrix program");
        let expected = expected(width, true);
        for release in [false, true] {
            let output = run_ashe(&directory.0, &source, release);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                output.status.success(),
                "{width} release={release}: {stderr}"
            );
            assert!(
                output.stderr.is_empty(),
                "{width} release={release}: {stderr}"
            );
            assert_eq!(
                String::from_utf8_lossy(&output.stdout),
                expected,
                "{width} release={release}"
            );
        }
    }
}

/// The constant variant, built with allocation tracking and run under
/// AddressSanitizer and UndefinedBehaviorSanitizer.
#[test]
fn float_integer_conversions_run_clean_under_address_and_undefined_sanitizers() {
    for width in WIDTHS {
        let source = program(width, false);
        let ast = ashe_parser::parse(&source).expect("conversion matrix parses");
        let analysis = ashe_semantics::analyze(&source, &ast).expect("conversion matrix checks");
        let program = ashe_ir::lower(&ast, &analysis).expect("conversion matrix lowers");
        let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program)
            .expect("conversion matrix emits");
        assert_sanitized_execution(&llvm_ir, &expected(width, false));
    }
}

/// `T(value)` from a float can fail, so it must be written with `try` for every
/// integer target and both widths. Without `try`, analysis rejects it.
#[test]
fn float_to_integer_conversion_requires_try_for_every_target_and_width() {
    const TARGETS: [&str; 8] = [
        "Int8", "UInt8", "Int16", "UInt16", "Int32", "UInt32", "Int", "UInt64",
    ];
    for width in WIDTHS {
        for target in TARGETS {
            let source =
                format!("fn main() {{\n    const f: {width} = 3.5\n    print({target}(f))\n}}\n");
            let ast = ashe_parser::parse(&source).expect("conversion parses");
            let errors = ashe_semantics::analyze(&source, &ast)
                .expect_err("untried float conversion must be rejected");
            let text = format!("{errors:?}");
            assert!(
                text.contains("MissingTry") || text.contains("can fail"),
                "{width} {target}: {text}"
            );
        }
    }
}
