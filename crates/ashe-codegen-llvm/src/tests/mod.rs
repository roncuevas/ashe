use ashe_ir::{
    BinaryOperator, BindingPattern, DropBinding, Enum, EnumCase, Expression, ExpressionKind,
    Function, Parameter, ParameterOwnership, Program, Statement, StringPart, Struct, StructField,
    Type, ValueOwnership,
};

use super::{
    CodegenError, CodegenErrorKind, FunctionEmitter, ModuleEmitter, emit,
    emit_with_allocation_tracking, emit_with_debug_info,
};
use ashe_ir::Span;

fn span() -> Span {
    Span { start: 0, end: 0 }
}

#[path = "aggregate_cleanup.rs"]
mod aggregate_cleanup;
#[path = "arrays.rs"]
mod arrays;
#[path = "debug_and_control_flow.rs"]
mod debug_and_control_flow;
#[path = "emission.rs"]
mod emission;
#[path = "ownership.rs"]
mod ownership;
