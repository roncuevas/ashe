//! Top-level declarations of one package, read from the pristine per-module
//! programs (contract sections 6 and 8).

use std::cell::OnceCell;
use std::cmp::Ordering;

use ashe_ast::{Span, Visibility};
use ashe_modules::ModuleSource;

use crate::positions::Positions;
use crate::signature::{Callable, callable};
use crate::symbol::{Kind, SymbolId, SymbolRecord};

/// Lists every top-level declaration of `package`, sorted by
/// `(package, module, file, range.start)`. Std and dependency modules are
/// excluded, as the query describes the package itself.
pub(crate) fn package_declarations(modules: &[ModuleSource], package: &str) -> Vec<SymbolRecord> {
    let mut records = Vec::new();
    for module in modules.iter().filter(|module| module.id.package == package) {
        push_module(module, &OnceCell::new(), &mut records);
    }
    records.sort_by(|left, right| {
        left.id
            .package
            .cmp(&right.id.package)
            .then_with(|| module_text_cmp(&left.id.module, &right.id.module))
            .then_with(|| left.file.cmp(&right.file))
            .then_with(|| left.range.start.cmp(&right.range.start))
    });
    records
}

fn module_text_cmp(left: &[String], right: &[String]) -> Ordering {
    fn bytes(segments: &[String]) -> impl Iterator<Item = u8> + '_ {
        segments
            .iter()
            .enumerate()
            .flat_map(move |(index, segment)| {
                segment
                    .bytes()
                    .chain((index + 1 < segments.len()).then_some(b'.'))
            })
    }

    bytes(left).cmp(bytes(right))
}

/// Every top-level declaration of one module. `positions` belongs to the
/// module's source and is filled by its first declaration.
pub(crate) fn push_module(
    module: &ModuleSource,
    positions: &OnceCell<Positions>,
    records: &mut Vec<SymbolRecord>,
) {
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
            positions,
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
                positions,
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
            positions,
            Kind::Struct,
            &structure.name,
            structure.span,
            structure.visibility,
        ));
    }
    for enumeration in &program.enums {
        records.push(type_declaration(
            module,
            positions,
            Kind::Enum,
            &enumeration.name,
            enumeration.span,
            enumeration.visibility,
        ));
    }
    for alias in &program.type_aliases {
        records.push(type_declaration(
            module,
            positions,
            Kind::TypeAlias,
            &alias.name,
            alias.span,
            alias.visibility,
        ));
    }
    for protocol in &program.protocols {
        records.push(type_declaration(
            module,
            positions,
            Kind::Protocol,
            &protocol.name,
            protocol.span,
            protocol.visibility,
        ));
    }
}

fn type_declaration(
    module: &ModuleSource,
    positions: &OnceCell<Positions>,
    kind: Kind,
    name: &str,
    span: Span,
    visibility: Visibility,
) -> SymbolRecord {
    record(
        module,
        positions,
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

fn record(
    module: &ModuleSource,
    positions: &OnceCell<Positions>,
    declaration: Declaration<'_>,
) -> SymbolRecord {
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
        location: positions
            .get_or_init(|| Positions::new(&module.source))
            .location(&module.source, declaration.span.start),
    }
}

#[cfg(test)]
mod tests {
    use super::module_text_cmp;

    #[test]
    fn module_text_comparison_matches_joined_string_order() {
        let paths = [
            vec![],
            vec!["a".to_owned()],
            vec!["a".to_owned(), "b".to_owned()],
            vec!["a.b".to_owned()],
            vec!["a".to_owned(), "".to_owned()],
            vec!["a-b".to_owned()],
            vec!["a_b".to_owned()],
            vec!["a0".to_owned()],
            vec!["A".to_owned()],
            vec!["é".to_owned()],
        ];

        for left in &paths {
            for right in &paths {
                assert_eq!(
                    module_text_cmp(left, right),
                    left.join(".").cmp(&right.join(".")),
                    "left={left:?}, right={right:?}",
                );
            }
        }
    }
}
