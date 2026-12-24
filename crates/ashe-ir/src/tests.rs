use crate::IntegerKind;
use ashe_parser::parse;
use ashe_semantics::analyze;

use super::{
    AssignmentTarget, Enum, EnumCase, ExpressionKind, Program, Statement, Struct, StructField,
    Type, ValueOwnership, lower,
};

#[test]
fn preserves_async_function_and_await_in_typed_ir_without_emitting_sync_body() {
    let source = "async fn load() -> Int { return 42 } async fn consume() -> Int { const future = load() return await future } fn main() {}";
    let ast = parse(source).expect("async source parses");
    let analysis = analyze(source, &ast).expect("async source type checks");
    let ir = lower(&ast, &analysis).expect("async source lowers to typed IR");
    assert_eq!(
        ir.functions[1].return_type,
        Type::Future(Box::new(Type::Integer(IntegerKind::INT)), None)
    );
    let Statement::Return {
        value: Some(value), ..
    } = &ir.functions[1].body[1]
    else {
        panic!("expected awaited IR return");
    };
    let ExpressionKind::Await(future) = &value.kind else {
        panic!("await must survive typed lowering");
    };
    assert!(matches!(
        future.kind,
        ExpressionKind::Identifier(ref name) if name == "future"
    ));
}

#[test]
fn lowers_unsafe_block_body_and_final_value_into_the_expression_ir() {
    let source = "fn main() { const result = unsafe { const base = 20 base + 22 } print(result) }";
    let ast = parse(source).expect("unsafe block source parses");
    let analysis = analyze(source, &ast).expect("unsafe block source type checks");
    let ir = lower(&ast, &analysis).expect("unsafe block source lowers");
    let Statement::Binding { value, .. } = &ir.functions[0].body[0] else {
        panic!("expected result binding");
    };
    let ExpressionKind::UnsafeBlock { body, value, .. } = &value.kind else {
        panic!("expected unsafe block expression in IR");
    };
    assert_eq!(body.len(), 1);
    assert!(matches!(body[0], Statement::Binding { ref name, .. } if name == "base"));
    assert_eq!(
        value.as_deref().map(|value| &value.type_),
        Some(&Type::Integer(IntegerKind::INT))
    );
    assert!(value.is_some());
}

#[test]
fn moves_future_handle_when_await_transfers_noncopyable_output() {
    let source = "async fn load() -> Int { return 42 } async fn wrap<T>(value: own T) -> T { return value } async fn consume() { const inner = load() const outer = wrap(inner) const result = await outer } fn main() {}";
    let ast = parse(source).expect("async source parses");
    let analysis = analyze(source, &ast).expect("async source type checks");
    let ir = lower(&ast, &analysis).expect("async source lowers to typed IR");
    let consume = ir
        .functions
        .iter()
        .find(|function| function.name == "consume")
        .expect("consume function is present");
    let Statement::Binding { value, .. } = &consume.body[2] else {
        panic!("expected awaited result binding");
    };
    let ExpressionKind::Await(future) = &value.kind else {
        panic!("await must survive typed lowering");
    };
    assert!(matches!(
        future.kind,
        ExpressionKind::Move(ref moved)
            if matches!(moved.kind, ExpressionKind::Identifier(ref name) if name == "outer")
    ));
}

#[test]
fn lowers_taskgroup_and_async_child_markers_and_drops_the_future_handle() {
    let source = "async fn load() -> Int { return 42 } fn main() { taskgroup { async const result = load() const value = await result print(value) } }";
    let ast = parse(source).expect("async source parses");
    let analysis = analyze(source, &ast).expect("async source type checks");
    let ir = lower(&ast, &analysis).expect("structured task syntax lowers to typed IR");
    let main = ir
        .functions
        .iter()
        .find(|function| function.name == "main")
        .expect("main function is present");
    let [Statement::TaskGroup { body, .. }] = main.body.as_slice() else {
        panic!("taskgroup must survive lowering as a structured IR node");
    };
    assert!(matches!(
        body.first(),
        Some(Statement::Binding {
            name,
            async_child: true,
            type_: Type::Future(..),
            ..
        }) if name == "result"
    ));
    assert!(body.iter().any(|statement| matches!(
        statement,
        Statement::Drop {
            name,
            type_: Type::Future(..),
            ..
        } if name == "result"
    )));
}

