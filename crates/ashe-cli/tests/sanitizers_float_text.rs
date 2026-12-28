//! Float64 and Float32 text layouts executed under AddressSanitizer and UBSan,
//! at debug and release optimization. The programs cover the approved policy
//! cases; the binary32 program also prints binary64 values so both Ryu units are
//! linked into one executable.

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

const PROGRAM32: &str = r#"fn main() {
    const direct: Float32 = 1.000000059604644775400625
    print(direct)
    const sum: Float32 = 0.1
    print(sum + 0.2)
    print(Float64(sum))
    const negative_zero: Float32 = -0.0
    print(negative_zero)
    const subnormal: Float32 = 0.000000000000000000000000000000000000000000001
    print(subnormal)
    print(1.5)
    print("s=\(sum)")
}"#;

const EXPECTED32: &str = "1.0000001\n0.3\n0.10000000149011612\n-0.0\n1e-45\n1.5\ns=0.1\n";

#[test]
fn binary32_text_layout_is_clean_under_address_and_undefined_sanitizers() {
    let llvm_ir = compile(PROGRAM32);
    assert!(llvm_ir.contains("call ptr @ashe_float32_text("));
    assert!(llvm_ir.contains("call ptr @ashe_float64_text("));
    assert_sanitized_execution(&llvm_ir, EXPECTED32);
}
