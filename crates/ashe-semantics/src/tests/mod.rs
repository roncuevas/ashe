mod recording;
mod unary_precedence;

use ashe_ast::{ExpressionKind, Statement};
use ashe_parser::parse;

use super::{SemanticErrorKind, Type, analyze};

fn analyze_source(source: &str) -> Result<super::Analysis, Vec<super::SemanticError>> {
    let program = parse(source).expect("test source should parse");
    analyze(source, &program)
}

#[test]
fn copy_parameters_require_copyable_types_and_copyable_generic_bounds() {
    analyze_source(
        "struct Box { values: Array<String> } fn duplicate<T: Copyable>(value: copy T) -> T { return value } fn main() { var values = [\"x\"] const box = Box(values: values) const result = duplicate(box) }",
    )
    .expect("Copyable is structural for arrays and aggregates and can constrain generic copies");
    analyze_source(
        "fn update(values: borrow mutable Array<Int>, snapshot: copy Array<Int>) {} fn main() { var values = [1] update(values, values) }",
    )
    .expect("a copy argument is independent of a mutable borrow of its source");

    let errors =
        analyze_source("fn duplicate<T>(value: copy T) -> T { return value } fn main() {}")
            .expect_err("a generic copy parameter must declare its Copyable requirement");
    assert!(errors.iter().any(|error| {
        matches!(
            &error.kind,
            SemanticErrorKind::TypeDoesNotConform { protocol, .. } if protocol == "Copyable"
        )
    }));
    analyze_source("fn inspect(value: borrow String) {} fn main() {}")
        .expect("explicit immutable borrow matches the default mode");
}

#[test]
fn immutable_borrows_can_alias_at_one_call() {
    analyze_source(
        "fn inspect(explicit: borrow String, implicit: String) {} fn main() { const value = \"shared\" inspect(value, value) }",
    )
    .expect("explicit and default immutable borrows may share the same source");
}

#[test]
fn call_argument_borrows_remain_active_while_later_arguments_are_evaluated() {
    for source in [
        r#"fn consume(value: own String) {}
fn unsafeAlias(view: borrow String, owner: own String) {
    consume(owner)
    print(view)
}
fn main() {
    const value = "managed-\(42)"
    unsafeAlias(value, value)
}"#,
        r#"fn consume(value: own String) -> Int { return 0 }
fn observe(view: borrow String, later: Int) { print(view) }
fn main() {
    const value = "managed-\(42)"
    observe(value, consume(value))
}"#,
        r#"fn consume(value: own String) {} fn observe(view: borrow mutable String, owner: own String) {} fn main() { var value = "shared" observe(value, value) }"#,
        r#"fn consume(value: own String) {} fn relay(view: borrow String, later: Int) {} fn main() { const value = "shared" relay(value, consume(value)) }"#,
        r#"fn mutate(value: borrow mutable String) -> Int { return 0 } fn observe(view: borrow String, later: Int) {} fn main() { var value = "shared" observe(value, mutate(value)) }"#,
        r#"struct Holder { text: String } fn mutate(value: borrow mutable Holder) -> Int { return 0 } fn observe(view: borrow String, later: Int) {} fn main() { var holder = Holder(text: "shared") observe(holder.text, mutate(holder)) }"#,
        "fn mutate(values: borrow mutable Array<Int>) -> Int { values.append(2) return 0 } fn observe(view: borrow Int, later: Int) {} fn main() { var values = [1] observe(values[0], mutate(values)) }",
    ] {
        let errors = analyze_source(source)
            .expect_err("a later move or mutation cannot invalidate an earlier argument borrow");
        assert!(
            errors.iter().any(|error| matches!(
                &error.kind,
                SemanticErrorKind::MoveWhileBorrowed(_)
                    | SemanticErrorKind::MutationWhileBorrowed(_)
                    | SemanticErrorKind::OverlappingMutableBorrow(_)
            )),
            "expected a borrow-liveness diagnostic, got {errors:?}"
        );
    }
}

