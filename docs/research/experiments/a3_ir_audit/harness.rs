// Dumps, for every listed source, its LLVM IR or the stage that refused it.
#[test]
fn dump() {
    let var = |name| std::env::var(name).unwrap();
    let (root, out) = (var("IR_ROOT"), var("IR_OUT"));
    for path in std::fs::read_to_string(var("IR_LIST")).unwrap().lines() {
        let source = std::fs::read_to_string(format!("{root}/{path}")).unwrap();
        let result = std::panic::catch_unwind(|| -> Result<String, String> {
            let ast = ashe_parser::parse(&source).map_err(|_| "parse")?;
            let analysis = ashe_semantics::analyze(&source, &ast).map_err(|_| "semantics")?;
            let ir = ashe_ir::lower(&ast, &analysis).map_err(|_| "lowering")?;
            Ok(ashe_codegen_llvm::emit(&ir).map_err(|_| "codegen")?)
        });
        let name = path.replace('/', "_");
        match result.unwrap_or_else(|_| Err("panic".into())) {
            Ok(ir) => std::fs::write(format!("{out}/{name}.ll"), ir).unwrap(),
            Err(stage) => std::fs::write(format!("{out}/{name}.rejected"), stage).unwrap(),
        }
    }
}
