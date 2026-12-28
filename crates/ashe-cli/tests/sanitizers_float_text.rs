//! Float64 text layout executed under AddressSanitizer and UBSan, at debug and
//! release optimization. The program covers the approved policy cases.

mod common;
use common::*;

const PROGRAM: &str = r#"fn main() {
    print(-0.0)
    print(42.0)
    print(0.1 + 0.2)
    print(1000000000000000.0)
    print(10000000000000000.0)
    print(0.00001)
    print(0.000000125)
    print(1.0 / 0.0)
    print(0.0 / 0.0)
    var text = "a=\(-2.5) b=\(1.0 / 3.0)"
    print(text)
}"#;

const EXPECTED: &str = "-0.0\n42.0\n0.30000000000000004\n1000000000000000.0\n1e+16\n1e-05\n1.25e-07\ninf\nnan\na=-2.5 b=0.3333333333333333\n";

fn compile(source: &str) -> String {
    let ast = ashe_parser::parse(source).expect("float text program parses");
    let analysis = ashe_semantics::analyze(source, &ast).expect("float text program checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("float text program lowers");
    ashe_codegen_llvm::emit_with_allocation_tracking(&program).expect("float text program emits")
}

#[test]
fn float_text_layout_is_clean_under_address_and_undefined_sanitizers() {
    let llvm_ir = compile(PROGRAM);
    assert!(llvm_ir.contains("call ptr @ashe_float64_text("));
    assert_sanitized_execution(&llvm_ir, EXPECTED);
}
