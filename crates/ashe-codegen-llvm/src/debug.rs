use super::*;

const ASHE_DWARF_LANGUAGE_ID: u16 = 0x8000;

pub(super) struct DebugMetadata {
    pub(super) nodes: Vec<String>,
    pub(super) function_ids: HashMap<String, usize>,
    pub(super) function_locations: HashMap<String, usize>,
    pub(super) function_implicit_locations: HashMap<String, usize>,
    pub(super) statement_locations: HashMap<(String, Span), usize>,
}

impl DebugMetadata {
    pub(super) fn new(
        program: &Program,
        filename: &str,
        directory: &str,
        source: &str,
        optimized: bool,
    ) -> Self {
        let mut nodes = vec![
            format!(
                "distinct !DICompileUnit(language: {ASHE_DWARF_LANGUAGE_ID}, file: !3, producer: \"Ashe compiler\", isOptimized: {optimized}, runtimeVersion: 0, emissionKind: FullDebug)"
            ),
            "!{i32 7, !\"Dwarf Version\", i32 5}".to_owned(),
            "!{i32 2, !\"Debug Info Version\", i32 3}".to_owned(),
            format!(
                "!DIFile(filename: {}, directory: {})",
                llvm_metadata_string(filename),
                llvm_metadata_string(directory)
            ),
            "!DISubroutineType(types: !5)".to_owned(),
            "!{}".to_owned(),
        ];
        let mut function_ids = HashMap::new();
        let mut function_locations = HashMap::new();
        let mut function_implicit_locations = HashMap::new();
        let mut statement_locations = HashMap::new();
        let positions = source_positions(program, source);

        for function in &program.functions {
            let (line, column) = position_at(&positions, function.span.start);
            let function_id = nodes.len();
            function_ids.insert(function.name.clone(), function_id);
            nodes.push(format!(
                "distinct !DISubprogram(name: {}, linkageName: {}, scope: !3, file: !3, line: {line}, type: !4, scopeLine: {line}, spFlags: DISPFlagDefinition, unit: !0)",
                llvm_metadata_string(&function.name),
                llvm_metadata_string(&format!("ashe_{}", function.name))
            ));
            let function_location = nodes.len();
            function_locations.insert(function.name.clone(), function_location);
            nodes.push(location_node(line, column, function_id));
            let implicit_location = nodes.len();
            function_implicit_locations.insert(function.name.clone(), implicit_location);
            nodes.push(format!(
                "!DILocation(line: 0, column: 0, scope: !{function_id}, isImplicitCode: true)"
            ));
            for statement in &function.body {
                collect_statement_locations(
                    statement,
                    &function.name,
                    function_id,
                    &positions,
                    &mut nodes,
                    &mut statement_locations,
                );
            }
        }

        Self {
            nodes,
            function_ids,
            function_locations,
            function_implicit_locations,
            statement_locations,
        }
    }

    pub(super) fn llvm_metadata(&self) -> String {
        let mut output = String::from("\n!llvm.dbg.cu = !{!0}\n!llvm.module.flags = !{!1, !2}\n");
        for (id, node) in self.nodes.iter().enumerate() {
            let _ = writeln!(output, "!{id} = {node}");
        }
        output
    }
}

