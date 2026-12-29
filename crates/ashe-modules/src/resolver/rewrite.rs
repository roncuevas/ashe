use ashe_ast::{Block, Expression, ExpressionKind, Program, Statement, TypeName, TypeNameKind};

use super::{DeclarationKind, ModuleScope, Namespace};
use crate::{ModuleError, ModuleErrorKind, ModuleId, ModuleLocation, Reference};

/// What rewriting one module produces besides the rewritten program.
pub(super) struct Sink<'a> {
    pub(super) errors: &'a mut Vec<ModuleError>,
    /// `None` unless the caller asked for references, as `check` does not.
    pub(super) references: Option<&'a mut Vec<Reference>>,
}

pub(super) fn rewrite_program(
    program: &mut Program,
    module: &ModuleId,
    scope: &ModuleScope,
    entry_point_package: Option<&str>,
    sink: &mut Sink,
) {
    for alias in &mut program.type_aliases {
        alias.name = local_symbol(
            scope,
            Namespace::Type,
            &alias.name,
            DeclarationKind::TypeAlias,
        );
        rewrite_type(&mut alias.type_name, module, scope, &[], sink);
    }
    for protocol in &mut program.protocols {
        protocol.name = local_symbol(
            scope,
            Namespace::Protocol,
            &protocol.name,
            DeclarationKind::Protocol,
        );
        for property in &mut protocol.properties {
            rewrite_type(&mut property.type_name, module, scope, &[], sink);
        }
    }
    for enum_decl in &mut program.enums {
        enum_decl.name = local_symbol(
            scope,
            Namespace::Type,
            &enum_decl.name,
            DeclarationKind::Enum,
        );
        let generic_names = generic_names(&enum_decl.type_parameters);
        rewrite_type_parameter_constraints(&mut enum_decl.type_parameters, module, scope, sink);
        for case in &mut enum_decl.cases {
            for payload in &mut case.payload_types {
                rewrite_type(payload, module, scope, &generic_names, sink);
            }
        }
        rewrite_conformances(
            &mut enum_decl.conformances,
            module,
            scope,
            enum_decl.span,
            sink,
        );
    }
    for struct_decl in &mut program.structs {
        struct_decl.name = local_symbol(
            scope,
            Namespace::Type,
            &struct_decl.name,
            DeclarationKind::Struct,
        );
        let generic_names = generic_names(&struct_decl.type_parameters);
        rewrite_type_parameter_constraints(&mut struct_decl.type_parameters, module, scope, sink);
        for field in &mut struct_decl.fields {
            rewrite_type(&mut field.type_name, module, scope, &generic_names, sink);
        }
        rewrite_conformances(
            &mut struct_decl.conformances,
            module,
            scope,
            struct_decl.span,
            sink,
        );
    }
    for block in &mut program.foreign_blocks {
        for function in &mut block.functions {
            // The C symbol is kept in `symbol`; only the referenced name changes.
            function.name = local_symbol(
                scope,
                Namespace::Function,
                &function.name,
                DeclarationKind::Foreign,
            );
        }
    }
    for function in &mut program.functions {
        if function.name == "main"
            && module.logical_path == ["main"]
            && entry_point_package.is_none_or(|package| package == module.package)
        {
            // Only the package entry-point module retains the native `main` symbol.
        } else {
            function.name = local_symbol(
                scope,
                Namespace::Function,
                &function.name,
                DeclarationKind::Function,
            );
        }
        let generic_names = generic_names(&function.type_parameters);
        for parameter in &mut function.parameters {
            rewrite_type(
                &mut parameter.type_name,
                module,
                scope,
                &generic_names,
                sink,
            );
        }
        rewrite_type_parameter_constraints(&mut function.type_parameters, module, scope, sink);
        if let Some(return_type) = &mut function.return_type {
            rewrite_type(return_type, module, scope, &generic_names, sink);
        }
        if let Some(throws_type) = &mut function.throws_type {
            rewrite_type(throws_type, module, scope, &generic_names, sink);
        }
        rewrite_block(&mut function.body, module, scope, sink);
    }
}

fn generic_names(type_parameters: &[ashe_ast::TypeParameter]) -> Vec<String> {
    type_parameters
        .iter()
        .map(|parameter| parameter.name.clone())
        .collect()
}

/// Resolves protocol constraints of generic parameters. Parameter names are not
/// module symbols, so they are never rewritten themselves.
fn rewrite_type_parameter_constraints(
    type_parameters: &mut [ashe_ast::TypeParameter],
    module: &ModuleId,
    scope: &ModuleScope,
    sink: &mut Sink,
) {
    for type_parameter in type_parameters {
        rewrite_conformances(
            &mut type_parameter.constraints,
            module,
            scope,
            type_parameter.span,
            sink,
        );
    }
}

fn local_symbol(
    scope: &ModuleScope,
    namespace: Namespace,
    name: &str,
    expected_kind: DeclarationKind,
) -> String {
    scope
        .visible
        .get(&(namespace, name.to_owned()))
        .filter(|symbol| symbol.kind == expected_kind)
        .map_or_else(|| name.to_owned(), |symbol| symbol.canonical_name.clone())
}

