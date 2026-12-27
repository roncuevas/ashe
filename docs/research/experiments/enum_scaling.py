#!/usr/bin/env python3
"""Memory and time of one million enum values as the number of cases grows.

Usage: enum_scaling.py ASHE [CASES ...]. Compares with the same Rust program.
Each program appends 999,999 values, then sums the array ten times.
"""
import os, re, subprocess, sys, tempfile

ashe = os.path.abspath(sys.argv[1])
os.chdir(tempfile.mkdtemp())
for k in map(int, sys.argv[2:] or ("1", "4", "16", "64")):
    with open("e.ashe", "w") as f:
        f.write("enum E {" + "".join(f" case c{i}(Int)" for i in range(k)) + " }\nfn val(e: E) -> Int { switch e {\n"
                + "\n".join(f"case .c{i}(x): return x + {i}" for i in range(k)) + " } }\nfn main() { var a = [E.c0(1)]\n"
                f" for i in 0..<999999 {{ a.append(E.c{k - 1}(i)) }}\n var t = 0\n"
                " for r in 0..<10 { for e in a { t = t + val(e) } }\n print(t) }\n")
    with open("e.rs", "w") as f:
        f.write("#[allow(dead_code)] enum E{" + ",".join(f"C{i}(i64)" for i in range(k)) + "}\nfn val(e:&E)->i64{match e{"
                + ",".join(f"E::C{i}(x)=>x+{i}" for i in range(k)) + "}}\nfn main(){let mut a=vec![E::C0(1)];"
                f"for i in 0..999999{{a.push(E::C{k - 1}(std::hint::black_box(i)))}}"
                'let mut t=0;for _ in 0..10{for e in &a{t+=val(e)}}println!("{}",t)}\n')
    subprocess.run([ashe, "build", "e.ashe", "-o", "e.a", "--release"], check=True, capture_output=True)
    subprocess.run(["rustc", "-O", "-Coverflow-checks=on", "e.rs", "-o", "e.r"], check=True)
    row, seen = [], set()
    for name in ("e.a", "e.r"):
        subprocess.run([f"./{name}"], check=True, capture_output=True)  # discard the first, cold run
        best = []
        for _ in range(5):
            done = subprocess.run(["/usr/bin/time", "-l", f"./{name}"], capture_output=True, text=True, check=True)
            seen.add(done.stdout)
            best.append((float(re.search(r"([\d.]+) real", done.stderr)[1]), int(re.search(r"(\d+)  maximum resident", done.stderr)[1])))
        seconds, peak = min(best)
        row.append(f"{seconds:.2f} s {peak / 1e6:.0f} MB")
    assert len(seen) == 1, seen
    print(f"{k} cases: Ashe {row[0]}, Rust {row[1]}")
