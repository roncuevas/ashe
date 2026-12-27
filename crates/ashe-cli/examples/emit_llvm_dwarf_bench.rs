//! Temporary benchmark helper: emit LLVM with or without DWARF metadata.
use std::{env, fs, process, time::Instant};

fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let mut args = env::args_os().skip(1);
    let path = args
        .next()
        .ok_or_else(|| "usage: emit_llvm_dwarf_bench <source.ashe> [debug|nodebug]".to_owned())?;
    let mode = args.next().unwrap_or_else(|| "debug".into());
    let started = Instant::now();
    let source = fs::read_to_string(&path)
        .map_err(|error| format!("could not read {}: {error}", path.to_string_lossy()))?;
    record("emitter_source_read", started);
    let started = Instant::now();
    let ast = ashe_parser::parse(&source).map_err(|error| format!("parse failed: {error:?}"))?;
    record("emitter_frontend_total", started);
    let started = Instant::now();
    let analysis = ashe_semantics::analyze(&source, &ast)
        .map_err(|errors| format!("semantic analysis failed: {errors:?}"))?;
    record("semantic", started);
    let started = Instant::now();
    let ir = ashe_ir::lower(&ast, &analysis)
        .map_err(|errors| format!("IR lowering failed: {errors:?}"))?;
    record("ir_lowering", started);
    let started = Instant::now();
    let llvm_ir = if mode == "debug" {
        let name = std::path::Path::new(&path)
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned();
        ashe_codegen_llvm::emit_with_debug_info(&ir, &name, "/fixture", &source, false)
    } else if mode == "nodebug" {
        ashe_codegen_llvm::emit(&ir)
    } else {
        return Err("mode must be debug or nodebug".to_owned());
    }
    .map_err(|errors| format!("LLVM emission failed: {errors:?}"))?;
    record("llvm_emission", started);
    print!("{llvm_ir}");
    Ok(())
}

fn record(stage: &str, started: Instant) {
    if env::var_os("ASHE_PROFILE_TIMINGS").is_some() {
        eprintln!(
            "ASHE_PROFILE_STAGE\t{stage}\t{}",
            started.elapsed().as_nanos()
        );
    }
}
