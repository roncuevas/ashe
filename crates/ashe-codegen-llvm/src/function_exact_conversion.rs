use super::*;
use crate::integers::double_power_of_two;
use ashe_ir::IntegerKind;

/// Case indices of `ConversionError`, in declaration order.
const OUT_OF_RANGE: &str = "0";
const FRACTIONAL: &str = "1";
const NON_FINITE: &str = "2";

/// `+inf` and `-inf` as LLVM double bit patterns.
const POSITIVE_INFINITY: &str = "0x7FF0000000000000";
const NEGATIVE_INFINITY: &str = "0xFFF0000000000000";

/// One outcome of the conversion: the `Result` value and the block it is in.
type Outcome = (String, String);

impl FunctionEmitter<'_, '_, '_> {
    /// `T(exactly: value)`: a `Result<T, ConversionError>` that never traps.
    ///
    /// Each precondition is tested in its own block before the instruction that
    /// needs it. Integer sources reuse the representability checks of the
    /// trapping conversion. Float sources test NaN and infinities first, then
    /// the range, and only then truncate and compare for a fraction.
    pub(super) fn exact_conversion(
        &mut self,
        expression: &Expression,
        target: IntegerKind,
        argument: &Expression,
    ) -> Value {
        let result_llvm = llvm_type(&expression.type_).expect("Result enum has LLVM type");
        let value = self.expression(argument);
        let merge = self.label("exact.conversion.end");
        let outcomes = match argument.type_ {
            Type::Integer(source) => self.exact_integer(
                expression,
                &result_llvm,
                source,
                target,
                &value.operand,
                &merge,
            ),
            Type::Float64 => {
                self.exact_float(expression, &result_llvm, target, &value.operand, &merge)
            }
            _ => {
                self.report(
                    CodegenErrorKind::UnsupportedExpression("exact conversion operand"),
                    expression.span,
                );
                return Value {
                    type_: expression.type_.clone(),
                    operand: "undef".to_owned(),
                };
            }
        };
        if let [(only, _)] = outcomes.as_slice() {
            return Value {
                type_: expression.type_.clone(),
                operand: only.clone(),
            };
        }
        self.start_block(&merge);
        let result = self.temp();
        let edges = outcomes
            .iter()
            .map(|(value, block)| format!("[ {value}, %{block} ]"))
            .collect::<Vec<_>>()
            .join(", ");
        let _ = writeln!(self.output, "  {result} = phi {result_llvm} {edges}");
        Value {
            type_: expression.type_.clone(),
            operand: result,
        }
    }

    /// Integer source: a single failure flag decides between the two outcomes.
    fn exact_integer(
        &mut self,
        expression: &Expression,
        result_llvm: &str,
        source: IntegerKind,
        target: IntegerKind,
        operand: &str,
        merge: &str,
    ) -> Vec<Outcome> {
        let (converted, failures) = self.integer_conversion_parts(source, target, operand);
        let Some(failed) = self.combine_failures(failures) else {
            let success = self.exact_success(expression, result_llvm, target, &converted);
            return vec![(success, self.current_label.clone())];
        };
        let failure_label = self.label("exact.conversion.out.of.range");
        let success_label = self.label("exact.conversion.in.range");
        let _ = writeln!(
            self.output,
            "  br i1 {failed}, label %{failure_label}, label %{success_label}"
        );
        self.terminated = true;
        let mut outcomes = Vec::new();
        self.start_block(&failure_label);
        let failure = self.exact_failure(expression, result_llvm, OUT_OF_RANGE);
        self.push_outcome(&mut outcomes, failure, merge);
        self.start_block(&success_label);
        let success = self.exact_success(expression, result_llvm, target, &converted);
        self.push_outcome(&mut outcomes, (success, self.current_label.clone()), merge);
        outcomes
    }

    /// Float source: NaN and infinities, then the range, then the fraction.
    fn exact_float(
        &mut self,
        expression: &Expression,
        result_llvm: &str,
        target: IntegerKind,
        operand: &str,
        merge: &str,
    ) -> Vec<Outcome> {
        let ty = llvm_integer(target);
        let bits = u32::from(target.bits);
        let (minimum, maximum_exponent) = if target.signed {
            (double_power_of_two(bits - 1, true), bits - 1)
        } else {
            ("0.0".to_owned(), bits)
        };
        let maximum_exclusive = double_power_of_two(maximum_exponent, false);
        let mut outcomes = Vec::new();

        // Non-finite: NaN, +inf and -inf. These are tested before any range or
        // truncation, which are undefined for them.
        let is_nan = self.temp();
        let _ = writeln!(self.output, "  {is_nan} = fcmp uno double {operand}, 0.0");
        let is_positive = self.temp();
        let _ = writeln!(
            self.output,
            "  {is_positive} = fcmp oeq double {operand}, {POSITIVE_INFINITY}"
        );
        let is_negative = self.temp();
        let _ = writeln!(
            self.output,
            "  {is_negative} = fcmp oeq double {operand}, {NEGATIVE_INFINITY}"
        );
        let nan_or_positive = self.temp();
        let _ = writeln!(
            self.output,
            "  {nan_or_positive} = or i1 {is_nan}, {is_positive}"
        );
        let non_finite = self.temp();
        let _ = writeln!(
            self.output,
            "  {non_finite} = or i1 {nan_or_positive}, {is_negative}"
        );
        let finite_label = self.label("exact.conversion.finite");
        let non_finite_label = self.label("exact.conversion.non.finite");
        let _ = writeln!(
            self.output,
            "  br i1 {non_finite}, label %{non_finite_label}, label %{finite_label}"
        );
        self.terminated = true;
        self.start_block(&non_finite_label);
        let failure = self.exact_failure(expression, result_llvm, NON_FINITE);
        self.push_outcome(&mut outcomes, failure, merge);

        // Range: only values in [minimum, maximum) may be truncated.
        self.start_block(&finite_label);
        let at_or_above = self.temp();
        let _ = writeln!(
            self.output,
            "  {at_or_above} = fcmp oge double {operand}, {minimum}"
        );
        let below_maximum = self.temp();
        let _ = writeln!(
            self.output,
            "  {below_maximum} = fcmp olt double {operand}, {maximum_exclusive}"
        );
        let in_range = self.temp();
        let _ = writeln!(
            self.output,
            "  {in_range} = and i1 {at_or_above}, {below_maximum}"
        );
        let whole_label = self.label("exact.conversion.in.range");
        let out_of_range_label = self.label("exact.conversion.out.of.range");
        let _ = writeln!(
            self.output,
            "  br i1 {in_range}, label %{whole_label}, label %{out_of_range_label}"
        );
        self.terminated = true;
        self.start_block(&out_of_range_label);
        let failure = self.exact_failure(expression, result_llvm, OUT_OF_RANGE);
        self.push_outcome(&mut outcomes, failure, merge);

        // Fraction: truncate, widen back, and compare with the source.
        self.start_block(&whole_label);
        let (truncate, widen) = if target.signed {
            ("fptosi", "sitofp")
        } else {
            ("fptoui", "uitofp")
        };
        let truncated = self.temp();
        let _ = writeln!(
            self.output,
            "  {truncated} = {truncate} double {operand} to {ty}"
        );
        let round_trip = self.temp();
        let _ = writeln!(
            self.output,
            "  {round_trip} = {widen} {ty} {truncated} to double"
        );
        let whole = self.temp();
        let _ = writeln!(
            self.output,
            "  {whole} = fcmp oeq double {operand}, {round_trip}"
        );
        let success_label = self.label("exact.conversion.exact");
        let fractional_label = self.label("exact.conversion.fractional");
        let _ = writeln!(
            self.output,
            "  br i1 {whole}, label %{success_label}, label %{fractional_label}"
        );
        self.terminated = true;
        self.start_block(&fractional_label);
        let failure = self.exact_failure(expression, result_llvm, FRACTIONAL);
        self.push_outcome(&mut outcomes, failure, merge);
        self.start_block(&success_label);
        let success = self.exact_success(expression, result_llvm, target, &truncated);
        self.push_outcome(&mut outcomes, (success, self.current_label.clone()), merge);
        outcomes
    }

    /// Records an outcome and branches from its block to the merge block.
    fn push_outcome(&mut self, outcomes: &mut Vec<Outcome>, outcome: Outcome, merge: &str) {
        let _ = writeln!(self.output, "  br label %{merge}");
        self.terminated = true;
        outcomes.push(outcome);
    }

    /// `.success(value)` in the current block.
    fn exact_success(
        &mut self,
        expression: &Expression,
        result_llvm: &str,
        target: IntegerKind,
        value: &str,
    ) -> String {
        self.emit_checked_result_success(
            &expression.type_,
            result_llvm,
            &Type::Integer(target),
            value,
            expression.span,
        )
    }

    /// `.failure(ConversionError.<case>)` in the current block.
    fn exact_failure(
        &mut self,
        expression: &Expression,
        result_llvm: &str,
        case_tag: &str,
    ) -> Outcome {
        let value = self.emit_result_failure(
            &expression.type_,
            result_llvm,
            &Type::Enum("ConversionError".to_owned()),
            case_tag,
            expression.span,
        );
        (value, self.current_label.clone())
    }
}
