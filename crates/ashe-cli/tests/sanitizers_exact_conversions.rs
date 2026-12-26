mod common;
use common::*;

/// `T(exactly: value)` over the boundary matrix, compiled and run under
/// AddressSanitizer and UndefinedBehaviorSanitizer in Debug and Release. The
/// helper also checks for leaked allocations. The expected output is the
/// independent oracle in `fixtures/exactly_matrix.stdout`.
#[test]
fn exactly_matrix_runs_clean_under_address_and_undefined_sanitizers() {
    let source = include_str!("fixtures/exactly_matrix.ashe");
    let expected = include_str!("fixtures/exactly_matrix.stdout");
    let ast = ashe_parser::parse(source).expect("exactly matrix parses");
    let analysis = ashe_semantics::analyze(source, &ast).expect("exactly matrix type-checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("exactly matrix lowers");
    let llvm_ir =
        ashe_codegen_llvm::emit_with_allocation_tracking(&program).expect("exactly matrix emits");
    assert_ffi_sanitized_execution(&llvm_ir, "", expected);
}

/// Structural check of the emitted IR: no float-to-integer truncation appears
/// before the NaN, infinity, and range tests that guard it. UndefinedBehavior-
/// Sanitizer does not instrument generated Ashe IR, so this order is the
/// evidence for that precondition.
#[test]
fn float_truncation_is_emitted_only_after_its_guards() {
    for (target, truncation) in [("Int", "fptosi"), ("UInt64", "fptoui"), ("UInt8", "fptoui")] {
        let source = format!(
            "fn convert(value: Float64) -> Result<{target}, ConversionError> {{ return {target}(exactly: value) }}\nfn main() {{ print(convert(1.5)) }}"
        );
        let ast = ashe_parser::parse(&source).expect("parse");
        let analysis = ashe_semantics::analyze(&source, &ast).expect("analyze");
        let program = ashe_ir::lower(&ast, &analysis).expect("lower");
        let llvm_ir = ashe_codegen_llvm::emit(&program).expect("emit");
        let guard_order = [
            llvm_ir.find("fcmp uno double").expect("NaN guard"),
            llvm_ir.find("fcmp olt double").expect("range guard"),
        ];
        let first_truncation = llvm_ir
            .find(&format!("{truncation} double"))
            .expect("truncation is emitted");
        assert!(
            guard_order[0] < guard_order[1] && guard_order[1] < first_truncation,
            "{target}: {truncation} must follow the NaN and range guards"
        );
    }
}
