use super::*;

const ASHE_DWARF_LANGUAGE_ID: u16 = 0x8000;

pub(super) struct DebugMetadata {
    pub(super) nodes: Vec<String>,
    pub(super) function_ids: HashMap<String, usize>,
    pub(super) function_locations: HashMap<String, usize>,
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
        let mut statement_locations = HashMap::new();

        for function in &program.functions {
            let (line, _) = source_location(source, function.span.start);
            let function_id = nodes.len();
            function_ids.insert(function.name.clone(), function_id);
            nodes.push(format!(
                "distinct !DISubprogram(name: {}, linkageName: {}, scope: !3, file: !3, line: {line}, type: !4, scopeLine: {line}, spFlags: DISPFlagDefinition, unit: !0)",
                llvm_metadata_string(&function.name),
                llvm_metadata_string(&format!("ashe_{}", function.name))
            ));
            let function_location = nodes.len();
            function_locations.insert(function.name.clone(), function_location);
            nodes.push(location_node(source, function.span.start, function_id));
            for statement in &function.body {
                collect_statement_locations(
                    statement,
                    &function.name,
                    function_id,
                    source,
                    &mut nodes,
                    &mut statement_locations,
                );
            }
        }

        Self {
            nodes,
            function_ids,
            function_locations,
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
    source: &str,
    nodes: &mut Vec<String>,
    locations: &mut HashMap<(String, Span), usize>,
) {
    let span = statement_span(statement);
    let id = nodes.len();
    nodes.push(location_node(source, span.start, scope_id));
    locations.insert((function_name.to_owned(), span), id);
    match statement {
        Statement::If {
            then_body,
            else_body,
            ..
        } => {
            collect_nested_locations(then_body, function_name, scope_id, source, nodes, locations);
            if let Some(body) = else_body {
                collect_nested_locations(body, function_name, scope_id, source, nodes, locations);
            }
        }
        Statement::IfLet {
            then_body,
            else_body,
            ..
        } => {
            collect_nested_locations(then_body, function_name, scope_id, source, nodes, locations);
            if let Some(body) = else_body {
                collect_nested_locations(body, function_name, scope_id, source, nodes, locations);
            }
        }
        Statement::While { body, .. }
        | Statement::DoWhile { body, .. }
        | Statement::ForInRange { body, .. }
        | Statement::ForInCollection { body, .. } => {
            collect_nested_locations(body, function_name, scope_id, source, nodes, locations);
        }
        Statement::DoCatch {
            body, catch_body, ..
        } => {
            collect_nested_locations(body, function_name, scope_id, source, nodes, locations);
            collect_nested_locations(
                catch_body,
                function_name,
                scope_id,
                source,
                nodes,
                locations,
            );
        }
        Statement::Switch { cases, .. } => {
            for case in cases {
                collect_nested_locations(
                    &case.body,
                    function_name,
                    scope_id,
                    source,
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
    source: &str,
    nodes: &mut Vec<String>,
    locations: &mut HashMap<(String, Span), usize>,
) {
    for statement in statements {
        collect_statement_locations(statement, function_name, scope_id, source, nodes, locations);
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
        | Statement::Break { span }
        | Statement::Continue { span }
        | Statement::Drop { span, .. }
        | Statement::DoCatch { span, .. }
        | Statement::Switch { span, .. } => *span,
        Statement::Expression(expression) => expression.span,
    }
}

fn location_node(source: &str, offset: usize, scope_id: usize) -> String {
    let (line, column) = source_location(source, offset);
    format!("!DILocation(line: {line}, column: {column}, scope: !{scope_id})")
}

fn source_location(source: &str, offset: usize) -> (usize, usize) {
    let offset = offset.min(source.len());
    let offset = (0..=offset)
        .rev()
        .find(|candidate| source.is_char_boundary(*candidate))
        .unwrap_or(0);
    let prefix = &source[..offset];
    let line = prefix.bytes().filter(|byte| *byte == b'\n').count() + 1;
    let column = prefix
        .rsplit_once('\n')
        .map_or(prefix, |(_, trailing)| trailing)
        .chars()
        .count()
        + 1;
    (line, column)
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
