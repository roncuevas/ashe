use std::collections::{HashMap, HashSet};

use ashe_ast::{
    Assignment, BindingPattern, Block, Expression, ExpressionKind, FunctionDecl,
    ParameterOwnership, Program, Span, Statement, StringPart,
};

use crate::{SemanticError, SemanticErrorKind};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Availability {
    Available,
    Moved,
    MaybeMoved,
}

#[derive(Clone)]
struct Local {
    mutable: bool,
    can_move: bool,
    availability: Availability,
}

struct MoveAnalyzer<'source> {
    source: &'source str,
    signatures: HashMap<String, Vec<ParameterOwnership>>,
    ownership_transfers: HashSet<Span>,
    error_states: Vec<Vec<HashMap<String, Local>>>,
    loop_break_states: Vec<Vec<HashMap<String, Local>>>,
    errors: Vec<SemanticError>,
}

pub(super) fn analyze(source: &str, program: &Program) -> (HashSet<Span>, Vec<SemanticError>) {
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
        ownership_transfers: HashSet::new(),
        error_states: Vec::new(),
        loop_break_states: Vec::new(),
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
                Local {
                    mutable: false,
                    can_move: parameter.ownership == ParameterOwnership::Own,
                    availability: Availability::Available,
                },
            );
        }
        let _ = self.block(&function.body, &mut locals);
    }

    /// Returns true when execution can continue after this block.
    fn block(&mut self, block: &Block, locals: &mut HashMap<String, Local>) -> bool {
        let outer_names = locals.keys().cloned().collect::<HashSet<_>>();
        let mut falls_through = true;
        for statement in &block.statements {
            if !falls_through {
                break;
            }
            falls_through = self.statement(statement, locals);
        }
        locals.retain(|name, _| outer_names.contains(name));
        falls_through
    }

    /// Returns true when execution reaches the next statement.
    fn statement(&mut self, statement: &Statement, locals: &mut HashMap<String, Local>) -> bool {
        match statement {
            Statement::Binding(binding) => {
                self.expression(&binding.initializer, locals);
                self.bind_pattern(&binding.pattern, binding.mutable, true, locals);
            }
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
                then_locals.insert(
                    name.clone(),
                    Local {
                        mutable: false,
                        can_move: true,
                        availability: Availability::Available,
                    },
                );
                let then_continues = self.block(then_block, &mut then_locals);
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
                self.expression(condition, locals);
                let before = locals.clone();
                let mut body_locals = before.clone();
                self.loop_break_states.push(Vec::new());
                let _ = self.block(body, &mut body_locals);
                let breaks = self.loop_break_states.pop().unwrap_or_default();
                let mut paths = vec![before.clone()];
                paths.extend(breaks);
                *locals = Self::join(&before, &paths);
            }
            Statement::DoWhile {
                body, condition, ..
            } => {
                let before = locals.clone();
                self.loop_break_states.push(Vec::new());
                let body_continues = self.block(body, locals);
                let breaks = self.loop_break_states.pop().unwrap_or_default();
                let mut paths = breaks;
                if body_continues {
                    self.expression(condition, locals);
                    paths.push(locals.clone());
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
                let mut loop_locals = before.clone();
                loop_locals.insert(
                    name.clone(),
                    Local {
                        mutable: false,
                        can_move: false,
                        availability: Availability::Available,
                    },
                );
                self.loop_break_states.push(Vec::new());
                let _ = self.block(body, &mut loop_locals);
                let breaks = self.loop_break_states.pop().unwrap_or_default();
                loop_locals.retain(|local, _| before.contains_key(local));
                let mut paths = vec![before.clone()];
                paths.extend(breaks);
                *locals = Self::join(&before, &paths);
            }
            Statement::ForInCollection {
                name,
                collection,
                body,
                ..
            } => {
                self.expression(collection, locals);
                let before = locals.clone();
                let mut loop_locals = before.clone();
                loop_locals.insert(
                    name.clone(),
                    Local {
                        mutable: false,
                        can_move: false,
                        availability: Availability::Available,
                    },
                );
                self.loop_break_states.push(Vec::new());
                let _ = self.block(body, &mut loop_locals);
                let breaks = self.loop_break_states.pop().unwrap_or_default();
                loop_locals.retain(|local, _| before.contains_key(local));
                let mut paths = vec![before.clone()];
                paths.extend(breaks);
                *locals = Self::join(&before, &paths);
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
                    catch_locals.insert(
                        error_name.clone(),
                        Local {
                            mutable: false,
                            can_move: true,
                            availability: Availability::Available,
                        },
                    );
                    let catch_continues = self.block(catch_body, &mut catch_locals);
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
                if let Some(states) = self.loop_break_states.last_mut() {
                    states.push(locals.clone());
                }
                return false;
            }
            Statement::Continue { .. } => return false,
        }
        true
    }

    fn assignment(&mut self, assignment: &Assignment, locals: &mut HashMap<String, Local>) {
        self.expression(&assignment.value, locals);
        if let ExpressionKind::Identifier(name) = &assignment.target.kind {
            if let Some(local) = locals.get_mut(name)
                && local.mutable
            {
                local.availability = Availability::Available;
            }
        } else {
            self.expression(&assignment.target, locals);
        }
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
                locals.insert(
                    name.clone(),
                    Local {
                        mutable,
                        can_move,
                        availability: Availability::Available,
                    },
                );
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
                self.call_receiver(callee, locals);
                let modes = self.call_modes(callee);
                for (index, argument) in arguments.iter().enumerate() {
                    if modes.get(index) == Some(&ParameterOwnership::Own) {
                        self.move_argument(argument, locals);
                    } else {
                        self.expression(argument, locals);
                    }
                }
            }
            ExpressionKind::LabeledCall { callee, arguments } => {
                self.call_receiver(callee, locals);
                let modes = self.call_modes(callee);
                for (index, argument) in arguments.iter().enumerate() {
                    if modes.get(index) == Some(&ParameterOwnership::Own) {
                        self.move_argument(&argument.value, locals);
                    } else {
                        self.expression(&argument.value, locals);
                    }
                }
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
            ExpressionKind::Unary { operand: value, .. } => {
                self.expression(value, locals);
            }
            ExpressionKind::ArrayLiteral(values) | ExpressionKind::TupleLiteral(values) => {
                for value in values {
                    self.expression(value, locals);
                }
            }
            ExpressionKind::Subscript { target, index } => {
                self.expression(target, locals);
                self.expression(index, locals);
            }
            ExpressionKind::MemberAccess { target, .. } => self.expression(target, locals),
            ExpressionKind::IntegerLiteral(_)
            | ExpressionKind::FloatLiteral(_)
            | ExpressionKind::CharacterLiteral(_)
            | ExpressionKind::StringLiteral(_)
            | ExpressionKind::BooleanLiteral(_)
            | ExpressionKind::NilLiteral => {}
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
        if !local.can_move {
            self.read(name, value.span, locals);
            return;
        }
        self.read_available_for_move(name, value.span, locals);
        if let Some(local) = locals.get_mut(name)
            && local.availability == Availability::Available
        {
            local.availability = Availability::Moved;
            self.ownership_transfers.insert(value.span);
        }
    }

    fn move_argument(&mut self, argument: &Expression, locals: &mut HashMap<String, Local>) {
        match &argument.kind {
            ExpressionKind::Identifier(name) => {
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
                self.error(SemanticErrorKind::UseAfterMove(name.to_owned()), span)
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
