//! The one walk over a [`Program`]'s source positions.

use crate::{
    BindingPattern, Block, Expression, ExpressionKind, Program, Span, Statement, StringPart,
    TypeName, TypeNameKind,
};

/// What a visited span belongs to.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum NodeKind {
    Program,
    Import,
    ForeignBlock,
    ForeignFunction,
    ExportAttribute,
    Function,
    Parameter,
    TypeParameter,
    TypeAlias,
    Protocol,
    Requirement,
    Enum,
    EnumCase,
    Struct,
    Field,
    Type,
    Block,
    /// The block the parser makes for a `= expression` body.
    SyntheticBlock,
    Binding,
    Pattern,
    Assignment,
    Return,
    /// The `return` the parser makes for a `= expression` body.
    SyntheticReturn,
    Throw,
    If,
    IfLet,
    While,
    DoWhile,
    ForRange,
    ForCollection,
    Break,
    Continue,
    DoCatch,
    TaskGroup,
    Task,
    Switch,
    SwitchCase,
    CaseBody,
    /// An expression that is a statement by itself.
    ExpressionStatement,
    Expression,
    Argument,
    FieldValue,
    /// A position that is not a node: the `async` modifier or the name bound
    /// by `if const`.
    Token,
}

impl Program {
    /// Shifts every source span by `offset`, for deterministic multi-source bundles.
    #[doc(hidden)]
    pub fn shift_spans(&mut self, offset: usize) {
        self.for_each_span(&mut |span| {
            span.start += offset;
            span.end += offset;
        });
    }

    /// Visits every source span in the program, so that positions can be
    /// moved, or cleared to compare two programs by structure alone.
    #[doc(hidden)]
    pub fn for_each_span<F: FnMut(&mut Span)>(&mut self, visit: &mut F) {
        self.visit_nodes(&mut |_, span| visit(span));
    }

