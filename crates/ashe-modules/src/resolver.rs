use std::collections::{BTreeMap, BTreeSet};

use ashe_ast::{ImportDecl, Program, TypeName, TypeNameKind, Visibility};
use ashe_lexer::{TokenKind, lex};

use crate::{
    ModuleError, ModuleErrorKind, ModuleId, ModuleLocation, ModuleSource, Reference,
    ResolvedModules, SourceFile,
};

mod rewrite;
use rewrite::{Sink, rewrite_program};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Namespace {
    Function,
    Type,
    Protocol,
}

impl Namespace {
    fn label(self) -> &'static str {
        match self {
            Self::Function => "function",
            Self::Type => "type",
            Self::Protocol => "protocol",
        }
    }
}

#[derive(Clone, Debug)]
struct Symbol {
    name: String,
    canonical_name: String,
    namespace: Namespace,
    visibility: Visibility,
    kind: DeclarationKind,
    module: ModuleId,
    span: ashe_ast::Span,
}

/// The kind of a top-level declaration a name can refer to.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum DeclarationKind {
    Function,
    Foreign,
    Struct,
    Enum,
    TypeAlias,
    Protocol,
}

impl DeclarationKind {
    fn label(self) -> &'static str {
        match self {
            Self::Function => "fn",
            Self::Foreign => "foreign",
            Self::Struct => "struct",
            Self::Enum => "enum",
            Self::TypeAlias => "typealias",
            Self::Protocol => "protocol",
        }
    }
}

#[derive(Default)]
struct ModuleScope {
    visible: BTreeMap<(Namespace, String), Symbol>,
    inaccessible: BTreeMap<(Namespace, String), Symbol>,
}

pub fn resolve(
    sources: Vec<ModuleSource>,
    direct_dependencies: &BTreeMap<String, Vec<String>>,
) -> Result<ResolvedModules, Vec<ModuleError>> {
    resolve_impl(sources, direct_dependencies, None, None)
}

/// Resolves a complete package graph with one native entry-point package.
pub fn resolve_package(
    sources: Vec<ModuleSource>,
    direct_dependencies: &BTreeMap<String, Vec<String>>,
    entry_point_package: &str,
) -> Result<ResolvedModules, Vec<ModuleError>> {
    resolve_impl(
        sources,
        direct_dependencies,
        Some(entry_point_package),
        None,
    )
}

/// [`resolve_package`] that also returns every top-level reference it resolved,
/// with module-local spans.
pub fn resolve_package_recording(
    sources: Vec<ModuleSource>,
    direct_dependencies: &BTreeMap<String, Vec<String>>,
    entry_point_package: &str,
) -> Result<(ResolvedModules, Vec<Reference>), Vec<ModuleError>> {
    let mut references = Vec::new();
    let resolved = resolve_impl(
        sources,
        direct_dependencies,
        Some(entry_point_package),
        Some(&mut references),
    )?;
    Ok((resolved, references))
}