#[test]
fn independent_and_copied_later_arguments_remain_valid_with_a_borrow() {
    for source in [
        r#"fn consume(value: own String) -> Int { return 0 } fn observe(view: borrow String, later: Int) {} fn main() { const first = "first" const second = "second" observe(first, consume(second)) }"#,
        r#"fn consume(value: own String) -> Int { return 0 } fn observe(view: borrow String, later: Int) {} fn main() { const value = "first" observe(value, consume("temporary")) }"#,
        r#"fn observe(view: borrow String, snapshot: copy String) {} fn main() { const value = "shared" observe(value, value) }"#,
        r#"fn observe(view: borrow String, snapshot: String) {} fn main() { const value = "shared" observe(value, value) }"#,
        r#"fn fail() throws ConversionError -> Int { return try Int(1.5) } fn observe(view: borrow String, later: Int) {} fn main() { const value = "shared" do { observe(value, try fail()) } catch error { print(value) } }"#,
    ] {
        analyze_source(source).expect("independent, copied, and throwing arguments remain valid");
    }
}

#[test]
fn task_capture_bodies_use_an_isolated_borrow_context() {
    for source in [
        r#"fn consume(value: own String) {} fn observe(value: borrow String, later: Int) {} fn main() { const value = "copied" observe(value, unsafe { taskgroup { task { consume(value) } } 0 }) }"#,
        r#"fn consume(value: own String) {} fn observe(value: borrow String, later: Int) {} fn main() { const value = "copied" observe(value, unsafe { taskgroup { task { taskgroup { task { consume(value) } } } } 0 }) }"#,
        r#"fn fail() throws ConversionError -> Int { return try Int(1.5) } fn consume(value: own String, later: Int) throws ConversionError {} fn observe(value: borrow String, later: Int) {} fn main() { const value = "copied" do { observe(value, unsafe { taskgroup { task { try consume(value, try fail()) } } 0 }) } catch error {} }"#,
    ] {
        analyze_source(source)
            .expect("independent Copyable task captures use task-local ownership");
    }

    let source = r#"async fn make() {} fn observe<T>(value: borrow T, later: Int) {} fn main() { const value = make() observe(value, unsafe { taskgroup { task { await value } } 0 }) }"#;
    let errors = analyze_source(source)
        .expect_err("an owned task capture cannot move a borrowed outer value");
    assert!(
        errors.iter().any(|error| matches!(
            &error.kind,
            SemanticErrorKind::MoveWhileBorrowed(name) if name == "value"
        )),
        "expected the capture transfer to preserve the outer borrow, got {errors:?}"
    );

    let source = r#"fn consume(value: own String) -> Int { return 0 } fn observe(value: borrow String, first: Int, later: Int) {} fn main() { const value = "copied" observe(value, unsafe { taskgroup { task { print(value) } } 0 }, consume(value)) }"#;
    let errors = analyze_source(source)
        .expect_err("an outer borrow must be restored after task-body analysis");
    assert!(
        errors.iter().any(|error| matches!(
            &error.kind,
            SemanticErrorKind::MoveWhileBorrowed(name) if name == "value"
        )),
        "expected the later outer argument to see its borrow, got {errors:?}"
    );

    let source = r#"fn consume(value: own String) {} fn main() { const value = "moved" consume(value) taskgroup { task { print(value) } } }"#;
    let errors =
        analyze_source(source).expect_err("a Copyable task capture must read a live source");
    assert!(
        errors.iter().any(|error| matches!(
            &error.kind,
            SemanticErrorKind::UseAfterMove(name) if name == "value"
        )),
        "expected the capture copy to observe the moved state, got {errors:?}"
    );
}

#[test]
fn if_const_shadowing_masks_only_the_shadowed_outer_borrow() {
    let source = r#"fn consume(value: own String) { print(value) } fn observe(value: borrow String, later: Int) { print(value) } fn main() { const value = "outer" const other: String? = "inner" observe(value, unsafe { if const value = other { consume(value) } 0 }) }"#;
    analyze_source(source)
        .expect("the shadowed Copyable binding is independent of the outer borrow");

    let source = r#"fn consume(value: own String) -> Int { return 0 } fn observe(value: borrow String, later: Int) {} fn main() { const value = "outer" const other: String? = "inner" observe(value, unsafe { if const value = other { consume(value) } consume(value) 0 }) }"#;
    let errors =
        analyze_source(source).expect_err("the outer borrow remains active after the shadow scope");
    assert!(
        errors.iter().any(|error| matches!(
            &error.kind,
            SemanticErrorKind::MoveWhileBorrowed(name) if name == "value"
        )),
        "expected the outer borrow to be restored after shadowing, got {errors:?}"
    );
}

