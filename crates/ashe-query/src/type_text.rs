//! The public text of a type and the ids of the declarations composing it
//! (AI-2 slice 2c, design section 4).
//!
//! The spellings are part of the `types` schema, so they live here and not in
//! the diagnostics' `Display`. Identities come from the [`Type`] value; the
//! text is never read back.

use std::collections::{BTreeSet, HashMap};

use ashe_modules::{DeclarationKind, ModuleSource, canonical_name};
use ashe_semantics::{SyntheticEnum, Type};

use crate::symbol::{Kind, SymbolId};

/// Enums the compiler provides under their own name, with no declaration.
const BUILTIN_ENUMS: [&str; 2] = ["ArithmeticError", "ConversionError"];

/// A declared struct or enum, under the name the analyzer knows it by.
struct Declared<'a> {
    name: &'a str,
    id: String,
}

pub(crate) struct TypeNames<'a> {
    declared: HashMap<String, Declared<'a>>,
    synthetic: HashMap<&'a str, &'a SyntheticEnum>,
}

impl<'a> TypeNames<'a> {
    pub(crate) fn new(modules: &'a [ModuleSource], synthetic: &'a [SyntheticEnum]) -> Self {
        let mut declared = HashMap::new();
        for module in modules {
            let structs = module.program.structs.iter();
            let enums = module.program.enums.iter();
            let types = structs
                .map(|item| (DeclarationKind::Struct, Kind::Struct, item.name.as_str()))
                .chain(enums.map(|item| (DeclarationKind::Enum, Kind::Enum, item.name.as_str())));
            for (declaration, kind, name) in types {
                let id = SymbolId {
                    package: module.id.package.clone(),
                    module: module.id.logical_path.clone(),
                    namespace: kind.namespace(),
                    kind,
                    name: name.to_owned(),
                    discriminator: None,
                };
                declared.insert(
                    canonical_name(&module.id, declaration, name),
                    Declared {
                        name,
                        id: id.canonical(),
                    },
                );
            }
        }
        Self {
            declared,
            synthetic: synthetic
                .iter()
                .map(|item| (item.name.as_str(), item))
                .collect(),
        }
    }

    /// Appends the text of `type_` to `text` and adds its declarations to `ids`.
    ///
    /// # Panics
    ///
    /// On a named type that is neither declared nor provided by the compiler:
    /// printing it would leak an internal name.
    pub(crate) fn write(&self, type_: &Type, text: &mut String, ids: &mut BTreeSet<String>) {
        let builtin = match type_ {
            Type::Integer(kind) => return text.push_str(&kind.name()),
            Type::Float32 => "Float32",
            Type::Float64 => "Float64",
            Type::Bool => "Bool",
            Type::Char => "Char",
            Type::String => "String",
            Type::OverflowError => "OverflowError",
            Type::DivisionError => "DivisionError",
            Type::BoundsError => "BoundsError",
            Type::Error => "Error",
            Type::Unit => "Unit",
            Type::TypeParameter(name) => name,
            Type::Struct(name) | Type::Enum(name) => return self.named(name, text, ids),
            Type::GenericStruct(application) => {
                let declared = self
                    .declared
                    .get(application.declaration.as_str())
                    .expect("a generic application names a declared struct");
                ids.insert(declared.id.clone());
                return self.generic(declared.name, &application.arguments, text, ids);
            }
            Type::Array(element) => return self.generic("Array", [&**element], text, ids),
            Type::Future(value, error) => {
                let arguments = std::iter::once(&**value).chain(error.as_deref());
                return self.generic("Future", arguments, text, ids);
            }
            Type::Tuple(elements) => {
                text.push('(');
                self.list(elements, text, ids);
                return text.push(')');
            }
            Type::Optional(inner) => {
                self.write(inner, text, ids);
                return text.push('?');
            }
        };
        text.push_str(builtin);
    }

    fn named(&self, name: &str, text: &mut String, ids: &mut BTreeSet<String>) {
        if let Some(declared) = self.declared.get(name) {
            text.push_str(declared.name);
            ids.insert(declared.id.clone());
        } else if BUILTIN_ENUMS.contains(&name) {
            text.push_str(name);
        } else {
            let payload = |case: &str| {
                self.synthetic
                    .get(name)
                    .and_then(|item| item.cases.iter().find(|entry| entry.name == case))
                    .and_then(|entry| entry.payload_types.first())
                    .expect("an undeclared named type is a synthetic `Result`")
            };
            let arguments = [payload("success"), payload("failure")];
            self.generic("Result", arguments, text, ids);
        }
    }

    fn generic<'t>(
        &self,
        head: &str,
        arguments: impl IntoIterator<Item = &'t Type>,
        text: &mut String,
        ids: &mut BTreeSet<String>,
    ) {
        text.push_str(head);
        text.push('<');
        self.list(arguments, text, ids);
        text.push('>');
    }

    fn list<'t>(
        &self,
        types: impl IntoIterator<Item = &'t Type>,
        text: &mut String,
        ids: &mut BTreeSet<String>,
    ) {
        for (index, type_) in types.into_iter().enumerate() {
            if index > 0 {
                text.push_str(", ");
            }
            self.write(type_, text, ids);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use ashe_semantics::{IntegerKind, SyntheticEnum, SyntheticEnumCase, Type};

    use super::TypeNames;

    fn result(name: &str, success: Type, failure: Type) -> SyntheticEnum {
        let case = |name: &str, payload| SyntheticEnumCase {
            name: name.to_owned(),
            payload_types: vec![payload],
        };
        SyntheticEnum {
            name: name.to_owned(),
            cases: vec![case("success", success), case("failure", failure)],
        }
    }

    /// The schema's spellings. A change here changes the public contract.
    #[test]
    fn spells_every_type_without_internal_names() {
        let synthetic = [
            result(
                "__AsheResult0",
                Type::Bool,
                Type::Enum("ArithmeticError".into()),
            ),
            result(
                "__AsheResult1",
                Type::Enum("__AsheResult0".into()),
                Type::Enum("ConversionError".into()),
            ),
        ];
        let names = TypeNames::new(&[], &synthetic);
        let boxed = Box::new;
        for (type_, expected) in [
            (Type::Integer(IntegerKind::INT), "Int"),
            (
                Type::Integer(IntegerKind {
                    signed: false,
                    bits: 8,
                }),
                "UInt8",
            ),
            (Type::Float32, "Float32"),
            (Type::Float64, "Float64"),
            (Type::Bool, "Bool"),
            (Type::Char, "Char"),
            (Type::String, "String"),
            (Type::OverflowError, "OverflowError"),
            (Type::DivisionError, "DivisionError"),
            (Type::BoundsError, "BoundsError"),
            (Type::Error, "Error"),
            (Type::Unit, "Unit"),
            (Type::TypeParameter("T".into()), "T"),
            (
                Type::Array(boxed(Type::Optional(boxed(Type::Bool)))),
                "Array<Bool?>",
            ),
            (Type::Tuple(vec![Type::Char, Type::Unit]), "(Char, Unit)"),
            (Type::Future(boxed(Type::Unit), None), "Future<Unit>"),
            (
                Type::Future(boxed(Type::Bool), Some(boxed(Type::Error))),
                "Future<Bool, Error>",
            ),
            (
                Type::Enum("__AsheResult1".into()),
                "Result<Result<Bool, ArithmeticError>, ConversionError>",
            ),
        ] {
            let (mut text, mut ids) = (String::new(), BTreeSet::new());
            names.write(&type_, &mut text, &mut ids);
            assert_eq!(text, expected);
            assert!(ids.is_empty(), "{expected} names no declaration");
        }
    }
}
