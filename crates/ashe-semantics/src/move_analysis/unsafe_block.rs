//! Ownership of the value an `unsafe` block produces.

use super::*;

impl MoveAnalyzer<'_> {
    /// An `unsafe` block owns nothing past its end: its value goes to whatever
    /// uses the block. `consumed` says that use takes ownership. A value the
    /// block declares leaves it either way, and can only leave by moving.
    ///
    /// Only a value holding a future moves here, because it cannot be copied.
    pub(super) fn unsafe_block(
        &mut self,
        block: &Block,
        consumed: bool,
        locals: &mut HashMap<String, Local>,
    ) {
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
            let leaves =
                consumed || tail_name(value).is_some_and(|name| declares(statements, name));
            if leaves && self.future_values.contains(&value.span) {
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

/// The binding a block's value names, looking through nested `unsafe` blocks.
fn tail_name(value: &Expression) -> Option<&str> {
    match &value.kind {
        ExpressionKind::Identifier(name) => Some(name),
        ExpressionKind::UnsafeBlock(block) => match block.statements.last() {
            Some(Statement::Expression(value)) => tail_name(value),
            _ => None,
        },
        _ => None,
    }
}

fn declares(statements: &[Statement], name: &str) -> bool {
    fn binds(pattern: &BindingPattern, name: &str) -> bool {
        match pattern {
            BindingPattern::Name { name: bound, .. } => bound == name,
            BindingPattern::Tuple { elements, .. } => {
                elements.iter().any(|element| binds(element, name))
            }
            BindingPattern::Discard { .. } => false,
        }
    }
    statements.iter().any(|statement| {
        matches!(statement, Statement::Binding(binding) if binds(&binding.pattern, name))
    })
}
