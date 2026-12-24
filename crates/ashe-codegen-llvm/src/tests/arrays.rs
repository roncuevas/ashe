use super::*;
use ashe_ir::IntegerKind;

#[test]
fn array_storage_header_tracks_references_and_capacity() {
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
            body: vec![Statement::Binding {
                name: "values".to_owned(),
                mutable: false,
                async_child: false,
                type_: array_type.clone(),
                value: Expression {
                    kind: ExpressionKind::ArrayLiteral(vec![Expression {
                        kind: ExpressionKind::IntegerLiteral("42".to_owned()),
                        type_: Type::Integer(IntegerKind::INT),
                        ownership: ValueOwnership::Owned,
                        span: span(),
                    }]),
                    type_: array_type,
                    ownership: ValueOwnership::Owned,
                    span: span(),
                },
                span: span(),
            }],
            span: span(),
        }],
    };

    let llvm = emit(&program).expect("array program emits");
    assert!(llvm.contains("define internal void @ashe_array_retain(ptr %data)"));
    assert!(llvm.contains(
        "define internal void @ashe_array_release(ptr %data, i64 %length, i64 %stride, ptr %drop_element)"
    ));
    assert!(llvm.contains("getelementptr i64, ptr null, i64 1"));
    assert!(llvm.contains("@llvm.umul.with.overflow.i64(i64 1, i64 "));
    assert!(llvm.contains("@llvm.uadd.with.overflow.i64(i64 "));
    assert!(llvm.contains("icmp ugt i64 "));
    assert!(llvm.contains("array.literal.size.multiplication.overflow"));
    assert!(llvm.contains("array.literal.size.header.overflow"));
    let header = llvm
        .lines()
        .find_map(|line| {
            let (result, instruction) = line.split_once(" = call ptr @malloc(i64 ")?;
            let result = result.trim();
            let is_array_header = llvm.contains(&format!("store i64 1, ptr {result}"))
                && llvm.contains(&format!("getelementptr i8, ptr {result}, i64 8"));
            (instruction.starts_with('%') && instruction.ends_with(')') && is_array_header)
                .then(|| result.to_owned())
        })
        .expect("array allocation has a header pointer");
    assert!(llvm.contains(&format!("store i64 1, ptr {header}")));
    assert!(llvm.contains(&format!("getelementptr i8, ptr {header}, i64 8")));
    assert!(llvm.contains(&format!("getelementptr i8, ptr {header}, i64 16")));
    assert!(!llvm.contains("@.ashe.allocations"));
    assert!(!llvm.contains("ashe_track_allocation"));
    assert!(!llvm.contains("ashe_cleanup_allocations"));

    let instrumented =
        emit_with_allocation_tracking(&program).expect("instrumented array program emits");
    assert!(instrumented.contains(&format!("call void @ashe_track_allocation(ptr {header})")));
    assert!(instrumented.contains("@.ashe.allocations = internal global ptr null"));
    assert!(!instrumented.contains("call void @ashe_cleanup_allocations()"));
}

#[test]
fn rejects_array_elements_larger_than_the_target_pointer_range() {
    let mut structs = Vec::new();
    let mut element_type = Type::Integer(IntegerKind::INT);
    for index in 0..160 {
        let name = format!("Huge{index}");
        structs.push(Struct {
            name: name.clone(),
            fields: if index == 0 {
                vec![
                    StructField {
                        name: "left".to_owned(),
                        type_: Type::Integer(IntegerKind::INT),
                    },
                    StructField {
                        name: "right".to_owned(),
                        type_: Type::Integer(IntegerKind::INT),
                    },
                ]
            } else {
                vec![
                    StructField {
                        name: "left".to_owned(),
                        type_: element_type.clone(),
                    },
                    StructField {
                        name: "right".to_owned(),
                        type_: element_type,
                    },
                ]
            },
        });
        element_type = Type::Struct(name);
    }
    let mut module = super::ModuleEmitter {
        structs: structs
            .into_iter()
            .map(|structure| (structure.name.clone(), structure))
            .collect(),
        ..super::ModuleEmitter::default()
    };
    let array_type = Type::Array(Box::new(element_type.clone()));
    let elements = vec![Expression {
        kind: ExpressionKind::Identifier("value".to_owned()),
        type_: element_type.clone(),
        ownership: ValueOwnership::Borrowed,
        span: span(),
    }];
    let expression = Expression {
        kind: ExpressionKind::ArrayLiteral(elements.clone()),
        type_: array_type,
        ownership: ValueOwnership::Owned,
        span: span(),
    };
    let function = Function {
        name: "make_array".to_owned(),
        parameters: vec![],
        return_type: Type::Unit,
        throws_type: None,
        body: vec![],
        span: span(),
    };
    let mut emitter = super::FunctionEmitter::new(&function, &mut module, None);
    let result = emitter.array_literal(&expression, &elements);

    assert_eq!(result.operand, "zeroinitializer");
    assert!(emitter.output.is_empty());
    assert!(matches!(
        emitter.module.errors.as_slice(),
        [CodegenError {
            kind: CodegenErrorKind::TypeLayoutTooLarge(Type::Struct(name)),
            ..
        }] if name == "Huge159"
    ));
}