fn resolve_symbol(
    module: &ModuleId,
    scope: &ModuleScope,
    namespace: Namespace,
    name: &str,
    span: ashe_ast::Span,
    sink: &mut Sink,
) -> String {
    if let Some(symbol) = scope.visible.get(&(namespace, name.to_owned())) {
        // The one place that decides what a top-level name refers to, so the
        // one place that records it.
        if let Some(references) = sink.references.as_deref_mut() {
            references.push(Reference {
                module: module.clone(),
                span,
                target: symbol.module.clone(),
                kind: symbol.kind,
                name: symbol.name.clone(),
            });
        }
        return symbol.canonical_name.clone();
    }
    if let Some(symbol) = scope.inaccessible.get(&(namespace, name.to_owned())) {
        sink.errors.push(ModuleError {
            kind: ModuleErrorKind::InaccessibleSymbol {
                name: name.to_owned(),
                namespace: namespace.label(),
                visibility: symbol.visibility,
            },
            module: module.clone(),
            span,
            related: Some(ModuleLocation {
                module: symbol.module.clone(),
                span: symbol.span,
            }),
        });
    }
    name.to_owned()
}

fn rewrite_type(
    type_name: &mut TypeName,
    module: &ModuleId,
    scope: &ModuleScope,
    generic_names: &[String],
    sink: &mut Sink,
) {
    match &mut type_name.kind {
        TypeNameKind::Tuple(elements) => {
            for element in elements {
                rewrite_type(element, module, scope, generic_names, sink);
            }
        }
        TypeNameKind::Named { name, arguments } => {
            if !generic_names.iter().any(|generic| generic == name) {
                *name = resolve_symbol(module, scope, Namespace::Type, name, type_name.span, sink);
            }
            for argument in arguments {
                rewrite_type(argument, module, scope, generic_names, sink);
            }
        }
    }
}

fn rewrite_conformances(
    conformances: &mut [String],
    module: &ModuleId,
    scope: &ModuleScope,
    span: ashe_ast::Span,
    sink: &mut Sink,
) {
    for conformance in conformances {
        *conformance = resolve_symbol(module, scope, Namespace::Protocol, conformance, span, sink);
    }
}

fn rewrite_block(block: &mut Block, module: &ModuleId, scope: &ModuleScope, sink: &mut Sink) {
    for statement in &mut block.statements {
        match statement {
            Statement::Binding(binding) => {
                rewrite_expression(&mut binding.initializer, module, scope, sink)
            }
            Statement::Assignment(assignment) => {
                rewrite_expression(&mut assignment.target, module, scope, sink);
                rewrite_expression(&mut assignment.value, module, scope, sink);
            }
            Statement::Return { value, .. } => {
                if let Some(value) = value {
                    rewrite_expression(value, module, scope, sink);
                }
            }
            Statement::Throw { value, .. } => rewrite_expression(value, module, scope, sink),
            Statement::If {
                condition,
                then_block,
                else_block,
                ..
            } => {
                rewrite_expression(condition, module, scope, sink);
                rewrite_block(then_block, module, scope, sink);
                if let Some(block) = else_block {
                    rewrite_block(block, module, scope, sink);
                }
            }
            Statement::IfLet {
                value,
                then_block,
                else_block,
                ..
            } => {
                rewrite_expression(value, module, scope, sink);
                rewrite_block(then_block, module, scope, sink);
                if let Some(block) = else_block {
                    rewrite_block(block, module, scope, sink);
                }
            }
            Statement::While {
                condition, body, ..
            } => {
                rewrite_expression(condition, module, scope, sink);
                rewrite_block(body, module, scope, sink);
            }
            Statement::DoWhile {
                body, condition, ..
            } => {
                rewrite_block(body, module, scope, sink);
                rewrite_expression(condition, module, scope, sink);
            }
            Statement::ForInRange {
                start, end, body, ..
            } => {
                rewrite_expression(start, module, scope, sink);
                rewrite_expression(end, module, scope, sink);
                rewrite_block(body, module, scope, sink);
            }
            Statement::ForInCollection {
                collection, body, ..
            } => {
                rewrite_expression(collection, module, scope, sink);
                rewrite_block(body, module, scope, sink);
            }
            Statement::DoCatch {
                body, catch_body, ..
            } => {
                rewrite_block(body, module, scope, sink);
                rewrite_block(catch_body, module, scope, sink);
            }
            Statement::TaskGroup { body, .. } | Statement::Task { body, .. } => {
                rewrite_block(body, module, scope, sink);
            }
            Statement::Switch { value, cases, .. } => {
                rewrite_expression(value, module, scope, sink);
                for case in cases {
                    rewrite_block(&mut case.body, module, scope, sink);
                }
            }
            Statement::Expression(expression) => {
                rewrite_expression(expression, module, scope, sink);
            }
            Statement::Break { .. } | Statement::Continue { .. } => {}
        }
    }
}

