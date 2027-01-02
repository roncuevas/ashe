use ashe_lexer::PieceKind;
use ashe_parser::NodeIndex;

fn main() {
    for path in std::env::args().skip(1) {
        let source = std::fs::read_to_string(&path).unwrap_or_default();
        let Ok((_, index)) = NodeIndex::parse(&source) else {
            println!("S\t{path}");
            continue;
        };
        println!("F\t{path}");
        for piece in index.view().pieces() {
            let (a, b) = (piece.span.start, piece.span.end);
            match piece.kind {
                PieceKind::Token(kind) => println!("T\t{a}\t{b}\t{kind:?}"),
                PieceKind::Comment => println!("C\t{a}\t{b}"),
                _ => {}
            }
        }
        for node in index.nodes() {
            println!("N\t{}\t{}\t{:?}", node.range.start, node.range.end, node.kind);
        }
        for name in index.names() {
            println!("I\t{}\t{}\t{:?}", name.span.start, name.span.end, name.role);
        }
    }
}
