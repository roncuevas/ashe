use super::*;
use crate::IntegerKind;

impl<'source, 'program> Analyzer<'source, 'program> {
    pub(super) fn collect_foreign_signatures(&mut self) {
        let blocks = self.program.foreign_blocks.clone();
        let mut symbols = HashSet::new();
        for block in blocks {
            if block.abi != "C" {
                self.error(
                    SemanticErrorKind::UnsupportedForeignDeclaration(format!(
                        "ABI `{}` is not supported; use `C`",
                        block.abi
                    )),
                    block.span,
                );
                continue;
            }
            if block.library.is_empty() {
                self.error(
                    SemanticErrorKind::UnsupportedForeignDeclaration(
                        "library name must not be empty".to_owned(),
                    ),
                    block.span,
                );
                continue;
            }
            if !valid_foreign_library_name(&block.library) {
                self.error(
                    SemanticErrorKind::UnsupportedForeignDeclaration(
                        "library must be a logical name without a path, linker flag, or file extension"
                            .to_owned(),
                    ),
                    block.span,
                );
                continue;
            }
            for function in block.functions {
                let mut valid = true;
                if function.async_span.is_some() {
                    self.error(
                        SemanticErrorKind::UnsupportedForeignDeclaration(
                            "async functions are not supported".to_owned(),
                        ),
                        function.span,
                    );
                    valid = false;
                }
                if !function.type_parameters.is_empty() {
                    self.error(
                        SemanticErrorKind::UnsupportedForeignDeclaration(
                            "generic functions are not supported".to_owned(),
                        ),
                        function.span,
                    );
                    valid = false;
                }
                if function.throws_type.is_some() {
                    self.error(
                        SemanticErrorKind::UnsupportedForeignDeclaration(
                            "throwing functions are not supported".to_owned(),
                        ),
                        function.span,
                    );
                    valid = false;
                }
                if !symbols.insert(function.symbol.clone()) {
                    self.error(
                        SemanticErrorKind::DuplicateForeignSymbol(function.symbol.clone()),
                        function.span,
                    );
                    valid = false;
                }
                if self.signatures.contains_key(&function.name) {
                    self.error(
                        SemanticErrorKind::DuplicateFunction(function.name.clone()),
                        function.span,
                    );
                    valid = false;
                }
                let parameter_types = function
                    .parameters
                    .iter()
                    .map(|parameter| self.resolve_type(&parameter.type_name))
                    .collect::<Vec<_>>();
                for (parameter, type_) in function.parameters.iter().zip(&parameter_types) {
                    if parameter.ownership != ParameterOwnership::Borrow {
                        self.error(
                            SemanticErrorKind::UnsupportedForeignDeclaration(
                                "ownership modifiers are not supported for scalar C parameters"
                                    .to_owned(),
                            ),
                            parameter.span,
                        );
                        valid = false;
                    }
                    if type_.as_ref().is_some_and(|type_| {
                        !matches!(type_, Type::Integer(IntegerKind::INT) | Type::Float64)
                    }) {
                        self.error(
                            SemanticErrorKind::UnsupportedForeignDeclaration(
                                "parameters must use `Int` or `Float64`".to_owned(),
                            ),
                            parameter.span,
                        );
                        valid = false;
                    }
                }
                let return_type = function
                    .return_type
                    .as_ref()
                    .and_then(|type_name| self.resolve_type(type_name));
                if return_type.as_ref().is_some_and(|type_| {
                    !matches!(type_, Type::Integer(IntegerKind::INT) | Type::Float64)
                }) {
                    self.error(
                        SemanticErrorKind::UnsupportedForeignDeclaration(
                            "results must use `Int`, `Float64`, or be omitted for `Void`"
                                .to_owned(),
                        ),
                        function.span,
                    );
                    valid = false;
                }
                if !valid || parameter_types.iter().any(Option::is_none) {
                    continue;
                }
                self.signatures.insert(
                    function.name.clone(),
                    Signature {
                        is_async: false,
                        type_parameters: Vec::new(),
                        protocol_constraints: BTreeMap::new(),
                        parameter_types,
                        parameter_ownership: function
                            .parameters
                            .iter()
                            .map(|parameter| parameter.ownership)
                            .collect(),
                        argument_labels: function
                            .parameters
                            .iter()
                            .map(|parameter| parameter.external_label.clone())
                            .collect(),
                        has_return_annotation: function.return_type.is_some(),
                        infer_return_type: false,
                        return_type: return_type.or(Some(Type::Unit)),
                        throws_type: None,
                        foreign: true,
                    },
                );
                self.foreign_functions.insert(
                    function.name.clone(),
                    super::super::ForeignFunctionInfo {
                        symbol: function.symbol,
                        library: block.library.clone(),
                    },
                );
            }
        }
    }

