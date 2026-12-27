// Timed loop formats into a reused String and sums lengths; output is written
// in a separate, untimed pass. Same boundary as ryu_bench.c and tochars_oracle.cpp.
use std::fmt::Write as _;
use std::io::{Read, Write};
fn main() {
    let mut bytes = Vec::new();
    std::fs::File::open("doubles.bin").unwrap().read_to_end(&mut bytes).unwrap();
    let values: Vec<f64> = bytes.chunks_exact(8).map(|c| f64::from_le_bytes(c.try_into().unwrap())).collect();
    let mut buf = String::with_capacity(64);
    let mut sink = 0usize;
    let t0 = std::time::Instant::now();
    for &x in &values { buf.clear(); write!(buf, "{:e}", x).unwrap(); sink += buf.len(); }
    let el = t0.elapsed();
    let mut out = String::with_capacity(values.len() * 24);
    for &x in &values { writeln!(out, "{:e}", x).unwrap(); }
    std::fs::File::create("rust.txt").unwrap().write_all(out.as_bytes()).unwrap();
    eprintln!("rust {:e} formatting: {:.3}s (sink={})", values.len() as f64, el.as_secs_f64(), sink);
}
