//! CORE-3c-3.4: generic struct instances in signatures, async and task bodies, and expression
//! statements. Signatures are validated in the budget context of their function (P4). The
//! positions blocked temporarily report `semantic.generic_position_unsupported` once per use.
//! Design: `docs/CORE_3C3_DESIGN.md` §16. Helpers filter only the declaration boundary, so
//! each result is the analysis result that the boundary would otherwise hide.

use super::generic_struct_identity::real_kinds;
use super::*;
use crate::analyzer::analyze_with_unique_instance_limit;
use crate::{GenericPosition, InstantiationLimit};

const MARKED: &str =
    "protocol Marker {} struct Box<T: Marker> { value: T } struct Plain { value: Int } ";
const BOX: &str = "struct Box<T> { value: T } struct A { v: Int } struct B { v: Int } struct C { v: Int } struct D { v: Int } ";

fn kinds(source: &str) -> Vec<SemanticErrorKind> {
    real_kinds(source)
}

/// Same as `kinds`, under a unique-instance limit, for the budget tests.
fn limited(source: &str, limit: usize) -> Vec<SemanticErrorKind> {
    let program = parse(source).expect("test source should parse");
    match analyze_with_unique_instance_limit(source, &program, limit) {
        Ok(_) => Vec::new(),
        Err(errors) => errors
            .into_iter()
            .map(|error| error.kind)
            .filter(|kind| {
                !matches!(
                    kind,
                    SemanticErrorKind::UnsupportedGenericDeclaration { .. }
                )
            })
            .collect(),
    }
}

fn constraint_count(kinds: &[SemanticErrorKind]) -> usize {
    kinds
        .iter()
        .filter(|kind| matches!(kind, SemanticErrorKind::TypeDoesNotConform { .. }))
        .count()
}

fn limit_count(kinds: &[SemanticErrorKind]) -> usize {
    kinds
        .iter()
        .filter(|kind| matches!(kind, SemanticErrorKind::InstantiationLimitExceeded { .. }))
        .count()
}

fn positions(kinds: &[SemanticErrorKind]) -> Vec<GenericPosition> {
    kinds
        .iter()
        .filter_map(|kind| match kind {
            SemanticErrorKind::GenericPositionUnsupported { position, .. } => Some(*position),
            _ => None,
        })
        .collect()
}

/// Every error except the generic position reports.
fn other_kinds(kinds: &[SemanticErrorKind]) -> Vec<SemanticErrorKind> {
    kinds
        .iter()
        .filter(|kind| !matches!(kind, SemanticErrorKind::GenericPositionUnsupported { .. }))
        .cloned()
        .collect()
}

// --- Signature constraints (P4: validated once, in the function's own context) -------------

#[test]
fn unmet_constraint_in_a_parameter_is_reported_once() {
    let found = kinds(&format!(
        "{MARKED}fn show(b: own Box<Plain>) {{ }}\nfn main() {{ }}\n"
    ));
    assert_eq!(constraint_count(&found), 1, "{found:?}");
    assert!(
        other_kinds(&found)
            .iter()
            .all(|kind| matches!(kind, SemanticErrorKind::TypeDoesNotConform { .. }))
    );
}

#[test]
fn unmet_constraint_in_a_return_type_is_reported_once() {
    let found = kinds(&format!(
        "{MARKED}fn make() -> Box<Plain> {{ return Box(value: Plain(value: 1)) }}\nfn main() {{ }}\n"
    ));
    assert_eq!(constraint_count(&found), 1, "{found:?}");
}

#[test]
fn unmet_constraint_in_an_inferred_return_type_is_reported_once() {
    let found = kinds(&format!(
        "{MARKED}fn make() = Box(value: Plain(value: 1))\nfn main() {{ }}\n"
    ));
    assert_eq!(constraint_count(&found), 1, "{found:?}");
}

