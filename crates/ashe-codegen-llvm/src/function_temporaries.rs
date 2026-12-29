use super::*;

#[derive(Clone, Copy)]
pub(super) struct TemporaryId {
    pub(super) scope: usize,
    pub(super) entry: usize,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum TemporaryDisposition {
    Pending,
    Dropped,
    Transferred,
}

pub(super) struct TrackedTemporary {
    pub(super) value: Value,
    pub(super) span: Span,
    pub(super) disposition: TemporaryDisposition,
    /// The frame owner that stands for this value while the coroutine can suspend.
    suspension_owner: Option<(String, Span)>,
}

/// Which temporaries exist at a point of the emission. Entries are only added
/// to the innermost scope, so the later ones are those in deeper scopes and
/// those appended to what was innermost. The default marks nothing as existing.
#[derive(Clone, Copy, Default)]
pub(super) struct TemporaryMark {
    scopes: usize,
    innermost_entries: usize,
}

#[derive(Default)]
pub(super) struct TemporaryCleanupScope {
    pub(super) entries: Vec<TrackedTemporary>,
}

impl<'function, 'module, 'debug> FunctionEmitter<'function, 'module, 'debug> {
    pub(super) fn track_owned_temporary(
        &mut self,
        expression: &Expression,
        value: &Value,
    ) -> Option<TemporaryId> {
        if expression.ownership == ValueOwnership::Owned
            && self.module.contains_owned_storage(&value.type_)
            && let Some((scope_index, scope)) = self
                .temporary_cleanup_scopes
                .len()
                .checked_sub(1)
                .and_then(|scope_index| {
                    self.temporary_cleanup_scopes
                        .get_mut(scope_index)
                        .map(|scope| (scope_index, scope))
                })
        {
            let entry = scope.entries.len();
            scope.entries.push(TrackedTemporary {
                value: value.clone(),
                span: expression.span,
                disposition: TemporaryDisposition::Pending,
                suspension_owner: None,
            });
            return Some(TemporaryId {
                scope: scope_index,
                entry,
            });
        }
        None
    }

    pub(super) fn track_retained_temporary(
        &mut self,
        expression: &Expression,
        value: &Value,
    ) -> Option<TemporaryId> {
        if !self.module.contains_owned_storage(&value.type_) {
            return None;
        }
        let (scope_index, scope) = self
            .temporary_cleanup_scopes
            .len()
            .checked_sub(1)
            .and_then(|scope_index| {
                self.temporary_cleanup_scopes
                    .get_mut(scope_index)
                    .map(|scope| (scope_index, scope))
            })?;
        let entry = scope.entries.len();
        scope.entries.push(TrackedTemporary {
            value: value.clone(),
            span: expression.span,
            disposition: TemporaryDisposition::Pending,
            suspension_owner: None,
        });
        Some(TemporaryId {
            scope: scope_index,
            entry,
        })
    }

    /// Makes each pending temporary an owner of the frame across a suspension, so
    /// that cancellation and frame destruction release it like any binding,
    /// newest first. Returns the drop flags to pass to
    /// [`Self::release_held_temporaries`] once execution continues.
    pub(super) fn hold_temporaries_across_suspension(&mut self) -> Vec<String> {
        let pending = self
            .temporary_cleanup_scopes
            .iter()
            .enumerate()
            .flat_map(|(scope, temporaries)| {
                temporaries
                    .entries
                    .iter()
                    .enumerate()
                    .filter(|(_, entry)| entry.disposition == TemporaryDisposition::Pending)
                    .map(move |(entry, _)| TemporaryId { scope, entry })
            })
            .collect::<Vec<_>>();
        let mut flags = Vec::with_capacity(pending.len());
        for id in pending {
            match self.hold_temporary(id) {
                Some(flag) => flags.push(flag),
                None => {
                    let span = self.temporary_cleanup_scopes[id.scope].entries[id.entry].span;
                    self.report(
                        CodegenErrorKind::OwnershipInvariant(
                            "pending temporary has no frame owner across a suspension",
                        ),
                        span,
                    );
                }
            }
        }
        flags
    }