fn collect_statement_locations(
    statement: &Statement,
    function_name: &str,
    scope_id: usize,
    positions: &[(usize, (usize, usize))],
    nodes: &mut Vec<String>,
    locations: &mut HashMap<(String, Span), usize>,
) {
    let span = statement_span(statement);
    let id = nodes.len();
    let (line, column) = position_at(positions, span.start);
    nodes.push(location_node(line, column, scope_id));
    locations.insert((function_name.to_owned(), span), id);
    match statement {
        Statement::If {
            then_body,
            else_body,
            ..
        } => {
            collect_nested_locations(
                then_body,
                function_name,
                scope_id,
                positions,
                nodes,
                locations,
            );
            if let Some(body) = else_body {
                collect_nested_locations(
                    body,
                    function_name,
                    scope_id,
                    positions,
                    nodes,
                    locations,
                );
            }
        }
        Statement::IfLet {
            then_body,
            else_body,
            ..
        } => {
            collect_nested_locations(
                then_body,
                function_name,
                scope_id,
                positions,
                nodes,
                locations,
            );
            if let Some(body) = else_body {
                collect_nested_locations(
                    body,
                    function_name,
                    scope_id,
                    positions,
                    nodes,
                    locations,
                );
            }
        }
        Statement::While { body, .. }
        | Statement::DoWhile { body, .. }
        | Statement::ForInRange { body, .. }
        | Statement::ForInCollection { body, .. } => {
            collect_nested_locations(body, function_name, scope_id, positions, nodes, locations);
        }
        Statement::DoCatch {
            body, catch_body, ..
        } => {
            collect_nested_locations(body, function_name, scope_id, positions, nodes, locations);
            collect_nested_locations(
                catch_body,
                function_name,
                scope_id,
                positions,
                nodes,
                locations,
            );
        }
        Statement::TaskGroup { body, .. } => {
            collect_nested_locations(body, function_name, scope_id, positions, nodes, locations);
        }
        Statement::Switch { cases, .. } => {
            for case in cases {
                collect_nested_locations(
                    &case.body,
                    function_name,
                    scope_id,
                    positions,
                    nodes,
                    locations,
                );
            }
        }
        Statement::Binding { .. }
        | Statement::TupleBinding { .. }
        | Statement::Assignment { .. }
        | Statement::Return { .. }
        | Statement::Throw { .. }
        | Statement::Break { .. }
        | Statement::Continue { .. }
        | Statement::Drop { .. }
        | Statement::Expression(_) => {}
    }
}

fn collect_nested_locations(
    statements: &[Statement],
    function_name: &str,
    scope_id: usize,
    positions: &[(usize, (usize, usize))],
    nodes: &mut Vec<String>,
    locations: &mut HashMap<(String, Span), usize>,
) {
    for statement in statements {
        collect_statement_locations(
            statement,
            function_name,
            scope_id,
            positions,
            nodes,
            locations,
        );
    }
}

pub(super) fn statement_span(statement: &Statement) -> Span {
    match statement {
        Statement::Binding { span, .. }
        | Statement::TupleBinding { span, .. }
        | Statement::Assignment { span, .. }
        | Statement::Return { span, .. }
        | Statement::Throw { span, .. }
        | Statement::If { span, .. }
        | Statement::IfLet { span, .. }
        | Statement::While { span, .. }
        | Statement::DoWhile { span, .. }
        | Statement::ForInRange { span, .. }
        | Statement::ForInCollection { span, .. }
        | Statement::Break { span, .. }
        | Statement::Continue { span, .. }
        | Statement::Drop { span, .. }
        | Statement::DoCatch { span, .. }
        | Statement::TaskGroup { span, .. }
        | Statement::Switch { span, .. } => *span,
        Statement::Expression(expression) => expression.span,
    }
}

fn location_node(line: usize, column: usize, scope_id: usize) -> String {
    format!("!DILocation(line: {line}, column: {column}, scope: !{scope_id})")
}

