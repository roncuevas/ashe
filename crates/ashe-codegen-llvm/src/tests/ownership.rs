use super::*;
use ashe_ir::IntegerKind;

#[test]
fn frees_asprintf_buffer_after_copying_interpolated_value() {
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
            body: vec![Statement::Expression(Expression {
                kind: ExpressionKind::StringInterpolation(vec![StringPart::Interpolation(
                    Expression {
                        kind: ExpressionKind::IntegerLiteral("42".to_owned()),
                        type_: Type::Integer(IntegerKind::INT),
                        ownership: ValueOwnership::Owned,
                        span: span(),
                    },
                )]),
                type_: Type::String,
                ownership: ValueOwnership::Owned,
                span: span(),
            })],
            span: span(),
        }],
    };

    let llvm = emit(&program).expect("numeric interpolation emits");
    let wrapper_call = llvm
        .lines()
        .position(|line| line.contains("= call ptr @ashe_wrap_c_string(ptr "))
        .expect("formatted value is copied into an owned string");
    let lines = llvm.lines().collect::<Vec<_>>();
    let result_buffer = lines[wrapper_call]
        .split_once("@ashe_wrap_c_string(ptr ")
        .and_then(|(_, suffix)| suffix.strip_suffix(')'))
        .expect("wrapper call has a source buffer")
        .trim();

    assert_eq!(
        lines[wrapper_call + 1].trim(),
        format!("call void @free(ptr {result_buffer})")
    );
}

#[test]
fn drops_owned_string_operands_after_comparison() {
    let dynamic_string = |text: &str| Expression {
        kind: ExpressionKind::StringInterpolation(vec![StringPart::Text(text.to_owned())]),
        type_: Type::String,
        ownership: ValueOwnership::Owned,
        span: span(),
    };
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
            body: vec![Statement::Expression(Expression {
                kind: ExpressionKind::Binary {
                    left: Box::new(dynamic_string("left")),
                    operator: BinaryOperator::Equal,
                    right: Box::new(dynamic_string("right")),
                },
                type_: Type::Bool,
                ownership: ValueOwnership::Owned,
                span: span(),
            })],
            span: span(),
        }],
    };

    let llvm = emit(&program).expect("valid comparison emits");
    let comparison = llvm
        .find("call i32 @memcmp")
        .expect("string comparison emitted");
    let comparison_tail = &llvm[comparison..];

    assert_eq!(
        comparison_tail
            .match_indices("call void @ashe_drop_0(ptr")
            .count(),
        2,
        "both dynamic string operands should be released after comparison"
    );
}

