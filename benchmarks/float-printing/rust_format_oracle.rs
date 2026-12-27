use std::io::{Read, Write};
fn main() {
    let mut bytes = Vec::new();
    std::fs::File::open("doubles.bin").unwrap().read_to_end(&mut bytes).unwrap();
    let mut out = String::with_capacity(bytes.len());
    let t0 = std::time::Instant::now();
    for chunk in bytes.chunks_exact(8) {
        let x = f64::from_le_bytes(chunk.try_into().unwrap());
        out.push_str(&format!("{:e}\n", x));
    }
    let el = t0.elapsed();
    std::fs::File::create("rust.txt").unwrap().write_all(out.as_bytes()).unwrap();
    eprintln!("rust {:e} formatting: {:.3}s", bytes.len() as f64 / 8.0, el.as_secs_f64());
}