fn rewrite_expression(
    expression: &mut Expression,
    module: &ModuleId,
    scope: &ModuleScope,
    sink: &mut Sink,
) {
    match &mut expression.kind {
        ExpressionKind::Call { callee, arguments } => {
            rewrite_callee(callee, module, scope, sink);
            for argument in arguments {
                rewrite_expression(argument, module, scope, sink);
            }
        }
        ExpressionKind::LabeledCall { callee, arguments }
            if let ExpressionKind::Identifier(name) = &callee.kind
                && arguments.iter().all(|argument| argument.label.is_some())
                && (scope
                    .visible
                    .get(&(Namespace::Type, name.clone()))
                    .is_some_and(|symbol| symbol.kind == DeclarationKind::Struct)
                    || scope
                        .inaccessible
                        .get(&(Namespace::Type, name.clone()))
                        .is_some_and(|symbol| symbol.kind == DeclarationKind::Struct)) =>
        {
            // The parser only knows struct declarations in its own source file.
            // Once imports are resolved, reinterpret a labeled call to an imported
            // struct as the same named-field initializer used for local structs.
            let ExpressionKind::LabeledCall { callee, arguments } =
                std::mem::replace(&mut expression.kind, ExpressionKind::NilLiteral)
            else {
                unreachable!("matched labeled call")
            };
            let ExpressionKind::Identifier(name) = callee.kind else {
                unreachable!("matched identifier callee")
            };
            let name = resolve_symbol(module, scope, Namespace::Type, &name, callee.span, sink);
            let fields = arguments
                .into_iter()
                .map(|argument| ashe_ast::StructFieldValue {
                    name: argument
                        .label
                        .expect("struct initializer arguments are labeled"),
                    span: argument.span,
                    value: argument.value,
                })
                .collect();
            expression.kind = ExpressionKind::StructLiteral { name, fields };
            let ExpressionKind::StructLiteral { fields, .. } = &mut expression.kind else {
                unreachable!("just assigned struct literal")
            };
            for field in fields {
                rewrite_expression(&mut field.value, module, scope, sink);
            }
        }
        ExpressionKind::LabeledCall { callee, arguments } => {
            rewrite_callee(callee, module, scope, sink);
            for argument in arguments {
                rewrite_expression(&mut argument.value, module, scope, sink);
            }
        }
        ExpressionKind::StructLiteral { name, fields } => {
            *name = resolve_symbol(module, scope, Namespace::Type, name, expression.span, sink);
            for field in fields {
                rewrite_expression(&mut field.value, module, scope, sink);
            }
        }
        ExpressionKind::MemberAccess { target, .. } => {
            if let ExpressionKind::Identifier(name) = &mut target.kind {
                if scope
                    .visible
                    .get(&(Namespace::Type, name.clone()))
                    .is_some_and(|symbol| symbol.kind == DeclarationKind::Enum)
                {
                    *name = resolve_symbol(module, scope, Namespace::Type, name, target.span, sink);
                } else if scope
                    .inaccessible
                    .get(&(Namespace::Type, name.clone()))
                    .is_some_and(|symbol| symbol.kind == DeclarationKind::Enum)
                {
                    let _ = resolve_symbol(module, scope, Namespace::Type, name, target.span, sink);
                }
            } else {
                rewrite_expression(target, module, scope, sink);
            }
        }
        ExpressionKind::NilCoalescing { optional, fallback }
        | ExpressionKind::Binary {
            left: optional,
            right: fallback,
            ..
        } => {
            rewrite_expression(optional, module, scope, sink);
            rewrite_expression(fallback, module, scope, sink);
        }
        ExpressionKind::Await(inner)
        | ExpressionKind::Try(inner)
        | ExpressionKind::Unary { operand: inner, .. } => {
            rewrite_expression(inner, module, scope, sink);
        }
        ExpressionKind::UnsafeBlock(block) => rewrite_block(block, module, scope, sink),
        ExpressionKind::ArrayLiteral(elements) | ExpressionKind::TupleLiteral(elements) => {
            for element in elements {
                rewrite_expression(element, module, scope, sink);
            }
        }
        ExpressionKind::Subscript { target, index } => {
            rewrite_expression(target, module, scope, sink);
            rewrite_expression(index, module, scope, sink);
        }
        ExpressionKind::StringInterpolation(parts) => {
            for part in parts {
                if let ashe_ast::StringPart::Interpolation(value) = part {
                    rewrite_expression(value, module, scope, sink);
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

fn rewrite_callee(
    callee: &mut Expression,
    module: &ModuleId,
    scope: &ModuleScope,
    sink: &mut Sink,
) {
    if let ExpressionKind::Identifier(name) = &mut callee.kind {
        *name = resolve_symbol(module, scope, Namespace::Function, name, callee.span, sink);
    } else {
        rewrite_expression(callee, module, scope, sink);
    }
}
