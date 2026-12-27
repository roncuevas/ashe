mod common;
use common::*;

const PROGRAM: &str = r#"fn main() {
    var a: UInt8 = 200
    var s: Int8 = -128
    var big: Int = 63
    var n: Int = 3
    print(a << n)
    print(a >> n)
    print(s >> 7)
    print(s << n)
    print(~a)
    print(a & 15 | 16 ^ a)
    print(-1 >> big)
    print(1 << big)
    print(~s)
}"#;

// Computed by hand from the reference rules: `<<` drops bits shifted out,
// `>>` is logical for unsigned and arithmetic for signed values.
const EXPECTED: &str = "64\n25\n-1\n0\n55\n216\n-1\n-9223372036854775808\n127\n";

fn compile(source: &str) -> String {
    let ast = ashe_parser::parse(source).expect("bitwise shift program parses");
    let analysis = ashe_semantics::analyze(source, &ast).expect("bitwise shift program checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("bitwise shift program lowers");
    ashe_codegen_llvm::emit_with_allocation_tracking(&program).expect("bitwise shift program emits")
}

/// Shifts run under AddressSanitizer and UndefinedBehaviorSanitizer, with the
/// allocation-leak check, in Debug and Release.
#[test]
fn shifts_and_bitwise_operators_run_clean_under_sanitizers() {
    let llvm_ir = compile(PROGRAM);
    assert_sanitized_execution(&llvm_ir, EXPECTED);
}

/// Every shift the program writes is preceded by its count guard, and no shift
/// carries `nsw` or `nuw`. Either flag would make an out-of-range count or a
/// dropped bit poison, which this design rules out. The runtime's own UTF-8
/// encoder also uses `lshr`, so the guard count is taken from `ashe_main` only.
#[test]
fn emitted_shifts_are_guarded_and_carry_no_wrap_flags() {
    let llvm_ir = compile(PROGRAM);
    let is_shift = |line: &str| {
        line.contains(" = shl ") || line.contains(" = lshr ") || line.contains(" = ashr ")
    };
    for line in llvm_ir.lines().filter(|line| is_shift(line)) {
        assert!(
            !line.contains("nsw") && !line.contains("nuw"),
            "shift carries a wrap flag: {line}"
        );
    }
    let main_start = llvm_ir
        .find("define void @ashe_main()")
        .expect("program emits ashe_main");
    let main_body = &llvm_ir[main_start..];
    let main_body = &main_body[..main_body.find("\n}\n").expect("ashe_main ends")];
    // Every shift and its truncated count sit in a `shift.count.ok` block. That
    // block is reached only from the guard's `br`, so no shift can run unguarded.
    let mut last_label = "";
    for line in main_body.lines() {
        let trimmed = line.trim();
        if trimmed.ends_with(':') && !trimmed.starts_with('%') {
            last_label = trimmed;
        }
        if is_shift(trimmed) || trimmed.contains(" = trunc i64 ") {
            assert!(
                last_label.starts_with("shift.count.ok"),
                "shift or truncation outside its guarded block: {line}"
            );
        }
    }
    assert!(
        !main_body.contains("exact") && !main_body.contains("poison"),
        "shifts carry no exact flag and produce no poison"
    );
    let shifts = main_body.lines().filter(|line| is_shift(line)).count();
    // `a << n`, `a >> n`, `s >> 7`, `s << n`, `-1 >> big`, and `1 << big`.
    assert_eq!(shifts, 6, "shifts in the program");
    assert_eq!(
        main_body.matches("icmp uge i64").count(),
        shifts,
        "each shift in the program has one count guard"
    );
}