#[test]
fn lowers_typed_program_with_control_flow_and_calls() {
    let source = "fn main() { const maybe: String? = nil const label = maybe ?? \"guest\" if const name = maybe { print(name) } else { while false { print(label) } } }";
    let ast = parse(source).expect("source parses");
    let analysis = analyze(source, &ast).expect("source type checks");
    let ir = lower(&ast, &analysis).expect("typed source lowers");
    let [main] = ir.functions.as_slice() else {
        panic!("expected main function");
    };
    let Statement::Binding { type_, value, .. } = &main.body[0] else {
        panic!("expected optional binding");
    };
    assert_eq!(*type_, Type::Optional(Box::new(Type::String)));
    assert_eq!(value.type_, Type::Optional(Box::new(Type::String)));
    let Statement::Binding { value, .. } = &main.body[1] else {
        panic!("expected coalesced binding");
    };
    assert!(matches!(value.kind, ExpressionKind::NilCoalescing { .. }));
    assert_eq!(value.type_, Type::String);
}

#[test]
fn erases_argument_labels_before_typed_ir() {
    let source = "fn sum(lhs left: Int, _ right: Int) -> Int { return left + right } fn main() { const result = sum(lhs: 20, 22) print(result) }";
    let ast = parse(source).expect("labeled source parses");
    let analysis = analyze(source, &ast).expect("labeled source type checks");
    let ir = lower(&ast, &analysis).expect("labeled source lowers");
    let main = ir
        .functions
        .iter()
        .find(|function| function.name == "main")
        .unwrap();
    let Statement::Binding { value, .. } = &main.body[0] else {
        panic!("expected result binding");
    };
    let ExpressionKind::Call {
        function,
        arguments,
    } = &value.kind
    else {
        panic!("expected positional IR call");
    };
    assert_eq!(function, "sum");
    assert_eq!(arguments.len(), 2);
}

