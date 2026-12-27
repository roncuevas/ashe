use super::*;
use ashe_ir::IntegerKind;

#[test]
fn emits_function_and_statement_source_locations() {
    let source = "fn main() {\n  const value = 1\n}";
    let statement_span = Span { start: 14, end: 29 };
    let program = Program {
        enums: vec![],
        structs: vec![],
        foreign_functions: Vec::new(),
        exported_functions: Vec::new(),
        library_mode: false,
        functions: vec![Function {
            name: "main".to_owned(),
            parameters: vec![],
            return_type: Type::Unit,
            throws_type: None,
            body: vec![Statement::Binding {
                name: "value".to_owned(),
                mutable: false,
                async_child: false,
                type_: Type::Integer(IntegerKind::INT),
                value: Expression {
                    kind: ExpressionKind::IntegerLiteral("1".to_owned()),
                    type_: Type::Integer(IntegerKind::INT),
                    ownership: ValueOwnership::Owned,
                    span: statement_span,
                },
                span: statement_span,
            }],
            span: Span {
                start: 0,
                end: source.len(),
            },
        }],
    };

    let llvm = emit_with_debug_info(&program, "main.ashe", "/project", source, false)
        .expect("debug module should emit");
    assert!(llvm.contains("!DICompileUnit(language: 32768"));
    assert!(llvm.contains("producer: \"Ashe compiler\", isOptimized: false"));
    assert!(llvm.contains("!DIFile(filename: \"main.ashe\", directory: \"/project\")"));
    assert!(llvm.contains("distinct !DISubprogram(name: \"main\""));
    assert!(llvm.contains("!DILocation(line: 2, column: 3, scope: !6)"));
    let statement_location = llvm
        .lines()
        .find_map(|line| {
            let (id, metadata) = line.strip_prefix('!')?.split_once(" = ")?;
            metadata
                .contains("!DILocation(line: 2, column: 3, scope: !6)")
                .then_some(id)
        })
        .expect("statement source location is present");
    assert!(llvm.contains(&format!("store i64 1, ptr %v0, !dbg !{statement_location}")));

    let optimized_llvm = emit_with_debug_info(&program, "main.ashe", "/project", source, true)
        .expect("optimized debug module should emit");
    assert!(optimized_llvm.contains("producer: \"Ashe compiler\", isOptimized: true"));
}

#[test]
fn hoists_loop_body_slots_into_the_function_entry_block() {
    let program = Program {
        enums: vec![],
        structs: vec![],
        foreign_functions: Vec::new(),
        exported_functions: Vec::new(),
        library_mode: false,
        functions: vec![Function {
            name: "main".to_owned(),
            parameters: vec![],
            return_type: Type::Unit,
            throws_type: None,
            body: vec![Statement::While {
                condition: Expression {
                    kind: ExpressionKind::BooleanLiteral(true),
                    type_: Type::Bool,
                    ownership: ValueOwnership::Owned,
                    span: span(),
                },
                body: vec![Statement::Binding {
                    name: "iterationValue".to_owned(),
                    mutable: false,
                    async_child: false,
                    type_: Type::Integer(IntegerKind::INT),
                    value: Expression {
                        kind: ExpressionKind::IntegerLiteral("1".to_owned()),
                        type_: Type::Integer(IntegerKind::INT),
                        ownership: ValueOwnership::Owned,
                        span: span(),
                    },
                    span: span(),
                }],
                span: span(),
            }],
            span: span(),
        }],
    };
    let llvm = emit(&program).expect("valid loop emits");
    let entry_alloca = llvm.find("entry:\n  %v0 = alloca i64").unwrap();
    let loop_body = llvm.find("while.body.1:").unwrap();
    assert!(entry_alloca < loop_body);
    assert!(llvm[loop_body..].contains("store i64 1, ptr %v0"));
}
