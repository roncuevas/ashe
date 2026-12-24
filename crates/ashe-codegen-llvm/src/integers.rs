//! LLVM spellings for built-in integer kinds.
//!
//! Lowering takes the width and signedness from an `IntegerKind` instead of
//! spelling `i64`, `sdiv`, or `slt` at each site.

use ashe_ir::{IntegerKind, Type};

/// The LLVM integer type with the kind's width, such as `i64`.
pub(super) fn llvm_integer(kind: IntegerKind) -> String {
    format!("i{}", kind.bits)
}

/// The overflow intrinsic for `operation` (`add`, `sub`, or `mul`) with the
/// kind's signedness, such as `llvm.uadd.with.overflow.i8`.
pub(super) fn overflow_intrinsic(operation: &str, kind: IntegerKind) -> String {
    let prefix = if kind.signed { "s" } else { "u" };
    format!(
        "llvm.{prefix}{operation}.with.overflow.{}",
        llvm_integer(kind)
    )
}

/// The saturating intrinsic for `operation` (`add` or `sub`) with the kind's
/// signedness, such as `llvm.usub.sat.i8`. LLVM has no saturating multiply.
pub(super) fn saturating_intrinsic(operation: &str, kind: IntegerKind) -> String {
    let prefix = if kind.signed { "s" } else { "u" };
    format!("llvm.{prefix}{operation}.sat.{}", llvm_integer(kind))
}

/// The one integer kind shared by every operand, or `None` when the operands
/// are not all integers of that kind. Family methods take their kind from the
/// receiver, so a mismatch is a lowering fault rather than a value to guess.
pub(super) fn shared_integer_kind(types: &[&Type]) -> Option<IntegerKind> {
    let Some(Type::Integer(kind)) = types.first() else {
        return None;
    };
    types
        .iter()
        .all(|type_| **type_ == Type::Integer(*kind))
        .then_some(*kind)
}

/// The `icmp` predicate for an ordering comparison on `kind`: `slt` for signed
/// kinds and `ult` for unsigned ones. `eq` and `ne` are signedness-independent.
pub(super) fn integer_comparison_predicate(predicate: &str, kind: IntegerKind) -> String {
    if kind.signed {
        predicate.to_owned()
    } else {
        predicate.replacen('s', "u", 1)
    }
}

/// The smallest value of a signed kind, as LLVM constant text.
pub(super) fn signed_minimum(kind: IntegerKind) -> String {
    (-(1i128 << (kind.bits - 1))).to_string()
}

/// The largest value of a signed kind, as LLVM constant text.
pub(super) fn signed_maximum(kind: IntegerKind) -> String {
    ((1i128 << (kind.bits - 1)) - 1).to_string()
}

/// LLVM constant text for a value of `kind`. LLVM writes integer constants in
/// the signed range, so unsigned values above the signed maximum (such as
/// `UInt8` 255 or the `UInt64` maximum) are written in two's-complement form.
pub(super) fn llvm_integer_constant(value: i128, kind: IntegerKind) -> String {
    if value > (1i128 << (kind.bits - 1)) - 1 {
        (value - (1i128 << kind.bits)).to_string()
    } else {
        value.to_string()
    }
}

/// Hex spelling of `+2^exponent` or `-2^exponent` as an LLVM `double` constant.
pub(super) fn double_power_of_two(exponent: u32, negative: bool) -> String {
    let sign = if negative { 1u64 << 63 } else { 0 };
    format!("0x{:016X}", sign | ((1023 + u64::from(exponent)) << 52))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn int_kind_keeps_the_existing_llvm_constants() {
        let kind = IntegerKind::INT;
        assert_eq!(llvm_integer(kind), "i64");
        assert_eq!(signed_minimum(kind), "-9223372036854775808");
        assert_eq!(signed_maximum(kind), "9223372036854775807");
        assert_eq!(
            overflow_intrinsic("sub", kind),
            "llvm.ssub.with.overflow.i64"
        );
        assert_eq!(double_power_of_two(63, true), "0xC3E0000000000000");
        assert_eq!(double_power_of_two(63, false), "0x43E0000000000000");
    }

    #[test]
    fn constants_follow_the_width_of_the_kind() {
        let kind = IntegerKind {
            signed: true,
            bits: 8,
        };
        assert_eq!(llvm_integer(kind), "i8");
        assert_eq!(signed_minimum(kind), "-128");
        assert_eq!(signed_maximum(kind), "127");
        assert_eq!(
            overflow_intrinsic("add", kind),
            "llvm.sadd.with.overflow.i8"
        );
        assert_eq!(double_power_of_two(7, true), "0xC060000000000000");
    }

    #[test]
    fn unsigned_kinds_use_unsigned_intrinsics_and_predicates() {
        let kind = IntegerKind {
            signed: false,
            bits: 16,
        };
        assert_eq!(
            overflow_intrinsic("mul", kind),
            "llvm.umul.with.overflow.i16"
        );
        assert_eq!(integer_comparison_predicate("slt", kind), "ult");
        assert_eq!(integer_comparison_predicate("sge", kind), "uge");
        assert_eq!(integer_comparison_predicate("eq", kind), "eq");
        assert_eq!(integer_comparison_predicate("sle", IntegerKind::INT), "sle");
    }

    #[test]
    fn constants_use_two_complement_above_the_signed_maximum() {
        let uint8 = IntegerKind {
            signed: false,
            bits: 8,
        };
        assert_eq!(llvm_integer_constant(255, uint8), "-1");
        assert_eq!(llvm_integer_constant(127, uint8), "127");
        assert_eq!(llvm_integer_constant(128, uint8), "-128");
        let uint64 = IntegerKind {
            signed: false,
            bits: 64,
        };
        assert_eq!(llvm_integer_constant(u64::MAX as i128, uint64), "-1");
        assert_eq!(
            llvm_integer_constant(1i128 << 63, uint64),
            "-9223372036854775808"
        );
        assert_eq!(
            llvm_integer_constant(-9_223_372_036_854_775_808, IntegerKind::INT),
            "-9223372036854775808"
        );
    }
}