#[test]
fn loop_and_catch_shadowing_mask_only_the_scoped_borrow() {
    let loop_case = r#"fn inspect(value: borrow Int) {} fn observe(value: borrow mutable String, later: Int) {} fn main() { var value = "outer" observe(value, unsafe { for value in 0..<1 { inspect(value) } 0 }) }"#;
    analyze_source(loop_case)
        .expect("the loop Int is independent of the outer mutable String borrow");

    let catch_case = r#"enum Failure { case failed } fn fail() throws Failure -> Int { throw Failure.failed() } fn consume_error<T>(value: own T) {} fn observe<T: Copyable>(value: borrow String, later: copy T) {} fn main() { const value = "outer" observe(value, unsafe { do { const result = try fail() } catch value { consume_error(value) } }) }"#;
    analyze_source(catch_case).expect("the caught error is independent of the outer String borrow");

    for source in [
        r#"fn inspect(value: borrow Int) {} fn consume(value: own String) {} fn observe(value: borrow mutable String, later: Int) {} fn main() { var value = "outer" observe(value, unsafe { for value in 0..<1 { inspect(value) } consume(value) 0 }) }"#,
        r#"enum Failure { case failed } fn fail() throws Failure -> Int { throw Failure.failed() } fn consume_error<T>(value: own T) {} fn consume_text(value: own String) {} fn observe<T: Copyable>(value: borrow String, later: copy T) {} fn main() { const value = "outer" observe(value, unsafe { do { const result = try fail() } catch value { consume_error(value) } consume_text(value) 0 }) }"#,
    ] {
        let errors = analyze_source(source)
            .expect_err("the outer borrow remains active after the shadowing scope");
        assert!(
            errors.iter().any(|error| matches!(
                &error.kind,
                SemanticErrorKind::MoveWhileBorrowed(name) if name == "value"
            )),
            "expected the outer borrow to be restored after shadowing, got {errors:?}"
        );
    }
}

#[test]
fn collection_loop_shadowing_masks_only_the_scoped_borrow() {
    let source = r#"fn inspect(value: borrow Int) {} fn observe(value: borrow mutable String, later: Int) {} fn main() { var value = "original" observe(value, unsafe { for value in [1, 2] { inspect(value) } 0 }) }"#;
    analyze_source(source)
        .expect("the collection-loop Int is independent of the outer mutable String borrow");

    let source = r#"fn inspect(value: borrow Int) {} fn consume(value: own String) {} fn observe(value: borrow mutable String, later: Int) {} fn main() { var value = "original" observe(value, unsafe { for value in [1, 2] { inspect(value) } consume(value) 0 }) }"#;
    let errors = analyze_source(source)
        .expect_err("the outer borrow remains active after the collection loop");
    assert!(
        errors.iter().any(|error| matches!(
            &error.kind,
            SemanticErrorKind::MoveWhileBorrowed(name) if name == "value"
        )),
        "expected the outer borrow to be restored after the loop, got {errors:?}"
    );
}

#[test]
fn switch_payload_binding_scope_respects_existing_duplicate_rule() {
    let source = r#"enum Packet { case number(Int) } fn inspect(value: borrow Int) {} fn observe(value: borrow mutable String, later: Int) {} fn main() { var value = "original" const packet = Packet.number(1) observe(value, unsafe { switch packet { case .number(number): inspect(number)  } 0 }) }"#;
    analyze_source(source).expect(
        "a distinct switch payload binding is independent of the outer mutable String borrow",
    );

    let source = r#"enum Packet { case number(Int) } fn inspect(value: borrow Int) {} fn observe(value: borrow mutable String, later: Int) {} fn main() { var value = "original" const packet = Packet.number(1) observe(value, unsafe { switch packet { case .number(value): inspect(value)  } 0 }) }"#;
    let errors =
        analyze_source(source).expect_err("switch payloads cannot shadow an existing binding");
    assert!(
        errors.iter().any(|error| matches!(
            &error.kind,
            SemanticErrorKind::DuplicateName(name) if name == "value"
        )),
        "expected switch binding collision to be rejected, got {errors:?}"
    );
}

#[test]
fn mutable_borrow_parameters_can_mutate_and_be_reborrowed() {
    analyze_source(
        "struct Counter { value: Int } fn increment(value: borrow mutable Counter) { value.value = value.value + 1 } fn relay(value: borrow mutable Counter) { increment(value) } fn main() { var counter = Counter(value: 0) relay(counter) }",
    )
    .expect("a mutable borrow grants mutation for the call and may be reborrowed");
}