fn resolve_impl(
    mut sources: Vec<ModuleSource>,
    direct_dependencies: &BTreeMap<String, Vec<String>>,
    entry_point_package: Option<&str>,
    mut references: Option<&mut Vec<Reference>>,
) -> Result<ResolvedModules, Vec<ModuleError>> {
    sources.sort_by(|left, right| left.id.cmp(&right.id));
    let mut errors = Vec::new();
    let mut modules = BTreeMap::<ModuleId, usize>::new();
    let mut portable_modules = BTreeMap::<(String, Vec<String>), ModuleId>::new();
    for (index, source) in sources.iter().enumerate() {
        if !valid_module_id(&source.id) {
            errors.push(ModuleError {
                kind: ModuleErrorKind::InvalidModuleIdentity(source.id.qualified_display()),
                module: source.id.clone(),
                span: source.program.span,
                related: None,
            });
        }
        if modules.insert(source.id.clone(), index).is_some() {
            errors.push(ModuleError {
                kind: ModuleErrorKind::DuplicateModule(source.id.qualified_display()),
                module: source.id.clone(),
                span: source.program.span,
                related: None,
            });
        }
        let portable_identity = (
            source.id.package.to_ascii_lowercase(),
            source
                .id
                .logical_path
                .iter()
                .map(|component| component.to_ascii_lowercase())
                .collect(),
        );
        if let Some(previous) = portable_modules.insert(portable_identity, source.id.clone())
            && previous != source.id
        {
            errors.push(ModuleError {
                kind: ModuleErrorKind::CaseInsensitiveModuleCollision {
                    first: previous.qualified_display(),
                    second: source.id.qualified_display(),
                },
                module: source.id.clone(),
                span: source.program.span,
                related: modules.get(&previous).map(|index| ModuleLocation {
                    module: previous,
                    span: sources[*index].program.span,
                }),
            });
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }

    let symbols = collect_symbols(&sources, &mut errors);
    if !errors.is_empty() {
        return Err(errors);
    }
    let mut import_edges = vec![Vec::<usize>::new(); sources.len()];
    let mut scopes = Vec::with_capacity(sources.len());
    scopes.resize_with(sources.len(), ModuleScope::default);

    for (index, source) in sources.iter().enumerate() {
        insert_local_symbols(&symbols, &source.id, &mut scopes[index]);
        let mut imported_modules = BTreeSet::new();
        for import in &source.program.imports {
            let target_id =
                imported_module_id(&source.id.package, &import.path, direct_dependencies);
            let Some(target_index) = modules.get(&target_id).copied() else {
                errors.push(ModuleError {
                    kind: ModuleErrorKind::UnknownModule(import_path(&import.path)),
                    module: source.id.clone(),
                    span: import.span,
                    related: None,
                });
                continue;
            };
            if !imported_modules.insert(target_id.clone()) {
                errors.push(ModuleError {
                    kind: ModuleErrorKind::DuplicateImport(target_id.qualified_display()),
                    module: source.id.clone(),
                    span: import.span,
                    related: Some(ModuleLocation {
                        module: source.id.clone(),
                        span: source
                            .program
                            .imports
                            .iter()
                            .find(|previous| previous.path == import.path)
                            .map_or(import.span, |previous| previous.span),
                    }),
                });
                continue;
            }
            import_edges[index].push(target_index);
            for symbol in symbols.get(&target_id).into_iter().flatten() {
                let same_package = source.id.package == target_id.package;
                let accessible = symbol.visibility == Visibility::Public
                    || (same_package && symbol.visibility == Visibility::Package);
                if accessible {
                    insert_imported_symbol(
                        symbol,
                        &source.id,
                        import,
                        &mut scopes[index],
                        &mut errors,
                    );
                } else if source.id != target_id {
                    scopes[index]
                        .inaccessible
                        .entry((symbol.namespace, symbol.name.clone()))
                        .or_insert_with(|| symbol.clone());
                }
            }
        }
    }

    for (source, scope) in sources.iter().zip(&scopes) {
        validate_public_interfaces(source, scope, &mut errors);
    }

    detect_cycles(&sources, &import_edges, &mut errors);
    if !errors.is_empty() {
        errors.sort_by(|left, right| {
            (&left.module, left.span.start).cmp(&(&right.module, right.span.start))
        });
        return Err(errors);
    }

    let mut combined = Program {
        imports: Vec::new(),
        foreign_blocks: Vec::new(),
        type_aliases: Vec::new(),
        protocols: Vec::new(),
        enums: Vec::new(),
        structs: Vec::new(),
        functions: Vec::new(),
        span: ashe_ast::Span { start: 0, end: 0 },
    };
    let mut combined_source = String::new();
    let mut source_files = Vec::with_capacity(sources.len());

    for (index, mut source) in sources.into_iter().enumerate() {
        rewrite_program(
            &mut source.program,
            &source.id,
            &scopes[index],
            entry_point_package,
            &mut Sink {
                errors: &mut errors,
                references: references.as_deref_mut(),
            },
        );
        let start = combined_source.len();
        source.program.shift_spans(start);
        let end = start + source.source.len();
        combined.span.end = end;
        combined.imports.append(&mut source.program.imports);
        combined
            .foreign_blocks
            .append(&mut source.program.foreign_blocks);
        combined
            .type_aliases
            .append(&mut source.program.type_aliases);
        combined.protocols.append(&mut source.program.protocols);
        combined.enums.append(&mut source.program.enums);
        combined.structs.append(&mut source.program.structs);
        combined.functions.append(&mut source.program.functions);
        combined_source.push_str(&source.source);
        source_files.push(SourceFile {
            id: source.id,
            display_path: source.display_path,
            source: source.source,
            global_start: start,
            global_end: end,
        });
        combined_source.push('\n');
    }
    if errors.is_empty() {
        Ok(ResolvedModules {
            source: combined_source,
            program: combined,
            files: source_files,
        })
    } else {
        Err(errors)
    }
}

fn validate_public_interfaces(
    source: &ModuleSource,
    scope: &ModuleScope,
    errors: &mut Vec<ModuleError>,
) {
    for function in source
        .program
        .functions
        .iter()
        .filter(|function| function.visibility == Visibility::Public)
    {
        let item = function.name.clone();
        let generic_names = function
            .type_parameters
            .iter()
            .map(|parameter| parameter.name.clone())
            .collect::<BTreeSet<_>>();
        for parameter in &function.parameters {
            validate_public_type(
                &parameter.type_name,
                &item,
                &generic_names,
                source,
                scope,
                errors,
            );
        }
        if let Some(type_name) = &function.return_type {
            validate_public_type(type_name, &item, &generic_names, source, scope, errors);
        }
        if let Some(type_name) = &function.throws_type {
            validate_public_type(type_name, &item, &generic_names, source, scope, errors);
        }
    }
    for declaration in source
        .program
        .structs
        .iter()
        .filter(|declaration| declaration.visibility == Visibility::Public)
    {
        let generic_names = declaration
            .type_parameters
            .iter()
            .map(|parameter| parameter.name.clone())
            .collect::<BTreeSet<_>>();
        for field in &declaration.fields {
            validate_public_type(
                &field.type_name,
                &declaration.name,
                &generic_names,
                source,
                scope,
                errors,
            );
        }
    }
    for declaration in source
        .program
        .enums
        .iter()
        .filter(|declaration| declaration.visibility == Visibility::Public)
    {
        let generic_names = declaration
            .type_parameters
            .iter()
            .map(|parameter| parameter.name.clone())
            .collect::<BTreeSet<_>>();
        for payload in declaration
            .cases
            .iter()
            .flat_map(|case| &case.payload_types)
        {
            validate_public_type(
                payload,
                &declaration.name,
                &generic_names,
                source,
                scope,
                errors,
            );
        }
    }
    for declaration in source
        .program
        .type_aliases
        .iter()
        .filter(|declaration| declaration.visibility == Visibility::Public)
    {
        validate_public_type(
            &declaration.type_name,
            &declaration.name,
            &BTreeSet::new(),
            source,
            scope,
            errors,
        );
    }
    for declaration in source
        .program
        .protocols
        .iter()
        .filter(|declaration| declaration.visibility == Visibility::Public)
    {
        for property in &declaration.properties {
            validate_public_type(
                &property.type_name,
                &declaration.name,
                &BTreeSet::new(),
                source,
                scope,
                errors,
            );
        }
    }
}

fn validate_public_type(
    type_name: &TypeName,
    item: &str,
    generic_names: &BTreeSet<String>,
    source: &ModuleSource,
    scope: &ModuleScope,
    errors: &mut Vec<ModuleError>,
) {
    match &type_name.kind {
        TypeNameKind::Tuple(elements) => {
            for element in elements {
                validate_public_type(element, item, generic_names, source, scope, errors);
            }
        }
        TypeNameKind::Named { name, arguments } => {
            if !generic_names.contains(name)
                && let Some(symbol) = scope.visible.get(&(Namespace::Type, name.clone()))
                && symbol.visibility != Visibility::Public
            {
                errors.push(ModuleError {
                    kind: ModuleErrorKind::PrivateTypeInPublicInterface {
                        item: item.to_owned(),
                        type_name: name.clone(),
                    },
                    module: source.id.clone(),
                    span: type_name.span,
                    related: Some(ModuleLocation {
                        module: symbol.module.clone(),
                        span: symbol.span,
                    }),
                });
            }
            for argument in arguments {
                validate_public_type(argument, item, generic_names, source, scope, errors);
            }
        }
    }
}

fn valid_module_id(id: &ModuleId) -> bool {
    valid_identifier(&id.package)
        && !id.logical_path.is_empty()
        && id.logical_path.iter().all(|part| valid_identifier(part))
}

fn valid_identifier(value: &str) -> bool {
    let Ok(tokens) = lex(value) else {
        return false;
    };
    tokens.len() == 2
        && tokens[0].kind == TokenKind::Identifier
        && tokens[0].span.start == 0
        && tokens[0].span.end == value.len()
        && tokens[1].kind == TokenKind::Eof
}

fn imported_module_id(
    current_package: &str,
    path: &[String],
    direct_dependencies: &BTreeMap<String, Vec<String>>,
) -> ModuleId {
    let external = path.first().is_some_and(|first| {
        direct_dependencies
            .get(current_package)
            .is_some_and(|dependencies| dependencies.contains(first))
    });
    if external {
        ModuleId {
            package: path[0].clone(),
            logical_path: path[1..].to_vec(),
        }
    } else {
        ModuleId {
            package: current_package.to_owned(),
            logical_path: path.to_vec(),
        }
    }
}

fn import_path(path: &[String]) -> String {
    path.join(".")
}

/// Canonical symbol name for a declaration. A reserved builtin name keeps its
/// source spelling: the analyzer must see `struct Int` as written, so a package
/// reports the same duplicate-name diagnostics as a single file.
pub fn canonical_name(id: &ModuleId, kind: DeclarationKind, name: &str) -> String {
    let reserved = match kind {
        DeclarationKind::Function | DeclarationKind::Foreign => false,
        DeclarationKind::Struct | DeclarationKind::Enum | DeclarationKind::TypeAlias => {
            ashe_ast::reserved::is_builtin_type_name(name)
        }
        DeclarationKind::Protocol => ashe_ast::reserved::is_builtin_protocol_name(name),
    };
    if reserved {
        return name.to_owned();
    }
    format!(
        "__ashe.{}.{}.{}.{}",
        id.package,
        id.display_path(),
        kind.label(),
        name
    )
}

fn collect_symbols(
    sources: &[ModuleSource],
    errors: &mut Vec<ModuleError>,
) -> BTreeMap<ModuleId, Vec<Symbol>> {
    let mut result = BTreeMap::new();
    for source in sources {
        let mut symbols = Vec::new();
        symbols.extend(source.program.functions.iter().map(|function| Symbol {
            name: function.name.clone(),
            canonical_name: canonical_name(&source.id, DeclarationKind::Function, &function.name),
            namespace: Namespace::Function,
            visibility: function.visibility,
            kind: DeclarationKind::Function,
            module: source.id.clone(),
            span: function.span,
        }));
        symbols.extend(source.program.structs.iter().map(|decl| Symbol {
            name: decl.name.clone(),
            canonical_name: canonical_name(&source.id, DeclarationKind::Struct, &decl.name),
            namespace: Namespace::Type,
            visibility: decl.visibility,
            kind: DeclarationKind::Struct,
            module: source.id.clone(),
            span: decl.span,
        }));
        symbols.extend(source.program.enums.iter().map(|decl| Symbol {
            name: decl.name.clone(),
            canonical_name: canonical_name(&source.id, DeclarationKind::Enum, &decl.name),
            namespace: Namespace::Type,
            visibility: decl.visibility,
            kind: DeclarationKind::Enum,
            module: source.id.clone(),
            span: decl.span,
        }));
        symbols.extend(source.program.type_aliases.iter().map(|decl| Symbol {
            name: decl.name.clone(),
            canonical_name: canonical_name(&source.id, DeclarationKind::TypeAlias, &decl.name),
            namespace: Namespace::Type,
            visibility: decl.visibility,
            kind: DeclarationKind::TypeAlias,
            module: source.id.clone(),
            span: decl.span,
        }));
        symbols.extend(
            source
                .program
                .foreign_blocks
                .iter()
                .flat_map(|block| block.functions.iter())
                .map(|function| Symbol {
                    name: function.name.clone(),
                    canonical_name: canonical_name(
                        &source.id,
                        DeclarationKind::Foreign,
                        &function.name,
                    ),
                    namespace: Namespace::Function,
                    // A foreign declaration cannot be `public` (the parser rejects
                    // it), so it is private to its module.
                    visibility: Visibility::Private,
                    kind: DeclarationKind::Foreign,
                    module: source.id.clone(),
                    span: function.span,
                }),
        );
        symbols.extend(source.program.protocols.iter().map(|decl| Symbol {
            name: decl.name.clone(),
            canonical_name: canonical_name(&source.id, DeclarationKind::Protocol, &decl.name),
            namespace: Namespace::Protocol,
            visibility: decl.visibility,
            kind: DeclarationKind::Protocol,
            module: source.id.clone(),
            span: decl.span,
        }));
        // Foreign symbols are private to their module, so a same-named foreign
        // symbol in another module is not a collision. Two foreign symbols of
        // one name in one module are reported by the analyzer, which checks the
        // C symbol they link to.
        let mut names = BTreeMap::new();
        for symbol in &symbols {
            let key = (symbol.namespace, symbol.name.clone());
            if let Some(previous) = names.insert(key, symbol)
                && !(symbol.kind == DeclarationKind::Foreign
                    && previous.kind == DeclarationKind::Foreign)
            {
                errors.push(duplicate_declaration(source, symbol, previous));
            }
        }
        // A type alias and a protocol of one name conflict even though they
        // live in different namespaces.
        for alias in symbols
            .iter()
            .filter(|symbol| symbol.kind == DeclarationKind::TypeAlias)
        {
            for protocol in symbols.iter().filter(|symbol| {
                symbol.kind == DeclarationKind::Protocol && symbol.name == alias.name
            }) {
                let (later, earlier) = if alias.span.start > protocol.span.start {
                    (alias, protocol)
                } else {
                    (protocol, alias)
                };
                errors.push(duplicate_declaration(source, later, earlier));
            }
        }
        result.insert(source.id.clone(), symbols);
    }
    result
}

/// The collision diagnostic for `symbol`, related to the earlier declaration.
fn duplicate_declaration(source: &ModuleSource, symbol: &Symbol, previous: &Symbol) -> ModuleError {
    ModuleError {
        kind: ModuleErrorKind::DuplicateDeclaration {
            name: symbol.name.clone(),
            namespace: symbol.namespace.label(),
        },
        module: source.id.clone(),
        span: symbol.span,
        related: Some(ModuleLocation {
            module: source.id.clone(),
            span: previous.span,
        }),
    }
}

fn insert_local_symbols(
    symbols: &BTreeMap<ModuleId, Vec<Symbol>>,
    module: &ModuleId,
    scope: &mut ModuleScope,
) {
    for symbol in symbols.get(module).into_iter().flatten() {
        scope
            .visible
            .insert((symbol.namespace, symbol.name.clone()), symbol.clone());
    }
}

fn insert_imported_symbol(
    symbol: &Symbol,
    importing_module: &ModuleId,
    import: &ImportDecl,
    scope: &mut ModuleScope,
    errors: &mut Vec<ModuleError>,
) {
    let key = (symbol.namespace, symbol.name.clone());
    if let Some(previous) = scope.visible.get(&key) {
        errors.push(ModuleError {
            kind: ModuleErrorKind::AmbiguousImport {
                name: symbol.name.clone(),
                namespace: symbol.namespace.label(),
            },
            module: importing_module.clone(),
            span: import.span,
            related: Some(ModuleLocation {
                module: previous.module.clone(),
                span: previous.span,
            }),
        });
        return;
    }
    scope.visible.insert(key, symbol.clone());
}

fn detect_cycles(sources: &[ModuleSource], edges: &[Vec<usize>], errors: &mut Vec<ModuleError>) {
    fn visit(
        node: usize,
        sources: &[ModuleSource],
        edges: &[Vec<usize>],
        marks: &mut [u8],
        stack: &mut Vec<usize>,
        errors: &mut Vec<ModuleError>,
    ) {
        match marks[node] {
            2 => return,
            1 => {
                let start = stack.iter().position(|item| *item == node).unwrap_or(0);
                let cycle = stack[start..]
                    .iter()
                    .map(|item| sources[*item].id.qualified_display())
                    .chain(std::iter::once(sources[node].id.qualified_display()))
                    .collect();
                let import = sources[node].program.imports.first();
                errors.push(ModuleError {
                    kind: ModuleErrorKind::ImportCycle(cycle),
                    module: sources[node].id.clone(),
                    span: import.map_or(sources[node].program.span, |item| item.span),
                    related: None,
                });
                return;
            }
            _ => {}
        }
        marks[node] = 1;
        stack.push(node);
        let mut children = edges[node].clone();
        children.sort_by(|left, right| sources[*left].id.cmp(&sources[*right].id));
        for child in children {
            visit(child, sources, edges, marks, stack, errors);
        }
        stack.pop();
        marks[node] = 2;
    }

    let mut marks = vec![0; sources.len()];
    let mut stack = Vec::new();
    for node in 0..sources.len() {
        visit(node, sources, edges, &mut marks, &mut stack, errors);
    }
}
