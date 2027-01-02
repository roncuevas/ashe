//! Ownership of the value an `unsafe` block produces.

use super::*;

impl MoveAnalyzer<'_> {
    /// An `unsafe` block owns nothing past its end: its value goes to whatever
    /// uses the block. A value holding a future cannot be copied, so it moves
    /// out, whether or not that use takes ownership.
    pub(super) fn unsafe_block(&mut self, block: &Block, locals: &mut HashMap<String, Local>) {
        let mut scoped = locals.clone();
        // A nested block for child handles too: its bindings die with it.
        self.block_depth += 1;
        let (statements, value) = match block.statements.split_last() {
            Some((Statement::Expression(value), statements)) => (statements, Some(value)),
            _ => (block.statements.as_slice(), None),
        };
        for statement in statements {
            self.statement(statement, &mut scoped);
        }
        if let Some(value) = value {
            if self.future_values.contains(&value.span) {
                self.transfer(value, "move it out of its block", &mut scoped);
            } else {
                self.expression(value, &mut scoped);
            }
        }
        self.block_depth -= 1;
        for (name, local) in locals.iter_mut() {
            if let Some(scoped_local) = scoped.get(name) {
                local.availability = scoped_local.availability;
                local.handle_moved_at = scoped_local.handle_moved_at;
                local.error_pending = scoped_local.error_pending;
            }
        }
    }
}
