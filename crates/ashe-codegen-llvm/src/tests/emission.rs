use super::*;

#[test]
fn reference_count_retain_guards_signed_overflow() {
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
            body: vec![],
            span: span(),
        }],
    };

    let llvm = emit(&program).expect("empty main emits a valid module");
    assert_eq!(
        llvm.matches("%overflow = icmp eq i64 %references, 9223372036854775807")
            .count(),
        2,
        "both array and string retains reject i64::MAX"
    );
    assert_eq!(
        llvm.matches("%invalid = icmp sle i64 %references, 0")
            .count(),
        4,
        "array and dynamic string reference counts must stay positive"
    );
}

#[test]
fn emits_printable_strings_and_float_literals() {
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
            body: vec![
                Statement::Expression(Expression {
                    kind: ExpressionKind::Call {
                        function: "print".to_owned(),
                        arguments: vec![Expression {
                            kind: ExpressionKind::StringLiteral("\"Hello, Ashe!\"".to_owned()),
                            type_: Type::String,
                            ownership: ValueOwnership::Owned,
                            span: span(),
                        }],
                    },
                    type_: Type::Unit,
                    ownership: ValueOwnership::Owned,
                    span: span(),
                }),
                Statement::Expression(Expression {
                    kind: ExpressionKind::Call {
                        function: "print".to_owned(),
                        arguments: vec![Expression {
                            kind: ExpressionKind::FloatLiteral("0.1".to_owned()),
                            type_: Type::Float64,
                            ownership: ValueOwnership::Owned,
                            span: span(),
                        }],
                    },
                    type_: Type::Unit,
                    ownership: ValueOwnership::Owned,
                    span: span(),
                }),
            ],
            span: span(),
        }],
    };
    let llvm = emit(&program).expect("valid module emits");
    assert_eq!(emit(&program).expect("same module emits again"), llvm);
    assert!(llvm.contains("@printf(ptr @.ashe.str."));
    assert!(llvm.contains("0x3FB999999999999A"));
    assert!(llvm.contains("define i32 @main()"));
}
