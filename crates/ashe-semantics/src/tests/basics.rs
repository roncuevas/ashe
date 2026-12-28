use super::*;
use crate::IntegerKind;

#[test]
fn checks_and_infers_the_initial_program() {
    let source = "fn main() {\n    const language = \"Ashe\"\n    const version: Float64 = 0.1\n    print(\"Hello, \\(language)!\")\n    print(version)\n}";
    let program = parse(source).expect("sample should parse");
    let analysis = analyze(source, &program).expect("sample should type check");
    let Statement::Binding(language) = &program.functions[0].body.statements[0] else {
        panic!("expected language binding");
    };
    assert_eq!(analysis.type_of(&language.initializer), Some(Type::String));
}

#[test]
fn checks_file_level_type_aliases_as_transparent_types() {
    let source = "typealias UserKey = Key typealias Key = Int typealias Keys = Array<UserKey> typealias MaybeKey = UserKey? typealias KeyLabel = (UserKey, String) struct User { key: UserKey } fn identity(value: UserKey) -> UserKey { return value } fn select(value: MaybeKey) -> Key { return value otherwise 0 } fn main() { const user = User(key: identity(42)) const keys: Keys = [user.key] const label: KeyLabel = (user.key, \"id\") const same: UserKey = keys[0] print(select(nil)) print(label.1) print(same) }";
    let program = parse(source).expect("type alias program should parse");
    let analysis = analyze(source, &program).expect("type aliases should resolve transparently");
    assert_eq!(
        analysis.type_aliases.get("UserKey"),
        Some(&Type::Integer(IntegerKind::INT))
    );
    assert_eq!(
        analysis.type_aliases.get("Keys"),
        Some(&Type::Array(Box::new(Type::Integer(IntegerKind::INT))))
    );
    assert_eq!(
        analysis.type_aliases.get("MaybeKey"),
        Some(&Type::Optional(Box::new(Type::Integer(IntegerKind::INT))))
    );
    assert_eq!(
        analysis.type_aliases.get("KeyLabel"),
        Some(&Type::Tuple(vec![
            Type::Integer(IntegerKind::INT),
            Type::String
        ]))
    );
}

#[test]
fn rejects_recursive_and_duplicate_type_aliases() {
    for source in [
        "typealias Loop = Loop fn main() {}",
        "typealias Left = Right typealias Right = Left fn main() {}",
    ] {
        let errors = analyze_source(source).expect_err("recursive aliases should be rejected");
        assert!(
            errors
                .iter()
                .any(|error| { matches!(error.kind, SemanticErrorKind::RecursiveTypeAlias(_)) })
        );
    }

    for source in [
        "typealias Value = Int typealias Value = String fn main() {}",
        "typealias Int = String fn main() {}",
        "struct User { id: Int } typealias User = Int fn main() {}",
        "protocol Identifiable {} typealias Identifiable = Int fn main() {}",
    ] {
        let errors = analyze_source(source).expect_err("duplicate type names should be rejected");
        assert!(
            errors
                .iter()
                .any(|error| { matches!(error.kind, SemanticErrorKind::DuplicateTypeAlias(_)) })
        );
    }
}

#[test]
fn a_method_on_the_wrong_receiver_reports_errors_and_does_not_panic() {
    // Recovery types the receiver twice.
    for call in ["x.checkedAt(0)", "x.append(0)"] {
        let source = format!("fn main() {{ const x = 1 const y = {call} }}");
        analyze_source(&source).expect_err("an Int has no array methods");
    }
}