#[test]
fn a_bound_of_one_function_does_not_decide_another_function() {
    // The same template key `Box<T>` with other bounds: the unbounded `c` must still be reported,
    // whichever function comes first.
    let bounded_first = kinds(&format!(
        "{MARKED}fn a<T: Marker>(b: own Box<T>) {{ }}\nfn c<T>(b: own Box<T>) {{ }}\nfn main() {{ }}\n"
    ));
    assert_eq!(constraint_count(&bounded_first), 1, "{bounded_first:?}");
    let unbounded_first = kinds(&format!(
        "{MARKED}fn c<T>(b: own Box<T>) {{ }}\nfn a<T: Marker>(b: own Box<T>) {{ }}\nfn main() {{ }}\n"
    ));
    assert_eq!(constraint_count(&unbounded_first), 1, "{unbounded_first:?}");
}

#[test]
fn an_annotated_construction_with_an_unmet_bound_is_reported_once() {
    let found = kinds(&format!(
        "{MARKED}fn main() {{ const b: Box<Plain> = Box(value: Plain(value: 1)) }}\n"
    ));
    assert_eq!(constraint_count(&found), 1, "{found:?}");
}

#[test]
fn an_unused_annotation_with_an_unmet_bound_is_reported() {
    let found = kinds(&format!(
        "{MARKED}fn main() {{ const b: Box<Plain>? = nil }}\n"
    ));
    assert_eq!(constraint_count(&found), 1, "{found:?}");
}

#[test]
fn unmet_constraint_inside_optional_tuple_and_array_is_reported() {
    for parameter in [
        "own Box<Plain>?",
        "own (Box<Plain>, Int)",
        "own Array<Box<Plain>>",
    ] {
        let found = kinds(&format!(
            "{MARKED}fn f(a: {parameter}) {{ }}\nfn main() {{ }}\n"
        ));
        assert_eq!(constraint_count(&found), 1, "{parameter}: {found:?}");
    }
}

#[test]
fn a_type_parameter_without_the_bound_is_reported_and_with_it_is_accepted() {
    let unbounded = kinds(&format!(
        "{MARKED}fn f<T>(b: own Box<T>) {{ }}\nfn main() {{ }}\n"
    ));
    assert_eq!(constraint_count(&unbounded), 1, "{unbounded:?}");
    let bounded = kinds(&format!(
        "{MARKED}fn f<T: Marker>(b: own Box<T>) {{ }}\nfn main() {{ }}\n"
    ));
    assert!(bounded.is_empty(), "{bounded:?}");
}

#[test]
fn a_duplicate_is_not_reported_when_the_body_reads_the_invalid_instance() {
    let found = kinds(&format!(
        "{MARKED}fn show(b: own Box<Plain>) {{ const x = b.value }}\nfn main() {{ }}\n"
    ));
    assert_eq!(constraint_count(&found), 1, "{found:?}");
    assert!(
        other_kinds(&found)
            .iter()
            .all(|kind| matches!(kind, SemanticErrorKind::TypeDoesNotConform { .. }))
    );
}

// --- Budget: one context per function, covering its signature and its body ------------------

#[test]
fn a_signature_and_its_body_share_one_budget() {
    // Two instances in the signature and one in the body are three distinct instances in
    // one function. With a limit of two, the third must be reported.
    let found = limited(
        &format!(
            "{BOX}fn f(a: own Box<A>, b: own Box<B>) {{ const c = Box(value: C(v: 1)) }}\nfn main() {{ }}\n"
        ),
        2,
    );
    assert_eq!(limit_count(&found), 1, "{found:?}");
}

#[test]
fn three_distinct_instances_in_a_signature_exhaust_the_budget_once() {
    let found = limited(
        &format!("{BOX}fn f(a: own Box<A>, b: own Box<B>, c: own Box<C>) {{ }}\nfn main() {{ }}\n"),
        2,
    );
    assert_eq!(limit_count(&found), 1, "{found:?}");
}

