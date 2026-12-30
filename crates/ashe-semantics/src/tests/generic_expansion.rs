//! Regression tests for the iterative expansion of generic struct applications
//! (CORE-3c-2). They reproduce the stack overflow that the recursive walk had on
//! long declaration chains and tuple nesting, and check that each case ends with a
//! controlled diagnostic. Each case runs on the default thread stack; the reduced
//! stack control runs on a thread with 256 KiB.

use super::*;
use crate::InstantiationLimit;

/// Analyzes with the production limits and returns every diagnostic kind.
fn error_kinds(source: &str) -> Vec<SemanticErrorKind> {
    match analyze_source(source) {
        Ok(_) => Vec::new(),
        Err(errors) => errors.into_iter().map(|error| error.kind).collect(),
    }
}

/// `count` generic declarations, each holding the next one through 64 tuple
/// wrappers, ending in `S<count><T>`. The chain is entered from `Outer`.
fn tuple_chain(count: usize) -> String {
    let mut source = String::new();
    for index in 0..count {
        let mut inner = format!("S{}<T>", index + 1);
        for _ in 0..64 {
            inner = format!("(Int, {inner})");
        }
        source.push_str(&format!("struct S{index}<T> {{ x: {inner} }} "));
    }
    source.push_str(&format!(
        "struct S{count}<T> {{ x: T }} struct Outer {{ o: S0<Int> }} fn main() {{}}"
    ));
    source
}

/// Counts the diagnostics of `kinds` that report the given limit kind.
fn limit_count(kinds: &[SemanticErrorKind]) -> usize {
    kinds
        .iter()
        .filter(|kind| matches!(kind, SemanticErrorKind::InstantiationLimitExceeded { .. }))
        .count()
}

/// One unsupported-declaration diagnostic per generic declaration, and nothing else.
fn assert_boundary_only(kinds: &[SemanticErrorKind], declarations: usize) {
    let boundary = kinds
        .iter()
        .filter(|kind| {
            matches!(
                kind,
                SemanticErrorKind::UnsupportedGenericDeclaration { .. }
            )
        })
        .count();
    assert_eq!(boundary, declarations, "{} diagnostics", kinds.len());
    assert_eq!(
        kinds.len(),
        declarations,
        "only the boundary is reported: {kinds:?}"
    );
}

#[test]
fn chains_of_300_and_600_declarations_end_at_the_boundary() {
    for count in [300, 600] {
        let kinds = error_kinds(&tuple_chain(count));
        assert_boundary_only(&kinds, count + 1);
    }
}

#[test]
fn chain_of_800_declarations_ends_at_the_boundary() {
    let kinds = error_kinds(&tuple_chain(800));
    assert_boundary_only(&kinds, 801);
}

#[test]
fn chain_of_1000_declarations_ends_at_the_boundary() {
    let kinds = error_kinds(&tuple_chain(1000));
    assert_boundary_only(&kinds, 1001);
}

#[test]
fn chains_on_a_reduced_thread_stack_do_not_depend_on_the_native_stack() {
    // 256 KiB: far below the stack the recursive walk needed for these chains.
    let handle = std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(|| {
            let kinds = error_kinds(&tuple_chain(600));
            kinds.len()
        })
        .expect("spawn a thread with a reduced stack");
    assert_eq!(handle.join().expect("the analysis must not overflow"), 601);
}

#[test]
fn chain_past_the_instance_budget_reports_once_per_site() {
    // Each declaration validates its own chain, so the limit can be reached from several
    // contexts. The invariant is that one site never reports the same limit twice, and
    // that every report is the unique-instance limit.
    let mut source = String::new();
    for index in 0..1100 {
        source.push_str(&format!("struct C{index}<T> {{ x: C{}<T> }} ", index + 1));
    }
    source.push_str("struct C1100<T> { x: T } struct Outer { o: C0<Int> } fn main() {}");
    let errors = analyze_source(&source).expect_err("the chain exceeds the budget");
    let mut sites = std::collections::BTreeSet::new();
    let mut reports = 0;
    for error in &errors {
        if let SemanticErrorKind::InstantiationLimitExceeded { limit, .. } = &error.kind {
            assert_eq!(*limit, InstantiationLimit::UniqueInstances(1024));
            reports += 1;
            assert!(
                sites.insert(error.span.start),
                "two reports at one site: {errors:?}"
            );
        }
    }
    assert!(reports >= 1, "the limit is reported");
}

#[test]
fn repeated_identical_instances_are_deduplicated() {
    let mut fields = Vec::new();
    for index in 0..2000 {
        fields.push(format!("f{index}: Box<S0>"));
    }
    let source = format!(
        "struct Box<T> {{ value: T }} struct S0 {{ x: Int }} struct Outer {{ {} }} fn main() {{}}",
        fields.join(", ")
    );
    let kinds = error_kinds(&source);
    assert_eq!(limit_count(&kinds), 0, "{kinds:?}");
}

#[test]
fn infinite_expansion_is_a_depth_limit_not_a_crash() {
    let kinds = error_kinds(
        "struct Box<T> { value: T } struct Grow<T> { value: T, next: Grow<Box<T>> } struct Outer { g: Grow<Int> } fn main() {}",
    );
    assert_eq!(limit_count(&kinds), 2, "{kinds:?}");
}

#[test]
fn layout_cycle_through_generic_declarations_is_reported_as_recursive() {
    let kinds = error_kinds(
        "struct A<T> { x: B<T>, v: T } struct B<T> { x: A<T>, v: T } struct Outer { a: A<Int> } fn main() {}",
    );
    assert!(
        kinds
            .iter()
            .any(|kind| matches!(kind, SemanticErrorKind::RecursiveStruct(_))),
        "{kinds:?}"
    );
}

#[test]
fn shared_substructures_and_nested_composites_report_within_budget() {
    let mut inner = "S0".to_owned();
    for _ in 0..12 {
        inner = format!("Pair<{inner}, {inner}>");
    }
    let source = format!(
        "struct S0 {{ x: Int }} struct Pair<A, B> {{ a: A, b: B }} struct Outer {{ a: {inner}, b: Array<Pair<Int, S0>> }} fn main() {{}}"
    );
    let kinds = error_kinds(&source);
    assert_eq!(limit_count(&kinds), 1, "{kinds:?}");
}

#[test]
fn diagnostics_are_deterministic_across_runs() {
    let source = tuple_chain(300);
    assert_eq!(error_kinds(&source), error_kinds(&source));
    let shared = "struct S0 { x: Int } struct Pair<A, B> { a: A, b: B } struct Double<T> { next: Double<Pair<T, T>>, other: T } fn main() {}";
    assert_eq!(error_kinds(shared), error_kinds(shared));
}
