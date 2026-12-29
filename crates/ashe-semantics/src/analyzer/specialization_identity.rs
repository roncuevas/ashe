//! Canonical identity of generic specializations (CORE-3a).
//!
//! A specialization is identified by its generic declaration's canonical name
//! and the concrete type arguments. The identity is the injective byte
//! encoding below, not the digest: the digest only names the specialization.
//! The encoding is exact, so two different argument lists never share a key.
//! A digest collision between different keys is reported as an internal error
//! (see `Analyzer::register_generic_instance`), never resolved silently.
//!
//! Known gap: overload signatures are not yet part of the declaration key.
//! The generic function's canonical name is used because overload resolution
//! is not implemented. When it is, the key must select the declaration by its
//! full overload signature (`docs/CORE_3_GENERICS_DESIGN.md` §7.2).

use sha2::{Digest, Sha256};

use crate::{IntegerKind, Type};

/// Hex characters kept from the SHA-256 digest. 128 bits: a collision is not
/// expected in practice and is still detected by the registry.
pub(crate) const DIGEST_HEX_LEN: usize = 32;

/// Digest function used to name a specialization. Tests replace it to force
/// collisions; production code uses [`default_digest`].
pub(crate) type DigestFn = fn(&[u8]) -> String;

/// Maps a synthetic `Result` enum name (`__AsheResultN`, numbered by discovery
/// order) to its success and failure types. Those names are not part of the
/// identity; their components are.
pub(crate) type SyntheticResults<'a> = &'a dyn Fn(&str) -> Option<(Type, Type)>;

