//! Emit raw LLVM IR for reproducible, compiler-internal benchmark fixtures.

use std::{env, fs, process};

fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let path = env::args_os()
        .nth(1)
        .ok_or_else(|| "usage: emit_llvm_fixture <source.ashe>".to_owned())?;
    let source = fs::read_to_string(&path)
        .map_err(|error| format!("could not read {}: {error}", path.to_string_lossy()))?;
    let ast = ashe_parser::parse(&source).map_err(|error| format!("parse failed: {error:?}"))?;
    let analysis = ashe_semantics::analyze(&source, &ast)
        .map_err(|errors| format!("semantic analysis failed: {errors:?}"))?;
    let ir = ashe_ir::lower(&ast, &analysis)
        .map_err(|errors| format!("IR lowering failed: {errors:?}"))?;
    let llvm_ir = ashe_codegen_llvm::emit(&ir)
        .map_err(|errors| format!("LLVM emission failed: {errors:?}"))?;
    print!("{llvm_ir}");
    Ok(())
}
