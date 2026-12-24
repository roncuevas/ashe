use super::*;
use ashe_ir::IntegerKind;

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
                    scalar_parameter("lhs", Type::Integer(IntegerKind::INT)),
                    scalar_parameter("rhs", Type::Integer(IntegerKind::INT)),
                ],
                return_type: Type::Integer(IntegerKind::INT),
                throws_type: None,
                body: vec![Statement::Return {
                    value: Some(Expression {
                        kind: ExpressionKind::Call {
                            function: "c_add".to_owned(),
                            arguments: vec![
                                Expression {
                                    kind: ExpressionKind::Identifier("lhs".to_owned()),
                                    type_: Type::Integer(IntegerKind::INT),
                                    ownership: ValueOwnership::Borrowed,
                                    span: source_span,
                                },
                                Expression {
                                    kind: ExpressionKind::Identifier("rhs".to_owned()),
                                    type_: Type::Integer(IntegerKind::INT),
                                    ownership: ValueOwnership::Borrowed,
                                    span: source_span,
                                },
                            ],
                        },
                        type_: Type::Integer(IntegerKind::INT),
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
                span: source_span,
                symbol: "c_add".to_owned(),
                library: "math".to_owned(),
                parameters: vec![
                    scalar_parameter("lhs", Type::Integer(IntegerKind::INT)),
                    scalar_parameter("rhs", Type::Integer(IntegerKind::INT)),
                ],
                return_type: Type::Integer(IntegerKind::INT),
                abi: ashe_ir::ForeignAbi::C,
                throws_type: None,
                status_errors: Vec::new(),
                unknown_status_error: None,
            },
            ashe_ir::ForeignFunction {
                name: "c_scale".to_owned(),
                span: source_span,
                symbol: "c_scale".to_owned(),
                library: "math".to_owned(),
                parameters: vec![scalar_parameter("value", Type::Float64)],
                return_type: Type::Float64,
                abi: ashe_ir::ForeignAbi::C,
                throws_type: None,
                status_errors: Vec::new(),
                unknown_status_error: None,
            },
            ashe_ir::ForeignFunction {
                name: "c_flush".to_owned(),
                span: source_span,
                symbol: "c_flush".to_owned(),
                library: "math".to_owned(),
                parameters: Vec::new(),
                return_type: Type::Unit,
                abi: ashe_ir::ForeignAbi::C,
                throws_type: None,
                status_errors: Vec::new(),
                unknown_status_error: None,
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

#[test]
fn emits_internal_string_adapter_calls_with_typed_status_conversion_and_cleanup() {
    let source_span = span();
    let error_type = Type::Enum("AdapterError".to_owned());
    let input = Expression {
        kind: ExpressionKind::Identifier("input".to_owned()),
        type_: Type::String,
        ownership: ValueOwnership::Borrowed,
        span: source_span,
    };
    let program = Program {
        enums: vec![Enum {
            name: "AdapterError".to_owned(),
            cases: vec![
                "invalidArgument",
                "invalidUtf8",
                "lengthOutOfRange",
                "unknownFailure",
            ]
            .into_iter()
            .map(|name| EnumCase {
                name: name.to_owned(),
                payload_types: Vec::new(),
            })
            .collect(),
        }],
        structs: Vec::new(),
        functions: vec![
            Function {
                name: "normalizeDocument".to_owned(),
                parameters: vec![Parameter {
                    name: "input".to_owned(),
                    ownership: ParameterOwnership::Borrow,
                    type_: Type::String,
                    span: source_span,
                }],
                return_type: Type::String,
                throws_type: Some(error_type.clone()),
                body: vec![Statement::Return {
                    value: Some(Expression {
                        kind: ExpressionKind::Call {
                            function: "normalizeRust".to_owned(),
                            arguments: vec![input],
                        },
                        type_: Type::String,
                        ownership: ValueOwnership::Owned,
                        span: source_span,
                    }),
                    drops: Vec::new(),
                    span: source_span,
                }],
                span: source_span,
            },
            Function {
                name: "main".to_owned(),
                parameters: Vec::new(),
                return_type: Type::Unit,
                throws_type: None,
                body: Vec::new(),
                span: source_span,
            },
        ],
        foreign_functions: vec![ashe_ir::ForeignFunction {
            name: "normalizeRust".to_owned(),
            span: source_span,
            symbol: "adapter_normalize".to_owned(),
            library: "adapter".to_owned(),
            parameters: vec![Parameter {
                name: "input".to_owned(),
                ownership: ParameterOwnership::Borrow,
                type_: Type::String,
                span: source_span,
            }],
            return_type: Type::String,
            abi: ashe_ir::ForeignAbi::AsheString,
            throws_type: Some(error_type),
            status_errors: vec![
                ashe_ir::ForeignStatusError {
                    status: 1,
                    case: "invalidArgument".to_owned(),
                },
                ashe_ir::ForeignStatusError {
                    status: 2,
                    case: "invalidUtf8".to_owned(),
                },
                ashe_ir::ForeignStatusError {
                    status: 3,
                    case: "lengthOutOfRange".to_owned(),
                },
            ],
            unknown_status_error: Some("unknownFailure".to_owned()),
        }],
        exported_functions: Vec::new(),
        library_mode: false,
    };
    let llvm = emit(&program).expect("generated String adapter call emits LLVM");
    assert!(llvm.contains("declare i32 @adapter_normalize(ptr, i64, ptr, ptr)"));
    assert!(llvm.contains("declare void @adapter_normalize_release(ptr, i64)"));
    assert!(llvm.contains("call i32 @adapter_normalize(ptr"));
    assert!(llvm.contains("call void @adapter_normalize_release(ptr"));
    let adapter_call = llvm
        .find("call i32 @adapter_normalize(ptr")
        .expect("adapter call is emitted");
    let function_start = llvm[..adapter_call]
        .rfind("\ndefine ")
        .map_or(0, |index| index + 1);
    let function_end = llvm[adapter_call..]
        .find("\ndefine ")
        .map_or(llvm.len(), |index| adapter_call + index);
    let adapter_function = &llvm[function_start..function_end];
    let release_position = adapter_function
        .find("call void @adapter_normalize_release(ptr")
        .expect("adapter output is released");
    let descriptor_position = adapter_function
        .find("call ptr @ashe_make_string(ptr")
        .expect("Ashe String descriptor is constructed");
    assert!(
        release_position < descriptor_position,
        "producer buffer must be released before Ashe allocation can fail"
    );
    assert!(llvm.contains("AdapterError.invalidArgument"));
    assert!(llvm.contains("AdapterError.invalidUtf8"));
    assert!(llvm.contains("AdapterError.lengthOutOfRange"));
    assert!(llvm.contains("AdapterError.unknownFailure"));
    assert!(llvm.contains("@__ashe_ffi_utf8_validate"));

    let directory = std::env::temp_dir().join(format!("ashe-ffi-ir-{}", std::process::id()));
    std::fs::create_dir_all(&directory).expect("create LLVM IR check directory");
    let ir_path = directory.join("adapter.ll");
    let object_path = directory.join("adapter.o");
    std::fs::write(&ir_path, llvm).expect("write adapter LLVM IR");
    let clang = std::process::Command::new("clang")
        .args(["-Wno-override-module", "-c"])
        .arg(&ir_path)
        .arg("-o")
        .arg(&object_path)
        .output()
        .expect("run Clang on generated adapter IR");
    assert!(
        clang.status.success(),
        "Clang rejected generated adapter IR: {}",
        String::from_utf8_lossy(&clang.stderr)
    );
    std::fs::remove_dir_all(directory).expect("remove LLVM IR check directory");
}

#[test]
fn emits_a_validated_length_delimited_string_export_and_owned_release_symbol() {
    let source_span = span();
    let program = Program {
        enums: Vec::new(),
        structs: Vec::new(),
        functions: vec![Function {
            name: "transform".to_owned(),
            parameters: vec![Parameter {
                name: "input".to_owned(),
                ownership: ParameterOwnership::Borrow,
                type_: Type::String,
                span: source_span,
            }],
            return_type: Type::String,
            throws_type: None,
            body: vec![Statement::Return {
                value: Some(Expression {
                    kind: ExpressionKind::StringLiteral("ok".to_owned()),
                    type_: Type::String,
                    ownership: ValueOwnership::Owned,
                    span: source_span,
                }),
                drops: Vec::new(),
                span: source_span,
            }],
            span: source_span,
        }],
        foreign_functions: Vec::new(),
        exported_functions: vec![ExportedFunction {
            function: "transform".to_owned(),
            symbol: "ashe_transform".to_owned(),
        }],
        library_mode: true,
    };
    let llvm = emit(&program).expect("String export emits LLVM IR");

    assert!(llvm.contains(
        "define dso_local i32 @ashe_transform(ptr %input_data, i64 %input_length, ptr %output_data_slot, ptr %output_length_slot)"
    ));
    assert!(llvm.contains("call i1 @__ashe_ffi_utf8_validate(ptr %input_data, i64 %input_length)"));
    assert!(llvm.contains("call ptr @ashe_impl_transform(ptr %owned.input)"));
    assert!(llvm.contains("define dso_local void @ashe_transform_release(ptr %data, i64 %length)"));
    assert!(llvm.contains("define internal i1 @__ashe_ffi_utf8_validate(ptr %data, i64 %length)"));
    assert!(!llvm.contains("define i32 @main()"));
}

#[test]
fn rejects_string_release_symbols_that_conflict_with_the_runtime() {
    let source_span = span();
    let program = Program {
        enums: Vec::new(),
        structs: Vec::new(),
        functions: vec![Function {
            name: "identity".to_owned(),
            parameters: vec![Parameter {
                name: "input".to_owned(),
                ownership: ParameterOwnership::Borrow,
                type_: Type::String,
                span: source_span,
            }],
            return_type: Type::String,
            throws_type: None,
            body: Vec::new(),
            span: source_span,
        }],
        foreign_functions: Vec::new(),
        exported_functions: vec![ExportedFunction {
            function: "identity".to_owned(),
            symbol: "ashe_string".to_owned(),
        }],
        library_mode: true,
    };
    let errors = emit(&program).expect_err("release symbol cannot shadow runtime glue");
    assert!(matches!(
        &errors[0].kind,
        CodegenErrorKind::FfiSymbolConflict(symbol) if symbol == "ashe_string_release"
    ));
    assert_eq!(errors[0].span, source_span);
}

#[test]
fn rejects_string_release_symbols_that_conflict_with_foreign_declarations() {
    let source_span = span();
    let program = Program {
        enums: Vec::new(),
        structs: Vec::new(),
        functions: vec![Function {
            name: "identity".to_owned(),
            parameters: vec![Parameter {
                name: "input".to_owned(),
                ownership: ParameterOwnership::Borrow,
                type_: Type::String,
                span: source_span,
            }],
            return_type: Type::String,
            throws_type: None,
            body: Vec::new(),
            span: source_span,
        }],
        foreign_functions: vec![ashe_ir::ForeignFunction {
            name: "release_buffer".to_owned(),
            span: source_span,
            symbol: "ashe_identity_release".to_owned(),
            library: "adapter".to_owned(),
            parameters: Vec::new(),
            return_type: Type::Unit,
            abi: ashe_ir::ForeignAbi::C,
            throws_type: None,
            status_errors: Vec::new(),
            unknown_status_error: None,
        }],
        exported_functions: vec![ExportedFunction {
            function: "identity".to_owned(),
            symbol: "ashe_identity".to_owned(),
        }],
        library_mode: true,
    };
    let errors = emit(&program).expect_err("generated release cannot shadow a foreign symbol");
    assert!(matches!(
        &errors[0].kind,
        CodegenErrorKind::FfiSymbolConflict(symbol) if symbol == "ashe_identity_release"
    ));
    assert_eq!(errors[0].span, source_span);
}