fn source_positions(program: &Program, source: &str) -> Vec<(usize, (usize, usize))> {
    let mut offsets = Vec::new();
    for function in &program.functions {
        offsets.push(function.span.start);
        for statement in &function.body {
            collect_statement_offsets(statement, &mut offsets);
        }
    }
    for offset in &mut offsets {
        *offset = (*offset).min(source.len());
        while *offset > 0 && !source.is_char_boundary(*offset) {
            *offset -= 1;
        }
    }
    offsets.sort_unstable();
    offsets.dedup();

    let mut positions = Vec::with_capacity(offsets.len());
    let mut next_offset = 0;
    let mut line = 1;
    let mut column = 1;
    for (byte_offset, character) in source.char_indices() {
        while offsets.get(next_offset) == Some(&byte_offset) {
            positions.push((byte_offset, (line, column)));
            next_offset += 1;
        }
        if character == '\n' {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }
    while offsets.get(next_offset) == Some(&source.len()) {
        positions.push((source.len(), (line, column)));
        next_offset += 1;
    }
    positions
}

fn collect_statement_offsets(statement: &Statement, offsets: &mut Vec<usize>) {
    offsets.push(statement_span(statement).start);
    match statement {
        Statement::If {
            then_body,
            else_body,
            ..
        }
        | Statement::IfLet {
            then_body,
            else_body,
            ..
        } => {
            collect_nested_offsets(then_body, offsets);
            if let Some(body) = else_body {
                collect_nested_offsets(body, offsets);
            }
        }
        Statement::While { body, .. }
        | Statement::DoWhile { body, .. }
        | Statement::ForInRange { body, .. }
        | Statement::ForInCollection { body, .. } => collect_nested_offsets(body, offsets),
        Statement::DoCatch {
            body, catch_body, ..
        } => {
            collect_nested_offsets(body, offsets);
            collect_nested_offsets(catch_body, offsets);
        }
        Statement::TaskGroup { body, .. } => collect_nested_offsets(body, offsets),
        Statement::Switch { cases, .. } => {
            for case in cases {
                collect_nested_offsets(&case.body, offsets);
            }
        }
        Statement::Binding { .. }
        | Statement::TupleBinding { .. }
        | Statement::Assignment { .. }
        | Statement::Return { .. }
        | Statement::Throw { .. }
        | Statement::Break { .. }
        | Statement::Continue { .. }
        | Statement::Drop { .. }
        | Statement::Expression(_) => {}
    }
}

fn collect_nested_offsets(statements: &[Statement], offsets: &mut Vec<usize>) {
    for statement in statements {
        collect_statement_offsets(statement, offsets);
    }
}

fn position_at(positions: &[(usize, (usize, usize))], offset: usize) -> (usize, usize) {
    positions
        .binary_search_by_key(&offset, |(position, _)| *position)
        .ok()
        .map(|index| positions[index].1)
        .expect("debug source position is collected before metadata emission")
}

fn llvm_metadata_string(value: &str) -> String {
    let mut output = String::from("\"");
    for byte in value.bytes() {
        if (0x20..=0x7e).contains(&byte) && !matches!(byte, b'"' | b'\\') {
            output.push(char::from(byte));
        } else {
            let _ = write!(output, "\\{byte:02X}");
        }
    }
    output.push('"');
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_positions_track_lines_and_unicode_scalar_columns() {
        let source = "a\nér\n";
        let expression = |start| {
            Statement::Expression(Expression {
                kind: ExpressionKind::BooleanLiteral(true),
                type_: Type::Bool,
                ownership: ValueOwnership::Borrowed,
                span: Span {
                    start,
                    end: start + 1,
                },
            })
        };
        let program = Program {
            enums: Vec::new(),
            structs: Vec::new(),
            foreign_functions: Vec::new(),
            exported_functions: Vec::new(),
            library_mode: false,
            functions: vec![Function {
                name: "main".to_owned(),
                parameters: Vec::new(),
                return_type: Type::Unit,
                throws_type: None,
                body: vec![expression(2), expression(4), expression(6)],
                span: Span {
                    start: 0,
                    end: source.len(),
                },
            }],
        };
        let positions = source_positions(&program, source);

        assert_eq!(position_at(&positions, 0), (1, 1));
        assert_eq!(position_at(&positions, 2), (2, 1));
        assert_eq!(position_at(&positions, 4), (2, 2));
        assert_eq!(position_at(&positions, 6), (3, 1));
    }
}