/// SHA-256 of the canonical key, truncated to [`DIGEST_HEX_LEN`] hex characters.
pub(crate) fn default_digest(canonical_key: &[u8]) -> String {
    let hash = Sha256::digest(canonical_key);
    let mut hex = String::with_capacity(DIGEST_HEX_LEN);
    for byte in hash.iter().take(DIGEST_HEX_LEN / 2) {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

/// Canonical key of a concrete type-argument list. Injective: distinct
/// argument lists produce distinct byte strings, and it does not depend on the
/// numbering of synthetic `Result` enums.
pub(crate) fn canonical_key(type_arguments: &[Type], results: SyntheticResults<'_>) -> Vec<u8> {
    let mut key = Vec::new();
    write_len(&mut key, type_arguments.len());
    for argument in type_arguments {
        encode_type(&mut key, argument, results);
    }
    key
}

/// Deterministic internal name of a specialization:
/// `<canonical function name>$ashe$<digest>`. Depends only on the canonical
/// name and the key, never on discovery order, source spans or paths.
pub(crate) fn mangled_name(function_name: &str, digest: &str) -> String {
    format!("{function_name}$ashe${digest}")
}

fn write_len(out: &mut Vec<u8>, length: usize) {
    let length = u32::try_from(length).expect("type argument list fits in u32");
    out.extend_from_slice(&length.to_le_bytes());
}

fn write_str(out: &mut Vec<u8>, text: &str) {
    write_len(out, text.len());
    out.extend_from_slice(text.as_bytes());
}

fn write_integer(out: &mut Vec<u8>, kind: IntegerKind) {
    out.push(u8::from(kind.signed));
    out.push(kind.bits);
}

// Tags are part of the internal key format. Changing one invalidates names
// only; it is not an ABI guarantee.
fn encode_type(out: &mut Vec<u8>, type_: &Type, results: SyntheticResults<'_>) {
    match type_ {
        Type::Integer(kind) => {
            out.push(0);
            write_integer(out, *kind);
        }
        Type::Float32 => out.push(1),
        Type::Float64 => out.push(2),
        Type::Bool => out.push(3),
        Type::Char => out.push(4),
        Type::String => out.push(5),
        Type::OverflowError => out.push(6),
        Type::DivisionError => out.push(7),
        Type::BoundsError => out.push(8),
        Type::Error => out.push(9),
        Type::Array(element) => {
            out.push(10);
            encode_type(out, element, results);
        }
        Type::Tuple(elements) if elements.is_empty() => {
            // The empty tuple and `Unit` denote the same type. Both encode as Unit.
            out.push(18);
        }
        Type::Tuple(elements) => {
            out.push(11);
            write_len(out, elements.len());
            for element in elements {
                encode_type(out, element, results);
            }
        }
        Type::TypeParameter(name) => {
            out.push(12);
            write_str(out, name);
        }
        Type::Enum(name) => match results(name) {
            // A synthetic Result is identified structurally by its components.
            Some((success, failure)) => {
                out.push(17);
                encode_type(out, &success, results);
                encode_type(out, &failure, results);
            }
            None => {
                out.push(13);
                write_str(out, name);
            }
        },
        Type::Struct(name) => {
            out.push(14);
            write_str(out, name);
        }
        Type::Optional(inner) => {
            out.push(15);
            encode_type(out, inner, results);
        }
        Type::Future(output, error) => {
            out.push(16);
            encode_type(out, output, results);
            match error {
                None => out.push(0),
                Some(error) => {
                    out.push(1);
                    encode_type(out, error, results);
                }
            }
        }
        Type::Unit => out.push(18),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn int() -> Type {
        Type::Integer(IntegerKind::INT)
    }

    fn no_results(_: &str) -> Option<(Type, Type)> {
        None
    }

    fn key(types: &[Type]) -> Vec<u8> {
        canonical_key(types, &no_results)
    }

    #[test]
    fn distinct_argument_lists_have_distinct_keys() {
        assert_ne!(key(&[int()]), key(&[Type::Bool]));
        assert_ne!(key(&[int()]), key(&[int(), int()]));
        assert_ne!(key(&[]), key(&[Type::Unit]));
    }

    #[test]
    fn string_boundaries_cannot_be_confused() {
        let ab_c = [Type::Struct("ab".into()), Type::Struct("c".into())];
        let a_bc = [Type::Struct("a".into()), Type::Struct("bc".into())];
        assert_ne!(key(&ab_c), key(&a_bc));
    }

    #[test]
    fn nominal_identity_uses_the_canonical_name() {
        let package_a = Type::Struct("__ashe.a.main.struct.Packet".into());
        let package_b = Type::Struct("__ashe.b.main.struct.Packet".into());
        assert_ne!(key(&[package_a]), key(&[package_b]));
    }

    #[test]
    fn empty_tuple_and_unit_share_one_key() {
        assert_eq!(key(&[Type::Tuple(Vec::new())]), key(&[Type::Unit]));
    }

    #[test]
    fn integer_kinds_are_distinguished_by_sign_and_width() {
        let signed8 = Type::Integer(IntegerKind {
            signed: true,
            bits: 8,
        });
        let unsigned8 = Type::Integer(IntegerKind {
            signed: false,
            bits: 8,
        });
        assert_ne!(key(&[signed8]), key(&[unsigned8]));
    }

    #[test]
    fn synthetic_results_are_identified_by_components_not_by_number() {
        let first = |name: &str| (name == "__AsheResult0").then(|| (int(), Type::Bool));
        let renumbered = |name: &str| (name == "__AsheResult7").then(|| (int(), Type::Bool));
        let other = |name: &str| (name == "__AsheResult0").then(|| (Type::Bool, int()));

        let by_zero = [Type::Enum("__AsheResult0".into())];
        let by_seven = [Type::Enum("__AsheResult7".into())];
        assert_eq!(
            canonical_key(&by_zero, &first),
            canonical_key(&by_seven, &renumbered)
        );
        assert_ne!(
            canonical_key(&by_zero, &first),
            canonical_key(&by_zero, &other)
        );
        assert_ne!(canonical_key(&by_zero, &first), key(&by_zero));
    }

    #[test]
    fn nested_synthetic_results_are_identified_by_components_at_every_level() {
        // Outer result of (inner result, Bool); inner result of (Int, Bool).
        // Two numberings of the same structure must give one key.
        let numbering = |outer: &'static str, inner: &'static str| {
            move |name: &str| {
                if name == outer {
                    Some((Type::Enum(inner.into()), Type::Bool))
                } else if name == inner {
                    Some((int(), Type::Bool))
                } else {
                    None
                }
            }
        };
        let first = numbering("__AsheResult1", "__AsheResult0");
        let second = numbering("__AsheResult9", "__AsheResult4");
        let outer_first = [Type::Enum("__AsheResult1".into())];
        let outer_second = [Type::Enum("__AsheResult9".into())];
        assert_eq!(
            canonical_key(&outer_first, &first),
            canonical_key(&outer_second, &second)
        );
        // Changing only the inner component changes the key.
        let inner_changed = |name: &str| match name {
            "__AsheResult1" => Some((Type::Enum("__AsheResult0".into()), Type::Bool)),
            "__AsheResult0" => Some((Type::Bool, Type::Bool)),
            _ => None,
        };
        assert_ne!(
            canonical_key(&outer_first, &first),
            canonical_key(&outer_first, &inner_changed)
        );
    }

    #[test]
    fn composite_shapes_do_not_collide_with_each_other() {
        let shapes = [
            Type::Array(Box::new(int())),
            Type::Optional(Box::new(int())),
            Type::Future(Box::new(int()), None),
            Type::Future(Box::new(int()), Some(Box::new(Type::Bool))),
            Type::Tuple(vec![int(), Type::Bool]),
            Type::Tuple(vec![Type::Bool, int()]),
            Type::Array(Box::new(Type::Array(Box::new(int())))),
        ];
        for (left_index, left) in shapes.iter().enumerate() {
            for right in shapes.iter().skip(left_index + 1) {
                assert_ne!(
                    key(std::slice::from_ref(left)),
                    key(std::slice::from_ref(right)),
                    "{left:?} and {right:?} must not share a key"
                );
            }
        }
    }

    #[test]
    fn digest_is_deterministic_and_has_fixed_width() {
        let encoded = key(&[int()]);
        let first = default_digest(&encoded);
        assert_eq!(first, default_digest(&encoded));
        assert_eq!(first.len(), DIGEST_HEX_LEN);
        assert!(first.bytes().all(|byte| byte.is_ascii_hexdigit()));
    }

    #[test]
    fn mangled_name_appends_the_digest_to_the_canonical_name() {
        assert_eq!(
            mangled_name("__ashe.app.main.function.identity", "00ff"),
            "__ashe.app.main.function.identity$ashe$00ff"
        );
    }
}
