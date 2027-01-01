//! A3: `apply` and the compiler give the same verdict on the same candidate.
//! It needs the `ashe` binary and `clang` is used for files without `main`:
//! `ASHE=$PWD/target/release/ashe cargo test --manifest-path
//! benchmarks/ai-native/representations/Cargo.toml -- --ignored parity`

use std::process::Command;

use super::request::{NodeRef, Operation, Position};
use super::{Code, layout, plan, splice, verify};
use crate::units::{is_unit, kind_name};

#[path = "../../tests/common/mod.rs"]
mod common;

#[test]
#[ignore = "needs the ashe binary; see the module documentation"]
fn parity_with_ashe_check() {
    let ashe = std::env::var("ASHE").expect("ASHE is the path of the compiler");
    let directory = std::env::temp_dir().join(format!("ashe-parity-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let (case, output) = (directory.join("case.ashe"), directory.join("library"));
    let mut verdicts = [0usize; 2];
    for (path, text) in common::corpus() {
        let Ok((_, index)) = ashe_parser::NodeIndex::parse(&text) else {
            continue;
        };
        for (id, node) in index.nodes().iter().enumerate() {
            if !is_unit(node) {
                continue;
            }
            let own = text[node.range.start..node.range.end].to_owned();
            let handle = || NodeRef {
                id: id as u64,
                kind: kind_name(node.kind),
            };
            let operations = [
                Operation::Delete {
                    node: handle(),
                    remove_comments: (0..index.comments().len() as u32).collect(),
                },
                Operation::Insert {
                    anchor: handle(),
                    position: Position::After,
                    code: own,
                },
            ];
            for operation in operations {
                let Some(verdict) = both(&text, operation, &case, &output, &ashe) else {
                    continue;
                };
                let (ours, theirs) = verdict;
                assert_eq!(ours, theirs, "{path}: #{id} {}", kind_name(node.kind));
                verdicts[usize::from(ours)] += 1;
            }
        }
    }
    std::fs::remove_dir_all(&directory).unwrap();
    println!("rejected and accepted by both: {verdicts:?}");
    assert!(verdicts[0] > 100 && verdicts[1] > 100, "{verdicts:?}");
}

/// The two verdicts, when the candidate gets as far as the check.
fn both(
    text: &str,
    operation: Operation,
    case: &std::path::Path,
    output: &std::path::Path,
    ashe: &str,
) -> Option<(bool, bool)> {
    // Comments are authorized by guess: drop the ids the operation keeps.
    let mut operation = operation;
    let (source, plan) = loop {
        match plan::plan(text, std::slice::from_ref(&operation)) {
            Ok(planned) => break planned,
            Err(error) if error.code == Code::UnknownComment => {
                let Operation::Delete {
                    remove_comments, ..
                } = &mut operation
                else {
                    return None;
                };
                let unknown: u32 = error.message.split(' ').next_back()?.parse().ok()?;
                remove_comments.retain(|&id| id != unknown);
            }
            Err(_) => return None,
        }
    };
    let code = layout::format(text, &source, &plan).ok()?;
    let candidate = splice::splice(text, &plan.edits, &code);
    let ours = match verify::frames(&plan, source, &candidate)
        .and_then(|program| verify::check(plan.library, &candidate.text, &program))
    {
        Ok(()) => true,
        Err(errors) if errors[0].code == Code::CheckFailed => false,
        Err(_) => return None,
    };
    std::fs::write(case, &candidate.text).unwrap();
    let mut command = Command::new(ashe);
    if plan.library {
        command.arg("build").arg(case).arg("--library");
        command.arg("-o").arg(output);
    } else {
        command.arg("check").arg(case);
    }
    let theirs = command.output().expect("ashe runs").status.success();
    Some((ours, theirs))
}
