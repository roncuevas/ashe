use std::collections::{HashMap, HashSet};

use ashe_ast::{
    Assignment, BindingDecl, BindingPattern, Block, Expression, ExpressionKind, FunctionDecl,
    ParameterOwnership, Program, Span, Statement, StringPart,
};

use crate::{SemanticError, SemanticErrorKind};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Availability {
    Available,
    Moved,
    MaybeMoved,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Local {
    mutable: bool,
    can_move: bool,
    availability: Availability,
    /// Block depth of the taskgroup body whose child this handle owns.
    task_block: Option<usize>,
    /// Where a future handle was last moved from this binding.
    handle_moved_at: Option<Span>,
}

impl Local {
    fn new(mutable: bool, can_move: bool) -> Self {
        Self {
            mutable,
            can_move,
            availability: Availability::Available,
            task_block: None,
            handle_moved_at: None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ActiveBorrow {
    name: String,
    mutable: bool,
}

#[derive(Default)]
struct LoopFlow {
    breaks: Vec<HashMap<String, Local>>,
    continues: Vec<HashMap<String, Local>>,
}

struct MoveAnalyzer<'source> {
    source: &'source str,
    signatures: HashMap<String, Vec<ParameterOwnership>>,
    single_use_futures: HashSet<Span>,
    /// Expressions whose type holds a `Future`, so they cannot be copied.
    future_values: HashSet<Span>,
    block_depth: usize,
    task_captures: HashMap<Span, Vec<super::TaskCapture>>,
    ownership_transfers: HashSet<Span>,
    error_states: Vec<Vec<HashMap<String, Local>>>,
    loop_flows: Vec<LoopFlow>,
    active_borrows: Vec<ActiveBorrow>,
    errors: Vec<SemanticError>,
}

pub(super) fn analyze(
    source: &str,
    program: &Program,
    single_use_futures: HashSet<Span>,
    future_values: HashSet<Span>,
    task_captures: &HashMap<Span, Vec<super::TaskCapture>>,
) -> (HashSet<Span>, Vec<SemanticError>) {
    let mut analyzer = MoveAnalyzer {
        source,
        signatures: program
            .functions
            .iter()
            .map(|function| {
                (
                    function.name.clone(),
                    function
                        .parameters
                        .iter()
                        .map(|parameter| parameter.ownership)
                        .collect(),
                )
            })
            .collect(),
        single_use_futures,
        future_values,
        block_depth: 0,
        task_captures: task_captures.clone(),
        ownership_transfers: HashSet::new(),
        error_states: Vec::new(),
        loop_flows: Vec::new(),
        active_borrows: Vec::new(),
        errors: Vec::new(),
    };
    for function in &program.functions {
        analyzer.function(function);
    }
    (analyzer.ownership_transfers, analyzer.errors)
}

impl MoveAnalyzer<'_> {
    fn function(&mut self, function: &FunctionDecl) {
        let mut locals = HashMap::new();
        for parameter in &function.parameters {
            locals.insert(
                parameter.name.clone(),
                Local::new(
                    matches!(
                        parameter.ownership,
                        ParameterOwnership::BorrowMutable | ParameterOwnership::Copy
                    ),
                    matches!(
                        parameter.ownership,
                        ParameterOwnership::Own | ParameterOwnership::Copy
                    ),
                ),
            );
        }
        let _ = self.block(&function.body, &mut locals);
    }

    /// Returns true when execution can continue after this block.
    fn block(&mut self, block: &Block, locals: &mut HashMap<String, Local>) -> bool {
        let outer_names = locals.keys().cloned().collect::<HashSet<_>>();
        let mut falls_through = true;
        self.block_depth += 1;
        for statement in &block.statements {
            if !falls_through {
                break;
            }
            falls_through = self.statement(statement, locals);
        }
        self.block_depth -= 1;
        locals.retain(|name, _| outer_names.contains(name));
        falls_through
    }

    /// Returns true when execution reaches the next statement.
    fn statement(&mut self, statement: &Statement, locals: &mut HashMap<String, Local>) -> bool {
        match statement {
            Statement::Binding(binding) => self.binding(binding, locals),
            Statement::Assignment(assignment) => self.assignment(assignment, locals),
            Statement::Return { value, .. } => {
                if let Some(value) = value {
                    self.return_value(value, locals);
                }
                return false;
            }
            Statement::Throw { value, .. } => {
                self.expression(value, locals);
                if let Some(states) = self.error_states.last_mut() {
                    states.push(locals.clone());
                }
                return false;
            }
            Statement::Expression(value) => {
                self.expression(value, locals);
            }
            Statement::If {
                condition,
                then_block,
                else_block,
                ..
            } => {
                self.expression(condition, locals);
                let before = locals.clone();
                let mut then_locals = before.clone();
                let then_continues = self.block(then_block, &mut then_locals);
                let mut else_locals = before.clone();
                let else_continues = else_block
                    .as_ref()
                    .is_none_or(|block| self.block(block, &mut else_locals));
                let mut paths = Vec::new();
                if then_continues {
                    paths.push(then_locals);
                }
                if else_continues {
                    paths.push(else_locals);
                }
                if paths.is_empty() {
                    return false;
                }
                *locals = Self::join(&before, &paths);
            }
            Statement::IfLet {
                name,
                value,
                then_block,
                else_block,
                ..
            } => {
                self.expression(value, locals);
                let before = locals.clone();
                let mut then_locals = before.clone();
                then_locals.insert(name.clone(), Local::new(false, true));
                let then_continues = self
                    .without_shadowed_borrow(name, |this| this.block(then_block, &mut then_locals));
                then_locals.retain(|local, _| before.contains_key(local));
                let mut else_locals = before.clone();
                let else_continues = else_block
                    .as_ref()
                    .is_none_or(|block| self.block(block, &mut else_locals));
                let mut paths = Vec::new();
                if then_continues {
                    paths.push(then_locals);
                }
                if else_continues {
                    paths.push(else_locals);
                }
                if paths.is_empty() {
                    return false;
                }
                *locals = Self::join(&before, &paths);
            }
            Statement::While {
                condition, body, ..
            } => {
                let before = locals.clone();
                let mut header = before.clone();
                let mut exits = Vec::new();
                for _ in 0..=before.len() * 2 + 1 {
                    let mut condition_locals = header.clone();
                    self.expression(condition, &mut condition_locals);
                    exits.push(condition_locals.clone());
                    let mut body_locals = condition_locals;
                    let (body_continues, flow) = self.analyze_loop_body(body, &mut body_locals);
                    exits.extend(flow.breaks);
                    let mut back_edges = flow.continues;
                    if body_continues {
                        back_edges.push(body_locals);
                    }
                    let next_header = if back_edges.is_empty() {
                        header.clone()
                    } else {
                        Self::join(&before, &back_edges)
                    };
                    if next_header == header {
                        break;
                    }
                    header = next_header;
                }
                let paths = exits;
                if paths.is_empty() {
                    return false;
                }
                *locals = Self::join(&before, &paths);
            }
            Statement::DoWhile {
                body, condition, ..
            } => {
                let before = locals.clone();
                let mut header = before.clone();
                let mut paths = Vec::new();
                let mut has_body_path = false;
                for _ in 0..=before.len() * 2 + 1 {
                    let mut body_locals = header.clone();
                    let (body_continues, flow) = self.analyze_loop_body(body, &mut body_locals);
                    paths.extend(flow.breaks);
                    let mut back_edges = flow.continues;
                    if body_continues {
                        back_edges.push(body_locals);
                    }
                    if back_edges.is_empty() {
                        break;
                    }
                    has_body_path = true;
                    let mut condition_paths = Vec::new();
                    for mut state in back_edges {
                        self.expression(condition, &mut state);
                        paths.push(state.clone());
                        condition_paths.push(state);
                    }
                    let next_header = Self::join(&before, &condition_paths);
                    if next_header == header {
                        break;
                    }
                    header = next_header;
                }
                if !has_body_path && paths.is_empty() {
                    return false;
                }
                if paths.is_empty() {
                    return false;
                }
                *locals = Self::join(&before, &paths);
            }
            Statement::ForInRange {
                name,
                start,
                end,
                body,
                ..
            } => {
                self.expression(start, locals);
                self.expression(end, locals);
                let before = locals.clone();
                let mut loop_header = before.clone();
                loop_header.insert(name.clone(), Local::new(false, false));
                let mut exits = vec![before.clone()];
                let mut header = loop_header.clone();
                for _ in 0..=before.len() * 2 + 1 {
                    let mut iteration = header.clone();
                    let (body_continues, flow) = self.without_shadowed_borrow(name, |this| {
                        this.analyze_loop_body(body, &mut iteration)
                    });
                    let mut back_edges = flow.continues;
                    exits.extend(flow.breaks);
                    if body_continues {
                        back_edges.push(iteration.clone());
                    }
                    for state in &back_edges {
                        let mut exit = state.clone();
                        exit.retain(|local, _| before.contains_key(local));
                        exits.push(exit);
                    }
                    if back_edges.is_empty() {
                        break;
                    }
                    let next_header = Self::join(&loop_header, &back_edges);
                    if next_header == header {
                        break;
                    }
                    header = next_header;
                }
                for state in &mut exits {
                    state.retain(|local, _| before.contains_key(local));
                }
                *locals = Self::join(&before, &exits);
            }
            Statement::ForInCollection {
                name,
                collection,
                body,
                ..
            } => {
                // Iterating would copy each element out of the array.
                if self.future_values.contains(&collection.span) {
                    self.error(SemanticErrorKind::PartialMoveUnsupported, collection.span);
                }
                self.expression(collection, locals);
                let before = locals.clone();
                let mut loop_header = before.clone();
                loop_header.insert(name.clone(), Local::new(false, false));
                let mut exits = vec![before.clone()];
                let mut header = loop_header.clone();
                for _ in 0..=before.len() * 2 + 1 {
                    let mut iteration = header.clone();
                    let (body_continues, flow) = self.without_shadowed_borrow(name, |this| {
                        this.analyze_loop_body(body, &mut iteration)
                    });
                    let mut back_edges = flow.continues;
                    exits.extend(flow.breaks);
                    if body_continues {
                        back_edges.push(iteration.clone());
                    }
                    for state in &back_edges {
                        let mut exit = state.clone();
                        exit.retain(|local, _| before.contains_key(local));
                        exits.push(exit);
                    }
                    if back_edges.is_empty() {
                        break;
                    }
                    let next_header = Self::join(&loop_header, &back_edges);
                    if next_header == header {
                        break;
                    }
                    header = next_header;
                }
                for state in &mut exits {
                    state.retain(|local, _| before.contains_key(local));
                }
                *locals = Self::join(&before, &exits);
            }
            Statement::DoCatch {
                body,
                error_name,
                catch_body,
                ..
            } => {
                let before = locals.clone();
                let mut body_locals = before.clone();
                self.error_states.push(Vec::new());
                let body_continues = self.block(body, &mut body_locals);
                let error_states = self
                    .error_states
                    .pop()
                    .expect("do/catch error-state scope was pushed");
                if error_states.is_empty() {
                    *locals = body_locals;
                    if !body_continues {
                        return false;
                    }
                } else {
                    let mut catch_locals = Self::join(&before, &error_states);
                    catch_locals.insert(error_name.clone(), Local::new(false, true));
                    let catch_continues = self.without_shadowed_borrow(error_name, |this| {
                        this.block(catch_body, &mut catch_locals)
                    });
                    catch_locals.retain(|local, _| before.contains_key(local));
                    let mut paths = Vec::new();
                    if body_continues {
                        paths.push(body_locals);
                    }
                    if catch_continues {
                        paths.push(catch_locals);
                    }
                    if paths.is_empty() {
                        return false;
                    }
                    *locals = Self::join(&before, &paths);
                }
            }
            Statement::Switch { value, cases, .. } => {
                self.expression(value, locals);
                let before = locals.clone();
                let mut paths = Vec::new();
                for case in cases {
                    let mut case_locals = before.clone();
                    for binding in &case.payload_bindings {
                        self.bind_pattern(binding, false, false, &mut case_locals);
                    }
                    let continues = self.block(&case.body, &mut case_locals);
                    case_locals.retain(|local, _| before.contains_key(local));
                    if continues {
                        paths.push(case_locals);
                    }
                }
                if paths.is_empty() {
                    return false;
                }
                *locals = Self::join(&before, &paths);
            }
            Statement::Break { .. } => {
                if let Some(flow) = self.loop_flows.last_mut() {
                    flow.breaks.push(locals.clone());
                }
                return false;
            }
            Statement::TaskGroup { body, .. } => {
                let mut child_locals = locals.clone();
                self.block(body, &mut child_locals);
                *locals = child_locals;
            }
            Statement::Task { body, span } => {
                let captures = self.task_captures.get(span).cloned().unwrap_or_default();
                for capture in &captures {
                    if capture.copyable {
                        self.read(&capture.name, capture.span, locals);
                    } else {
                        self.transfer(
                            &Expression {
                                kind: ExpressionKind::Identifier(capture.name.clone()),
                                span: capture.span,
                            },
                            "capture it in a `task` block",
                            locals,
                        );
                    }
                }
                let mut task_locals = captures
                    .iter()
                    .map(|capture| (capture.name.clone(), Local::new(false, true)))
                    .collect();
                let enclosing_borrows = std::mem::take(&mut self.active_borrows);
                self.block(body, &mut task_locals);
                self.active_borrows = enclosing_borrows;
            }
            Statement::Continue { .. } => {
                if let Some(flow) = self.loop_flows.last_mut() {
                    flow.continues.push(locals.clone());
                }
                return false;
            }
        }
        true
    }

    fn analyze_loop_body(
        &mut self,
        body: &Block,
        locals: &mut HashMap<String, Local>,
    ) -> (bool, LoopFlow) {
        self.loop_flows.push(LoopFlow::default());
        let falls_through = self.block(body, locals);
        (falls_through, self.take_loop_flow())
    }

    fn without_shadowed_borrow<R>(
        &mut self,
        name: &str,
        analyze: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let enclosing_borrows = std::mem::take(&mut self.active_borrows);
        self.active_borrows = enclosing_borrows
            .iter()
            .filter(|borrow| borrow.name != name)
            .cloned()
            .collect();
        let result = analyze(self);
        self.active_borrows = enclosing_borrows;
        result
    }

    fn take_loop_flow(&mut self) -> LoopFlow {
        self.loop_flows.pop().unwrap_or_default()
    }

    fn assignment(&mut self, assignment: &Assignment, locals: &mut HashMap<String, Local>) {
        self.check_mutation(&assignment.target);
        if self.future_values.contains(&assignment.value.span) {
            self.transfer(
                &assignment.value,
                "assign it to an existing binding",
                locals,
            );
        } else {
            self.expression(&assignment.value, locals);
        }
        if let ExpressionKind::Identifier(name) = &assignment.target.kind {
            // Overwriting a child's handle would free the frame its group joins.
            // A moved owner stays rejected too: the backend still treats it as one.
            if locals
                .get(name)
                .is_some_and(|local| local.task_block.is_some())
            {
                self.error(
                    SemanticErrorKind::TaskHandleEscape {
                        name: name.clone(),
                        operation: "overwrite it",
                    },
                    assignment.target.span,
                );
            }
            if let Some(local) = locals.get_mut(name)
                && local.mutable
            {
                local.availability = Availability::Available;
            }
        } else {
            self.expression(&assignment.target, locals);
        }
    }

    fn binding(&mut self, binding: &BindingDecl, locals: &mut HashMap<String, Local>) {
        let initializer = &binding.initializer;
        if !self.future_values.contains(&initializer.span) || binding.async_span.is_some() {
            self.expression(initializer, locals);
            self.bind_pattern(&binding.pattern, binding.mutable, true, locals);
            if binding.async_span.is_some()
                && let BindingPattern::Name { name, .. } = &binding.pattern
                && let Some(local) = locals.get_mut(name)
            {
                local.task_block = Some(self.block_depth);
            }
            return;
        }
        // A future has one owner, so initializing from a binding moves it.
        let task_block = match &initializer.kind {
            ExpressionKind::Identifier(name) => locals.get(name).and_then(|local| local.task_block),
            _ => None,
        };
        let stays_in_group = task_block == Some(self.block_depth)
            && matches!(binding.pattern, BindingPattern::Name { .. });
        if task_block.is_some() && !stays_in_group {
            let operation = if task_block == Some(self.block_depth) {
                "destructure or discard it"
            } else {
                "move it out of its block"
            };
            self.transfer(initializer, operation, locals);
        } else {
            self.move_argument(initializer, locals);
        }
        self.bind_pattern(&binding.pattern, binding.mutable, true, locals);
        if stays_in_group
            && let BindingPattern::Name { name, .. } = &binding.pattern
            && let Some(local) = locals.get_mut(name)
        {
            local.task_block = task_block;
        }
    }

    /// Moves a value somewhere a child's handle may not go yet.
    fn transfer(
        &mut self,
        value: &Expression,
        operation: &'static str,
        locals: &mut HashMap<String, Local>,
    ) {
        if let ExpressionKind::Identifier(name) = &value.kind
            && locals.get(name).is_some_and(|local| {
                local.task_block.is_some() && local.availability == Availability::Available
            })
        {
            self.error(
                SemanticErrorKind::TaskHandleEscape {
                    name: name.clone(),
                    operation,
                },
                value.span,
            );
            return;
        }
        self.move_argument(value, locals);
    }

    fn bind_pattern(
        &mut self,
        pattern: &BindingPattern,
        mutable: bool,
        can_move: bool,
        locals: &mut HashMap<String, Local>,
    ) {
        match pattern {
            BindingPattern::Name { name, .. } => {
                locals.insert(name.clone(), Local::new(mutable, can_move));
            }
            BindingPattern::Tuple { elements, .. } => {
                for element in elements {
                    self.bind_pattern(element, mutable, can_move, locals);
                }
            }
            BindingPattern::Discard { .. } => {}
        }
    }

    fn expression(&mut self, expression: &Expression, locals: &mut HashMap<String, Local>) {
        match &expression.kind {
            ExpressionKind::Identifier(name) => self.read(name, expression.span, locals),
            ExpressionKind::Call { callee, arguments } => {
                self.call(callee, arguments.iter(), locals);
            }
            ExpressionKind::LabeledCall { callee, arguments } => {
                self.call(
                    callee,
                    arguments.iter().map(|argument| &argument.value),
                    locals,
                );
            }
            ExpressionKind::NilCoalescing { optional, fallback } => {
                self.expression(optional, locals);
                let before = locals.clone();
                let mut fallback_locals = before.clone();
                self.expression(fallback, &mut fallback_locals);
                *locals = Self::join(&before, &[before.clone(), fallback_locals]);
            }
            ExpressionKind::Binary {
                left,
                operator: ashe_ast::BinaryOperator::LogicalAnd | ashe_ast::BinaryOperator::LogicalOr,
                right,
            } => {
                self.expression(left, locals);
                let before = locals.clone();
                let mut right_locals = before.clone();
                self.expression(right, &mut right_locals);
                *locals = Self::join(&before, &[before.clone(), right_locals]);
            }
            ExpressionKind::Binary { left, right, .. } => {
                self.expression(left, locals);
                self.expression(right, locals);
            }
            ExpressionKind::StringInterpolation(parts) => {
                for part in parts {
                    if let StringPart::Interpolation(value) = part {
                        self.expression(value, locals);
                    }
                }
            }
            ExpressionKind::StructLiteral { fields, .. } => {
                for field in fields {
                    self.expression(&field.value, locals);
                }
            }
            ExpressionKind::Try(value) => {
                self.expression(value, locals);
                if let Some(states) = self.error_states.last_mut() {
                    states.push(locals.clone());
                }
            }
            ExpressionKind::Await(value) => {
                if self.single_use_futures.contains(&value.span) {
                    self.move_argument(value, locals);
                    // `await` consumes the result; the handle was not moved.
                    if let ExpressionKind::Identifier(name) = &value.kind
                        && let Some(local) = locals.get_mut(name)
                    {
                        local.handle_moved_at = None;
                    }
                } else {
                    self.expression(value, locals);
                }
                if let Some(states) = self.error_states.last_mut() {
                    states.push(locals.clone());
                }
            }
            ExpressionKind::Unary { operand: value, .. } => {
                self.expression(value, locals);
            }
            ExpressionKind::ArrayLiteral(values) | ExpressionKind::TupleLiteral(values) => {
                for value in values {
                    if self.future_values.contains(&value.span) {
                        self.transfer(value, "store it in a tuple or array", locals);
                    } else {
                        self.expression(value, locals);
                    }
                }
            }
            ExpressionKind::Subscript { target, index } => {
                self.expression(target, locals);
                self.expression(index, locals);
            }
            ExpressionKind::MemberAccess { target, .. } => self.expression(target, locals),
            ExpressionKind::UnsafeBlock(block) => {
                let mut scoped = locals.clone();
                // A nested block for child handles too: its bindings die with it.
                self.block_depth += 1;
                for statement in &block.statements {
                    self.statement(statement, &mut scoped);
                }
                self.block_depth -= 1;
                for (name, local) in locals.iter_mut() {
                    if let Some(scoped_local) = scoped.get(name) {
                        local.availability = scoped_local.availability;
                        local.handle_moved_at = scoped_local.handle_moved_at;
                    }
                }
            }
            ExpressionKind::IntegerLiteral(_)
            | ExpressionKind::FloatLiteral(_)
            | ExpressionKind::CharacterLiteral(_)
            | ExpressionKind::StringLiteral(_)
            | ExpressionKind::BooleanLiteral(_)
            | ExpressionKind::NilLiteral => {}
        }
    }

    fn call<'expression>(
        &mut self,
        callee: &Expression,
        arguments: impl Iterator<Item = &'expression Expression>,
        locals: &mut HashMap<String, Local>,
    ) {
        let mut appends = false;
        if let ExpressionKind::MemberAccess { target, member } = &callee.kind
            && member == "append"
        {
            self.check_mutation(target);
            appends = true;
        }
        self.call_receiver(callee, locals);
        let modes = self.call_modes(callee);
        let inherited_borrows = self.active_borrows.len();
        for (index, argument) in arguments.enumerate() {
            match modes.get(index) {
                Some(ParameterOwnership::Own) => {
                    self.transfer(argument, "pass it to an `own` parameter", locals)
                }
                Some(ParameterOwnership::Borrow | ParameterOwnership::BorrowMutable) => {
                    let mutable = modes.get(index) == Some(&ParameterOwnership::BorrowMutable);
                    self.expression(argument, locals);
                    if let Some(name) = root_local_name(argument)
                        && locals.contains_key(name)
                    {
                        self.check_borrow_conflict(name, mutable, argument.span, inherited_borrows);
                        self.active_borrows.push(ActiveBorrow {
                            name: name.to_owned(),
                            mutable,
                        });
                    }
                }
                // `append` stores its argument, so a handle moves into the array.
                _ if appends && self.future_values.contains(&argument.span) => {
                    self.transfer(argument, "append it to an array", locals)
                }
                _ => self.expression(argument, locals),
            }
        }
        self.active_borrows.truncate(inherited_borrows);
    }

    fn check_borrow_conflict(&mut self, name: &str, mutable: bool, span: Span, before: usize) {
        if self.active_borrows[..before]
            .iter()
            .any(|active| active.name == name && (active.mutable || mutable))
        {
            self.error(
                SemanticErrorKind::OverlappingMutableBorrow(name.to_owned()),
                span,
            );
        }
    }

    fn check_mutation(&mut self, target: &Expression) {
        let Some(name) = root_local_name(target) else {
            return;
        };
        if self.active_borrows.iter().any(|active| active.name == name) {
            self.error(
                SemanticErrorKind::MutationWhileBorrowed(name.to_owned()),
                target.span,
            );
        }
    }

    fn call_modes(&self, callee: &Expression) -> Vec<ParameterOwnership> {
        let name = match &callee.kind {
            ExpressionKind::Identifier(name) => name,
            _ => return Vec::new(),
        };
        self.signatures.get(name).cloned().unwrap_or_default()
    }

    fn call_receiver(&mut self, callee: &Expression, locals: &mut HashMap<String, Local>) {
        if let ExpressionKind::MemberAccess { target, .. } = &callee.kind {
            self.expression(target, locals);
        }
    }

    fn return_value(&mut self, value: &Expression, locals: &mut HashMap<String, Local>) {
        let ExpressionKind::Identifier(name) = &value.kind else {
            self.expression(value, locals);
            return;
        };
        let Some(local) = locals.get(name) else {
            return;
        };
        if local.task_block.is_some() {
            self.transfer(value, "return it", locals);
            return;
        }
        if !local.can_move {
            self.read(name, value.span, locals);
            return;
        }
        if self
            .active_borrows
            .iter()
            .any(|active| active.name == *name)
        {
            self.error(
                SemanticErrorKind::MoveWhileBorrowed(name.clone()),
                value.span,
            );
            return;
        }
        self.read_available_for_move(name, value.span, locals);
        if let Some(local) = locals.get_mut(name)
            && local.availability == Availability::Available
        {
            local.availability = Availability::Moved;
            if self.future_values.contains(&value.span) {
                local.handle_moved_at = Some(value.span);
            }
            self.ownership_transfers.insert(value.span);
        }
    }

    fn move_argument(&mut self, argument: &Expression, locals: &mut HashMap<String, Local>) {
        match &argument.kind {
            ExpressionKind::Identifier(name) => {
                if self
                    .active_borrows
                    .iter()
                    .any(|active| active.name == *name)
                {
                    self.error(
                        SemanticErrorKind::MoveWhileBorrowed(name.clone()),
                        argument.span,
                    );
                    return;
                }
                self.read_available_for_move(name, argument.span, locals);
                if locals.get(name).is_some_and(|local| !local.can_move) {
                    self.error(
                        SemanticErrorKind::CannotMoveBorrowed(name.clone()),
                        argument.span,
                    );
                    return;
                }
                if let Some(local) = locals.get_mut(name)
                    && matches!(local.availability, Availability::Available)
                {
                    local.availability = Availability::Moved;
                    if self.future_values.contains(&argument.span) {
                        local.handle_moved_at = Some(argument.span);
                    }
                    self.ownership_transfers.insert(argument.span);
                }
            }
            ExpressionKind::MemberAccess { .. } | ExpressionKind::Subscript { .. } => {
                if root_local_name(argument).is_some_and(|name| locals.contains_key(name)) {
                    self.error(SemanticErrorKind::PartialMoveUnsupported, argument.span);
                } else {
                    self.expression(argument, locals);
                }
            }
            _ => self.expression(argument, locals),
        }
    }

    fn read_available_for_move(&mut self, name: &str, span: Span, locals: &HashMap<String, Local>) {
        match locals.get(name).map(|local| local.availability) {
            Some(Availability::Moved) => {
                let kind = match locals.get(name).and_then(|local| local.handle_moved_at) {
                    Some(moved_at) => SemanticErrorKind::FutureHandleMoved {
                        name: name.to_owned(),
                        line: self.source[..moved_at.start].matches('\n').count() + 1,
                    },
                    None => SemanticErrorKind::UseAfterMove(name.to_owned()),
                };
                self.error(kind, span)
            }
            Some(Availability::MaybeMoved) => {
                self.error(SemanticErrorKind::MaybeMoved(name.to_owned()), span)
            }
            _ => {}
        }
    }

    fn read(&mut self, name: &str, span: Span, locals: &HashMap<String, Local>) {
        self.read_available_for_move(name, span, locals);
    }

    fn join(
        base: &HashMap<String, Local>,
        paths: &[HashMap<String, Local>],
    ) -> HashMap<String, Local> {
        let mut joined = base.clone();
        for (name, local) in &mut joined {
            let mut saw_available = false;
            let mut saw_moved = false;
            for path in paths {
                match path.get(name).map(|local| local.availability) {
                    Some(Availability::Available) => saw_available = true,
                    Some(Availability::Moved | Availability::MaybeMoved) | None => {
                        saw_moved = true;
                    }
                }
            }
            local.availability = match (saw_available, saw_moved) {
                (true, false) => Availability::Available,
                (false, true) => Availability::Moved,
                (true, true) => Availability::MaybeMoved,
                (false, false) => Availability::Available,
            };
        }
        joined
    }

    fn error(&mut self, kind: SemanticErrorKind, span: Span) {
        if self
            .errors
            .iter()
            .any(|error| error.kind == kind && error.span == span)
        {
            return;
        }
        let prefix = &self.source[..span.start];
        let line = prefix.bytes().filter(|byte| *byte == b'\n').count() + 1;
        let column = prefix
            .rsplit('\n')
            .next()
            .map_or(1, |line| line.chars().count() + 1);
        self.errors.push(SemanticError {
            kind,
            span,
            line,
            column,
        });
    }
}

fn root_local_name(expression: &Expression) -> Option<&str> {
    match &expression.kind {
        ExpressionKind::Identifier(name) => Some(name),
        ExpressionKind::MemberAccess { target, .. } | ExpressionKind::Subscript { target, .. } => {
            root_local_name(target)
        }
        _ => None,
    }
}
