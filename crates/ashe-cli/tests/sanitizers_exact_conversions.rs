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

/// Guards of `T(exactly: value)`: NaN/infinity, then both range comparisons.
const EXACTLY_GUARDS: [&str; 3] = ["fcmp uno double", "fcmp oge double", "fcmp olt double"];

/// Guards of `try T(value)`: the range comparisons only. Ordered comparisons
/// are false for NaN, so NaN never reaches the truncation.
const TRAP_GUARDS: [&str; 2] = ["fcmp oge double", "fcmp olt double"];

/// Dominance check on the emitted control-flow graph. The block that performs
/// float-to-integer truncation must have exactly one predecessor and must be
/// dominated by the guards. So every path to the truncation passes them, not
/// just a textual prefix.
///
/// Every integer target, from both `Float32` and `Float64`, in both forms.
#[test]
fn float_truncation_is_dominated_by_every_guard_in_the_control_flow_graph() {
    const TARGETS: [&str; 8] = [
        "Int8", "UInt8", "Int16", "UInt16", "Int32", "UInt32", "Int", "UInt64",
    ];
    for width in ["Float32", "Float64"] {
        for target in TARGETS {
            let exactly = format!(
                "fn convert(value: {width}) -> Result<{target}, ConversionError> {{ return {target}(exactly: value) }}\nfn main() {{ print(convert(1.5)) }}"
            );
            let trap = format!(
                "fn convert(value: {width}) throws ConversionError -> {target} {{ return try {target}(value) }}\nfn main() {{ do {{ print(try convert(1.5)) }} catch error {{ print(error) }} }}"
            );
            for (form, source, guards) in [
                ("exactly", exactly, &EXACTLY_GUARDS[..]),
                ("try", trap, &TRAP_GUARDS[..]),
            ] {
                let ast = ashe_parser::parse(&source).expect("parse");
                let analysis = ashe_semantics::analyze(&source, &ast).expect("analyze");
                let program = ashe_ir::lower(&ast, &analysis).expect("lower");
                let llvm_ir = ashe_codegen_llvm::emit(&program).expect("emit");
                if let Err(reason) = guards_dominate_truncation(&llvm_ir, guards) {
                    panic!("{width} {target} ({form}): {reason}");
                }
            }
        }
    }
}

/// Negative control: a truncation reachable without the range comparisons
/// must be rejected by the same checker.
#[test]
fn dominance_checker_rejects_a_truncation_reachable_without_its_guards() {
    let unguarded = "define i64 @f(double %v) {\nentry:\n  br label %t\nt:\n  %r = fptosi double %v to i64\n  ret i64 %r\n}\n";
    let reason =
        guards_dominate_truncation(unguarded, &EXACTLY_GUARDS).expect_err("unguarded truncation");
    assert!(reason.contains("missing guard"), "{reason}");
}

/// Returns why the truncation block is not dominated by `guards`, or `Ok`.
fn guards_dominate_truncation(llvm_ir: &str, guards: &[&str]) -> Result<(), String> {
    for function in llvm_ir.split("\ndefine ") {
        let blocks = parse_blocks(function);
        let Some(trunc) = blocks.iter().position(|block| {
            block
                .lines
                .iter()
                .any(|l| l.contains("fptosi double") || l.contains("fptoui double"))
        }) else {
            continue;
        };
        let preds: Vec<usize> = (0..blocks.len())
            .filter(|&b| blocks[b].successors.contains(&trunc))
            .collect();
        if preds.len() != 1 {
            return Err(format!(
                "truncation has {} predecessors, expected 1",
                preds.len()
            ));
        }
        let dominators = dominators(&blocks);
        for guard in guards {
            let Some(guard_block) = blocks
                .iter()
                .position(|b| b.lines.iter().any(|l| l.contains(guard)))
            else {
                return Err(format!("missing guard `{guard}`"));
            };
            if !dominators[trunc][guard_block] {
                return Err(format!("`{guard}` block does not dominate the truncation"));
            }
        }
        return Ok(());
    }
    Err("no float-to-integer truncation found".to_owned())
}

struct Block {
    lines: Vec<String>,
    successors: Vec<usize>,
}

/// Splits one function into basic blocks, with successors from `br` targets.
fn parse_blocks(function: &str) -> Vec<Block> {
    let mut names: Vec<String> = Vec::new();
    let mut lines: Vec<Vec<String>> = Vec::new();
    for raw in function.lines() {
        let line = raw.trim();
        if let Some(label) = raw.strip_suffix(':').filter(|l| !l.starts_with(' ')) {
            names.push(label.to_owned());
            lines.push(Vec::new());
        } else if !line.is_empty() {
            if names.is_empty() {
                names.push("entry".to_owned());
                lines.push(Vec::new());
            }
            lines.last_mut().expect("block").push(line.to_owned());
        }
    }
    let index = |name: &str| names.iter().position(|n| n == name);
    lines
        .into_iter()
        .map(|block_lines| {
            let successors = block_lines
                .iter()
                .filter(|l| l.starts_with("br "))
                .flat_map(|l| l.split("label %").skip(1))
                .filter_map(|rest| {
                    let name: String = rest
                        .chars()
                        .take_while(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '-'))
                        .collect();
                    index(&name)
                })
                .collect();
            Block {
                lines: block_lines,
                successors,
            }
        })
        .collect()
}

/// `dominators[b][d]` is true when block `d` dominates block `b`.
fn dominators(blocks: &[Block]) -> Vec<Vec<bool>> {
    let count = blocks.len();
    let mut dom = vec![vec![true; count]; count];
    dom[0] = vec![false; count];
    dom[0][0] = true;
    let mut changed = true;
    while changed {
        changed = false;
        for b in 1..count {
            let preds: Vec<usize> = (0..count)
                .filter(|&p| blocks[p].successors.contains(&b))
                .collect();
            let mut next = vec![true; count];
            if preds.is_empty() {
                next = vec![false; count];
            } else {
                for &p in &preds {
                    for d in 0..count {
                        next[d] &= dom[p][d];
                    }
                }
            }
            next[b] = true;
            if next != dom[b] {
                dom[b] = next;
                changed = true;
            }
        }
    }
    dom
}
