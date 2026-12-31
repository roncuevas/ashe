//! Scopes whose bindings reuse names of the surrounding ones.
//!
//! State is stored by name, so a state that leaves such a scope must hold the
//! surrounding binding under that name again, not the inner one.

use super::*;

impl MoveAnalyzer<'_> {
    /// Analyzes a scope in which `name` is a new binding, possibly shadowing
    /// another one. Nothing in the scope can reach the shadowed binding, so it
    /// keeps its state on every way out: falling through, `break`, `continue`
    /// and errors.
    pub(super) fn with_binding<R>(
        &mut self,
        name: &str,
        binding: Local,
        locals: &mut HashMap<String, Local>,
        analyze: impl FnOnce(&mut Self, &mut HashMap<String, Local>) -> R,
    ) -> R {
        let shadowed = locals.insert(name.to_owned(), binding);
        let (breaks, continues) = self
            .loop_flows
            .last()
            .map_or((0, 0), |flow| (flow.breaks.len(), flow.continues.len()));
        let errors = self.error_states.last().map_or(0, Vec::len);

        let result = self.without_shadowed_borrow(name, |this| analyze(this, locals));

        let restore = |state: &mut HashMap<String, Local>| {
            match &shadowed {
                Some(local) => state.insert(name.to_owned(), local.clone()),
                None => state.remove(name),
            };
        };
        restore(locals);
        if let Some(flow) = self.loop_flows.last_mut() {
            flow.breaks[breaks..].iter_mut().for_each(restore);
            flow.continues[continues..].iter_mut().for_each(restore);
        }
        if let Some(states) = self.error_states.last_mut() {
            states[errors..].iter_mut().for_each(restore);
        }
        result
    }

    /// Analyzes a `task` body. It runs in its own frame with its own bindings,
    /// so none of its states describe the surrounding ones. Returns whether it
    /// recorded any, which a `try` or `await` does even when it cannot fail.
    pub(super) fn task_body(&mut self, body: &Block, locals: &mut HashMap<String, Local>) -> bool {
        let errors = std::mem::replace(&mut self.error_states, vec![Vec::new()]);
        let loops = std::mem::take(&mut self.loop_flows);
        let borrows = std::mem::take(&mut self.active_borrows);
        self.block(body, locals);
        let raised = std::mem::replace(&mut self.error_states, errors);
        self.loop_flows = loops;
        self.active_borrows = borrows;
        raised.iter().any(|states| !states.is_empty())
    }
}
