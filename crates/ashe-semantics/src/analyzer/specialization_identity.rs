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

use std::collections::HashMap;

use sha2::{Digest, Sha256};

use crate::Type;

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
    let mut encoder = Encoder {
        out: Vec::new(),
        results,
        seen_results: HashMap::new(),
    };
    write_len(&mut encoder.out, type_arguments.len());
    for argument in type_arguments {
        encoder.encode(argument);
    }
    encoder.out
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

/// Encoding state for one key. A synthetic `Result` shared by several
/// components (for example `Result<R, R>` in nested aliases) is written in full
/// only at its first visit; later visits write a back-reference. The key is
/// therefore linear in the number of distinct nodes, not in the tree expansion.
/// Sharing is by synthetic name, and each name denotes exactly one structure,
/// so the encoding is canonical and injective: the decoder numbers definitions
/// in the same first-visit order.
struct Encoder<'a> {
    out: Vec<u8>,
    results: SyntheticResults<'a>,
    seen_results: HashMap<String, u32>,
}

impl Encoder<'_> {
    fn encode(&mut self, type_: &Type) {
        match type_ {
            Type::Integer(kind) => {
                self.out.push(0);
                self.out.push(u8::from(kind.signed));
                self.out.push(kind.bits);
            }
            Type::Float32 => self.out.push(1),
            Type::Float64 => self.out.push(2),
            Type::Bool => self.out.push(3),
            Type::Char => self.out.push(4),
            Type::String => self.out.push(5),
            Type::OverflowError => self.out.push(6),
            Type::DivisionError => self.out.push(7),
            Type::BoundsError => self.out.push(8),
            Type::Error => self.out.push(9),
            Type::Array(element) => {
                self.out.push(10);
                self.encode(element);
            }
            // The empty tuple and `Unit` denote the same type. Both encode as Unit.
            Type::Tuple(elements) if elements.is_empty() => self.out.push(18),
            Type::Tuple(elements) => {
                self.out.push(11);
                write_len(&mut self.out, elements.len());
                for element in elements {
                    self.encode(element);
                }
            }
            Type::TypeParameter(name) => {
                self.out.push(12);
                write_str(&mut self.out, name);
            }
            Type::Enum(name) => self.encode_enum(name),
            Type::Struct(name) => {
                self.out.push(14);
                write_str(&mut self.out, name);
            }
            Type::GenericStruct(application) => {
                self.out.push(20);
                write_str(&mut self.out, &application.declaration);
                write_len(&mut self.out, application.arguments.len());
                for argument in &application.arguments {
                    self.encode(argument);
                }
            }
            Type::Optional(inner) => {
                self.out.push(15);
                self.encode(inner);
            }
            Type::Future(output, error) => {
                self.out.push(16);
                self.encode(output);
                match error {
                    None => self.out.push(0),
                    Some(error) => {
                        self.out.push(1);
                        self.encode(error);
                    }
                }
            }
            Type::Unit => self.out.push(18),
        }
    }

    fn encode_enum(&mut self, name: &str) {
        let results = self.results;
        let Some((success, failure)) = results(name) else {
            self.out.push(13);
            write_str(&mut self.out, name);
            return;
        };
        if let Some(index) = self.seen_results.get(name) {
            self.out.push(19);
            self.out.extend_from_slice(&index.to_le_bytes());
            return;
        }
        let index = u32::try_from(self.seen_results.len()).expect("Result count fits in u32");
        self.seen_results.insert(name.to_owned(), index);
        self.out.push(17);
        self.encode(&success);
        self.encode(&failure);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::IntegerKind;
    use std::collections::HashMap;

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
    fn shared_nested_results_encode_linearly_in_depth() {
        // Level i is Result<level i-1, level i-1>: a tree with 2^25 leaves but
        // only 25 distinct nodes. The key must grow with the nodes, not the tree.
        let depth = 25;
        let mut table = HashMap::new();
        table.insert("__AsheResult0".to_owned(), (int(), Type::Bool));
        for level in 1..=depth {
            table.insert(
                format!("__AsheResult{level}"),
                (
                    Type::Enum(format!("__AsheResult{}", level - 1)),
                    Type::Enum(format!("__AsheResult{}", level - 1)),
                ),
            );
        }
        let lookup = |name: &str| table.get(name).cloned();
        let top = [Type::Enum(format!("__AsheResult{depth}"))];
        let encoded = canonical_key(&top, &lookup);
        assert!(
            encoded.len() < 16 * depth as usize,
            "key is {} bytes for {depth} shared levels",
            encoded.len()
        );
    }

    #[test]
    fn shared_components_are_distinguished_from_different_components() {
        let shared = |name: &str| match name {
            "__AsheResult1" => Some((
                Type::Enum("__AsheResult0".into()),
                Type::Enum("__AsheResult0".into()),
            )),
            "__AsheResult0" => Some((int(), Type::Bool)),
            _ => None,
        };
        let distinct = |name: &str| match name {
            "__AsheResult1" => Some((
                Type::Enum("__AsheResult0".into()),
                Type::Enum("__AsheResult2".into()),
            )),
            "__AsheResult0" => Some((int(), Type::Bool)),
            "__AsheResult2" => Some((int(), Type::Bool)),
            _ => None,
        };
        let top = [Type::Enum("__AsheResult1".into())];
        assert_ne!(canonical_key(&top, &shared), canonical_key(&top, &distinct));
    }

    fn generic(declaration: &str, arguments: Vec<Type>) -> Type {
        Type::GenericStruct(Box::new(crate::GenericStructApplication {
            declaration: declaration.into(),
            arguments,
        }))
    }

    #[test]
    fn generic_applications_are_identified_by_declaration_and_arguments() {
        let box_int = generic("__ashe.app.main.struct.Box", vec![int()]);
        let box_bool = generic("__ashe.app.main.struct.Box", vec![Type::Bool]);
        let pair_int = generic("__ashe.app.main.struct.Pair", vec![int(), int()]);
        assert_ne!(
            key(std::slice::from_ref(&box_int)),
            key(std::slice::from_ref(&box_bool))
        );
        assert_ne!(
            key(std::slice::from_ref(&box_int)),
            key(std::slice::from_ref(&pair_int))
        );
        assert_eq!(
            key(std::slice::from_ref(&box_int)),
            key(std::slice::from_ref(&generic(
                "__ashe.app.main.struct.Box",
                vec![int()]
            )))
        );
    }

    #[test]
    fn homonymous_generic_declarations_from_different_modules_are_distinct() {
        // Same source name `Box`, different canonical declarations.
        let first = generic("__ashe.a.main.struct.Box", vec![int()]);
        let second = generic("__ashe.b.main.struct.Box", vec![int()]);
        assert_ne!(
            key(std::slice::from_ref(&first)),
            key(std::slice::from_ref(&second))
        );
        assert_ne!(first, second);
    }

    #[test]
    fn generic_applications_do_not_collide_with_plain_structs_or_other_shapes() {
        let declaration = "__ashe.app.main.struct.Box";
        let plain = Type::Struct(declaration.into());
        let applied = generic(declaration, Vec::new());
        assert_ne!(
            key(std::slice::from_ref(&plain)),
            key(std::slice::from_ref(&applied))
        );
        let nested = generic(declaration, vec![generic(declaration, vec![int()])]);
        let flat = generic(declaration, vec![int()]);
        assert_ne!(
            key(std::slice::from_ref(&nested)),
            key(std::slice::from_ref(&flat))
        );
    }

    #[test]
    fn generic_arguments_are_encoded_with_synthetic_result_components() {
        let by_zero = generic(
            "__ashe.app.main.struct.Box",
            vec![Type::Enum("__AsheResult0".into())],
        );
        let by_seven = generic(
            "__ashe.app.main.struct.Box",
            vec![Type::Enum("__AsheResult7".into())],
        );
        let lookup = |name: &str| (name == "__AsheResult0").then(|| (int(), Type::Bool));
        let renumbered = |name: &str| (name == "__AsheResult7").then(|| (int(), Type::Bool));
        assert_eq!(
            canonical_key(std::slice::from_ref(&by_zero), &lookup),
            canonical_key(std::slice::from_ref(&by_seven), &renumbered)
        );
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