    pub(super) fn collect_export_signatures(&mut self) {
        let functions = self.program.functions.clone();
        let mut exported_symbols = self
            .foreign_functions
            .values()
            .map(|function| function.symbol.clone())
            .collect::<HashSet<_>>();
        for function in functions {
            let Some(export) = function.export else {
                continue;
            };
            let mut valid = true;
            if export.abi != "C" {
                self.error(
                    SemanticErrorKind::InvalidExport(format!(
                        "ABI `{}` is not supported; use `C`",
                        export.abi
                    )),
                    export.span,
                );
                valid = false;
            }
            if !is_valid_portable_c_identifier(&export.name) {
                self.error(
                    SemanticErrorKind::InvalidExport(
                        "symbol name must be a portable C identifier (not a C keyword or beginning with `_`)"
                            .to_owned(),
                    ),
                    export.span,
                );
                valid = false;
            }
            if !exported_symbols.insert(export.name.clone()) {
                self.error(
                    SemanticErrorKind::DuplicateExportSymbol(export.name.clone()),
                    export.span,
                );
                valid = false;
            }
            let Some(signature) = self.signatures.get(&function.name).cloned() else {
                continue;
            };
            if signature.foreign {
                self.error(
                    SemanticErrorKind::InvalidExport(
                        "foreign declarations cannot be re-exported".to_owned(),
                    ),
                    export.span,
                );
                valid = false;
            }
            if signature.is_async || !signature.type_parameters.is_empty() {
                self.error(
                    SemanticErrorKind::InvalidExport(
                        "async and generic functions are not supported".to_owned(),
                    ),
                    function.span,
                );
                valid = false;
            }
            if signature.throws_type.is_some() {
                self.error(
                    SemanticErrorKind::InvalidExport(
                        "throwing functions are not supported".to_owned(),
                    ),
                    function.span,
                );
                valid = false;
            }
            if signature
                .parameter_ownership
                .iter()
                .any(|ownership| *ownership != ParameterOwnership::Borrow)
            {
                self.error(
                    SemanticErrorKind::InvalidExport(
                        "ownership modifiers are not supported for C parameters".to_owned(),
                    ),
                    function.span,
                );
                valid = false;
            }
            let parameter_types = signature
                .parameter_types
                .iter()
                .map(Option::as_ref)
                .collect::<Option<Vec<_>>>();
            if parameter_types.as_ref().is_none_or(|types| {
                types.iter().any(|type_| {
                    !matches!(
                        type_,
                        Type::Integer(IntegerKind::INT) | Type::Float64 | Type::String
                    )
                })
            }) {
                self.error(
                    SemanticErrorKind::InvalidExport(
                        "parameters must use `Int`, `Float64`, or the approved String bridge"
                            .to_owned(),
                    ),
                    function.span,
                );
                valid = false;
            }
            let result = signature.return_type.unwrap_or(Type::Unit);
            if !matches!(
                result,
                Type::Unit | Type::Integer(IntegerKind::INT) | Type::Float64 | Type::String
            ) {
                self.error(
                    SemanticErrorKind::InvalidExport(
                        "result must use `Int`, `Float64`, `String`, or `Void`".to_owned(),
                    ),
                    function.span,
                );
                valid = false;
            }
            let uses_string_bridge = result == Type::String
                || parameter_types
                    .as_ref()
                    .is_some_and(|types| types.iter().any(|type_| **type_ == Type::String));
            if uses_string_bridge
                && (result != Type::String
                    || !parameter_types
                        .as_ref()
                        .is_some_and(|types| types.len() == 1 && types[0] == &Type::String))
            {
                self.error(
                    SemanticErrorKind::InvalidExport(
                        "the initial String bridge requires exactly one borrowed `String` parameter and a `String` result"
                            .to_owned(),
                    ),
                    function.span,
                );
                valid = false;
            }
            if uses_string_bridge {
                let release_symbol = format!("{}_release", export.name);
                if !exported_symbols.insert(release_symbol.clone()) {
                    self.error(
                        SemanticErrorKind::DuplicateExportSymbol(release_symbol),
                        export.span,
                    );
                    valid = false;
                }
            }
            if valid {
                self.exported_functions.insert(function.name, export.name);
            }
        }
    }
}

fn valid_foreign_library_name(name: &str) -> bool {
    !name.starts_with('-')
        && name.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '_' | '+' | '-')
        })
}

pub fn is_valid_portable_c_identifier(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && bytes.all(|byte| byte == b'_' || byte.is_ascii_alphanumeric())
        && !is_c_keyword(name)
}

fn is_c_keyword(name: &str) -> bool {
    // This covers standard C keywords through C23. External identifiers that
    // begin with `_` are rejected separately because the C standard reserves
    // that namespace at file scope.
    matches!(
        name,
        "alignas"
            | "alignof"
            | "auto"
            | "bool"
            | "break"
            | "case"
            | "char"
            | "const"
            | "constexpr"
            | "continue"
            | "default"
            | "do"
            | "double"
            | "else"
            | "enum"
            | "extern"
            | "false"
            | "float"
            | "for"
            | "goto"
            | "if"
            | "inline"
            | "int"
            | "long"
            | "nullptr"
            | "register"
            | "restrict"
            | "return"
            | "short"
            | "signed"
            | "sizeof"
            | "static"
            | "static_assert"
            | "struct"
            | "switch"
            | "thread_local"
            | "true"
            | "typedef"
            | "typeof"
            | "typeof_unqual"
            | "union"
            | "unsigned"
            | "void"
            | "volatile"
            | "while"
    )
}
