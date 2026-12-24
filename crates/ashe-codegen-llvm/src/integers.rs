//! LLVM spellings for built-in integer kinds.
//!
//! Lowering takes the width from an `IntegerKind` instead of spelling `i64`
//! at each site. Signed operations are the only ones emitted today; unsigned
//! kinds are introduced in a later stage together with their opcodes.

use ashe_ir::IntegerKind;

/// The LLVM integer type with the kind's width, such as `i64`.
pub(super) fn llvm_integer(kind: IntegerKind) -> String {
    format!("i{}", kind.bits)
}

/// The signed overflow intrinsic for `operation` (`add`, `sub`, or `mul`).
pub(super) fn signed_overflow_intrinsic(operation: &str, kind: IntegerKind) -> String {
    format!("llvm.s{operation}.with.overflow.{}", llvm_integer(kind))
}

/// The smallest value of a signed kind, as LLVM constant text.
pub(super) fn signed_minimum(kind: IntegerKind) -> String {
    (-(1i128 << (kind.bits - 1))).to_string()
}

/// The largest value of a signed kind, as LLVM constant text.
pub(super) fn signed_maximum(kind: IntegerKind) -> String {
    ((1i128 << (kind.bits - 1)) - 1).to_string()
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
            signed_overflow_intrinsic("sub", kind),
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
            signed_overflow_intrinsic("add", kind),
            "llvm.sadd.with.overflow.i8"
        );
        assert_eq!(double_power_of_two(7, true), "0xC060000000000000");
    }
}
