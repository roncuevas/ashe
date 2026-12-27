#!/usr/bin/env python3
"""Memory and time of one million enum values as the number of cases grows.

Usage: enum_scaling.py ASHE [CASES ...]. Supported case counts and exact
expected output are in programs/enum_scaling.expected.json.
"""
import json, os, re, subprocess, sys, tempfile

ashe = os.path.abspath(sys.argv[1])
time_command = os.environ.get("ASHE_TIME", "/usr/bin/time")
with open(os.path.join(os.path.dirname(__file__), "programs", "enum_scaling.expected.json")) as f:
    expected_by_cases = json.load(f)
os.chdir(tempfile.mkdtemp())
for k in map(int, sys.argv[2:] or ("1", "4", "16", "64")):
    expected = expected_by_cases.get(str(k))
    if expected is None:
        sys.exit(f"no expected-output fixture for {k} cases")
    expected = expected.encode("utf-8")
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
    programs = ("e.a", "e.r")
    for name in programs:
        cold = subprocess.run([f"./{name}"], capture_output=True)
        if cold.returncode or cold.stdout != expected or cold.stderr:
            sys.exit(f"{name}: cold run rejected (exit={cold.returncode}, stdout_matches={cold.stdout == expected}, stderr_bytes={len(cold.stderr)})")
    samples_s = {name: [] for name in programs}
    max_rss_bytes = {name: [] for name in programs}
    for round_index in range(5):
        order = programs if round_index % 2 == 0 else tuple(reversed(programs))
        for name in order:
            done = subprocess.run([time_command, "-l", "-o", "time.txt", f"./{name}"], capture_output=True)
            if done.returncode or done.stdout != expected or done.stderr:
                sys.exit(f"{name}: timed run rejected (exit={done.returncode}, stdout_matches={done.stdout == expected}, stderr_bytes={len(done.stderr)})")
            report = open("time.txt", "r").read()
            real = re.search(r"([\d.]+) real", report)
            peak = re.search(r"(\d+)  maximum resident", report)
            if real is None or peak is None:
                sys.exit(f"{name}: incomplete /usr/bin/time report: {report!r}")
            samples_s[name].append(float(real[1]))
            max_rss_bytes[name].append(int(peak[1]))
    print(json.dumps({
        "cases": k,
        "samples_s": samples_s,
        "p50_s": {name: sorted(values)[len(values) // 2] for name, values in samples_s.items()},
        "p95_s": {name: max(values) for name, values in samples_s.items()},
        "max_rss_bytes": max_rss_bytes,
        "paired_delta_s": [ashe_s - rust_s for ashe_s, rust_s in zip(samples_s["e.a"], samples_s["e.r"])],
    }))
