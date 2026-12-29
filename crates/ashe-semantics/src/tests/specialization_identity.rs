use super::*;
use crate::analyzer::analyze_with_specialization_digest;
use crate::diagnostics::SemanticErrorKind;

const IDENTITY: &str = "fn identity<T>(value: T) -> T { return value }";

fn specializations(source: &str) -> Vec<(String, String)> {
    let program = parse(source).expect("test source should parse");
    let analysis = analyze(source, &program).expect("test source should analyze");
    let mut names = analysis
        .generic_instances
        .iter()
        .map(|instance| {
            (
                instance.function_name.clone(),
                instance.specialized_name.clone(),
            )
        })
        .collect::<Vec<_>>();
    names.sort();
    names
}

fn constant_digest(_canonical_key: &[u8]) -> String {
    "00000000000000000000000000000000".to_owned()
}

#[test]
fn alias_and_its_target_share_one_specialization() {
    let source = format!(
        "typealias Key = Int {IDENTITY} fn main() {{ const key: Key = 1 const a = identity(key) const b = identity(2) print(a) print(b) }}"
    );
    assert_eq!(specializations(&source).len(), 1);
}

#[test]
fn names_are_stable_when_source_spans_shift() {
    let source = format!("{IDENTITY} fn main() {{ print(identity(1)) }}");
    let shifted = format!("\n\n\n{source}");
    assert_eq!(specializations(&source), specializations(&shifted));
}

#[test]
fn names_are_stable_when_declarations_are_reordered() {
    let first = format!(
        "struct P {{ value: Int }} {IDENTITY} fn main() {{ print(identity(P(value: 1)).value) }}"
    );
    let reordered = format!(
        "fn main() {{ print(identity(P(value: 1)).value) }} {IDENTITY} struct P {{ value: Int }}"
    );
    assert_eq!(specializations(&first), specializations(&reordered));
}

#[test]
fn default_names_are_the_canonical_name_and_a_32_digit_digest() {
    let source = format!("{IDENTITY} fn main() {{ print(identity(1)) print(identity(true)) }}");
    let names = specializations(&source);
    assert_eq!(names.len(), 2);
    for (function_name, specialized_name) in names {
        assert_eq!(function_name, "identity");
        let digest = specialized_name
            .strip_prefix("identity$ashe$")
            .expect("name is the canonical name followed by the digest");
        assert_eq!(digest.len(), 32);
        assert!(digest.bytes().all(|byte| byte.is_ascii_hexdigit()));
    }
}

#[test]
fn distinct_specializations_with_colliding_digests_are_reported() {
    let source = format!("{IDENTITY} fn main() {{ print(identity(1)) print(identity(true)) }}");
    let program = parse(&source).expect("test source should parse");
    let errors = analyze_with_specialization_digest(&source, &program, constant_digest)
        .expect_err("two distinct specializations must not share a name");
    assert!(errors.iter().any(|error| matches!(
        &error.kind,
        SemanticErrorKind::SpecializationNameCollision(name) if name == "identity$ashe$00000000000000000000000000000000"
    )));
}

#[test]
fn equal_specializations_do_not_collide_under_a_constant_digest() {
    let source = format!("{IDENTITY} fn main() {{ print(identity(1)) print(identity(2)) }}");
    let program = parse(&source).expect("test source should parse");
    let analysis = analyze_with_specialization_digest(&source, &program, constant_digest)
        .expect("one key, one instance: no collision is possible");
    assert_eq!(analysis.generic_instances.len(), 1);
}

#[test]
fn synthetic_result_specializations_do_not_depend_on_creation_order() {
    // The Int result is the first synthetic Result in one program and the
    // second in the other. Its specialization name must not change.
    let body = "fn identity<T>(value: T) -> T { return value }";
    let alone = format!(
        "{body} fn main() {{ const x: Int = 1 const a = x.checkedAdd(1) const c = identity(a) }}"
    );
    let after_int8 = format!(
        "{body} fn main() {{ const y: Int8 = 1 const b = y.checkedAdd(1) const x: Int = 1 const a = x.checkedAdd(1) const c = identity(a) }}"
    );
    let alone_names = specializations(&alone);
    assert_eq!(alone_names.len(), 1);
    assert_eq!(
        alone_names,
        specializations(&after_int8),
        "creation order of synthetic Result enums must not change specialization names"
    );
}

#[test]
fn nested_composite_arguments_are_distinct_and_reused() {
    let body = "fn identity<T>(value: T) -> T { return value }";
    let distinct = format!(
        "{body} fn main() {{ \
         const a: Array<Int> = [1] const b: Array<Bool> = [true] \
         const c = identity(a) const d = identity(b) \
         const e = identity(a) const nested: Array<Array<Int>> = [a] const f = identity(nested) \
         }}"
    );
    let names = specializations(&distinct);
    let unique: std::collections::BTreeSet<_> = names.iter().map(|(_, name)| name).collect();
    assert_eq!(
        unique.len(),
        names.len(),
        "each distinct argument list has its own name"
    );
    assert_eq!(
        names.len(),
        3,
        "Array<Int>, Array<Bool>, Array<Array<Int>>: {names:?}"
    );
}

#[test]
fn integer_kinds_with_equal_values_get_distinct_specializations() {
    let source = format!(
        "{IDENTITY} fn main() {{ const a: Int = 1 const b: Int8 = 1 print(identity(a)) print(identity(b)) }}"
    );
    assert_eq!(specializations(&source).len(), 2);
}

#[test]
fn aliases_nested_in_composite_arguments_normalize_recursively() {
    let source = format!(
        "typealias Key = Int \
         typealias Pair = (Key, Array<Key>) \
         {IDENTITY} \
         fn through_alias(value: Pair) -> Pair {{ return identity(value) }} \
         fn through_structure(value: (Int, Array<Int>)) -> (Int, Array<Int>) {{ return identity(value) }} \
         fn main() {{ }}"
    );
    let names = specializations(&source);
    assert_eq!(
        names.len(),
        1,
        "an alias inside a tuple must equal its structure: {names:?}"
    );
}
