//! C8 of AI-5.2c: every single-token deletion, duplication and swap of
//! neighbours, over each form of each source that checks. No model is called:
//! the counts say how a grammar takes damage, not what an agent gets wrong.
//!
//! Every form is judged by the same compiler over the same sources. `shared` is
//! the deletions and duplications of the tokens all forms write, so its rows
//! have one population; `added` is the mutants of what only a form writes: `;`,
//! `` ` `` and closing names.
//!
//! `cargo run --release --example mutations` from the package directory.

#[path = "../tests/common/mod.rs"]
mod common;

use std::collections::HashSet;
use std::panic::{AssertUnwindSafe, catch_unwind};

use ashe_ast::{Program, Span};
use ashe_lexer::{PieceKind, TokenKind, lex, lex_lossless};
use ashe_parser::{NodeIndex, NodeKind};
use ashe_representations::{
    Form, Steps, check_agent, check_source, compact, decode, encode, print,
};

const FORMS: [(&str, Option<(bool, bool)>); 6] = [
    ("human", None),
    ("minimal", None),
    ("g1-complete", Some((false, false))),
    ("g1c+ends", Some((true, false))),
    ("g1c+closers", Some((false, true))),
    ("g1.1-e", Some((true, true))),
];
const SCOPES: [&str; 5] = [
    "every token",
    "substituted constructs",
    "shared tokens (delete and duplicate)",
    "added tokens",
    "braces",
];
const OUTCOMES: [&str; 7] = [
    "codec",
    "parser",
    "semantic",
    "other AST",
    "same AST",
    "panic",
    "in declaration",
];

/// What the form writes differently: the constructs compared side by side.
fn substituted(kind: TokenKind) -> bool {
    use TokenKind::*;
    matches!(
        kind,
        Fn | Enum | Throws | Arrow | If | Throw | Return | Do | Const | Try | Catch
    )
}

struct Written {
    text: String,
    form: Option<Form>,
    /// Byte ranges of the tokens.
    tokens: Vec<(usize, usize)>,
    /// Tokens of a substituted construct, or that only the form writes.
    targeted: HashSet<usize>,
    /// Tokens only this form writes.
    added: HashSet<usize>,
    /// The `case` of each enum, which the agent forms omit.
    cases: HashSet<usize>,
    /// Where each top-level declaration starts.
    declarations: Vec<usize>,
    program: Program,
}

fn cleared(source: &str) -> Option<Program> {
    let mut program = ashe_parser::parse(source).ok()?;
    program.for_each_span(&mut |span: &mut Span| *span = Span { start: 0, end: 0 });
    Some(program)
}

impl Written {
    fn new(text: String, form: Option<Form>) -> Self {
        let decoded = form.map(|form| decode(&text, form).expect("canonical text"));
        let source = decoded.as_ref().map_or(text.as_str(), |d| &d.source);
        let place = |at: usize| decoded.as_ref().map_or(at, |d| d.agent_offset(at));
        let tokens: Vec<(usize, usize)> = lex_lossless(&text)
            .pieces()
            .iter()
            .filter(|p| matches!(p.kind, PieceKind::Token(_) | PieceKind::Error))
            .map(|p| (p.span.start, p.span.end))
            .collect();
        let (_, index) = NodeIndex::parse(source).unwrap();
        // The `case` of an enum, which G1-complete omits: in agent text its
        // place is that of the name it is read before.
        let in_enum = |at: usize| {
            let mut enums = index.nodes().iter().filter(|n| n.kind == NodeKind::Enum);
            enums.any(|n| (n.range.start..n.range.end).contains(&at))
        };
        let lexed = lex(source).unwrap();
        let places = |keep: &dyn Fn(&ashe_lexer::Token) -> bool| -> HashSet<usize> {
            let found = lexed.iter().filter(|t| keep(t));
            found.map(|t| place(t.span.start)).collect()
        };
        let case = |t: &ashe_lexer::Token| t.kind == TokenKind::Case && in_enum(t.span.start);
        let mut at = places(&|t| substituted(t.kind) || case(t));
        let cases = if form.is_none() {
            places(&case)
        } else {
            HashSet::new()
        };
        let top: Vec<_> = index
            .nodes()
            .iter()
            .filter(|node| {
                let parent = node.parent.and_then(|id| index.node(id));
                parent.is_some_and(|parent| parent.kind == NodeKind::Program)
            })
            .collect();
        let mut own = HashSet::new();
        if let Some(form) = form {
            let word = |&(a, b): &(usize, usize)| &text[a..b];
            own.extend(
                tokens
                    .iter()
                    .filter(|token| matches!(word(token), ";" | "`"))
                    .map(|&(a, _)| a),
            );
            // The token after the `}` that ends a declaration with a name.
            let named = top.iter().filter(|node| {
                form.closers
                    && matches!(
                        node.kind,
                        NodeKind::Function | NodeKind::Enum | NodeKind::Struct | NodeKind::Protocol
                    )
                    && source[..node.range.end].ends_with('}')
            });
            for node in named {
                let brace = place(node.range.end - 1);
                let name = tokens.iter().find(|&&(a, _)| a > brace);
                own.insert(name.expect("a closing name").0);
            }
        }
        at.extend(&own);
        let indexes = |at: &HashSet<usize>| {
            (0..tokens.len())
                .filter(|&i| at.contains(&tokens[i].0))
                .collect()
        };
        let (targeted, added, cases) = (indexes(&at), indexes(&own), indexes(&cases));
        let declarations = top.iter().map(|node| place(node.range.start)).collect();
        let program = cleared(source).unwrap();
        Self {
            text,
            form,
            tokens,
            targeted,
            added,
            cases,
            declarations,
            program,
        }
    }

