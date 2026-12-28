//! Parameters and local bindings as query targets (AI-2 slice 2b-1).
//!
//! Which use belongs to which binding is the analyzer's record. This module
//! only attaches identities and name ranges, for the root package's own source.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use ashe_ast::Span;
use ashe_modules::SourceFile;
use ashe_semantics::LocalReferences;

use crate::references::{Index, is_generated};
use crate::symbol::{Kind, SymbolRecord};

/// One parameter or binding, with everything in file-local offsets.
pub(crate) struct Local<'a> {
    pub id: String,
    pub parameter: bool,
    pub name: String,
    pub file: &'a str,
    pub definition: Span,
    pub uses: BTreeSet<(&'a str, usize, usize)>,
}

/// The file a global span came from, and the span within it. `files` are in the
/// order they were concatenated.
pub(crate) fn locate(files: &[SourceFile], span: Span) -> Option<(&SourceFile, Span)> {
    let after = files.partition_point(|file| file.global_start <= span.start);
    let file = files[..after]
        .last()
        .filter(|file| span.end <= file.global_end)?;
    let local = Span {
        start: span.start - file.global_start,
        end: span.end - file.global_start,
    };
    Some((file, local))
}

pub(crate) fn locals<'a>(
    index: &Index<'a>,
    recorded: &LocalReferences,
    files: &[SourceFile],
) -> Vec<Local<'a>> {
    // Std, dependency and generated modules are not described.
    let locate = |span: Span| {
        let (file, local) = locate(files, span)?;
        let module = *index
            .modules
            .get(&file.id)
            .filter(|module| module.id.package == index.root && !is_generated(module))?;
        Some((module, local))
    };

    // Each file's functions by start; they do not nest.
    let mut functions = HashMap::<&str, Vec<&SymbolRecord>>::new();
    for record in index.records.values() {
        if record.id.kind == Kind::Function {
            functions.entry(&record.file).or_default().push(record);
        }
    }
    for records in functions.values_mut() {
        records.sort_by_key(|record| record.range.start);
    }

    let mut found = BTreeMap::new();
    for (position, definition) in recorded.definitions.iter().enumerate() {
        let Some((module, span)) = locate(definition.span) else {
            continue;
        };
        let name = if definition.parameter {
            // `label name: Type`: the internal name is the last one before `:`.
            index.name_before_colon(module, span, &definition.name)
        } else {
            index.spelled_name(module, span, &definition.name)
        };
        let records = &functions[module.display_path.as_str()];
        let after = records.partition_point(|record| record.range.start <= name.start);
        let owner = records[..after]
            .last()
            .filter(|record| name.start < record.range.end)
            .expect("a binding lies inside a function of its module");
        let kind = if definition.parameter {
            "parameter"
        } else {
            "local"
        };
        found.insert(
            position,
            Local {
                id: format!(
                    "{}/{kind}:{}@{}",
                    owner.id.canonical(),
                    definition.name,
                    name.start
                ),
                parameter: definition.parameter,
                name: definition.name.clone(),
                file: module.display_path.as_str(),
                definition: name,
                uses: BTreeSet::new(),
            },
        );
    }
    for &(span, definition) in &recorded.uses {
        if let (Some((module, span)), Some(local)) = (locate(span), found.get_mut(&definition)) {
            let name = index.spelled_name(module, span, &local.name);
            local
                .uses
                .insert((module.display_path.as_str(), name.start, name.end));
        }
    }
    found.into_values().collect()
}
