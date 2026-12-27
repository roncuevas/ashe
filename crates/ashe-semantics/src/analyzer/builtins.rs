//! Builtin protocol identity for the analyzer. The reserved name lists live in
//! `ashe_ast::reserved`, so the module resolver and the analyzer share them.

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
    fn every_reserved_protocol_name_is_a_builtin_protocol() {
        for name in ashe_ast::reserved::BUILTIN_PROTOCOL_NAMES {
            assert!(BuiltinProtocol::from_name(name).is_some(), "{name}");
        }
    }
}
