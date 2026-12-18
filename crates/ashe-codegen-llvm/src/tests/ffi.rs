use super::*;

#[test]
fn emits_typed_c_declarations_and_explicit_export_wrappers_without_main() {
    let source_span = span();
    let scalar_parameter = |name: &str, type_: Type| Parameter {
        name: name.to_owned(),
        ownership: ParameterOwnership::Borrow,
        type_,
        span: source_span,
    };
    let program = Program {
        enums: Vec::new(),
        structs: Vec::new(),
        functions: vec![
            Function {
                name: "sum".to_owned(),
                parameters: vec![
                    scalar_parameter("lhs", Type::Int),
                    scalar_parameter("rhs", Type::Int),
                ],
                return_type: Type::Int,
                throws_type: None,
                body: vec![Statement::Return {
                    value: Some(Expression {
                        kind: ExpressionKind::Call {
                            function: "c_add".to_owned(),
                            arguments: vec![
                                Expression {
                                    kind: ExpressionKind::Identifier("lhs".to_owned()),
                                    type_: Type::Int,
                                    ownership: ValueOwnership::Borrowed,
                                    span: source_span,
                                },
                                Expression {
                                    kind: ExpressionKind::Identifier("rhs".to_owned()),
                                    type_: Type::Int,
                                    ownership: ValueOwnership::Borrowed,
                                    span: source_span,
                                },
                            ],
                        },
                        type_: Type::Int,
                        ownership: ValueOwnership::Owned,
                        span: source_span,
                    }),
                    drops: Vec::new(),
                    span: source_span,
                }],
                span: source_span,
            },
            Function {
                name: "flush".to_owned(),
                parameters: Vec::new(),
                return_type: Type::Unit,
                throws_type: None,
                body: vec![Statement::Expression(Expression {
                    kind: ExpressionKind::Call {
                        function: "c_flush".to_owned(),
                        arguments: Vec::new(),
                    },
                    type_: Type::Unit,
                    ownership: ValueOwnership::Owned,
                    span: source_span,
                })],
                span: source_span,
            },
        ],
        foreign_functions: vec![
            ashe_ir::ForeignFunction {
                name: "c_add".to_owned(),
                symbol: "c_add".to_owned(),
                library: "math".to_owned(),
                parameters: vec![
                    scalar_parameter("lhs", Type::Int),
                    scalar_parameter("rhs", Type::Int),
                ],
                return_type: Type::Int,
            },
            ashe_ir::ForeignFunction {
                name: "c_scale".to_owned(),
                symbol: "c_scale".to_owned(),
                library: "math".to_owned(),
                parameters: vec![scalar_parameter("value", Type::Float64)],
                return_type: Type::Float64,
            },
            ashe_ir::ForeignFunction {
                name: "c_flush".to_owned(),
                symbol: "c_flush".to_owned(),
                library: "math".to_owned(),
                parameters: Vec::new(),
                return_type: Type::Unit,
            },
        ],
        exported_functions: vec![
            ExportedFunction {
                function: "sum".to_owned(),
                symbol: "ashe_sum".to_owned(),
            },
            ExportedFunction {
                function: "flush".to_owned(),
                symbol: "ashe_flush".to_owned(),
            },
        ],
        library_mode: true,
    };
    let llvm = emit(&program).expect("FFI source emits LLVM IR");

    assert!(llvm.contains("declare i64 @c_add(i64, i64)"));
    assert!(llvm.contains("declare double @c_scale(double)"));
    assert!(llvm.contains("declare void @c_flush()"));
    assert!(llvm.contains("call i64 @c_add(i64"));
    assert!(llvm.contains("define dso_local i64 @ashe_sum(i64 %arg0, i64 %arg1)"));
    assert!(llvm.contains("define dso_local void @ashe_flush()"));
    assert!(!llvm.contains("define i32 @main()"));
    assert!(llvm.contains("define internal i64 @ashe_impl_sum("));
    assert!(!llvm.contains("invoke "));
    assert!(!llvm.contains("landingpad"));
    assert!(!llvm.contains("personality "));
}
