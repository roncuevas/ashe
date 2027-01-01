//! CORE-3c-3.2 follow-up: each function body is its own budget context. The instance
//! registry is shared across functions, so deduplication and failed states persist, but the
//! unique-instance limit counts only the instances a function registers.

use super::*;
use crate::InstantiationLimit;
use crate::analyzer::analyze_with_unique_instance_limit;

const BOX: &str = "struct Box<T> { value: T }\n";

/// `Box` plus `count` distinct concrete structs `S0..S{count}`.
fn declarations(count: usize) -> String {
    let mut source = String::from(BOX);
    for index in 0..count {
        source.push_str(&format!("struct S{index} {{ x: Int }}\n"));
    }
    source
}

/// A function body that constructs `Box(value: S_i(x: 1))` for every index in `range`.
fn constructing(name: &str, range: std::ops::Range<usize>) -> String {
    let mut body = String::new();
    for index in range {
        body.push_str(&format!(
            "    const v{index} = Box(value: S{index}(x: 1))\n"
        ));
    }
    format!("fn {name}() {{\n{body}}}\n")
}

fn kinds_of(source: &str) -> Vec<SemanticErrorKind> {
    match analyze_source(source) {
        Ok(_) => Vec::new(),
        Err(errors) => errors.into_iter().map(|error| error.kind).collect(),
    }
}

fn limit_reports(kinds: &[SemanticErrorKind]) -> usize {
    kinds
        .iter()
        .filter(|kind| {
            matches!(
                kind,
                SemanticErrorKind::InstantiationLimitExceeded {
                    limit: InstantiationLimit::UniqueInstances(_),
                    ..
                }
            )
        })
        .count()
}

fn hooked_kinds(source: &str, limit: usize) -> Vec<SemanticErrorKind> {
    let program = parse(source).expect("test source should parse");
    match analyze_with_unique_instance_limit(source, &program, limit) {
        Ok(_) => Vec::new(),
        Err(errors) => errors.into_iter().map(|error| error.kind).collect(),
    }
}

// Two functions with 600 distinct instances each are within the budget: the total is 1200.
#[test]
fn two_functions_with_600_instances_each_are_within_the_budget() {
    let source = format!(
        "{}{}{}fn main() {{}}\n",
        declarations(1200),
        constructing("first", 0..600),
        constructing("second", 600..1200)
    );
    assert_eq!(
        limit_reports(&kinds_of(&source)),
        0,
        "{:?}",
        kinds_of(&source)
    );
}

// A function may register exactly 1024 instances, the production limit.
#[test]
fn one_function_with_1024_instances_is_within_the_limit() {
    let source = format!(
        "{}{}fn main() {{}}\n",
        declarations(1024),
        constructing("only", 0..1024)
    );
    assert_eq!(
        limit_reports(&kinds_of(&source)),
        0,
        "{:?}",
        kinds_of(&source)
    );
}

// The 1025th distinct instance of one function is reported, once.
#[test]
fn one_function_with_1025_instances_reports_the_limit_once() {
    let source = format!(
        "{}{}fn main() {{}}\n",
        declarations(1025),
        constructing("only", 0..1025)
    );
    assert_eq!(
        limit_reports(&kinds_of(&source)),
        1,
        "{:?}",
        kinds_of(&source)
    );
}

// A function that exhausts its budget does not refuse the next function: the next function's
// construction is checked like any other, so its own type mismatch is reported.
#[test]
fn an_exhausted_function_does_not_contaminate_the_next_one() {
    let mismatch = "fn second() {\n    const bad: Int = Box(value: S0(x: 1))\n}\n";
    let source = format!(
        "{}{}{mismatch}fn main() {{}}\n",
        declarations(1025),
        constructing("first", 0..1025)
    );
    let kinds = kinds_of(&source);
    assert_eq!(limit_reports(&kinds), 1, "{kinds:?}");
    assert!(
        kinds
            .iter()
            .any(|kind| matches!(kind, SemanticErrorKind::TypeMismatch { .. })),
        "the next function's construction must be checked: {kinds:?}"
    );
}

// An instance registered by one function is reused by the next one: `Box<S0>` is not counted
// again there, so a second distinct instance still fits a limit of one.
#[test]
fn an_instance_registered_by_one_function_is_reused_by_the_next() {
    let source = format!(
        "{BOX}struct S0 {{ x: Int }}\nstruct S1 {{ x: Int }}\n\
         fn first() {{\n    const a = Box(value: S0(x: 1))\n}}\n\
         fn second() {{\n    const b = Box(value: S0(x: 2))\n    const c = Box(value: S1(x: 1))\n}}\n\
         fn main() {{}}\n"
    );
    assert_eq!(limit_reports(&hooked_kinds(&source, 1)), 0);
}

// Without reuse the same program would count `Box<S0>` again and exceed a limit of one.
#[test]
fn the_same_program_without_reuse_exceeds_a_limit_of_one() {
    let source = format!(
        "{BOX}struct S0 {{ x: Int }}\nstruct S1 {{ x: Int }}\n\
         fn second() {{\n    const b = Box(value: S0(x: 2))\n    const c = Box(value: S1(x: 1))\n}}\n\
         fn main() {{}}\n"
    );
    assert_eq!(limit_reports(&hooked_kinds(&source, 1)), 1);
}

// An instance refused by the budget of one function was never registered, so it is not a failed
// instance. The next function checks its own construction as a fresh one, and its own mismatch
// is reported.
#[test]
fn a_budget_refused_instance_is_checked_fresh_in_the_next_function() {
    let declarations = format!("{BOX}struct Wrap<T> {{ inner: Box<T> }}\n");
    let first = "fn first() {\n    const a = Wrap(inner: Box(value: Box(value: 1)))\n}\n";
    let second = "fn second() {\n    const bad: Int = Wrap(inner: Box(value: Box(value: 1)))\n}\n";
    let source = format!("{declarations}{first}{second}fn main() {{}}\n");
    let kinds = hooked_kinds(&source, 2);
    assert_eq!(limit_reports(&kinds), 1, "{kinds:?}");
    assert!(
        kinds
            .iter()
            .any(|kind| matches!(kind, SemanticErrorKind::TypeMismatch { .. })),
        "the second function's construction must be checked: {kinds:?}"
    );
}
