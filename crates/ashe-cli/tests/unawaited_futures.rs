//! A program whose taskgroup never awaits still needs the task runtime: its
//! `main` is a coroutine that the runtime drives.

mod common;

use common::assert_sanitized_execution;
use std::process::Command;

/// Each body prints only what runs: a lazy future that is never awaited must not.
const PROGRAMS: &[(&str, &str, &str)] = &[
    (
        "empty_group",
        "fn main() {\n    taskgroup {}\n    print(1)\n}\n",
        "1\n",
    ),
    (
        "never_awaited",
        "async fn never() -> Int {\n    print(99)\n    return 1\n}\nfn main() {\n    taskgroup {\n        const f = never()\n    }\n    print(2)\n}\n",
        "2\n",
    ),
    (
        "never_awaited_owned_argument",
        "async fn never(_ values: own Array<Int>) -> Int {\n    print(values[0])\n    return 1\n}\nfn main() {\n    taskgroup {\n        const f = never([99])\n    }\n    print(3)\n}\n",
        "3\n",
    ),
];

#[test]
fn builds_and_runs_in_both_profiles() {
    let directory = std::env::temp_dir().join(format!("ashe-unawaited-{}", std::process::id()));
    std::fs::create_dir_all(&directory).expect("create test directory");
    for (name, source, expected) in PROGRAMS {
        let path = directory.join(format!("{name}.ashe"));
        std::fs::write(&path, source).expect("write source");
        for release in [false, true] {
            let mut command = Command::new(env!("CARGO_BIN_EXE_ashe"));
            command.arg("run").arg(&path);
            if release {
                command.arg("--release");
            }
            let output = command.output().expect("run ashe");
            assert!(
                output.status.success(),
                "{name} release={release}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(
                String::from_utf8_lossy(&output.stdout),
                *expected,
                "{name} release={release}"
            );
        }
    }
    std::fs::remove_dir_all(&directory).expect("remove test directory");
}

/// Coroutine frames come straight from `malloc`, outside the allocation
/// registry, so this counts them and prints how many are left.
fn count_frames(ir: &str) -> String {
    let mut in_coroutine = false;
    let mut frame_size = String::new();
    let mut counted = String::new();
    for line in ir.lines() {
        if line.starts_with("define ") {
            in_coroutine = line.contains("presplitcoroutine");
        }
        if let Some((name, _)) = line.split_once(" = call i64 @llvm.coro.size.i64()") {
            frame_size = format!("call ptr @malloc(i64 {})", name.trim());
        }
        let line = if in_coroutine && !frame_size.is_empty() && line.contains(&frame_size) {
            line.replace("@malloc(", "@test.frame.alloc(")
        } else if in_coroutine {
            line.replace("call void @free(", "call void @test.frame.free(")
        } else {
            line.to_owned()
        };
        counted.push_str(&line);
        counted.push('\n');
    }
    let exit = "  ret i32 %exit.status\n}\n";
    assert_eq!(counted.matches(exit).count(), 1);
    counted = counted.replacen(
        exit,
        &format!("  %test.frames = load i32, ptr @test.frames\n  call i32 (ptr, ...) @printf(ptr @test.format, i32 %test.frames)\n  call i32 @fflush(ptr null)\n{exit}"),
        1,
    );
    counted
        + r#"
@test.frames = internal global i32 0
@test.format = private constant [11 x i8] c"frames %d\0A\00"
define internal ptr @test.frame.alloc(i64 %size) {
entry:
  %old = load i32, ptr @test.frames
  %new = add i32 %old, 1
  store i32 %new, ptr @test.frames
  %frame = call ptr @malloc(i64 %size)
  ret ptr %frame
}
define internal void @test.frame.free(ptr %frame) {
entry:
  %old = load i32, ptr @test.frames
  %new = sub i32 %old, 1
  store i32 %new, ptr @test.frames
  call void @free(ptr %frame)
  ret void
}
"#
}

#[test]
fn releases_the_unstarted_frame_and_its_arguments() {
    for (name, source, expected) in PROGRAMS {
        let ast = ashe_parser::parse(source).expect("source parses");
        let analysis = ashe_semantics::analyze(source, &ast).expect("source checks");
        let program = ashe_ir::lower(&ast, &analysis).expect("source lowers");
        let ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program).expect(name);
        assert_sanitized_execution(&count_frames(&ir), &format!("{expected}frames 0\n"));
    }
}
