use super::*;
use ashe_ir::IntegerKind;

#[test]
fn cleans_up_earlier_owned_values_when_later_aggregate_children_throw() {
    let int_array = Type::Array(Box::new(Type::Integer(IntegerKind::INT)));
    let nested_array = Type::Array(Box::new(int_array.clone()));
    let owned_array = |value: &str| Expression {
        kind: ExpressionKind::ArrayLiteral(vec![Expression {
            kind: ExpressionKind::IntegerLiteral(value.to_owned()),
            type_: Type::Integer(IntegerKind::INT),
            ownership: ValueOwnership::Owned,
            span: span(),
        }]),
        type_: int_array.clone(),
        ownership: ValueOwnership::Owned,
        span: span(),
    };
    let failing_array = || Expression {
        kind: ExpressionKind::Try {
            expression: Box::new(Expression {
                kind: ExpressionKind::Call {
                    function: "fail".to_owned(),
                    arguments: vec![],
                },
                type_: int_array.clone(),
                ownership: ValueOwnership::Owned,
                span: span(),
            }),
            error_drops: vec![],
        },
        type_: int_array.clone(),
        ownership: ValueOwnership::Owned,
        span: span(),
    };
    let catch_expression = |expression| Statement::DoCatch {
        body: vec![Statement::Expression(expression)],
        error_name: "error".to_owned(),
        catch_body: vec![],
        span: span(),
    };
    let program = Program {
        enums: vec![Enum {
            name: "Payload".to_owned(),
            cases: vec![EnumCase {
                name: "pair".to_owned(),
                payload_types: vec![int_array.clone(), int_array.clone()],
            }],
        }],
        structs: vec![Struct {
            name: "Pair".to_owned(),
            fields: vec![
                StructField {
                    name: "first".to_owned(),
                    type_: int_array.clone(),
                },
                StructField {
                    name: "second".to_owned(),
                    type_: int_array.clone(),
                },
            ],
        }],
        foreign_functions: Vec::new(),
        exported_functions: Vec::new(),
        library_mode: false,
        functions: vec![
            Function {
                name: "fail".to_owned(),
                parameters: vec![],
                return_type: int_array.clone(),
                throws_type: Some(Type::BoundsError),
                body: vec![Statement::Return {
                    value: Some(owned_array("9")),
                    drops: vec![],
                    span: span(),
                }],
                span: span(),
            },
            Function {
                name: "failIndex".to_owned(),
                parameters: vec![],
                return_type: Type::Integer(IntegerKind::INT),
                throws_type: Some(Type::BoundsError),
                body: vec![Statement::Return {
                    value: Some(Expression {
                        kind: ExpressionKind::IntegerLiteral("0".to_owned()),
                        type_: Type::Integer(IntegerKind::INT),
                        ownership: ValueOwnership::Owned,
                        span: span(),
                    }),
                    drops: vec![],
                    span: span(),
                }],
                span: span(),
            },
            Function {
                name: "main".to_owned(),
                parameters: vec![],
                return_type: Type::Unit,
                throws_type: None,
                body: vec![
                    catch_expression(Expression {
                        kind: ExpressionKind::ArrayLiteral(vec![owned_array("1"), failing_array()]),
                        type_: nested_array,
                        ownership: ValueOwnership::Owned,
                        span: span(),
                    }),
                    catch_expression(Expression {
                        kind: ExpressionKind::TupleLiteral(vec![owned_array("2"), failing_array()]),
                        type_: Type::Tuple(vec![int_array.clone(), int_array.clone()]),
                        ownership: ValueOwnership::Owned,
                        span: span(),
                    }),
                    catch_expression(Expression {
                        kind: ExpressionKind::StructLiteral {
                            name: "Pair".to_owned(),
                            fields: vec![
                                ("first".to_owned(), owned_array("3")),
                                ("second".to_owned(), failing_array()),
                            ],
                        },
                        type_: Type::Struct("Pair".to_owned()),
                        ownership: ValueOwnership::Owned,
                        span: span(),
                    }),
                    catch_expression(Expression {
                        kind: ExpressionKind::EnumCase {
                            tag: 0,
                            payloads: vec![owned_array("4"), failing_array()],
                        },
                        type_: Type::Enum("Payload".to_owned()),
                        ownership: ValueOwnership::Owned,
                        span: span(),
                    }),
                    catch_expression(Expression {
                        kind: ExpressionKind::Subscript {
                            target: Box::new(owned_array("5")),
                            index: Box::new(Expression {
                                kind: ExpressionKind::Try {
                                    expression: Box::new(Expression {
                                        kind: ExpressionKind::Call {
                                            function: "failIndex".to_owned(),
                                            arguments: vec![],
                                        },
                                        type_: Type::Integer(IntegerKind::INT),
                                        ownership: ValueOwnership::Owned,
                                        span: span(),
                                    }),
                                    error_drops: vec![],
                                },
                                type_: Type::Integer(IntegerKind::INT),
                                ownership: ValueOwnership::Owned,
                                span: span(),
                            }),
                        },
                        type_: Type::Integer(IntegerKind::INT),
                        ownership: ValueOwnership::Owned,
                        span: span(),
                    }),
                ],
                span: span(),
            },
        ],
    };

    let llvm = emit(&program).expect("valid module emits");
    let main = llvm
        .split("define void @ashe_main()")
        .nth(1)
        .expect("main function is emitted")
        .split("\n}\n")
        .next()
        .expect("main function has a closing brace");
    let lines = main.lines().collect::<Vec<_>>();
    let error_indices = lines
        .iter()
        .enumerate()
        .filter_map(|(index, line)| {
            (line.contains("call.error") && line.trim_end().ends_with(':')).then_some(index)
        })
        .collect::<Vec<_>>();
    assert_eq!(error_indices.len(), 5, "{main}");
    for error_index in error_indices {
        let error_block = lines[error_index + 1..]
            .iter()
            .take_while(|line| line.starts_with("  "))
            .copied()
            .collect::<Vec<_>>();
        let cleanup_label = error_block
            .iter()
            .find_map(|line| line.trim().strip_prefix("br label %"))
            .expect("error path branches to cleanup");
        let cleanup_index = lines
            .iter()
            .position(|line| line.trim_end() == format!("{cleanup_label}:"))
            .expect("cleanup block exists");
        let cleanup_block = lines[cleanup_index + 1..]
            .iter()
            .take_while(|line| line.starts_with("  "))
            .copied()
            .collect::<Vec<_>>();
        let drop_index = cleanup_block
            .iter()
            .position(|line| line.contains("call void @ashe_drop_0(ptr"))
            .expect("earlier owned array is released on the error path");
        let catch_index = cleanup_block
            .iter()
            .position(|line| line.contains("store ptr"))
            .expect("error is transferred to catch after cleanup");
        assert!(drop_index < catch_index);
    }
}
