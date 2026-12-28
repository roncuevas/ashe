//! Names the compiler reserves for builtin types and protocols.
//!
//! This is the single registry. The semantic analyzer uses it to reject user
//! declarations, and the module resolver uses it to keep reserved declarations
//! under their source name, so a package reports the same diagnostics as a
//! single file.

/// Type names reserved by the compiler. User `struct`, `enum`, and `typealias`
/// declarations may not reuse them.
pub const BUILTIN_TYPE_NAMES: [&str; 25] = [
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
    "Float32",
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

/// Protocols implemented by the compiler. Source code may conform to or
/// constrain by these names but may not declare them.
pub const BUILTIN_PROTOCOL_NAMES: [&str; 2] = ["Copyable", "Equatable"];

/// Returns `true` when `name` is reserved for a compiler builtin type.
#[must_use]
pub fn is_builtin_type_name(name: &str) -> bool {
    BUILTIN_TYPE_NAMES.contains(&name)
}

/// Returns `true` when `name` is a compiler builtin protocol.
#[must_use]
pub fn is_builtin_protocol_name(name: &str) -> bool {
    BUILTIN_PROTOCOL_NAMES.contains(&name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_type_names_are_reserved() {
        for name in BUILTIN_TYPE_NAMES {
            assert!(is_builtin_type_name(name), "{name} must be reserved");
        }
        assert!(!is_builtin_type_name("Point"));
    }

    #[test]
    fn builtin_protocol_names_are_reserved_separately() {
        assert!(is_builtin_protocol_name("Copyable"));
        assert!(is_builtin_protocol_name("Equatable"));
        assert!(!is_builtin_protocol_name("Int"));
    }
}
