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
        });
        Some(TemporaryId {
            scope: scope_index,
            entry,
        })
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
}
