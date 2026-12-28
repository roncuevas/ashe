//! Binary32 layout checked against the real LLVM data layout.
//!
//! The probe takes the named type definitions that Ashe emitted for a program,
//! adds a `main` that prints `ptrtoint` offsets of `getelementptr` constants,
//! and runs it. The numbers come from LLVM's own type layout on this host, not
//! from constants in the compiler. No public API is involved.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

fn emit(source: &str) -> String {
    let ast = ashe_parser::parse(source).expect("layout program parses");
    let analysis = ashe_semantics::analyze(source, &ast).expect("layout program checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("layout program lowers");
    ashe_codegen_llvm::emit(&program).expect("layout program emits")
}

/// What a probe measures: the size or alignment of a type, or the byte offset
/// of field `index` within a named struct or enum payload.
enum Probe {
    Size(&'static str),
    Align(&'static str),
    Offset(&'static str, u32),
}

/// Builds a standalone module from the emitted named types and the probes,
/// compiles it with clang, runs it, and returns one number per probe.
fn run_probes(ir: &str, probes: &[Probe]) -> Vec<i64> {
    let types: String = ir
        .lines()
        .filter(|line| line.starts_with('%') && line.contains(" = type "))
        .map(|line| format!("{line}\n"))
        .collect();
    let mut body = String::new();
    body.push_str("@fmt = private constant [6 x i8] c\"%lld\\0A\\00\"\n");
    body.push_str("declare i32 @printf(ptr, ...)\n");
    body.push_str("define i32 @main() {\nentry:\n");
    for probe in probes {
        let value = match probe {
            Probe::Size(ty) => {
                format!("ptrtoint (ptr getelementptr ({ty}, ptr null, i32 1) to i64)")
            }
            Probe::Align(ty) => format!(
                "ptrtoint (ptr getelementptr ({{ i8, {ty} }}, ptr null, i32 0, i32 1) to i64)"
            ),
            Probe::Offset(ty, index) => {
                format!("ptrtoint (ptr getelementptr ({ty}, ptr null, i32 0, i32 {index}) to i64)")
            }
        };
        body.push_str(&format!(
            "  call i32 (ptr, ...) @printf(ptr @fmt, i64 {value})\n"
        ));
    }
    body.push_str("  ret i32 0\n}\n");
    let module = format!("{types}\n{body}");

    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root: PathBuf = std::env::temp_dir().join(format!(
        "ashe-f32-layout-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&root).expect("create layout probe directory");
    let ll = root.join("probe.ll");
    let exe = root.join("probe");
    std::fs::write(&ll, module).expect("write layout probe IR");
    let compile = Command::new("clang")
        .args(["-Wno-override-module", "-x", "ir"])
        .arg(&ll)
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("run clang for layout probe");
    assert!(
        compile.status.success(),
        "layout probe failed to compile: {}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let output = Command::new(&exe).output().expect("run layout probe");
    let _ = std::fs::remove_dir_all(&root);
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| line.parse().expect("probe prints an integer"))
        .collect()
}

/// Runs clang's O0 pipeline on emitted IR; it includes coroutine splitting, so
/// the returned module contains the real `%<name>.Frame` of each async function.
fn lowered_coroutine_ir(ir: &str) -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root: PathBuf = std::env::temp_dir().join(format!(
        "ashe-f32-frame-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&root).expect("create frame probe directory");
    let input = root.join("input.ll");
    let output = root.join("lowered.ll");
    std::fs::write(&input, ir).expect("write frame probe IR");
    let status = Command::new("clang")
        .args([
            "-Wno-override-module",
            "-x",
            "ir",
            "-O0",
            "-S",
            "-emit-llvm",
        ])
        .arg(&input)
        .arg("-o")
        .arg(&output)
        .output()
        .expect("run clang for coroutine lowering");
    assert!(
        status.status.success(),
        "coroutine lowering failed: {}",
        String::from_utf8_lossy(&status.stderr)
    );
    let text = std::fs::read_to_string(&output).expect("read lowered IR");
    let _ = std::fs::remove_dir_all(&root);
    text
}

#[test]
fn float32_has_four_byte_size_and_alignment_in_emitted_ir() {
    let ir = emit("fn main() {\n    const a: Float32 = 0.5\n    print(a)\n}");
    assert!(ir.contains("float"), "Float32 is emitted as LLVM float");
    let values = run_probes(&ir, &[Probe::Size("float"), Probe::Align("float")]);
    assert_eq!(values, vec![4, 4]);
}

#[test]
fn struct_with_float32_fields_and_padding_matches_llvm_layout() {
    let source = "struct Mixed {\n    a: Int8,\n    f: Float32,\n    b: Int,\n    g: Float32,\n}\nfn main() {\n    const m = Mixed(a: 1, f: 0.5, b: 2, g: 0.25)\n    print(m.f)\n}";
    let ir = emit(source);
    assert!(
        ir.contains("%ashe.struct.Mixed = type { i8, float, i64, float }"),
        "unexpected struct IR:\n{ir}"
    );
    let values = run_probes(
        &ir,
        &[
            Probe::Size("%ashe.struct.Mixed"),
            Probe::Align("%ashe.struct.Mixed"),
            Probe::Offset("%ashe.struct.Mixed", 0),
            Probe::Offset("%ashe.struct.Mixed", 1),
            Probe::Offset("%ashe.struct.Mixed", 2),
            Probe::Offset("%ashe.struct.Mixed", 3),
        ],
    );
    // i8 at 0, float at 4 (padding after the byte), i64 at 8, float at 16.
    assert_eq!(values, vec![24, 8, 0, 4, 8, 16]);
}

#[test]
fn array_of_float32_steps_by_four_bytes() {
    let ir = emit(
        "fn main() {\n    const values: Array<Float32> = [0.5, 0.25]\n    print(values[1])\n}",
    );
    assert!(
        ir.contains("getelementptr float, ptr"),
        "array elements are addressed as float"
    );
    let values = run_probes(&ir, &[Probe::Size("float")]);
    assert_eq!(values, vec![4]);
}

#[test]
fn enum_with_float32_payload_matches_llvm_layout() {
    let source = "enum Shape {\n    case weight(Float32)\n    case pair(Float32, Int8)\n    case empty\n}\nfn main() {\n    print(Shape.weight(0.5))\n}";
    let ir = emit(source);
    assert!(
        ir.contains("%ashe.enum.Shape = type { i32, { { float }, { float, i8 }, i8 } }"),
        "unexpected enum IR:\n{ir}"
    );
    let values = run_probes(
        &ir,
        &[
            Probe::Size("%ashe.enum.Shape"),
            Probe::Align("%ashe.enum.Shape"),
            Probe::Offset("%ashe.enum.Shape", 0),
        ],
    );
    // Tag i32 at 0; the payload is one struct holding every case, starting at
    // offset 4 with alignment 4 and size 16, so the enum is 20 bytes.
    assert_eq!(values[1], 4, "enum alignment");
    assert_eq!(values[0], 20, "enum size");
    assert_eq!(values[2], 0, "tag offset");
}

#[test]
fn async_result_promise_holds_float32_at_its_aligned_offset() {
    let source = "async fn make() -> Float32 {\n    return 0.25\n}\nfn main() {\n    taskgroup {\n        task {\n            print(await make())\n        }\n    }\n}";
    let ir = emit(source);
    let promise_type = ir
        .lines()
        .find(|line| line.starts_with("%ashe.promise.g = type "))
        .expect("Float32 promise type is emitted");
    assert!(promise_type.contains("float"), "{promise_type}");
    let values = run_probes(
        &ir,
        &[
            Probe::Size("%ashe.promise.g"),
            Probe::Align("%ashe.promise.g"),
            Probe::Offset("%ashe.promise.g", 3),
        ],
    );
    // Three i1 flags, then the float at 4, then the pointer at 8.
    assert_eq!(values, vec![24, 8, 4]);
}

#[test]
fn float32_live_across_a_suspension_is_stored_in_the_async_frame() {
    // `value` is used after `await`, so it must live in the coroutine frame.
    let source = "async fn pause() {}\nasync fn hold(value: own Float32) -> Float32 {\n    await pause()\n    return value\n}\nfn main() {\n    taskgroup {\n        task {\n            print(await hold(0.25))\n        }\n    }\n}";
    let lowered = lowered_coroutine_ir(&emit(source));
    let frame = lowered
        .lines()
        .find(|line| line.starts_with("%ashe_hold.Frame = type "))
        .expect("coroutine frame for hold is emitted");
    // Field 6 of the frame is the spilled Float32 parameter.
    assert!(frame.contains(", float, i2, i1 }"), "{frame}");
    let values = run_probes(
        &lowered,
        &[
            Probe::Size("%ashe_hold.Frame"),
            Probe::Align("%ashe_hold.Frame"),
            Probe::Offset("%ashe_hold.Frame", 6),
        ],
    );
    // Hand-derived from the frame fields: promise at 16 (24 bytes), the awaited
    // task record at 40 (40 bytes), two pointers at 80 and 88, the float at 96,
    // then i2 and i1, rounded up to alignment 8.
    assert_eq!(values, vec![104, 8, 96]);
}