#[test]
fn an_instance_in_both_the_signature_and_the_body_is_charged_once() {
    let found = limited(
        &format!("{BOX}fn f(a: own Box<A>) {{ const b = Box(value: A(v: 1)) }}\nfn main() {{ }}\n"),
        1,
    );
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn exhaustion_in_one_function_does_not_refuse_another() {
    // `f` uses A and B. `g` uses C and D, and A again. A is reused without a charge, so
    // `g` needs two instances of its own, which is its whole budget.
    let found = limited(
        &format!(
            "{BOX}fn f(a: own Box<A>, b: own Box<B>) {{ }}\nfn g(a: own Box<C>, b: own Box<D>, c: own Box<A>) {{ }}\nfn main() {{ }}\n"
        ),
        2,
    );
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn an_exhausted_function_reports_its_limit_and_no_more_than_once() {
    let found = limited(
        &format!(
            "{BOX}fn f(a: own Box<A>, b: own Box<B>, c: own Box<C>, d: own Box<D>) {{ }}\nfn main() {{ }}\n"
        ),
        2,
    );
    assert_eq!(limit_count(&found), 1, "{found:?}");
}

// --- Unused annotations and template positions are validated ---------------------------------

#[test]
fn a_template_signature_with_a_type_parameter_is_validated_before_any_expansion() {
    let found = kinds(&format!(
        "{MARKED}fn wrap<T>(v: own T) -> Box<T> {{ return Box(value: v) }}\nfn main() {{ }}\n"
    ));
    // `T` has no bound, so `Box<T>` cannot be built. The error belongs to the template.
    assert_eq!(constraint_count(&found), 1, "{found:?}");
}

// --- Async and task positions (P3) ------------------------------------------------------------

#[test]
fn an_async_parameter_of_an_instance_type_is_blocked() {
    let found = kinds(&format!(
        "{BOX}async fn f(b: own Box<A>) {{ }}\nfn main() {{ }}\n"
    ));
    assert_eq!(
        positions(&found),
        vec![GenericPosition::AsyncSignature],
        "{found:?}"
    );
    assert!(other_kinds(&found).is_empty(), "{found:?}");
}

#[test]
fn an_async_return_of_an_instance_type_is_blocked_with_its_construction() {
    let found = kinds(&format!(
        "{BOX}async fn f() -> Box<A> {{ return Box(value: A(v: 1)) }}\nfn main() {{ }}\n"
    ));
    let mut found_positions = positions(&found);
    found_positions.sort_by_key(|position| *position as u8);
    assert_eq!(
        found_positions,
        vec![
            GenericPosition::AsyncSignature,
            GenericPosition::AsyncOrTaskBody
        ],
        "{found:?}"
    );
    assert!(other_kinds(&found).is_empty(), "{found:?}");
}

#[test]
fn an_async_local_construction_is_blocked_once() {
    let found = kinds(&format!(
        "{BOX}async fn f() {{ const b = Box(value: A(v: 1)) }}\nfn main() {{ }}\n"
    ));
    assert_eq!(
        positions(&found),
        vec![GenericPosition::AsyncOrTaskBody],
        "{found:?}"
    );
}

#[test]
fn an_annotated_async_local_initialized_by_a_call_is_blocked() {
    let found = kinds(&format!(
        "{BOX}fn make() -> Box<A> {{ return Box(value: A(v: 1)) }}\nasync fn f() {{ const b: Box<A> = make() }}\nfn main() {{ }}\n"
    ));
    assert_eq!(
        positions(&found),
        vec![GenericPosition::AsyncOrTaskBody],
        "{found:?}"
    );
}

#[test]
fn a_task_body_construction_is_blocked_once() {
    let found = kinds(&format!(
        "{BOX}fn main() {{ taskgroup {{ task {{ const b = Box(value: A(v: 1)) }} }} }}\n"
    ));
    assert_eq!(
        positions(&found),
        vec![GenericPosition::AsyncOrTaskBody],
        "{found:?}"
    );
}

#[test]
fn a_blocked_construction_does_not_cascade_into_its_uses() {
    // The construction is blocked but still typed, so the scalar read is not reported.
    let found = kinds(&format!(
        "{BOX}async fn f() {{ const b = Box(value: 1) const v = b.value }}\nfn main() {{ }}\n"
    ));
    assert_eq!(
        positions(&found),
        vec![GenericPosition::AsyncOrTaskBody],
        "{found:?}"
    );
    assert!(other_kinds(&found).is_empty(), "{found:?}");
}

#[test]
fn an_async_construction_used_as_a_statement_is_reported_once() {
    let found = kinds(&format!(
        "{BOX}async fn f() {{ Box(value: A(v: 1)) }}\nfn main() {{ }}\n"
    ));
    assert_eq!(
        positions(&found),
        vec![GenericPosition::AsyncOrTaskBody],
        "{found:?}"
    );
}

#[test]
fn the_existing_borrow_rule_for_async_parameters_is_unchanged() {
    // Two independent restrictions: the borrow rule of async parameters, and the instance block.
    let found = kinds(&format!(
        "{BOX}async fn f(b: borrow Box<A>) {{ }}\nfn main() {{ }}\n"
    ));
    assert!(
        matches!(
            other_kinds(&found).as_slice(),
            [SemanticErrorKind::AsyncFunctionRequiresOwnedParameters]
        ),
        "{found:?}"
    );
    assert_eq!(
        positions(&found),
        vec![GenericPosition::AsyncSignature],
        "{found:?}"
    );
}

// --- Expression statements (P2) ---------------------------------------------------------------

#[test]
fn a_construction_used_as_a_statement_is_blocked_once() {
    let found = kinds(&format!("{BOX}fn main() {{ Box(value: A(v: 1)) }}\n"));
    assert_eq!(
        positions(&found),
        vec![GenericPosition::ExpressionStatement],
        "{found:?}"
    );
}

#[test]
fn a_call_returning_an_instance_used_as_a_statement_is_blocked_once() {
    let found = kinds(&format!(
        "{BOX}fn make() -> Box<A> {{ return Box(value: A(v: 1)) }}\nfn main() {{ make() }}\n"
    ));
    assert_eq!(
        positions(&found),
        vec![GenericPosition::ExpressionStatement],
        "{found:?}"
    );
}

// --- Parity with non-generic declarations -------------------------------------------------------

#[test]
fn non_generic_structs_have_the_same_positions_without_any_report() {
    let found = kinds(
        "struct Plain { value: Int }\n\
         async fn f(p: own Plain) { const q = Plain(value: 1) const v = q.value }\n\
         fn g(p: own Plain) -> Plain { return p }\n\
         fn main() { Plain(value: 1) }\n",
    );
    assert!(found.is_empty(), "{found:?}");
}

// --- Instances inside a synthetic `Result`, and optional bindings (review of PR #253) ----------

#[test]
fn an_instance_inside_a_result_parameter_of_an_async_function_is_blocked() {
    let found = kinds(&format!(
        "{BOX}async fn f(r: own Result<Box<A>, BoundsError>) {{ }}\nfn main() {{ }}\n"
    ));
    assert_eq!(
        positions(&found),
        vec![GenericPosition::AsyncSignature],
        "{found:?}"
    );
    assert!(other_kinds(&found).is_empty(), "{found:?}");
}

#[test]
fn an_unmet_bound_inside_a_result_parameter_is_reported_in_a_synchronous_function() {
    let found = kinds(&format!(
        "{MARKED}fn f(r: own Result<Box<Plain>, BoundsError>) {{ }}\nfn main() {{ }}\n"
    ));
    assert_eq!(constraint_count(&found), 1, "{found:?}");
}

#[test]
fn an_optional_binding_of_an_instance_in_an_async_function_is_blocked() {
    let found = kinds(&format!(
        "{BOX}fn make() -> Box<A>? {{ return nil }}\nasync fn f() {{ if const b = make() {{ }} }}\nfn main() {{ }}\n"
    ));
    assert_eq!(
        positions(&found),
        vec![GenericPosition::AsyncOrTaskBody],
        "{found:?}"
    );
    assert!(other_kinds(&found).is_empty(), "{found:?}");
}

// --- Every binding site of an instance local (review of PR #253) ------------------------------

#[test]
fn a_loop_binding_of_an_instance_in_an_async_function_is_blocked() {
    let found = kinds(&format!(
        "{BOX}fn items() -> Array<Box<A>> {{ return [] }}\nasync fn f() {{ for b in items() {{ }} }}\nfn main() {{ }}\n"
    ));
    assert_eq!(
        positions(&found),
        vec![GenericPosition::AsyncOrTaskBody],
        "{found:?}"
    );
    assert!(other_kinds(&found).is_empty(), "{found:?}");
}

#[test]
fn a_switch_payload_of_an_instance_in_an_async_function_is_blocked() {
    let found = kinds(&format!(
        "{BOX}enum Holder {{ case boxed(Box<A>) case idle }}\nasync fn f() {{ const h = Holder.idle switch h {{ case .boxed(value): print(0)  case .idle: print(1) }} }}\nfn main() {{ }}\n"
    ));
    assert_eq!(
        positions(&found),
        vec![GenericPosition::AsyncOrTaskBody],
        "{found:?}"
    );
}

#[test]
fn a_tuple_destructuring_of_an_instance_in_an_async_function_is_blocked_once() {
    let found = kinds(&format!(
        "{BOX}fn pair() -> (Box<A>, Int) {{ return (Box(value: A(v: 1)), 2) }}\nasync fn f() {{ const (b, n) = pair() }}\nfn main() {{ }}\n"
    ));
    assert_eq!(
        positions(&found),
        vec![GenericPosition::AsyncOrTaskBody],
        "{found:?}"
    );
    assert!(other_kinds(&found).is_empty(), "{found:?}");
}

#[test]
fn the_same_loop_and_switch_outside_async_are_accepted() {
    let found = kinds(&format!(
        "{BOX}fn items() -> Array<Box<A>> {{ return [] }}\nenum Holder {{ case boxed(Box<A>) case idle }}\nfn f() {{ for b in items() {{ }} const h = Holder.idle switch h {{ case .boxed(value): print(0)  case .idle: print(1) }} }}\nfn main() {{ }}\n"
    ));
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn a_template_hidden_in_a_result_argument_is_reported_in_each_function() {
    // `Box<Result<T, E>>` hides `T` in a synthetic enum, and `Result` does not conform to `Marker`.
    // Each function has its own bounds and reports its own violation: two reports, not one.
    let found = kinds(&format!(
        "{MARKED}fn a<T>(r: own Box<Result<T, BoundsError>>) {{ }}\nfn c<T>(r: own Box<Result<T, BoundsError>>) {{ }}\nfn main() {{ }}\n"
    ));
    assert_eq!(constraint_count(&found), 2, "{found:?}");
}

#[test]
fn a_result_field_of_a_concrete_instance_is_checked_with_its_substituted_payload() {
    // `Outer<Int>` substitutes `T` inside its Result field, so the payload is `Holder<Int>`,
    // which conforms. An unsubstituted `Holder<T>` would wrongly report `T` as unbounded.
    let conforming = kinds(
        "struct Holder<U: Copyable> { value: U } struct Outer<T: Copyable> { value: Result<Holder<T>, BoundsError> } fn f(x: own Outer<Int>) { } fn main() { }",
    );
    assert_eq!(constraint_count(&conforming), 0, "{conforming:?}");
    assert!(other_kinds(&conforming).is_empty(), "{conforming:?}");
    // With `Outer<Box<Int>>` the payload is `Holder<Box<Int>>`: the substituted argument must
    // be the one reported, and `Box<Int>` is not Copyable.
    let violating = kinds(
        "struct Box<T> { value: T } struct Holder<U: Copyable> { value: U } struct Outer<T> { value: Result<Holder<T>, BoundsError> } fn f(x: own Outer<Box<Int>>) { } fn main() { }",
    );
    assert!(
        violating.iter().any(|kind| matches!(
            kind,
            SemanticErrorKind::TypeDoesNotConform { type_: Type::GenericStruct(application), .. }
                if application.declaration == "Box"
        )),
        "{violating:?}"
    );
}

/// A chain of synthetic `Result` aliases in which each level uses the previous one twice.
/// Shared by name, it has linear size; an unshared walk visits it in exponential time.
fn shared_result_chain(depth: usize, base: &str) -> String {
    let mut source = format!("typealias R0 = {base} ");
    for index in 1..=depth {
        source.push_str(&format!(
            "typealias R{index} = Result<Array<R{}>, Array<R{}>> ",
            index - 1,
            index - 1
        ));
    }
    source
}

#[test]
fn a_shared_result_chain_is_walked_once_per_validation() {
    // Without the per-validation memory, signature validation visits `R30` in 2^30 steps.
    // The instance at the base is reported once as an async signature, and nothing else.
    let chain = shared_result_chain(30, "Box<Int>");
    let found = kinds(&format!(
        "{BOX}{chain}async fn f(x: own R30) {{ }}\nfn main() {{ }}\n"
    ));
    assert_eq!(
        positions(&found),
        vec![GenericPosition::AsyncSignature],
        "{found:?}"
    );
    assert!(other_kinds(&found).is_empty(), "{found:?}");
    let synchronous = kinds(&format!(
        "{BOX}{chain}fn f(x: own R30) {{ }}\nfn main() {{ }}\n"
    ));
    assert!(synchronous.is_empty(), "{synchronous:?}");
}

#[test]
fn a_result_without_type_parameters_is_not_walked_by_a_generic_field() {
    // `R24` has nothing to substitute: walking its 2^24 shared paths would exceed the budget,
    // and `G<Int>` would report a limit for a valid program.
    let chain = shared_result_chain(24, "Int");
    let found = kinds(&format!(
        "{chain}struct G<T> {{ x: R24, y: T }} fn f(g: own G<Int>) {{ }} fn main() {{ }}\n"
    ));
    assert_eq!(limit_count(&found), 0, "{found:?}");
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn a_growing_result_argument_hits_the_depth_limit_on_a_reduced_stack() {
    // Each instance wraps its argument in one more `Result`. The depth limit must see through
    // the synthetic `Result`, so the analysis reports it without a native overflow.
    let handle = std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(|| {
            kinds("struct Grow<T> { value: T, next: Grow<Result<T, BoundsError>> } fn main() { }")
        })
        .expect("spawn a thread with a reduced stack");
    let found = handle.join().expect("the analysis must not overflow");
    assert!(
        found.iter().any(|kind| matches!(
            kind,
            SemanticErrorKind::InstantiationLimitExceeded {
                limit: InstantiationLimit::ArgumentDepth(64),
                ..
            }
        )),
        "{found:?}"
    );
}

#[test]
fn an_invalid_application_inside_an_array_is_reported_once_per_instance() {
    // The array elements are checked without expansion; the invalid `Box<Plain>` is recorded
    // on its first check, so the second parameter is silent, as for a direct application.
    let inside_array = kinds(&format!(
        "{MARKED}fn f(a: own Array<Box<Plain>>, b: own Array<Box<Plain>>) {{ }}\nfn main() {{ }}\n"
    ));
    assert_eq!(constraint_count(&inside_array), 1, "{inside_array:?}");
    let direct = kinds(&format!(
        "{MARKED}fn f(a: own Box<Plain>, b: own Box<Plain>) {{ }}\nfn main() {{ }}\n"
    ));
    assert_eq!(constraint_count(&direct), 1, "{direct:?}");
}
