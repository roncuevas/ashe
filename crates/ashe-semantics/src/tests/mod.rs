use ashe_ast::{ExpressionKind, Statement};
use ashe_parser::parse;

use super::{SemanticErrorKind, Type, analyze};

fn analyze_source(source: &str) -> Result<super::Analysis, Vec<super::SemanticError>> {
    let program = parse(source).expect("test source should parse");
    analyze(source, &program)
}

#[test]
fn rejects_parameter_modes_until_move_and_borrow_analysis_is_available() {
    for (mode, source) in [
        ("own", "fn take(value: own String) {} fn main() {}"),
        (
            "borrow mutable",
            "fn update(value: borrow mutable String) {} fn main() {}",
        ),
        ("copy", "fn duplicate(value: copy Int) {} fn main() {}"),
    ] {
        let errors = analyze_source(source).expect_err("unimplemented modes must be rejected");
        assert!(errors.iter().any(|error| {
            matches!(
                error.kind,
                SemanticErrorKind::UnsupportedParameterOwnership(_)
            ) && error.message().contains(mode)
        }));
    }
    analyze_source("fn inspect(value: borrow String) {} fn main() {}")
        .expect("explicit immutable borrow matches the default mode");
}

#[path = "aggregates.rs"]
mod aggregates;
#[path = "basics.rs"]
mod basics;
#[path = "expressions_and_control_flow.rs"]
mod expressions_and_control_flow;
#[path = "functions_and_errors.rs"]
mod functions_and_errors;
#[path = "generics_protocols.rs"]
mod generics_protocols;
