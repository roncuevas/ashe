use std::hint::black_box;

fn normalize(input: &str) -> String {
    let mut output = String::with_capacity("normalized:".len() + input.len());
    output.push_str("normalized:");
    output.push_str(input);
    output
}

fn main() {
    for _ in 0..5000 {
        black_box(normalize(black_box("payload 🌎")));
    }
    println!("done");
}
