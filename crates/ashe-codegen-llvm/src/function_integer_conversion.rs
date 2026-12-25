use super::*;
use ashe_ir::IntegerKind;

impl FunctionEmitter<'_, '_, '_> {
    /// Ordinary conversion `Target(value)` between integer kinds.
    ///
    /// The value is extended or truncated to the target width, and it traps
    /// when it is not representable in the target. Only the range checks that
    /// the source range can violate are emitted:
    ///
    /// - below the target minimum (`slt`): only when the source is signed and
    ///   the target minimum is larger, which covers every signed-to-unsigned
    ///   conversion;
    /// - above the target maximum (`sgt` or `ugt`): only when the target
    ///   maximum is smaller than the source maximum.
    ///
    /// Comparisons run in the source width, where every bound is representable,
    /// so no wider intermediate is needed.
    pub(super) fn integer_conversion(
        &mut self,
        source: IntegerKind,
        target: IntegerKind,
        value: Value,
    ) -> Value {
        let source_ty = llvm_integer(source);
        let target_ty = llvm_integer(target);
        let operand = value.operand;
        if source == target {
            return Value {
                type_: Type::Integer(target),
                operand,
            };
        }

        let converted = if target.bits > source.bits {
            let extension = if source.signed { "sext" } else { "zext" };
            let result = self.temp();
            let _ = writeln!(
                self.output,
                "  {result} = {extension} {source_ty} {operand} to {target_ty}"
            );
            result
        } else if target.bits < source.bits {
            let result = self.temp();
            let _ = writeln!(
                self.output,
                "  {result} = trunc {source_ty} {operand} to {target_ty}"
            );
            result
        } else {
            // Same width: the bit pattern is kept and only the range is checked.
            operand.clone()
        };

        let mut failures = Vec::new();
        if target.minimum() > source.minimum() {
            let below = self.temp();
            let _ = writeln!(
                self.output,
                "  {below} = icmp slt {source_ty} {operand}, {}",
                llvm_integer_constant(target.minimum(), source)
            );
            failures.push(below);
        }
        if target.maximum() < source.maximum() {
            let above = self.temp();
            let predicate = if source.signed { "sgt" } else { "ugt" };
            let _ = writeln!(
                self.output,
                "  {above} = icmp {predicate} {source_ty} {operand}, {}",
                llvm_integer_constant(target.maximum(), source)
            );
            failures.push(above);
        }

        let Some(first) = failures.first().cloned() else {
            return Value {
                type_: Type::Integer(target),
                operand: converted,
            };
        };
        let mut failed = first;
        for check in failures.iter().skip(1) {
            let combined = self.temp();
            let _ = writeln!(self.output, "  {combined} = or i1 {failed}, {check}");
            failed = combined;
        }
        let trap_label = self.label("conversion.trap");
        let ok_label = self.label("conversion.ok");
        let _ = writeln!(
            self.output,
            "  br i1 {failed}, label %{trap_label}, label %{ok_label}"
        );
        self.terminated = true;
        self.start_block(&trap_label);
        self.emit_integer_trap();
        self.start_block(&ok_label);
        Value {
            type_: Type::Integer(target),
            operand: converted,
        }
    }
}
