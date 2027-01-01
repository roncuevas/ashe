//! The implicit join of a `taskgroup` as a way into a `catch`.
//!
//! A child's failure reaches the parent at an `await` of its handle or, when no
//! `await` observed it, as the group joins. Observing an error says nothing
//! about the handle, which may stay usable, nor about the join, which every
//! child still owes.

use super::*;

impl MoveAnalyzer<'_> {
    pub(super) fn task_group(&mut self, body: &Block, locals: &mut HashMap<String, Local>) {
        let enclosing = std::mem::take(&mut self.failing_task);
        let mut group_locals = locals.clone();
        let falls_through = self.block_statements(body, &mut group_locals);
        // Only this group's children: its own bindings, before they go away.
        let unobserved = group_locals
            .iter()
            .any(|(name, local)| local.error_pending && !locals.contains_key(name))
            || body
                .statements
                .iter()
                .any(|statement| self.fails_unnamed(statement));
        group_locals.retain(|name, _| locals.contains_key(name));
        let failing_task = std::mem::replace(&mut self.failing_task, enclosing);
        // Leaving the group early cancels its children and drops their errors.
        if falls_through
            && (failing_task || unobserved)
            && let Some(states) = self.error_states.last_mut()
        {
            states.push(group_locals.clone());
        }
        *locals = group_locals;
    }

    /// `async const _` has no handle to await, so only the join sees its error.
    fn fails_unnamed(&self, statement: &Statement) -> bool {
        matches!(statement, Statement::Binding(binding)
            if binding.async_span.is_some()
                && matches!(binding.pattern, BindingPattern::Discard { .. })
                && self.failing_children.contains(&binding.initializer.span))
    }
}
