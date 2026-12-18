use std::collections::{BTreeMap, BTreeSet};

use ashe_ast::{
    Block, Expression, ExpressionKind, ImportDecl, Program, Statement, TypeName, TypeNameKind,
    Visibility,
};

use crate::{
    ModuleError, ModuleErrorKind, ModuleId, ModuleLocation, ModuleSource, ResolvedModules,
    SourceFile,
};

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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DeclarationKind {
    Function,
    Struct,
    Enum,
    TypeAlias,
    Protocol,
}

impl DeclarationKind {
    fn label(self) -> &'static str {
        match self {
            Self::Function => "fn",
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
    mut sources: Vec<ModuleSource>,
    direct_dependencies: &BTreeMap<String, Vec<String>>,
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
        rewrite_program(&mut source.program, &source.id, &scopes[index], &mut errors);
        let start = combined_source.len();
        source.program.shift_spans(start);
        let end = start + source.source.len();
        combined.span.end = end;
        combined.imports.append(&mut source.program.imports);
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
        for field in &declaration.fields {
            validate_public_type(
                &field.type_name,
                &declaration.name,
                &BTreeSet::new(),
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
        for payload in declaration
            .cases
            .iter()
            .flat_map(|case| &case.payload_types)
        {
            validate_public_type(
                payload,
                &declaration.name,
                &BTreeSet::new(),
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
    let mut characters = value.bytes();
    characters
        .next()
        .is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_')
        && characters.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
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

fn canonical_name(id: &ModuleId, kind: DeclarationKind, name: &str) -> String {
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
        symbols.extend(source.program.protocols.iter().map(|decl| Symbol {
            name: decl.name.clone(),
            canonical_name: canonical_name(&source.id, DeclarationKind::Protocol, &decl.name),
            namespace: Namespace::Protocol,
            visibility: decl.visibility,
            kind: DeclarationKind::Protocol,
            module: source.id.clone(),
            span: decl.span,
        }));
        let mut names = BTreeMap::new();
        for symbol in &symbols {
            let key = (symbol.namespace, symbol.name.clone());
            if let Some(previous) = names.insert(key, symbol) {
                errors.push(ModuleError {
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
                });
            }
        }
        result.insert(source.id.clone(), symbols);
    }
    result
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

fn rewrite_program(
    program: &mut Program,
    module: &ModuleId,
    scope: &ModuleScope,
    errors: &mut Vec<ModuleError>,
) {
    for alias in &mut program.type_aliases {
        alias.name = local_symbol(
            scope,
            Namespace::Type,
            &alias.name,
            DeclarationKind::TypeAlias,
        );
        rewrite_type(&mut alias.type_name, module, scope, &[], errors);
    }
    for protocol in &mut program.protocols {
        protocol.name = local_symbol(
            scope,
            Namespace::Protocol,
            &protocol.name,
            DeclarationKind::Protocol,
        );
        for property in &mut protocol.properties {
            rewrite_type(&mut property.type_name, module, scope, &[], errors);
        }
    }
    for enum_decl in &mut program.enums {
        enum_decl.name = local_symbol(
            scope,
            Namespace::Type,
            &enum_decl.name,
            DeclarationKind::Enum,
        );
        for case in &mut enum_decl.cases {
            for payload in &mut case.payload_types {
                rewrite_type(payload, module, scope, &[], errors);
            }
        }
        rewrite_conformances(
            &mut enum_decl.conformances,
            module,
            scope,
            enum_decl.span,
            errors,
        );
    }
    for struct_decl in &mut program.structs {
        struct_decl.name = local_symbol(
            scope,
            Namespace::Type,
            &struct_decl.name,
            DeclarationKind::Struct,
        );
        for field in &mut struct_decl.fields {
            rewrite_type(&mut field.type_name, module, scope, &[], errors);
        }
        rewrite_conformances(
            &mut struct_decl.conformances,
            module,
            scope,
            struct_decl.span,
            errors,
        );
    }
    for function in &mut program.functions {
        if function.name == "main" && module.logical_path == ["main"] {
            // Only the package entry-point module retains the native `main` symbol.
        } else {
            function.name = local_symbol(
                scope,
                Namespace::Function,
                &function.name,
                DeclarationKind::Function,
            );
        }
        let generic_names = function
            .type_parameters
            .iter()
            .map(|parameter| parameter.name.clone())
            .collect::<BTreeSet<_>>();
        let generic_names = generic_names.into_iter().collect::<Vec<_>>();
        for parameter in &mut function.parameters {
            rewrite_type(
                &mut parameter.type_name,
                module,
                scope,
                &generic_names,
                errors,
            );
        }
        for type_parameter in &mut function.type_parameters {
            rewrite_conformances(
                &mut type_parameter.constraints,
                module,
                scope,
                type_parameter.span,
                errors,
            );
        }
        if let Some(return_type) = &mut function.return_type {
            rewrite_type(return_type, module, scope, &generic_names, errors);
        }
        if let Some(throws_type) = &mut function.throws_type {
            rewrite_type(throws_type, module, scope, &generic_names, errors);
        }
        rewrite_block(&mut function.body, module, scope, errors);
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
    errors: &mut Vec<ModuleError>,
) -> String {
    if let Some(symbol) = scope.visible.get(&(namespace, name.to_owned())) {
        return symbol.canonical_name.clone();
    }
    if let Some(symbol) = scope.inaccessible.get(&(namespace, name.to_owned())) {
        errors.push(ModuleError {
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
    errors: &mut Vec<ModuleError>,
) {
    match &mut type_name.kind {
        TypeNameKind::Tuple(elements) => {
            for element in elements {
                rewrite_type(element, module, scope, generic_names, errors);
            }
        }
        TypeNameKind::Named { name, arguments } => {
            if !generic_names.iter().any(|generic| generic == name) {
                *name =
                    resolve_symbol(module, scope, Namespace::Type, name, type_name.span, errors);
            }
            for argument in arguments {
                rewrite_type(argument, module, scope, generic_names, errors);
            }
        }
    }
}

fn rewrite_conformances(
    conformances: &mut [String],
    module: &ModuleId,
    scope: &ModuleScope,
    span: ashe_ast::Span,
    errors: &mut Vec<ModuleError>,
) {
    for conformance in conformances {
        *conformance = resolve_symbol(
            module,
            scope,
            Namespace::Protocol,
            conformance,
            span,
            errors,
        );
    }
}

fn rewrite_block(
    block: &mut Block,
    module: &ModuleId,
    scope: &ModuleScope,
    errors: &mut Vec<ModuleError>,
) {
    for statement in &mut block.statements {
        match statement {
            Statement::Binding(binding) => {
                rewrite_expression(&mut binding.initializer, module, scope, errors)
            }
            Statement::Assignment(assignment) => {
                rewrite_expression(&mut assignment.target, module, scope, errors);
                rewrite_expression(&mut assignment.value, module, scope, errors);
            }
            Statement::Return { value, .. } => {
                if let Some(value) = value {
                    rewrite_expression(value, module, scope, errors);
                }
            }
            Statement::Throw { value, .. } => rewrite_expression(value, module, scope, errors),
            Statement::If {
                condition,
                then_block,
                else_block,
                ..
            } => {
                rewrite_expression(condition, module, scope, errors);
                rewrite_block(then_block, module, scope, errors);
                if let Some(block) = else_block {
                    rewrite_block(block, module, scope, errors);
                }
            }
            Statement::IfLet {
                value,
                then_block,
                else_block,
                ..
            } => {
                rewrite_expression(value, module, scope, errors);
                rewrite_block(then_block, module, scope, errors);
                if let Some(block) = else_block {
                    rewrite_block(block, module, scope, errors);
                }
            }
            Statement::While {
                condition, body, ..
            } => {
                rewrite_expression(condition, module, scope, errors);
                rewrite_block(body, module, scope, errors);
            }
            Statement::DoWhile {
                body, condition, ..
            } => {
                rewrite_block(body, module, scope, errors);
                rewrite_expression(condition, module, scope, errors);
            }
            Statement::ForInRange {
                start, end, body, ..
            } => {
                rewrite_expression(start, module, scope, errors);
                rewrite_expression(end, module, scope, errors);
                rewrite_block(body, module, scope, errors);
            }
            Statement::ForInCollection {
                collection, body, ..
            } => {
                rewrite_expression(collection, module, scope, errors);
                rewrite_block(body, module, scope, errors);
            }
            Statement::DoCatch {
                body, catch_body, ..
            } => {
                rewrite_block(body, module, scope, errors);
                rewrite_block(catch_body, module, scope, errors);
            }
            Statement::TaskGroup { body, .. } | Statement::Task { body, .. } => {
                rewrite_block(body, module, scope, errors);
            }
            Statement::Switch { value, cases, .. } => {
                rewrite_expression(value, module, scope, errors);
                for case in cases {
                    rewrite_block(&mut case.body, module, scope, errors);
                }
            }
            Statement::Expression(expression) => {
                rewrite_expression(expression, module, scope, errors);
            }
            Statement::Break { .. } | Statement::Continue { .. } => {}
        }
    }
}

fn rewrite_expression(
    expression: &mut Expression,
    module: &ModuleId,
    scope: &ModuleScope,
    errors: &mut Vec<ModuleError>,
) {
    match &mut expression.kind {
        ExpressionKind::Call { callee, arguments } => {
            rewrite_callee(callee, module, scope, errors);
            for argument in arguments {
                rewrite_expression(argument, module, scope, errors);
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
            let name = resolve_symbol(module, scope, Namespace::Type, &name, callee.span, errors);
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
                rewrite_expression(&mut field.value, module, scope, errors);
            }
        }
        ExpressionKind::LabeledCall { callee, arguments } => {
            rewrite_callee(callee, module, scope, errors);
            for argument in arguments {
                rewrite_expression(&mut argument.value, module, scope, errors);
            }
        }
        ExpressionKind::StructLiteral { name, fields } => {
            *name = resolve_symbol(
                module,
                scope,
                Namespace::Type,
                name,
                expression.span,
                errors,
            );
            for field in fields {
                rewrite_expression(&mut field.value, module, scope, errors);
            }
        }
        ExpressionKind::MemberAccess { target, .. } => {
            if let ExpressionKind::Identifier(name) = &mut target.kind {
                if scope
                    .visible
                    .get(&(Namespace::Type, name.clone()))
                    .is_some_and(|symbol| symbol.kind == DeclarationKind::Enum)
                {
                    *name =
                        resolve_symbol(module, scope, Namespace::Type, name, target.span, errors);
                } else if scope
                    .inaccessible
                    .get(&(Namespace::Type, name.clone()))
                    .is_some_and(|symbol| symbol.kind == DeclarationKind::Enum)
                {
                    let _ =
                        resolve_symbol(module, scope, Namespace::Type, name, target.span, errors);
                }
            } else {
                rewrite_expression(target, module, scope, errors);
            }
        }
        ExpressionKind::NilCoalescing { optional, fallback }
        | ExpressionKind::Binary {
            left: optional,
            right: fallback,
            ..
        } => {
            rewrite_expression(optional, module, scope, errors);
            rewrite_expression(fallback, module, scope, errors);
        }
        ExpressionKind::Await(inner)
        | ExpressionKind::Try(inner)
        | ExpressionKind::Unary { operand: inner, .. } => {
            rewrite_expression(inner, module, scope, errors);
        }
        ExpressionKind::ArrayLiteral(elements) | ExpressionKind::TupleLiteral(elements) => {
            for element in elements {
                rewrite_expression(element, module, scope, errors);
            }
        }
        ExpressionKind::Subscript { target, index } => {
            rewrite_expression(target, module, scope, errors);
            rewrite_expression(index, module, scope, errors);
        }
        ExpressionKind::StringInterpolation(parts) => {
            for part in parts {
                if let ashe_ast::StringPart::Interpolation(value) = part {
                    rewrite_expression(value, module, scope, errors);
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
    errors: &mut Vec<ModuleError>,
) {
    if let ExpressionKind::Identifier(name) = &mut callee.kind {
        *name = resolve_symbol(
            module,
            scope,
            Namespace::Function,
            name,
            callee.span,
            errors,
        );
    } else {
        rewrite_expression(callee, module, scope, errors);
    }
}
