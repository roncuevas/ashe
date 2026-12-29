//! Cost of `lex` on one file (AI-4A, budget L3). Uses only `lex`, so the same
//! file builds against an older revision.
//!
//! Usage: lex_cost <file> <repeats>; prints the median nanoseconds and tokens.

use std::hint::black_box;
use std::time::Instant;

fn main() {
    let mut arguments = std::env::args().skip(1);
    let path = arguments.next().expect("a file");
    let repeats: usize = arguments
        .next()
        .expect("repeats")
        .parse()
        .expect("a number");
    let source = std::fs::read_to_string(path).expect("read");
    let mut samples = Vec::with_capacity(repeats);
    let mut count = 0;
    for _ in 0..repeats {
        let started = Instant::now();
        let tokens = ashe_lexer::lex(black_box(&source)).expect("the input lexes");
        samples.push(started.elapsed().as_nanos());
        count = black_box(&tokens).len();
    }
    samples.sort_unstable();
    println!("{} {count}", samples[samples.len() / 2]);
}