#[test]
fn mutable_borrow_requires_a_var_whole_binding_and_exclusive_call_arguments() {
    for (source, expected) in [
        (
            "struct Counter { value: Int } fn increment(value: borrow mutable Counter) {} fn main() { const counter = Counter(value: 0) increment(counter) }",
            SemanticErrorKind::MutableBorrowRequiresMutableBinding,
        ),
        (
            "struct Counter { value: Int } fn increment(value: borrow mutable Counter) {} fn main() { increment(Counter(value: 0)) }",
            SemanticErrorKind::MutableBorrowRequiresWholeBinding,
        ),
        (
            "struct Counter { value: Int } struct Holder { counter: Counter } fn increment(value: borrow mutable Counter) {} fn main() { var holder = Holder(counter: Counter(value: 0)) increment(holder.counter) }",
            SemanticErrorKind::MutableBorrowRequiresWholeBinding,
        ),
        (
            "struct Counter { value: Int } fn increment(value: borrow mutable Counter) {} fn main() { var values = [Counter(value: 0)] increment(values[0]) }",
            SemanticErrorKind::MutableBorrowRequiresWholeBinding,
        ),
        (
            "struct Counter { value: Int } fn update(value: borrow mutable Counter, other: Counter) {} fn main() { var counter = Counter(value: 0) update(counter, counter) }",
            SemanticErrorKind::OverlappingMutableBorrow("counter".to_owned()),
        ),
        (
            "struct Counter { value: Int } fn update(value: borrow mutable Counter, other: Int) {} fn main() { var counter = Counter(value: 0) update(counter, counter.value) }",
            SemanticErrorKind::OverlappingMutableBorrow("counter".to_owned()),
        ),
    ] {
        let errors =
            analyze_source(source).expect_err("invalid mutable borrowing must be rejected");
        assert!(errors.iter().any(|error| error.kind == expected));
    }
}

#[test]
fn own_arguments_move_whole_bindings_and_reject_later_reads() {
    let errors = analyze_source(
        "fn consume(value: own String) {} fn main() { const text = \"owned\" consume(text) print(text) }",
    )
    .expect_err("a moved value cannot be read again");
    assert!(errors.iter().any(|error| {
        matches!(&error.kind, SemanticErrorKind::UseAfterMove(name) if name == "text")
    }));
}

#[test]
fn own_arguments_reject_partial_moves_and_track_branch_joins() {
    for source in [
        "fn consume(value: own String) {} fn main() { const pair = (\"left\", \"right\") consume(pair.0) }",
        "struct Holder { text: String } fn consume(value: own String) {} fn main() { const holder = Holder(text: \"field\") consume(holder.text) }",
        "fn consume(value: own String) {} fn main() { var values = [\"element\"] consume(values[0]) }",
    ] {
        let partial = analyze_source(source).expect_err("partial moves are not supported");
        assert!(
            partial
                .iter()
                .any(|error| { matches!(error.kind, SemanticErrorKind::PartialMoveUnsupported) })
        );
    }

    let joined = analyze_source(
        "fn consume(value: own String) {} fn main() { const text = \"owned\" if true { consume(text) } print(text) }",
    )
    .expect_err("a value moved on one branch may not be used after the join");
    assert!(joined.iter().any(|error| {
        matches!(&error.kind, SemanticErrorKind::MaybeMoved(name) if name == "text")
    }));
}

#[test]
fn moved_mutable_binding_can_be_reinitialized() {
    analyze_source(
        "fn consume(value: own String) {} fn main() { var text = \"first\" consume(text) text = \"second\" print(text) }",
    )
    .expect("a moved mutable binding can be assigned a new value");
}

#[test]
fn borrowed_parameters_cannot_be_transferred_to_owned_parameters() {
    let errors = analyze_source(
        "fn consume(value: own String) {} fn relay(value: String) { consume(value) } fn main() {}",
    )
    .expect_err("a borrowed parameter cannot be transferred out of its call region");
    assert!(errors.iter().any(|error| {
        matches!(&error.kind, SemanticErrorKind::CannotMoveBorrowed(name) if name == "value")
    }));
}