#[test]
fn emits_bounds_traps_and_drops_owned_values_after_return_evaluation() {
    let array_type = Type::Array(Box::new(Type::Integer(IntegerKind::INT)));
    let values = DropBinding {
        name: "values".to_owned(),
        type_: array_type.clone(),
        span: span(),
        path: Vec::new(),
    };
    let program = Program {
        enums: vec![],
        structs: vec![],
        foreign_functions: Vec::new(),
        exported_functions: Vec::new(),
        library_mode: false,
        functions: vec![
            Function {
                name: "read".to_owned(),
                parameters: vec![],
                return_type: Type::Integer(IntegerKind::INT),
                throws_type: Some(Type::BoundsError),
                body: vec![
                    Statement::Binding {
                        name: "values".to_owned(),
                        mutable: false,
                        async_child: false,
                        type_: array_type.clone(),
                        value: Expression {
                            kind: ExpressionKind::ArrayLiteral(vec![Expression {
                                kind: ExpressionKind::IntegerLiteral("1".to_owned()),
                                type_: Type::Integer(IntegerKind::INT),
                                ownership: ValueOwnership::Owned,
                                span: span(),
                            }]),
                            type_: array_type,
                            ownership: ValueOwnership::Owned,
                            span: span(),
                        },
                        span: span(),
                    },
                    Statement::Return {
                        value: Some(Expression {
                            kind: ExpressionKind::Try {
                                expression: Box::new(Expression {
                                    kind: ExpressionKind::Subscript {
                                        target: Box::new(Expression {
                                            kind: ExpressionKind::Identifier("values".to_owned()),
                                            type_: Type::Array(Box::new(Type::Integer(
                                                IntegerKind::INT,
                                            ))),
                                            ownership: ValueOwnership::Borrowed,
                                            span: span(),
                                        }),
                                        index: Box::new(Expression {
                                            kind: ExpressionKind::IntegerLiteral("2".to_owned()),
                                            type_: Type::Integer(IntegerKind::INT),
                                            ownership: ValueOwnership::Owned,
                                            span: span(),
                                        }),
                                    },
                                    type_: Type::Integer(IntegerKind::INT),
                                    ownership: ValueOwnership::Owned,
                                    span: span(),
                                }),
                                error_drops: vec![values.clone()],
                            },
                            type_: Type::Integer(IntegerKind::INT),
                            ownership: ValueOwnership::Owned,
                            span: span(),
                        }),
                        drops: vec![values],
                        span: span(),
                    },
                ],
                span: span(),
            },
            Function {
                name: "main".to_owned(),
                parameters: vec![],
                return_type: Type::Unit,
                throws_type: None,
                body: vec![],
                span: span(),
            },
        ],
    };

    let llvm = emit(&program).expect("valid module emits");
    let read_function = llvm
        .split("define { i1, ptr, i64 } @ashe_read()")
        .nth(1)
        .expect("read function is emitted")
        .split("\n}\n")
        .next()
        .expect("read function has a closing brace");
    assert_eq!(
        read_function.matches("call void @ashe_drop_0(ptr").count(),
        1
    );
    let bounds_error = read_function
        .find("bounds.error")
        .expect("subscript has a trap block");
    let trap = read_function
        .find("call void @llvm.trap()")
        .expect("invalid subscripts trap in every build profile");
    let cleanup = read_function
        .find("call void @ashe_drop_0(ptr")
        .expect("return path drops the local array");
    assert!(bounds_error < trap);
    assert!(cleanup > trap);
}