    fn hold_temporary(&mut self, id: TemporaryId) -> Option<String> {
        let entry = &self.temporary_cleanup_scopes[id.scope].entries[id.entry];
        let (value, span) = (entry.value.clone(), entry.span);
        // Leaving an `unsafe` block forgets the owners registered inside it.
        let owner = entry
            .suspension_owner
            .clone()
            .filter(|owner| self.owned_flags.contains_key(owner));
        let llvm_type = llvm_type(&value.type_)?;
        let pointer = match &owner {
            Some(owner) => self.binding_locals.get(owner)?.pointer.clone(),
            None => self.stack_slot(&llvm_type),
        };
        let _ = writeln!(
            self.output,
            "  store {llvm_type} {}, ptr {pointer}",
            value.operand
        );
        if let Some(owner) = owner {
            let flag = self.owned_flags.get(&owner)?.clone();
            let _ = writeln!(self.output, "  store i1 true, ptr {flag}");
            return Some(flag);
        }
        let name = format!("__ashe_suspended_temporary_{}", self.next_value);
        let local = Local {
            type_: value.type_.clone(),
            pointer,
        };
        self.binding_locals.insert((name.clone(), span), local);
        self.register_owned_binding(&name, span, &value.type_);
        let flag = self.owned_flags.get(&(name.clone(), span))?.clone();
        self.temporary_cleanup_scopes[id.scope].entries[id.entry].suspension_owner =
            Some((name, span));
        Some(flag)
    }

    /// Returns ownership of held temporaries to their temporary scopes.
    pub(super) fn release_held_temporaries(&mut self, flags: &[String]) {
        for flag in flags {
            let _ = writeln!(self.output, "  store i1 false, ptr {flag}");
        }
    }

    pub(super) fn temporary_mark(&self) -> TemporaryMark {
        TemporaryMark {
            scopes: self.temporary_cleanup_scopes.len(),
            innermost_entries: self
                .temporary_cleanup_scopes
                .last()
                .map_or(0, |scope| scope.entries.len()),
        }
    }

    /// The values still pending that were created after `mark`, newest first.
    pub(super) fn pending_temporaries_since(&self, mark: TemporaryMark) -> Vec<Value> {
        let innermost_at_mark = mark.scopes.checked_sub(1);
        self.temporary_cleanup_scopes
            .iter()
            .enumerate()
            .rev()
            .flat_map(|(index, scope)| {
                let first = if index >= mark.scopes {
                    0
                } else if Some(index) == innermost_at_mark {
                    mark.innermost_entries
                } else {
                    scope.entries.len()
                };
                scope.entries.iter().skip(first).rev()
            })
            .filter(|temporary| temporary.disposition == TemporaryDisposition::Pending)
            .map(|temporary| temporary.value.clone())
            .collect()
    }

    pub(super) fn finish_temporary_cleanup_scope(&mut self) {
        let scope = self
            .temporary_cleanup_scopes
            .pop()
            .expect("temporary cleanup scope was pushed");
        for temporary in scope.entries {
            if temporary.disposition == TemporaryDisposition::Pending {
                self.report(
                    CodegenErrorKind::OwnershipInvariant(
                        "owned temporary was neither dropped nor transferred",
                    ),
                    temporary.span,
                );
            }
        }
    }

    pub(super) fn transfer_temporary(&mut self, temporary: Option<TemporaryId>) {
        self.set_temporary_disposition(temporary, TemporaryDisposition::Transferred);
    }

    pub(super) fn mark_temporary_dropped(&mut self, temporary: Option<TemporaryId>) {
        self.set_temporary_disposition(temporary, TemporaryDisposition::Dropped);
    }

    pub(super) fn drop_temporary(&mut self, temporary: Option<TemporaryId>) {
        let Some(temporary) = temporary else {
            return;
        };
        let Some(value) = self.temporary_value(temporary) else {
            return;
        };
        self.emit_drop_value(&value);
        self.set_temporary_disposition(Some(temporary), TemporaryDisposition::Dropped);
    }

    fn temporary_value(&self, temporary: TemporaryId) -> Option<Value> {
        let entry = self
            .temporary_cleanup_scopes
            .get(temporary.scope)?
            .entries
            .get(temporary.entry)?;
        (entry.disposition == TemporaryDisposition::Pending).then(|| entry.value.clone())
    }

