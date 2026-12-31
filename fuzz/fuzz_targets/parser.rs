#![no_main]

use ashe_parser::{NodeIndex, NodeKind, parse, parse_with_names};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    let source = String::from_utf8_lossy(bytes);
    let parsed = parse(&source);
    let indexed = NodeIndex::parse(&source);
    // The index accepts what `parse` accepts, with the same program.
    let (program, index) = match (parsed, indexed) {
        (Ok(program), Ok((indexed, index))) => {
            assert_eq!(program, indexed);
            (program, index)
        }
        (Err(error), Err(other)) => return assert_eq!(error, other),
        _ => panic!("parse and the node index disagree"),
    };
    let (named, names) = parse_with_names(&source).expect("what parses, parses");
    assert_eq!(named, program);
    assert_eq!(names, index.names());

    // Nodes nest inside their parents, after their earlier siblings, on
    // character boundaries.
    let nodes = index.nodes();
    assert_eq!(nodes[0].kind, NodeKind::Program);
    let mut end_of_sibling = vec![0; nodes.len()];
    for (at, node) in nodes.iter().enumerate().skip(1) {
        let parent = node.parent.expect("only the root has no parent").index();
        let outer = nodes[parent].range;
        assert!(parent < at);
        assert!(outer.start <= node.range.start && node.range.end <= outer.end);
        assert!(end_of_sibling[parent] <= node.range.start);
        end_of_sibling[parent] = node.range.end;
        assert!(source.get(node.range.start..node.range.end).is_some());
    }
    let mut end = 0;
    for name in index.names() {
        assert!(end <= name.span.start && name.span.start < name.span.end);
        assert!(source.get(name.span.start..name.span.end).is_some());
        end = name.span.end;
    }
    for comment in index.comments() {
        assert!(index.text(comment.span).starts_with("//"));
    }
});
