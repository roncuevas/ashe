use crate::{FrontendError, ParseError, ParseErrorKind, parse};
use ashe_ast::*;

#[test]
fn parses_interpolated_strings_and_decodes_escapes() {
    let program = parse(r#"fn main() { print("Hello, \(uppercase("Ashe"))!\n") }"#)
        .expect("interpolation expression should parse");
    let Statement::Expression(call) = &program.functions[0].body.statements[0] else {
        panic!("expected print call");
    };
    let ExpressionKind::Call { arguments, .. } = &call.kind else {
        panic!("expected call expression");
    };
    let ExpressionKind::StringInterpolation(parts) = &arguments[0].kind else {
        panic!("expected interpolated string");
    };
    assert!(matches!(&parts[0], StringPart::Text(text) if text == "Hello, "));
    let StringPart::Interpolation(expression) = &parts[1] else {
        panic!("expected interpolation expression");
    };
    assert!(matches!(expression.kind, ExpressionKind::Call { .. }));
    assert!(matches!(&parts[2], StringPart::Text(text) if text == "!\n"));
}
#[test]
fn parses_multiline_strings_and_preserves_content() {
    let program = parse("fn main() { print(\"\"\"first\n  second\\n\\(1)\"\"\") }")
        .expect("triple-quoted string should parse");
    let Statement::Expression(call) = &program.functions[0].body.statements[0] else {
        panic!("expected print call");
    };
    let ExpressionKind::Call { arguments, .. } = &call.kind else {
        panic!("expected call expression");
    };
    let ExpressionKind::StringInterpolation(parts) = &arguments[0].kind else {
        panic!("expected interpolation");
    };
    assert!(matches!(&parts[0], StringPart::Text(text) if text == "first\n  second\n"));
    assert!(matches!(parts[1], StringPart::Interpolation(_)));
}
#[test]
fn parses_single_scalar_character_literals_and_escapes() {
    let program =
        parse(r"fn main() { print('ñ') print('\n') }").expect("character literals should parse");
    let Statement::Expression(first) = &program.functions[0].body.statements[0] else {
        panic!("expected print expression");
    };
    let ExpressionKind::Call { arguments, .. } = &first.kind else {
        panic!("expected call");
    };
    assert!(matches!(
        arguments[0].kind,
        ExpressionKind::CharacterLiteral('ñ')
    ));

    let Statement::Expression(second) = &program.functions[0].body.statements[1] else {
        panic!("expected print expression");
    };
    let ExpressionKind::Call { arguments, .. } = &second.kind else {
        panic!("expected call");
    };
    assert!(matches!(
        arguments[0].kind,
        ExpressionKind::CharacterLiteral('\n')
    ));
}
#[test]
fn rejects_character_literals_with_invalid_scalar_count_or_escape() {
    for source in [
        "fn main() { print('') }",
        "fn main() { print('ab') }",
        r"fn main() { print('\q') }",
    ] {
        assert!(matches!(
            parse(source),
            Err(FrontendError::Syntax(ParseError {
                kind: ParseErrorKind::InvalidCharacterLiteral,
                ..
            }))
        ));
    }
}
#[test]
fn rejects_unknown_escapes_and_nested_interpolation() {
    let unknown = parse(r#"fn main() { print("bad\q") }"#).expect_err("unknown escape should fail");
    assert!(matches!(
        unknown,
        FrontendError::Syntax(ParseError {
            kind: ParseErrorKind::InvalidStringEscape('q'),
            ..
        })
    ));

    let nested = parse(r#"fn main() { print("\(wrap("nested \(value)"))") }"#)
        .expect_err("nested interpolation is unsupported");
    assert!(matches!(
        nested,
        FrontendError::Syntax(ParseError {
            kind: ParseErrorKind::NestedInterpolation,
            ..
        })
    ));
}