#[test]
fn drops_first_owned_comparison_operand_if_second_throws() {
    let left = Expression {
        kind: ExpressionKind::StringInterpolation(vec![StringPart::Text("left".to_owned())]),
        type_: Type::String,
        ownership: ValueOwnership::Owned,
        span: span(),
    };
    let right = Expression {
        kind: ExpressionKind::Try {
            expression: Box::new(Expression {
                kind: ExpressionKind::Call {
                    function: "fail".to_owned(),
                    arguments: vec![],
                },
                type_: Type::String,
                ownership: ValueOwnership::Owned,
                span: span(),
            }),
            error_drops: vec![],
        },
        type_: Type::String,
        ownership: ValueOwnership::Owned,
        span: span(),
    };
    let program = Program {
        enums: vec![],
        structs: vec![],
        foreign_functions: Vec::new(),
        exported_functions: Vec::new(),
        library_mode: false,
        functions: vec![
            Function {
                name: "fail".to_owned(),
                parameters: vec![],
                return_type: Type::String,
                throws_type: Some(Type::BoundsError),
                body: vec![Statement::Return {
                    value: Some(Expression {
                        kind: ExpressionKind::StringLiteral("unused".to_owned()),
                        type_: Type::String,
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
                body: vec![Statement::DoCatch {
                    body: vec![Statement::Expression(Expression {
                        kind: ExpressionKind::Binary {
                            left: Box::new(left),
                            operator: BinaryOperator::Equal,
                            right: Box::new(right),
                        },
                        type_: Type::Bool,
                        ownership: ValueOwnership::Owned,
                        span: span(),
                    })],
                    error_name: "error".to_owned(),
                    catch_body: vec![],
                    span: span(),
                }],
                span: span(),
            },
        ],
    };

    let llvm = emit(&program).expect("valid throwing comparison emits");
    let error_block = llvm
        .find("call.error.")
        .map(|index| &llvm[index..])
        .expect("throwing call error block emitted");
    let release = error_block
        .find("call void @ashe_drop_0(ptr")
        .expect("first owned string released on the error path");
    let catch_transfer = error_block
        .find("br label %catch.error.")
        .expect("error forwarded to the catch block");

    assert!(
        release < catch_transfer,
        "owned comparison operand must be released before entering catch"
    );
}

#[test]
fn evaluates_interpolation_expressions_before_opening_stream() {
    let failing_call = Expression {
        kind: ExpressionKind::Try {
            expression: Box::new(Expression {
                kind: ExpressionKind::Call {
                    function: "fail".to_owned(),
                    arguments: vec![],
                },
                type_: Type::String,
                ownership: ValueOwnership::Owned,
                span: span(),
            }),
            error_drops: vec![],
        },
        type_: Type::String,
        ownership: ValueOwnership::Owned,
        span: span(),
    };
    let program = Program {
        enums: vec![],
        structs: vec![],
        foreign_functions: Vec::new(),
        exported_functions: Vec::new(),
        library_mode: false,
        functions: vec![
            Function {
                name: "makeText".to_owned(),
                parameters: vec![],
                return_type: Type::String,
                throws_type: None,
                body: vec![Statement::Return {
                    value: Some(Expression {
                        kind: ExpressionKind::StringInterpolation(vec![StringPart::Text(
                            "owned".to_owned(),
                        )]),
                        type_: Type::String,
                        ownership: ValueOwnership::Owned,
                        span: span(),
                    }),
                    drops: vec![],
                    span: span(),
                }],
                span: span(),
            },
            Function {
                name: "fail".to_owned(),
                parameters: vec![],
                return_type: Type::String,
                throws_type: Some(Type::BoundsError),
                body: vec![Statement::Return {
                    value: Some(Expression {
                        kind: ExpressionKind::StringLiteral("unused".to_owned()),
                        type_: Type::String,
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
                body: vec![Statement::DoCatch {
                    body: vec![Statement::Expression(Expression {
                        kind: ExpressionKind::StringInterpolation(vec![
                            StringPart::Text("prefix: ".to_owned()),
                            StringPart::Interpolation(Expression {
                                kind: ExpressionKind::Call {
                                    function: "makeText".to_owned(),
                                    arguments: vec![],
                                },
                                type_: Type::String,
                                ownership: ValueOwnership::Owned,
                                span: span(),
                            }),
                            StringPart::Text(" ".to_owned()),
                            StringPart::Interpolation(failing_call),
                        ]),
                        type_: Type::String,
                        ownership: ValueOwnership::Owned,
                        span: span(),
                    })],
                    error_name: "error".to_owned(),
                    catch_body: vec![],
                    span: span(),
                }],
                span: span(),
            },
        ],
    };

    let llvm = emit(&program).expect("valid throwing interpolation emits");
    let call = llvm
        .find("call { i1, ptr, ptr } @ashe_fail()")
        .expect("throwing interpolation expression is emitted");
    let stream = llvm
        .rfind("call ptr @open_memstream")
        .expect("interpolation stream is emitted");
    assert!(
        call < stream,
        "all potentially throwing interpolation expressions must run before opening the stream"
    );
    let error_block = llvm[call..]
        .find("call.error.")
        .map(|index| &llvm[call + index..])
        .expect("throwing interpolation call has an error route");
    let release = error_block
        .find("call void @ashe_drop_")
        .expect("earlier owned interpolation value is released on the error route");
    let catch_transfer = error_block
        .find("br label %catch.error.")
        .expect("interpolation error is transferred to the catch branch");
    assert!(
        release < catch_transfer,
        "earlier owned interpolation values must be released before entering catch"
    );
}

#[test]
fn drops_discarded_owned_array_expressions() {
    let array_type = Type::Array(Box::new(Type::Integer(IntegerKind::INT)));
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
            body: vec![Statement::Expression(Expression {
                kind: ExpressionKind::ArrayLiteral(vec![Expression {
                    kind: ExpressionKind::IntegerLiteral("1".to_owned()),
                    type_: Type::Integer(IntegerKind::INT),
                    ownership: ValueOwnership::Owned,
                    span: span(),
                }]),
                type_: array_type,
                ownership: ValueOwnership::Owned,
                span: span(),
            })],
            span: span(),
        }],
    };

    let llvm = emit(&program).expect("valid module emits");

    assert!(llvm.contains("call void @ashe_drop_0(ptr"));
    assert!(llvm.contains("call void @ashe_array_release"));
}

#[test]
fn drops_owned_tuple_fields_discarded_by_nested_patterns() {
    let array_type = Type::Array(Box::new(Type::Integer(IntegerKind::INT)));
    let array = |value: &str| Expression {
        kind: ExpressionKind::ArrayLiteral(vec![Expression {
            kind: ExpressionKind::IntegerLiteral(value.to_owned()),
            type_: Type::Integer(IntegerKind::INT),
            ownership: ValueOwnership::Owned,
            span: span(),
        }]),
        type_: array_type.clone(),
        ownership: ValueOwnership::Owned,
        span: span(),
    };
    let tuple_type = Type::Tuple(vec![array_type.clone(), array_type.clone()]);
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
            body: vec![Statement::TupleBinding {
                pattern: BindingPattern::Tuple(vec![
                    BindingPattern::Discard,
                    BindingPattern::Name("retained".to_owned()),
                ]),
                mutable: false,
                value: Expression {
                    kind: ExpressionKind::TupleLiteral(vec![array("1"), array("2")]),
                    type_: tuple_type,
                    ownership: ValueOwnership::Owned,
                    span: span(),
                },
                span: span(),
            }],
            span: span(),
        }],
    };

    let llvm = emit(&program).expect("valid tuple binding emits");
    assert_eq!(
        llvm.matches("call void @ashe_drop_0(ptr").count(),
        1,
        "the discarded owned array field must be dropped exactly once"
    );
}

#[test]
fn releases_owned_array_arguments_after_the_call() {
    let array_type = Type::Array(Box::new(Type::Integer(IntegerKind::INT)));
    let program = Program {
        enums: vec![],
        structs: vec![],
        foreign_functions: Vec::new(),
        exported_functions: Vec::new(),
        library_mode: false,
        functions: vec![
            Function {
                name: "consume".to_owned(),
                parameters: vec![Parameter {
                    name: "values".to_owned(),
                    ownership: ParameterOwnership::Borrow,
                    type_: array_type.clone(),
                    span: span(),
                }],
                return_type: Type::Unit,
                throws_type: None,
                body: vec![],
                span: span(),
            },
            Function {
                name: "main".to_owned(),
                parameters: vec![],
                return_type: Type::Unit,
                throws_type: None,
                body: vec![Statement::Expression(Expression {
                    kind: ExpressionKind::Call {
                        function: "consume".to_owned(),
                        arguments: vec![Expression {
                            kind: ExpressionKind::ArrayLiteral(vec![Expression {
                                kind: ExpressionKind::IntegerLiteral("1".to_owned()),
                                type_: Type::Integer(IntegerKind::INT),
                                ownership: ValueOwnership::Owned,
                                span: span(),
                            }]),
                            type_: array_type,
                            ownership: ValueOwnership::Owned,
                            span: span(),
                        }],
                    },
                    type_: Type::Unit,
                    ownership: ValueOwnership::Owned,
                    span: span(),
                })],
                span: span(),
            },
        ],
    };

    let llvm = emit(&program).expect("valid module emits");
    let call_offset = llvm.find("call void @ashe_consume(").expect("call emitted");
    let drop_offset = llvm[call_offset..]
        .find("call void @ashe_drop_0(ptr")
        .map(|offset| call_offset + offset)
        .expect("owned argument cleanup emitted");

    assert!(call_offset < drop_offset);
}