    fn set_temporary_disposition(
        &mut self,
        temporary: Option<TemporaryId>,
        disposition: TemporaryDisposition,
    ) {
        let Some(temporary) = temporary else {
            return;
        };
        let already_consumed_span = {
            let Some(entry) = self
                .temporary_cleanup_scopes
                .get_mut(temporary.scope)
                .and_then(|scope| scope.entries.get_mut(temporary.entry))
            else {
                return;
            };
            if entry.disposition != TemporaryDisposition::Pending {
                Some(entry.span)
            } else {
                entry.disposition = disposition;
                None
            }
        };
        if let Some(span) = already_consumed_span {
            self.report(
                CodegenErrorKind::OwnershipInvariant("owned temporary was consumed more than once"),
                span,
            );
        }
    }

    pub(super) fn consume_tracked_value(&mut self, value: &Value) -> bool {
        let temporary = self
            .temporary_cleanup_scopes
            .iter()
            .enumerate()
            .rev()
            .find_map(|(scope_index, scope)| {
                scope
                    .entries
                    .iter()
                    .enumerate()
                    .rev()
                    .find(|(_, entry)| {
                        entry.disposition == TemporaryDisposition::Pending
                            && entry.value.type_ == value.type_
                            && entry.value.operand == value.operand
                    })
                    .map(|(entry_index, _)| TemporaryId {
                        scope: scope_index,
                        entry: entry_index,
                    })
            });
        if temporary.is_some() {
            self.drop_temporary(temporary);
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_owned_temporaries_without_a_drop_or_transfer() {
        let function = Function {
            name: "main".to_owned(),
            parameters: Vec::new(),
            return_type: Type::Unit,
            throws_type: None,
            body: Vec::new(),
            span: Span { start: 0, end: 0 },
        };
        let mut module = ModuleEmitter::default();
        let mut emitter = FunctionEmitter::new(&function, &mut module, None);
        emitter
            .temporary_cleanup_scopes
            .push(TemporaryCleanupScope::default());
        let expression = Expression {
            kind: ExpressionKind::ArrayLiteral(Vec::new()),
            type_: Type::Array(Box::new(Type::Integer(IntegerKind::INT))),
            ownership: ValueOwnership::Owned,
            span: Span { start: 4, end: 9 },
        };
        emitter.track_owned_temporary(
            &expression,
            &Value {
                type_: expression.type_.clone(),
                operand: "zeroinitializer".to_owned(),
            },
        );

        emitter.finish_temporary_cleanup_scope();
        drop(emitter);

        assert!(matches!(
            module.errors.as_slice(),
            [CodegenError {
                kind: CodegenErrorKind::OwnershipInvariant(
                    "owned temporary was neither dropped nor transferred"
                ),
                span: Span { start: 4, end: 9 },
            }]
        ));
    }

    #[test]
    fn reports_a_pending_temporary_that_cannot_be_held() {
        let function = Function {
            name: "main".to_owned(),
            parameters: Vec::new(),
            return_type: Type::Unit,
            throws_type: None,
            body: Vec::new(),
            span: Span { start: 0, end: 0 },
        };
        let mut module = ModuleEmitter::default();
        // A synchronous function registers no frame owner for the temporary.
        let mut emitter = FunctionEmitter::new(&function, &mut module, None);
        emitter
            .temporary_cleanup_scopes
            .push(TemporaryCleanupScope::default());
        let expression = Expression {
            kind: ExpressionKind::ArrayLiteral(Vec::new()),
            type_: Type::Array(Box::new(Type::Integer(IntegerKind::INT))),
            ownership: ValueOwnership::Owned,
            span: Span { start: 4, end: 9 },
        };
        let temporary = emitter.track_owned_temporary(
            &expression,
            &Value {
                type_: expression.type_.clone(),
                operand: "zeroinitializer".to_owned(),
            },
        );

        assert!(emitter.hold_temporaries_across_suspension().is_empty());
        emitter.mark_temporary_dropped(temporary);
        emitter.finish_temporary_cleanup_scope();
        drop(emitter);

        assert!(matches!(
            module.errors.as_slice(),
            [CodegenError {
                kind: CodegenErrorKind::OwnershipInvariant(
                    "pending temporary has no frame owner across a suspension"
                ),
                span: Span { start: 4, end: 9 },
            }]
        ));
    }
}
