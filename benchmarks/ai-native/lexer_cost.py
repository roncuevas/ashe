#!/usr/bin/env python3
"""Cost of lexing, for budgets L3-L5 of AI-4A (docs/AI_NATIVE_AI4_DESIGN.md).

The bin directory holds `lex-base` and `lex-new` (the `lex_cost` example of
`ashe-lexer` built at each revision), `lex-base-copy` (the A/A control) and
`lossless` (the `lossless_cost` example). macOS: peak RSS comes from wait4 in
bytes. The inputs are generated and deterministic.
"""
import hashlib, json, os, platform, random, statistics, subprocess, sys, tempfile

B, out = sys.argv[1], sys.argv[2]
inputs = tempfile.mkdtemp()


def unit(i):
    return (f"// unit {i}: ño é 😀\nstruct S{i} {{ a: Int, b: String }}\n"
            f"fn f{i}(_ n: copy Int) -> Int {{\n\tif n > {i} {{ return n * 2 }}  // trailing\n"
            f"    print(\"v \\(n + 1) \\\" q\")\n    return n + {i}\n}}\n\n")
for name, size in (("20k", 20_000), ("200k", 200_000), ("2m", 2_000_000)):
    parts, total, i = [], 0, 0
    while total < size:
        parts.append(unit(i))
        total += len(parts[-1].encode())
        i += 1
    with open(f"{inputs}/{name}.ashe", "wb") as file:
        file.write("".join(parts).encode())


def run(binary, path, repeats):
    with tempfile.TemporaryFile() as o:
        p = subprocess.Popen([binary, path, str(repeats)], stdout=o)
        _, status, usage = os.wait4(p.pid, 0); p.returncode = os.waitstatus_to_exitcode(status)
        assert p.returncode == 0
        o.seek(0); ns, count = o.read().split()
    return int(ns), int(count), usage.ru_maxrss / 1048576
names = ["lex-base", "lex-base-copy", "lex-new", "lossless"]
report = {"host": platform.platform(), "binaries": {n: hashlib.sha256(open(f"{B}/{n}", "rb").read()).hexdigest() for n in names},
          "rounds": 60, "sizes": {}}
for size in ("20k", "200k", "2m"):
    path = f"{inputs}/{size}.ashe"
    repeats = {"20k": 200, "200k": 40, "2m": 7}[size]
    samples = {n: [] for n in names}
    for r in range(63):
        order = names[:]; random.Random(r).shuffle(order)
        for n in order:
            s = run(f"{B}/{n}", path, repeats)
            if r >= 3: samples[n].append(s)
    report["sizes"][size] = {"bytes": os.path.getsize(path),
        **{n: {"ns": [s[0] for s in v], "count": v[0][1], "rss_mib": [round(s[2], 3) for s in v]} for n, v in samples.items()}}
def boot(values):
    rng = random.Random(1); n = len(values)
    m = sorted(statistics.median(rng.choices(values, k=n)) for _ in range(5000))
    return m[125], m[4875]
for size, row in report["sizes"].items():
    med = {n: (statistics.median(row[n]["ns"]), statistics.median(row[n]["rss_mib"])) for n in names}
    for label, a, b in (("A/A", "lex-base", "lex-base-copy"), ("L3 lex new/base", "lex-base", "lex-new"), ("L4 lossless/lex", "lex-new", "lossless")):
        d = [(y - x) / x * 100 for x, y in zip(row[a]["ns"], row[b]["ns"])]
        lo, hi = boot(d)
        print(f"{size:5} {label:16} time {statistics.median(d):+8.2f}% CI[{lo:+.2f},{hi:+.2f}] ratio {med[b][0]/med[a][0]:.3f} rss {med[b][1]-med[a][1]:+.3f} MiB")
    pieces = row["lossless"]["count"]
    print(f"{size:5} tokens {row['lex-new']['count']} pieces {pieces} lex_ns {med['lex-new'][0]} lossless_ns {med['lossless'][0]} added_limit {48*pieces/1048576+1:.3f} MiB")
s = report["sizes"]
for a, b in (("20k", "200k"), ("200k", "2m")):
    print(f"L5 {a}->{b}: input x{s[b]['bytes']/s[a]['bytes']:.2f} time x{statistics.median(s[b]['lossless']['ns'])/statistics.median(s[a]['lossless']['ns']):.2f} pieces x{s[b]['lossless']['count']/s[a]['lossless']['count']:.2f}")
json.dump(report, open(out, "w"))