    /// [`Program::for_each_span`], also saying what each span belongs to. A
    /// node is visited before the nodes inside it. The matches name every
    /// variant, so a new kind of syntax does not compile without a
    /// [`NodeKind`].
    #[doc(hidden)]
    pub fn visit_nodes<F: FnMut(NodeKind, &mut Span)>(&mut self, visit: &mut F) {
        fn visit_type<F: FnMut(NodeKind, &mut Span)>(type_name: &mut TypeName, visit: &mut F) {
            visit(NodeKind::Type, &mut type_name.span);
            if let TypeNameKind::Named { arguments, .. } = &mut type_name.kind {
                for argument in arguments {
                    visit_type(argument, visit);
                }
            } else if let TypeNameKind::Tuple(elements) = &mut type_name.kind {
                for element in elements {
                    visit_type(element, visit);
                }
            }
        }

        fn visit_pattern<F: FnMut(NodeKind, &mut Span)>(
            pattern: &mut BindingPattern,
            visit: &mut F,
        ) {
            match pattern {
                BindingPattern::Name { span, .. } | BindingPattern::Discard { span } => {
                    visit(NodeKind::Pattern, span);
                }
                BindingPattern::Tuple { elements, span } => {
                    visit(NodeKind::Pattern, span);
                    for element in elements {
                        visit_pattern(element, visit);
                    }
                }
            }
        }

        fn visit_expression<F: FnMut(NodeKind, &mut Span)>(
            expression: &mut Expression,
            visit: &mut F,
        ) {
            visit(NodeKind::Expression, &mut expression.span);
            visit_operands(expression, visit);
        }

        fn visit_operands<F: FnMut(NodeKind, &mut Span)>(
            expression: &mut Expression,
            visit: &mut F,
        ) {
            match &mut expression.kind {
                ExpressionKind::NilCoalescing { optional, fallback }
                | ExpressionKind::Binary {
                    left: optional,
                    right: fallback,
                    ..
                } => {
                    visit_expression(optional, visit);
                    visit_expression(fallback, visit);
                }
                ExpressionKind::Await(inner)
                | ExpressionKind::Try(inner)
                | ExpressionKind::Unary { operand: inner, .. } => visit_expression(inner, visit),
                ExpressionKind::UnsafeBlock(block) => visit_block(NodeKind::Block, block, visit),
                ExpressionKind::StructLiteral { fields, .. } => {
                    for field in fields {
                        visit(NodeKind::FieldValue, &mut field.span);
                        visit_expression(&mut field.value, visit);
                    }
                }
                ExpressionKind::Call { callee, arguments } => {
                    visit_expression(callee, visit);
                    for argument in arguments {
                        visit_expression(argument, visit);
                    }
                }
                ExpressionKind::LabeledCall { callee, arguments } => {
                    visit_expression(callee, visit);
                    for argument in arguments {
                        visit(NodeKind::Argument, &mut argument.span);
                        visit_expression(&mut argument.value, visit);
                    }
                }
                ExpressionKind::ArrayLiteral(elements) | ExpressionKind::TupleLiteral(elements) => {
                    for element in elements {
                        visit_expression(element, visit);
                    }
                }
                ExpressionKind::Subscript { target, index } => {
                    visit_expression(target, visit);
                    visit_expression(index, visit);
                }
                ExpressionKind::MemberAccess { target, .. } => visit_expression(target, visit),
                ExpressionKind::StringInterpolation(parts) => {
                    for part in parts {
                        if let StringPart::Interpolation(expression) = part {
                            visit_expression(expression, visit);
                        }
                    }
                }
                ExpressionKind::Identifier(_)
                | ExpressionKind::IntegerLiteral(_)
                | ExpressionKind::FloatLiteral(_)
                | ExpressionKind::CharacterLiteral(_)
                | ExpressionKind::StringLiteral(_)
                | ExpressionKind::BooleanLiteral(_)
                | ExpressionKind::NilLiteral => {}
            }
        }

        fn visit_block<F: FnMut(NodeKind, &mut Span)>(
            kind: NodeKind,
            block: &mut Block,
            visit: &mut F,
        ) {
            visit(kind, &mut block.span);
            for statement in &mut block.statements {
                visit_statement(statement, visit);
            }
        }

        fn visit_statement<F: FnMut(NodeKind, &mut Span)>(
            statement: &mut Statement,
            visit: &mut F,
        ) {
            match statement {
                Statement::Binding(binding) => {
                    visit(NodeKind::Binding, &mut binding.span);
                    if let Some(span) = &mut binding.async_span {
                        visit(NodeKind::Token, span);
                    }
                    visit_pattern(&mut binding.pattern, visit);
                    if let Some(type_name) = &mut binding.type_annotation {
                        visit_type(type_name, visit);
                    }
                    visit_expression(&mut binding.initializer, visit);
                }
                Statement::Assignment(assignment) => {
                    visit(NodeKind::Assignment, &mut assignment.span);
                    visit_expression(&mut assignment.target, visit);
                    visit_expression(&mut assignment.value, visit);
                }
                Statement::Return { value, span } => {
                    visit(NodeKind::Return, span);
                    if let Some(value) = value {
                        visit_expression(value, visit);
                    }
                }
                Statement::Throw { value, span } => {
                    visit(NodeKind::Throw, span);
                    visit_expression(value, visit);
                }
                Statement::If {
                    condition,
                    then_block,
                    else_block,
                    span,
                } => {
                    visit(NodeKind::If, span);
                    visit_expression(condition, visit);
                    visit_block(NodeKind::Block, then_block, visit);
                    if let Some(block) = else_block {
                        visit_block(NodeKind::Block, block, visit);
                    }
                }
                Statement::IfLet {
                    target_span,
                    value,
                    then_block,
                    else_block,
                    span,
                    ..
                } => {
                    visit(NodeKind::IfLet, span);
                    visit(NodeKind::Token, target_span);
                    visit_expression(value, visit);
                    visit_block(NodeKind::Block, then_block, visit);
                    if let Some(block) = else_block {
                        visit_block(NodeKind::Block, block, visit);
                    }
                }
                Statement::While {
                    condition,
                    body,
                    span,
                } => {
                    visit(NodeKind::While, span);
                    visit_expression(condition, visit);
                    visit_block(NodeKind::Block, body, visit);
                }
                Statement::DoWhile {
                    body,
                    condition,
                    span,
                } => {
                    visit(NodeKind::DoWhile, span);
                    visit_block(NodeKind::Block, body, visit);
                    visit_expression(condition, visit);
                }
                Statement::ForInRange {
                    start,
                    end,
                    body,
                    span,
                    ..
                } => {
                    visit(NodeKind::ForRange, span);
                    visit_expression(start, visit);
                    visit_expression(end, visit);
                    visit_block(NodeKind::Block, body, visit);
                }
                Statement::ForInCollection {
                    collection,
                    body,
                    span,
                    ..
                } => {
                    visit(NodeKind::ForCollection, span);
                    visit_expression(collection, visit);
                    visit_block(NodeKind::Block, body, visit);
                }
                Statement::Break { span } => visit(NodeKind::Break, span),
                Statement::Continue { span } => visit(NodeKind::Continue, span),
                Statement::DoCatch {
                    body,
                    catch_body,
                    span,
                    ..
                } => {
                    visit(NodeKind::DoCatch, span);
                    visit_block(NodeKind::Block, body, visit);
                    visit_block(NodeKind::Block, catch_body, visit);
                }
                Statement::TaskGroup { body, span } => {
                    visit(NodeKind::TaskGroup, span);
                    visit_block(NodeKind::Block, body, visit);
                }
                Statement::Task { body, span } => {
                    visit(NodeKind::Task, span);
                    visit_block(NodeKind::Block, body, visit);
                }
                Statement::Switch { value, cases, span } => {
                    visit(NodeKind::Switch, span);
                    visit_expression(value, visit);
                    for case in cases {
                        visit(NodeKind::SwitchCase, &mut case.span);
                        for pattern in &mut case.payload_bindings {
                            visit_pattern(pattern, visit);
                        }
                        visit_block(NodeKind::CaseBody, &mut case.body, visit);
                    }
                }
                Statement::Expression(expression) => {
                    visit(NodeKind::ExpressionStatement, &mut expression.span);
                    visit_operands(expression, visit);
                }
            }
        }

        visit(NodeKind::Program, &mut self.span);
        for import in &mut self.imports {
            visit(NodeKind::Import, &mut import.span);
        }
        for block in &mut self.foreign_blocks {
            visit(NodeKind::ForeignBlock, &mut block.span);
            for function in &mut block.functions {
                visit(NodeKind::ForeignFunction, &mut function.span);
                if let Some(span) = &mut function.async_span {
                    visit(NodeKind::Token, span);
                }
                for parameter in &mut function.parameters {
                    visit(NodeKind::Parameter, &mut parameter.span);
                    visit_type(&mut parameter.type_name, visit);
                }
                for parameter in &mut function.type_parameters {
                    visit(NodeKind::TypeParameter, &mut parameter.span);
                }
                if let Some(type_name) = &mut function.return_type {
                    visit_type(type_name, visit);
                }
                if let Some(type_name) = &mut function.throws_type {
                    visit_type(type_name, visit);
                }
            }
        }
        for alias in &mut self.type_aliases {
            visit(NodeKind::TypeAlias, &mut alias.span);
            visit_type(&mut alias.type_name, visit);
        }
        for protocol in &mut self.protocols {
            visit(NodeKind::Protocol, &mut protocol.span);
            for property in &mut protocol.properties {
                visit(NodeKind::Requirement, &mut property.span);
                visit_type(&mut property.type_name, visit);
            }
        }
        for declaration in &mut self.enums {
            visit(NodeKind::Enum, &mut declaration.span);
            for parameter in &mut declaration.type_parameters {
                visit(NodeKind::TypeParameter, &mut parameter.span);
            }
            for case in &mut declaration.cases {
                visit(NodeKind::EnumCase, &mut case.span);
                for type_name in &mut case.payload_types {
                    visit_type(type_name, visit);
                }
            }
        }
        for declaration in &mut self.structs {
            visit(NodeKind::Struct, &mut declaration.span);
            for parameter in &mut declaration.type_parameters {
                visit(NodeKind::TypeParameter, &mut parameter.span);
            }
            for field in &mut declaration.fields {
                visit(NodeKind::Field, &mut field.span);
                visit_type(&mut field.type_name, visit);
            }
        }
        for function in &mut self.functions {
            visit(NodeKind::Function, &mut function.span);
            if let Some(span) = &mut function.async_span {
                visit(NodeKind::Token, span);
            }
            for parameter in &mut function.parameters {
                visit(NodeKind::Parameter, &mut parameter.span);
                visit_type(&mut parameter.type_name, visit);
            }
            for parameter in &mut function.type_parameters {
                visit(NodeKind::TypeParameter, &mut parameter.span);
            }
            if let Some(type_name) = &mut function.return_type {
                visit_type(type_name, visit);
            }
            if let Some(type_name) = &mut function.throws_type {
                visit_type(type_name, visit);
            }
            if let Some(export) = &mut function.export {
                visit(NodeKind::ExportAttribute, &mut export.span);
            }
            if function.expression_body {
                // The parser made the block and the `return`: they have no
                // text of their own.
                visit(NodeKind::SyntheticBlock, &mut function.body.span);
                for statement in &mut function.body.statements {
                    if let Statement::Return { value, span } = statement {
                        visit(NodeKind::SyntheticReturn, span);
                        if let Some(value) = value {
                            visit_expression(value, visit);
                        }
                    } else {
                        visit_statement(statement, visit);
                    }
                }
            } else {
                visit_block(NodeKind::Block, &mut function.body, visit);
            }
        }
    }
}