    fn declaration(&self, offset: usize) -> usize {
        self.declarations.partition_point(|&start| start <= offset)
    }

    /// The text with the tokens `first..=last` replaced by the tokens `with`,
    /// with a space only where two newly adjacent ones would read as one.
    fn replaced(&self, first: usize, last: usize, with: &[usize]) -> String {
        let word = |i: usize| &self.text[self.tokens[i].0..self.tokens[i].1];
        let mut out = self.text[..self.tokens[first].0].to_owned();
        // The token `out` ends with.
        let mut end = first.checked_sub(1);
        for (n, &i) in with.iter().enumerate() {
            if n > 0 && first != last {
                out.push_str(&self.text[self.tokens[first].1..self.tokens[last].0]);
            }
            let new = end.is_some_and(|end| end + 1 != i && fuses(word(end), word(i)));
            if new && !out.ends_with(char::is_whitespace) {
                out.push(' ');
            }
            out.push_str(word(i));
            end = Some(i);
        }
        let after = &self.text[self.tokens[last].1..];
        let joined = end.is_some_and(|end| {
            end != last && last + 1 < self.tokens.len() && fuses(word(end), word(last + 1))
        });
        if joined && !out.ends_with(char::is_whitespace) && !after.starts_with(char::is_whitespace)
        {
            out.push(' ');
        }
        out.push_str(after);
        out
    }

    /// The outcome of the damaged text, and whether a rejection points into
    /// the declaration damaged.
    fn judge(&self, mutant: &str, at: usize) -> (usize, bool) {
        let checked = catch_unwind(AssertUnwindSafe(|| match self.form {
            Some(form) => check_agent(mutant, form, Steps::All),
            None => check_source(mutant, Steps::All),
        }));
        let Ok(checked) = checked else {
            return (5, false);
        };
        match checked {
            Err(errors) => {
                let error = &errors[0];
                let stage = match error.stage {
                    "parse" => 1,
                    "lexical" if self.form.is_none() => 1,
                    "analyze" | "lower" | "emit" => 2,
                    _ => 0,
                };
                let line: usize = mutant
                    .split_inclusive('\n')
                    .take(error.line - 1)
                    .map(str::len)
                    .sum();
                let offset = line
                    + mutant[line..]
                        .chars()
                        .take(error.column - 1)
                        .map(char::len_utf8)
                        .sum::<usize>();
                // Back to the place in the undamaged text.
                let offset = if offset > at {
                    (offset + self.text.len())
                        .saturating_sub(mutant.len())
                        .max(at)
                } else {
                    offset
                };
                (stage, self.declaration(offset) == self.declaration(at))
            }
            Ok(()) => {
                let source = match self.form {
                    Some(form) => decode(mutant, form).expect("checked").source,
                    None => mutant.to_owned(),
                };
                let same = cleared(&source).is_some_and(|program| program == self.program);
                (if same { 4 } else { 3 }, false)
            }
        }
    }
}