#[test]
fn records_borrowed_and_owned_expression_values() {
    let source = "fn echo(values: Array<Int>) -> Array<Int> { return values } fn main() { const values = [1] const alias = values const returned = echo(alias) const pair = (returned, values) }";
    let ast = parse(source).expect("source parses");
    let analysis = analyze(source, &ast).expect("source type checks");
    let ir = lower(&ast, &analysis).expect("typed source lowers");
    let [echo, main] = ir.functions.as_slice() else {
        panic!("expected two functions");
    };
    let Statement::Return {
        value: Some(returned),
        ..
    } = &echo.body[0]
    else {
        panic!("expected returned parameter");
    };
    assert_eq!(returned.ownership, ValueOwnership::Owned);
    assert!(matches!(returned.kind, ExpressionKind::Retain(_)));

    let bindings = main
        .body
        .iter()
        .filter_map(|statement| match statement {
            Statement::Binding { value, .. } => Some(value),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(bindings.len(), 4);
    assert_eq!(
        main.body
            .iter()
            .filter(|statement| matches!(statement, Statement::Drop { .. }))
            .count(),
        4
    );
    let [literal, alias, call, tuple] = bindings.as_slice() else {
        panic!("expected four binding expressions");
    };
    assert_eq!(literal.ownership, ValueOwnership::Owned);
    assert_eq!(alias.ownership, ValueOwnership::Owned);
    assert!(matches!(alias.kind, ExpressionKind::Retain(_)));
    assert_eq!(call.ownership, ValueOwnership::Owned);
    assert_eq!(tuple.ownership, ValueOwnership::Owned);
    let ExpressionKind::TupleLiteral(elements) = &tuple.kind else {
        panic!("expected tuple literal");
    };
    assert!(
        elements
            .iter()
            .all(|element| matches!(element.kind, ExpressionKind::Retain(_)))
    );
}

#[test]
fn drops_loop_local_owners_before_break_and_continue() {
    let source = r#"
fn main() {
    for value in [1] {
        const beforeBreak = [value]
        break
    }
    for value in [2] {
        const beforeContinue = [value]
        continue
    }
}
"#;
    let ast = parse(source).expect("source parses");
    let analysis = analyze(source, &ast).expect("source type checks");
    let ir = lower(&ast, &analysis).expect("typed source lowers");
    let [main] = ir.functions.as_slice() else {
        panic!("expected main function");
    };

    let loops = main
        .body
        .iter()
        .filter_map(|statement| match statement {
            Statement::ForInCollection { body, .. } => Some(body),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(loops.len(), 2);

    for (body, owner, control) in [
        (loops[0], "beforeBreak", "break"),
        (loops[1], "beforeContinue", "continue"),
    ] {
        let drop_index = body.iter().position(
            |statement| matches!(statement, Statement::Drop { name, .. } if name == owner),
        );
        let control_index = body.iter().position(|statement| {
            matches!(
                (control, statement),
                ("break", Statement::Break { .. }) | ("continue", Statement::Continue { .. })
            )
        });
        assert!(drop_index.is_some(), "missing drop for {owner}");
        assert!(
            drop_index < control_index,
            "drop for {owner} must precede {control}"
        );
    }
}

#[test]
fn retains_borrowed_array_storage_inside_optional_and_struct_copies() {
    let source = "struct Box { values: Array<Int> } fn echo(value: Box) -> Box { return value } fn main() { const original = Box(values: [1]) const alias = original const optional: Box? = alias const selected = optional ?? alias const returned = echo(alias) }";
    let ast = parse(source).expect("source parses");
    let analysis = analyze(source, &ast).expect("source type checks");
    let ir = lower(&ast, &analysis).expect("typed source lowers");
    let [echo, main] = ir.functions.as_slice() else {
        panic!("expected two functions");
    };
    let Statement::Return {
        value: Some(value), ..
    } = &echo.body[0]
    else {
        panic!("expected a returned value");
    };
    assert!(matches!(value.kind, ExpressionKind::Retain(_)));

    let bindings = main
        .body
        .iter()
        .filter_map(|statement| match statement {
            Statement::Binding { value, .. } => Some(value),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(bindings.len(), 5);
    assert_eq!(
        main.body
            .iter()
            .filter(|statement| matches!(statement, Statement::Drop { .. }))
            .count(),
        5
    );
    let [_, alias, optional, selected, returned] = bindings.as_slice() else {
        panic!("expected five binding expressions");
    };
    assert!(matches!(alias.kind, ExpressionKind::Retain(_)));
    let ExpressionKind::OptionalSome(inner) = &optional.kind else {
        panic!("expected optional injection");
    };
    assert!(matches!(inner.kind, ExpressionKind::Retain(_)));
    let ExpressionKind::NilCoalescing { optional, fallback } = &selected.kind else {
        panic!("expected nil coalescing expression");
    };
    assert!(matches!(optional.kind, ExpressionKind::Retain(_)));
    assert!(matches!(fallback.kind, ExpressionKind::Retain(_)));
    assert!(matches!(returned.kind, ExpressionKind::Call { .. }));
}

#[test]
fn attaches_error_cleanup_to_try_and_places_return_drops_after_value_evaluation() {
    let source = r#"
fn readOwned(index: Int) throws ConversionError -> Int {
    const values = [10]
    return try Int(1.5)
}
fn main() {
    const outer = [1]
    do {
        const scoped = [2]
        print(try readOwned(4))
    } catch error {
        print(outer.count)
    }

}
"#;
    let ast = parse(source).expect("source parses");
    let analysis = analyze(source, &ast).expect("source type checks");
    let ir = lower(&ast, &analysis).expect("typed source lowers");
    let read_owned = ir
        .functions
        .iter()
        .find(|function| function.name == "readOwned")
        .expect("readOwned is lowered");
    let Statement::Return {
        value: Some(value),
        drops,
        ..
    } = &read_owned.body[1]
    else {
        panic!("expected return after local array binding");
    };
    assert_eq!(drops.len(), 1);
    assert_eq!(drops[0].name, "values");
    let ExpressionKind::Try { error_drops, .. } = &value.kind else {
        panic!("expected try expression");
    };
    assert_eq!(error_drops.len(), 1);
    assert_eq!(error_drops[0].name, "values");

    let main = ir
        .functions
        .iter()
        .find(|function| function.name == "main")
        .expect("main is lowered");
    let Statement::DoCatch {
        body, catch_body, ..
    } = &main.body[1]
    else {
        panic!("expected do/catch after outer array binding");
    };
    assert!(catch_body.iter().any(|statement| {
        matches!(
            statement,
            Statement::Drop {
                name,
                type_: Type::Error,
                ..
            } if name == "error"
        )
    }));
    let Statement::Binding { name, .. } = &body[0] else {
        panic!("expected scoped array binding");
    };
    let Statement::Expression(print_call) = &body[1] else {
        panic!("expected print expression with try");
    };
    let ExpressionKind::Call { arguments, .. } = &print_call.kind else {
        panic!("expected print call");
    };
    let ExpressionKind::Try { error_drops, .. } = &arguments[0].kind else {
        panic!("expected try around throwing call");
    };
    assert_eq!(error_drops.len(), 1);
    assert_eq!(error_drops[0].name, *name);
}

#[test]
fn records_active_owner_cleanup_for_throwing_array_element_assignment_value() {
    let source = r#"
fn failArray() throws ConversionError -> Array<Int> { return [try Int(1.5)] }
fn update(index: Int) throws ConversionError {
    var groups = [[1]]
    try groups[index] = failArray()
}
fn main() {}
"#;
    let ast = parse(source).expect("source parses");
    let analysis = analyze(source, &ast).expect("source type checks");
    let ir = lower(&ast, &analysis).expect("source lowers");
    let update = ir
        .functions
        .iter()
        .find(|function| function.name == "update")
        .expect("update is lowered");
    let Statement::Assignment {
        target,
        value,
        error_drops,
        is_try,
        ..
    } = &update.body[1]
    else {
        panic!("expected the array element assignment");
    };

    assert!(matches!(
        target,
        AssignmentTarget::ArrayElement { binding, .. } if binding == "groups"
    ));
    assert!(matches!(value.type_, Type::Array(_)));
    assert!(value.ownership == ValueOwnership::Owned);
    assert!(*is_try);
    assert_eq!(error_drops.len(), 1);
    assert_eq!(error_drops[0].name, "groups");
}

#[test]
fn records_old_array_fields_for_reassignment_drops() {
    let source = r#"
struct Box { values: Array<Int> }
fn main() {
    var box = Box(values: [1])
    box.values = [2]
    var values = [3]
    values = [4]
}
"#;
    let ast = parse(source).expect("source parses");
    let analysis = analyze(source, &ast).expect("source type checks");
    let ir = lower(&ast, &analysis).expect("typed source lowers");
    let main = ir
        .functions
        .iter()
        .find(|function| function.name == "main")
        .expect("main is lowered");
    let assignments = main
        .body
        .iter()
        .filter_map(|statement| match statement {
            Statement::Assignment { drops, .. } => Some(drops),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(assignments.len(), 2);
    assert_eq!(assignments[0].len(), 1);
    assert_eq!(assignments[0][0].name, "box");
    assert_eq!(assignments[0][0].path, ["values"]);
    assert_eq!(
        assignments[0][0].type_,
        Type::Array(Box::new(Type::Integer(IntegerKind::INT)))
    );
    assert_eq!(assignments[1].len(), 1);
    assert_eq!(assignments[1][0].name, "values");
    assert!(assignments[1][0].path.is_empty());
}

#[test]
fn detects_owned_storage_through_nominal_and_structural_types() {
    let program = Program {
        enums: vec![Enum {
            name: "Envelope".to_owned(),
            cases: vec![EnumCase {
                name: "payload".to_owned(),
                payload_types: vec![Type::Struct("Payload".to_owned())],
            }],
        }],
        structs: vec![Struct {
            name: "Payload".to_owned(),
            fields: vec![StructField {
                name: "items".to_owned(),
                type_: Type::Optional(Box::new(Type::Array(Box::new(Type::Integer(
                    IntegerKind::INT,
                ))))),
            }],
        }],
        foreign_functions: Vec::new(),
        exported_functions: Vec::new(),
        library_mode: false,
        functions: vec![],
    };

    assert!(
        program.contains_owned_storage(&Type::Array(Box::new(Type::Integer(IntegerKind::INT))))
    );
    assert!(program.contains_owned_storage(&Type::Tuple(vec![
        Type::Bool,
        Type::Enum("Envelope".to_owned()),
    ])));
    assert!(program.contains_owned_storage(&Type::String));
    assert!(program.contains_owned_storage(&Type::Error));
    assert!(!program.contains_owned_storage(&Type::Enum("Unknown".to_owned())));
}
