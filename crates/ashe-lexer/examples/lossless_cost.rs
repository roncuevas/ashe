//! Cost of `lex_lossless` on one file (AI-4A, budgets L4 and L5).
//!
//! Usage: lossless_cost <file> <repeats>; prints the median nanoseconds and pieces.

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
        let lossless = ashe_lexer::lex_lossless(black_box(&source));
        samples.push(started.elapsed().as_nanos());
        count = black_box(&lossless).pieces().len();
    }
    samples.sort_unstable();
    println!("{} {count}", samples[samples.len() / 2]);
}
