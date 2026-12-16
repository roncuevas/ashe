mod common;
use common::*;

#[test]
fn releases_optional_checked_array_results_when_a_later_tuple_value_throws() {
    let source = r#"fn makeText(value: Int) -> String { return "payload-\(value)" }
fn makeNestedTexts() -> Array<Array<String>> { return [[makeText(1)]] }
fn optionalCheckedAt(
    values: Array<Array<String>>,
    index: Int,
) -> Result<Array<String>, BoundsError>? {
    return values.checkedAt(index)
}
fn failText(value: Float64) throws ConversionError -> String {
    const ignored = try Int(value)
    return "unreachable"
}
fn main() {
    do {
        const ignoredSuccess = (optionalCheckedAt(makeNestedTexts(), 0), try failText(1.5))
    } catch error {
        const ignoredError = error
    }
    do {
        const ignoredFailure = (optionalCheckedAt(makeNestedTexts(), 1), try failText(1.5))
    } catch error {
        const ignoredError = error
    }
    do {
        switch makeNestedTexts().checkedAt(0) {
            case .success(value) {
                const ignored = try failText(1.5)
            }
            case .failure(error) {
                const ignored = try failText(1.5)
            }
        }
    } catch error {
        const ignoredError = error
    }
    do {
        switch makeNestedTexts().checkedAt(1) {
            case .success(value) {
                const ignored = try failText(1.5)
            }
            case .failure(error) {
                const ignored = try failText(1.5)
            }
        }
    } catch error {
        const ignoredError = error
    }
}"#;
    let ast = ashe_parser::parse(source).expect("parse optional checked-result sanitizer program");
    let analysis = ashe_semantics::analyze(source, &ast)
        .expect("check optional checked-result sanitizer program");
    let program = ashe_ir::lower(&ast, &analysis).expect("lower sanitizer program");
    let llvm_ir =
        ashe_codegen_llvm::emit_with_allocation_tracking(&program).expect("emit sanitizer program");

    assert_sanitized_execution(&llvm_ir, "");
}
