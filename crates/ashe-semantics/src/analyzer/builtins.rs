//! Single registry of names the compiler reserves for builtin types and
//! protocols. Analyzer modules query this registry instead of repeating
//! string lists or comparing protocol names as raw strings.

/// Type names reserved by the compiler. User declarations may not reuse them.
const BUILTIN_TYPE_NAMES: [&str; 24] = [
    "Int",
    "Int8",
    "Int16",
    "Int32",
    "Int64",
    "UInt",
    "UInt8",
    "UInt16",
    "UInt32",
    "UInt64",
    "Float",
    "Float64",
    "Bool",
    "Char",
    "String",
    "Array",
    "OverflowError",
    "DivisionError",
    "ConversionError",
    "BoundsError",
    "ArithmeticError",
    "Result",
    "Error",
    "Unit",
];

/// Returns `true` when `name` is reserved for a compiler builtin type.
pub(super) fn is_builtin_type_name(name: &str) -> bool {
    BUILTIN_TYPE_NAMES.contains(&name)
}

/// Protocols implemented by the compiler. Source code may conform to or
/// constrain by these names but may not declare them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum BuiltinProtocol {
    Copyable,
    Equatable,
}

impl BuiltinProtocol {
    /// Resolves a protocol name written in source to a builtin protocol.
    pub(super) fn from_name(name: &str) -> Option<Self> {
        match name {
            "Copyable" => Some(Self::Copyable),
            "Equatable" => Some(Self::Equatable),
            _ => None,
        }
    }

    /// Source spelling used in diagnostics.
    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::Copyable => "Copyable",
            Self::Equatable => "Equatable",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_protocols_round_trip_through_their_names() {
        for protocol in [BuiltinProtocol::Copyable, BuiltinProtocol::Equatable] {
            assert_eq!(BuiltinProtocol::from_name(protocol.name()), Some(protocol));
        }
        assert_eq!(BuiltinProtocol::from_name("Hashable"), None);
    }

    #[test]
    fn builtin_type_names_are_reserved() {
        for name in BUILTIN_TYPE_NAMES {
            assert!(is_builtin_type_name(name), "{name} must be reserved");
        }
        assert!(!is_builtin_type_name("Point"));
    }
}
