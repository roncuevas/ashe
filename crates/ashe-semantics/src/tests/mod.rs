use ashe_ast::{ExpressionKind, Statement};
use ashe_parser::parse;

use super::{SemanticErrorKind, Type, analyze};

fn analyze_source(source: &str) -> Result<super::Analysis, Vec<super::SemanticError>> {
    let program = parse(source).expect("test source should parse");
    analyze(source, &program)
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
