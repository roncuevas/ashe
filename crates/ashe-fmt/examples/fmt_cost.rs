//! Cost of formatting one file against parsing it (AI-4B, budgets P3 and P4).
//!
//! Usage: fmt_cost <file> <repeats> parse|format; prints the median
//! nanoseconds and a count: functions parsed, or bytes written.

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
    let mode = arguments.next().expect("parse or format");
    let source = std::fs::read_to_string(path).expect("read");
    let mut samples = Vec::with_capacity(repeats);
    let mut count = 0;
    for _ in 0..repeats {
        let started = Instant::now();
        count = match mode.as_str() {
            "parse" => black_box(ashe_parser::parse(black_box(&source)).expect("parses"))
                .functions
                .len(),
            "format" => black_box(ashe_fmt::format(black_box(&source)).expect("formats")).len(),
            _ => panic!("parse or format"),
        };
        samples.push(started.elapsed().as_nanos());
    }
    samples.sort_unstable();
    println!("{} {count}", samples[samples.len() / 2]);
}