#[test]
fn moved_binding_cannot_be_used_as_a_member_call_receiver() {
    let errors = analyze_source(
        "fn consume(values: own Array<Int>) {} fn main() { var values = [1] consume(values) values.append(2) }",
    )
    .expect_err("a moved binding cannot be used as an array receiver");
    assert!(errors.iter().any(|error| {
        matches!(&error.kind, SemanticErrorKind::UseAfterMove(name) if name == "values")
    }));
}

#[test]
fn loop_exit_joins_moved_and_available_states() {
    let errors = analyze_source(
        "fn consume(value: own String) {} fn main() { var text = \"x\" while true { consume(text) break } print(text) }",
    )
    .expect_err("a loop may execute zero times, so its moved binding is maybe moved");
    assert!(errors.iter().any(|error| {
        matches!(&error.kind, SemanticErrorKind::MaybeMoved(name) if name == "text")
    }));
}

#[test]
fn loop_back_edges_reject_reusing_a_value_moved_on_an_earlier_iteration() {
    for body in ["consume(text)", "consume(text) continue"] {
        let source = format!(
            "fn consume(value: own String) {{}} fn main() {{ var text = \"x\" while true {{ {body} }} print(text) }}"
        );
        let errors = analyze_source(&source)
            .expect_err("a loop back edge can reach a later iteration with text already moved");
        assert!(errors.iter().any(|error| {
            matches!(
                &error.kind,
                SemanticErrorKind::UseAfterMove(name) | SemanticErrorKind::MaybeMoved(name)
                    if name == "text"
            )
        }));
    }
}

#[test]
fn range_loop_joins_normal_iteration_moves_with_the_zero_iteration_path() {
    let errors = analyze_source(
        "fn consume(value: own String) {} fn main() { var text = \"x\" for index in 0..<3 { consume(text) } print(text) }",
    )
    .expect_err("the range may run zero times or move text before it exits");
    assert!(errors.iter().any(|error| {
        matches!(&error.kind, SemanticErrorKind::MaybeMoved(name) if name == "text")
    }));
}

#[test]
fn range_loop_rechecks_conditional_reads_on_later_iterations() {
    let errors = analyze_source(
        "fn consume(value: own String) {} fn main() { var text = \"x\" for index in 0..<3 { if index > 0 { print(text) } consume(text) } }",
    )
    .expect_err("the second iteration can read text after the first iteration moved it");
    assert!(errors.iter().any(|error| {
        matches!(
            &error.kind,
            SemanticErrorKind::UseAfterMove(name) | SemanticErrorKind::MaybeMoved(name)
                if name == "text"
        )
    }));
}

#[test]
fn returning_branch_does_not_taint_fallthrough_move_state() {
    analyze_source(
        "fn consume(value: own String) {} fn main() { var text = \"x\" if true { consume(text) return } print(text) }",
    )
    .expect("the branch that moved text returns, so only the available path reaches print");
}

#[test]
fn all_returning_branches_do_not_create_a_fallthrough_path() {
    analyze_source(
        "fn consume(value: own String) {} fn main() { const text = \"x\" if true { consume(text) return } else { consume(text) return } print(text) }",
    )
    .expect("each branch transfers text and returns, so unreachable code adds no read error");
}

#[test]
fn catch_paths_observe_moves_before_a_later_throwing_expression() {
    let errors = analyze_source(
        "fn consume(value: own String, count: Int) {} fn fail() throws ConversionError -> Int { return try Int(1.5) } fn main() { const text = \"x\" do { consume(text, try fail()) } catch error { print(text) } }",
    )
    .expect_err("the catch path sees that the first argument already moved the value");
    assert!(errors.iter().any(|error| {
        matches!(&error.kind, SemanticErrorKind::UseAfterMove(name) if name == "text")
    }));
}

#[path = "aggregates.rs"]
mod aggregates;
#[path = "basics.rs"]
mod basics;
mod bitwise_and_shifts;
#[path = "expressions_and_control_flow.rs"]
mod expressions_and_control_flow;
#[path = "ffi.rs"]
mod ffi;
#[path = "functions_and_errors.rs"]
mod functions_and_errors;
mod generic_aggregate_context;
mod generic_call_context;
mod generic_declarations;
mod generic_expansion;
mod generic_field_reads;
mod generic_positions;
mod generic_struct_constructors;
mod generic_struct_contexts;
mod generic_struct_identity;
#[path = "generics_protocols.rs"]
mod generics_protocols;
mod integer_kinds;
mod specialization_identity;
