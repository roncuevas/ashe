use std::hint::black_box;

unsafe extern "C" {
    fn adapter_bench_now_ns() -> u64;
}

fn normalize(input: &str) -> String {
    let mut output = String::with_capacity("normalized:".len() + input.len());
    output.push_str("normalized:");
    output.push_str(input);
    output
}

fn main() {
    println!("{}", normalize("BENCH_PAYLOAD"));
    let start = unsafe { adapter_bench_now_ns() };
    for _ in 0..5000 {
        black_box(normalize(black_box("BENCH_PAYLOAD")));
    }
    let elapsed = unsafe { adapter_bench_now_ns() } - start;
    println!("{elapsed}");
}
