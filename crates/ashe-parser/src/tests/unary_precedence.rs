//! Shape of prefix `-`, `+`, `~`, and `!` against binary operators, per
//! docs/research/A1_UNARY_PRECEDENCE_SPEC.md sections 8.0, 8.1, and 8.6.

use super::shape::{initializer, shape};
use crate::{FrontendError, parse};
use ashe_ast::*;

fn assert_shapes(cases: &[(&str, &str)]) {
    for (source, expected) in cases {
        assert_eq!(shape(source), *expected, "{source}");
    }
}

#[test]
fn incompatibility_regressions_have_the_approved_shape() {
    assert_shapes(&[
        ("12 / -2 * 3", "(* (/ 12 (- 2)) 3)"),
        ("-a * 2", "(* (- a) 2)"),
        ("-a / 2", "(/ (- a) 2)"),
        ("-128 * x", "(* (- 128) x)"),
        ("7 * -3 / 2", "(/ (* 7 (- 3)) 2)"),
        ("100 / -10 / 2", "(/ (/ 100 (- 10)) 2)"),
        ("12 / -1 / 2", "(/ (/ 12 (- 1)) 2)"),
        ("~-5 * 3", "(* (~ (- 5)) 3)"),
        ("12 / +2 * 3", "(* (/ 12 (+ 2)) 3)"),
        ("12.0 / -2.0 * 3.0", "(* (/ 12.0 (- 2.0)) 3.0)"),
    ]);
}

#[test]
fn signs_bind_one_unary_operand_and_binary_operators_stay_left_associative() {
    assert_shapes(&[
        ("-a * b", "(* (- a) b)"),
        ("-a / b", "(/ (- a) b)"),
        ("-a % b", "(% (- a) b)"),
        ("-a * b / c", "(/ (* (- a) b) c)"),
        ("a * -b", "(* a (- b))"),
        ("a / -b * c", "(* (/ a (- b)) c)"),
        ("a * -b / c", "(/ (* a (- b)) c)"),
        ("a / -b / c", "(/ (/ a (- b)) c)"),
        ("a - b", "(- a b)"),
        ("a--b", "(- a (- b))"),
        ("a - -b * c", "(- a (* (- b) c))"),
        ("a * -b * -c / -d", "(/ (* (* a (- b)) (- c)) (- d))"),
        ("+a * b", "(* (+ a) b)"),
        ("a / +b * c", "(* (/ a (+ b)) c)"),
    ]);
}

#[test]
fn prefix_operators_nest_right_to_left() {
    assert_shapes(&[
        ("--x", "(- (- x))"),
        ("---x", "(- (- (- x)))"),
        ("-+-x", "(- (+ (- x)))"),
        ("~~-x", "(~ (~ (- x)))"),
        ("--a * b", "(* (- (- a)) b)"),
        ("~-a * b", "(* (~ (- a)) b)"),
        ("-~a * b", "(* (- (~ a)) b)"),
        ("~+a * b", "(* (~ (+ a)) b)"),
    ]);
}

#[test]
fn looser_operators_parentheses_and_logical_not_are_unchanged() {
    assert_shapes(&[
        ("-a + b", "(+ (- a) b)"),
        ("-a << 1", "(<< (- a) 1)"),
        ("-a & b", "(& (- a) b)"),
        ("-a == b", "(== (- a) b)"),
        ("-a ?? b", "(?? (- a) b)"),
        ("-(a * b)", "(- (* a b))"),
        ("(-a) * b", "(* (- a) b)"),
        ("((-a)) * b", "(* (- a) b)"),
        ("-((a)) * b", "(* (- a) b)"),
        ("-(a / b) * c", "(* (- (/ a b)) c)"),
        ("!a == b", "(== (! a) b)"),
        ("!a && b", "(&& (! a) b)"),
        // `!` keeps its binding: it still takes a whole multiplicative chain.
        ("!a * b", "(! (* a b))"),
    ]);
}

#[test]
fn postfix_forms_bind_before_signs_and_signs_before_multiplication() {
    assert_shapes(&[
        ("-f(a) * b", "(* (- (call f a)) b)"),
        ("-p.x * b", "(* (- (. p x)) b)"),
        ("-xs[0] * b", "(* (- (index xs 0)) b)"),
        ("-await f() * b", "(* (- (await (call f))) b)"),
        ("-try f() + 1", "(- (try (+ (call f) 1)))"),
        (
            "12 / -xs[0].count * 3",
            "(* (/ 12 (- (. (index xs 0) count))) 3)",
        ),
        ("-x.method()", "(- (call (. x method)))"),
        ("-5.checkedAdd(1)", "(- (call (. 5 checkedAdd) 1))"),
        ("Int8(-x) * y", "(* (call Int8 (- x)) y)"),
        ("-Int8(x) * y", "(* (- (call Int8 x)) y)"),
        ("Int8(-a * b)", "(call Int8 (* (- a) b))"),
    ]);
}

#[test]
fn remainder_chains_associate_left_around_signs() {
    assert_shapes(&[
        ("12 / -5 % 3", "(% (/ 12 (- 5)) 3)"),
        ("7 % -5 * 3", "(* (% 7 (- 5)) 3)"),
        ("7 * -5 % 3", "(% (* 7 (- 5)) 3)"),
        ("a % -b % c", "(% (% a (- b)) c)"),
        ("a % -b * -c % d", "(% (* (% a (- b)) (- c)) d)"),
        ("12 / -(5 % 3)", "(/ 12 (- (% 5 3)))"),
        ("7 % -(5 * 3)", "(% 7 (- (* 5 3)))"),
        ("7 * -(5 % 3)", "(* 7 (- (% 5 3)))"),
        ("-(a % b)", "(- (% a b))"),
    ]);
}

#[test]
fn a_sign_ignores_spaces_and_line_breaks() {
    assert_shapes(&[
        ("- a * b", "(* (- a) b)"),
        ("-\na * b", "(* (- a) b)"),
        // After an operand, a line that starts with `-` is still a subtraction.
        ("x\n-a * b", "(- x (* a b))"),
        ("x\n- -a * b", "(- x (* (- a) b))"),
    ]);
}

#[test]
fn a_unary_node_spans_only_its_operand() {
    let source = "-a * b";
    let expression = initializer(source);
    let ExpressionKind::Binary { left, .. } = &expression.kind else {
        panic!("expected a product")
    };
    assert!(matches!(left.kind, ExpressionKind::Unary { .. }));
    assert_eq!(left.span.end - left.span.start, "-a".len());
    assert_eq!(expression.span.end - expression.span.start, source.len());
}

#[test]
fn a_sign_without_an_operand_is_a_syntax_error_at_the_missing_operand() {
    for (source, offending_token) in [("-", '}'), ("a * -", '}'), ("-* a", '*')] {
        let program = format!("fn main() {{ const r = {source} }}");
        let Err(FrontendError::Syntax(error)) = parse(&program) else {
            panic!("`{source}` should be a syntax error")
        };
        let offending = if offending_token == '}' {
            program.rfind(offending_token)
        } else {
            program.find(offending_token)
        }
        .expect("offending token");
        assert_eq!(error.span.start, offending, "{source}: {error:?}");
    }
}
