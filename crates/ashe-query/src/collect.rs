//! Top-level declarations of one package, read from the pristine per-module
//! programs (contract sections 6 and 8).

use ashe_ast::{Span, Visibility};
use ashe_modules::ModuleSource;

use crate::signature::{Callable, callable};
use crate::symbol::{Kind, Location, SymbolId, SymbolRecord};

/// Lists every top-level declaration of `package`, sorted by
/// `(package, module, file, range.start)`. Std and dependency modules are
/// excluded, as the query describes the package itself.
pub(crate) fn package_declarations(modules: &[ModuleSource], package: &str) -> Vec<SymbolRecord> {
    let mut records = Vec::new();
    for module in modules.iter().filter(|module| module.id.package == package) {
        push_module(module, &mut records);
    }
    records.sort_by(|left, right| {
        (
            &left.id.package,
            left.id.module_text(),
            &left.file,
            left.range.start,
        )
            .cmp(&(
                &right.id.package,
                right.id.module_text(),
                &right.file,
                right.range.start,
            ))
    });
    records
}

/// Every top-level declaration of one module.
pub(crate) fn push_module(module: &ModuleSource, records: &mut Vec<SymbolRecord>) {
    let program = &module.program;
    for function in &program.functions {
        let signature = callable(&Callable {
            name: &function.name,
            is_async: function.async_span.is_some(),
            type_parameters: &function.type_parameters,
            parameters: &function.parameters,
            throws_type: function.throws_type.as_ref(),
            return_type: function.return_type.as_ref(),
        });
        records.push(record(
            module,
            Declaration {
                kind: Kind::Function,
                name: &function.name,
                span: function.span,
                visibility: Some(function.visibility),
                signature: Some(signature),
                foreign: None,
            },
        ));
    }
    for block in &program.foreign_blocks {
        for function in &block.functions {
            let signature = callable(&Callable {
                name: &function.name,
                is_async: function.async_span.is_some(),
                type_parameters: &function.type_parameters,
                parameters: &function.parameters,
                throws_type: function.throws_type.as_ref(),
                return_type: function.return_type.as_ref(),
            });
            records.push(record(
                module,
                Declaration {
                    kind: Kind::ForeignFunction,
                    name: &function.name,
                    span: function.span,
                    visibility: None,
                    signature: Some(signature),
                    foreign: Some((&block.abi, &block.library)),
                },
            ));
        }
    }
    for structure in &program.structs {
        records.push(type_declaration(
            module,
            Kind::Struct,
            &structure.name,
            structure.span,
            structure.visibility,
        ));
    }
    for enumeration in &program.enums {
        records.push(type_declaration(
            module,
            Kind::Enum,
            &enumeration.name,
            enumeration.span,
            enumeration.visibility,
        ));
    }
    for alias in &program.type_aliases {
        records.push(type_declaration(
            module,
            Kind::TypeAlias,
            &alias.name,
            alias.span,
            alias.visibility,
        ));
    }
    for protocol in &program.protocols {
        records.push(type_declaration(
            module,
            Kind::Protocol,
            &protocol.name,
            protocol.span,
            protocol.visibility,
        ));
    }
}

fn type_declaration(
    module: &ModuleSource,
    kind: Kind,
    name: &str,
    span: Span,
    visibility: Visibility,
) -> SymbolRecord {
    record(
        module,
        Declaration {
            kind,
            name,
            span,
            visibility: Some(visibility),
            signature: None,
            foreign: None,
        },
    )
}

/// What the schema needs from one declaration, before its identity is built.
struct Declaration<'a> {
    kind: Kind,
    name: &'a str,
    span: Span,
    visibility: Option<Visibility>,
    signature: Option<String>,
    /// `(abi, library)` for foreign functions.
    foreign: Option<(&'a str, &'a str)>,
}

fn record(module: &ModuleSource, declaration: Declaration<'_>) -> SymbolRecord {
    let (abi, library) = match declaration.foreign {
        Some((abi, library)) => (Some(abi.to_owned()), Some(library.to_owned())),
        None => (None, None),
    };
    SymbolRecord {
        id: SymbolId {
            package: module.id.package.clone(),
            module: module.id.logical_path.clone(),
            namespace: declaration.kind.namespace(),
            kind: declaration.kind,
            name: declaration.name.to_owned(),
            discriminator: None,
        },
        visibility: declaration.visibility,
        signature: declaration.signature,
        abi,
        library,
        file: module.display_path.clone(),
        range: declaration.span,
        location: location(&module.source, declaration.span.start),
    }
}

/// Converts a byte offset to a one-based line and scalar-value column.
pub(crate) fn location(source: &str, offset: usize) -> Location {
    let before = source
        .get(..offset)
        .expect("declaration span lies on a char boundary of its source");
    let line_start = before.rfind('\n').map_or(0, |index| index + 1);
    Location {
        line: before.matches('\n').count() + 1,
        column: before[line_start..].chars().count() + 1,
    }
}

#[cfg(test)]
mod tests {
    use super::location;

    #[test]
    fn columns_count_scalar_values_not_bytes() {
        // Line 2 is `éé fn`: `fn` is at scalar column 4, though at byte 8.
        let source = "é\néé fn";
        let offset = source.find("fn").expect("fn present");
        assert_eq!(location(source, offset).line, 2);
        assert_eq!(location(source, offset).column, 4);
    }
}