fn fuses(left: &str, right: &str) -> bool {
    let together = [left, right].concat();
    let lossless = lex_lossless(&together);
    !matches!(lossless.pieces(), [first, _] if first.span.end == left.len())
}

#[derive(Clone, Copy, Default)]
struct Tally {
    mutants: usize,
    outcomes: [usize; 7],
}

fn main() {
    std::panic::set_hook(Box::new(|_| {}));
    let mut totals = [[[Tally::default(); 3]; 5]; 6];
    let mut files = 0;
    for (_, text) in common::corpus() {
        let Ok(human) = print(&text) else { continue };
        if check_source(&human, Steps::All).is_err() {
            continue;
        }
        files += 1;
        let forms = FORMS.map(|(name, form)| {
            let form = form.map(|(ends, closers)| Form { ends, closers });
            let written = match form {
                Some(form) => encode(&text, form).unwrap(),
                None if name == "human" => human.clone(),
                None => compact(&text).unwrap(),
            };
            Written::new(written, form)
        });
        for (form, totals) in forms.iter().zip(&mut totals) {
            let word = |i: usize| &form.text[form.tokens[i].0..form.tokens[i].1];
            for i in 0..form.tokens.len() {
                let mut mutants = vec![
                    (0, i, form.replaced(i, i, &[])),
                    (1, i, form.replaced(i, i, &[i, i])),
                ];
                if i + 1 < form.tokens.len() && word(i) != word(i + 1) {
                    mutants.push((2, i + 1, form.replaced(i, i + 1, &[i + 1, i])));
                }
                for (kind, other, mutant) in mutants {
                    let (outcome, local) = form.judge(&mutant, form.tokens[i].0);
                    let touches = |set: &HashSet<usize>| set.contains(&i) || set.contains(&other);
                    let scopes = [
                        true,
                        touches(&form.targeted),
                        kind < 2 && !touches(&form.added) && !touches(&form.cases),
                        touches(&form.added),
                        matches!(word(i), "{" | "}")
                            || kind == 2 && matches!(word(i + 1), "{" | "}"),
                    ];
                    for (scope, _) in totals.iter_mut().zip(scopes).filter(|(_, within)| *within) {
                        let tally = &mut scope[kind];
                        tally.mutants += 1;
                        tally.outcomes[outcome] += 1;
                        tally.outcomes[6] += usize::from(local);
                    }
                }
            }
        }
    }
    println!("sources that check: {files}");
    for (scope, title) in SCOPES.iter().enumerate() {
        println!("\n## {title}\n");
        println!("| form | mutation | mutants | {} |", OUTCOMES.join(" | "));
        println!("|---|---|---|{}", "---|".repeat(OUTCOMES.len()));
        for ((form, _), totals) in FORMS.iter().zip(&totals) {
            let mut all = Tally::default();
            for (kind, name) in ["delete", "duplicate", "swap", "all"].iter().enumerate() {
                let tally = totals[scope].get(kind).copied().unwrap_or(all);
                all.mutants += if kind < 3 { tally.mutants } else { 0 };
                if tally.mutants == 0 && (kind < 3 || all.mutants == 0) {
                    continue;
                }
                for (sum, n) in all.outcomes.iter_mut().zip(tally.outcomes) {
                    *sum += if kind < 3 { n } else { 0 };
                }
                let rejected = tally.outcomes[..3].iter().sum::<usize>();
                let cells: Vec<String> = tally
                    .outcomes
                    .iter()
                    .enumerate()
                    .map(|(i, &n)| {
                        let of = if i == 6 { rejected } else { tally.mutants };
                        format!("{n} ({:.1} %)", 100.0 * n as f64 / of.max(1) as f64)
                    })
                    .collect();
                println!(
                    "| {form} | {name} | {} | {} |",
                    tally.mutants,
                    cells.join(" | ")
                );
            }
        }
    }
}
