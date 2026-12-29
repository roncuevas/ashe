#!/usr/bin/env python3
"""Cost of lexing, for budgets L3-L5 of AI-4A (docs/AI_NATIVE_AI4_DESIGN.md).

The bin directory holds `lex-base` and `lex-new` (the `lex_cost` example of
`ashe-lexer` built at each revision), `lex-base-copy` (the A/A control) and
`lossless` (the `lossless_cost` example). macOS: peak RSS comes from wait4 in
bytes. The inputs are generated and deterministic.

Usage:

    lexer_cost.py BIN OUTPUT --baseline-revision REV --candidate-revision REV \
        --toolchain 1.100.1

The probes of both revisions are built with
`CARGO_INCREMENTAL=0 cargo +TOOLCHAIN build --release --locked -p ashe-lexer`
and `--example lex_cost` (`--examples` for the candidate, whose `lex_cost.rs`
is also copied into the baseline checkout). The report records the revisions,
the compiler, and the hashes of the probe sources, binaries and inputs.

A sample is kept only if the probe succeeds, writes nothing to stderr and
prints the token or piece count expected for that input.
"""
import argparse, hashlib, json, os, platform, random, statistics, subprocess, sys, tempfile

SIZES = (("20k", 20_000), ("200k", 200_000), ("2m", 2_000_000))
NAMES = ["lex-base", "lex-base-copy", "lex-new", "lossless"]
# Tokens of `lex` (with Eof) and pieces of `lex_lossless` for each input.
TOKENS = {"20k": 4705, "200k": 45697, "2m": 445033}
PIECES = {"20k": 9184, "200k": 89216, "2m": 868872}


def unit(i):
    return (f"// unit {i}: ño é 😀\nstruct S{i} {{ a: Int, b: String }}\n"
            f"fn f{i}(_ n: copy Int) -> Int {{\n\tif n > {i} {{ return n * 2 }}  // trailing\n"
            f"    print(\"v \\(n + 1) \\\" q\")\n    return n + {i}\n}}\n\n")
def write_inputs(directory):
    for name, size in SIZES:
        parts, total, i = [], 0, 0
        while total < size:
            parts.append(unit(i))
            total += len(parts[-1].encode())
            i += 1
        with open(f"{directory}/{name}.ashe", "wb") as file:
            file.write("".join(parts).encode())


def run(binary, path, repeats, expected):
    with tempfile.TemporaryFile() as o, tempfile.TemporaryFile() as e:
        p = subprocess.Popen([binary, path, str(repeats)], stdout=o, stderr=e)
        _, status, usage = os.wait4(p.pid, 0)
        p.returncode = os.waitstatus_to_exitcode(status)
        o.seek(0)
        e.seek(0)
        stdout, stderr = o.read(), e.read()
    fields = stdout.split()
    valid = (
        p.returncode == 0
        and not stderr
        and len(fields) == 2
        and fields[0].isdigit()
        and stdout == b"%s %d\n" % (fields[0], expected)
    )
    if not valid:
        raise RuntimeError(
            f"{binary} on {path}: exit {p.returncode}, stdout {stdout!r}, "
            f"stderr {stderr!r}, expected count {expected}"
        )
    return int(fields[0]), expected, usage.ru_maxrss / 1048576


def sha256(path):
    with open(path, "rb") as file:
        return hashlib.sha256(file.read()).hexdigest()


def provenance(baseline, candidate, toolchain, inputs):
    """What was measured and how it was built; revisions must exist here."""
    root = os.path.dirname(os.path.abspath(__file__))

    def output(*command):
        return subprocess.run(
            command, cwd=root, check=True, capture_output=True, text=True
        ).stdout.strip()

    def revision(name):
        return output("git", "rev-parse", "--verify", f"{name}^{{commit}}")

    examples = os.path.join(root, "../../crates/ashe-lexer/examples")
    return {
        "revisions": {"baseline": revision(baseline), "candidate": revision(candidate)},
        "rustc": output("rustc", f"+{toolchain}", "-vV"),
        "cargo": output("cargo", f"+{toolchain}", "-V"),
        "profile": "release, CARGO_INCREMENTAL=0, --locked",
        "probe_sources": {
            name: sha256(os.path.join(examples, name))
            for name in ("lex_cost.rs", "lossless_cost.rs")
        },
        "inputs": {name: sha256(f"{inputs}/{name}.ashe") for name, _ in SIZES},
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("bin")
    parser.add_argument("output")
    parser.add_argument("--baseline-revision", required=True)
    parser.add_argument("--candidate-revision", required=True)
    parser.add_argument("--toolchain", required=True)
    arguments = parser.parse_args()
    B, out = arguments.bin, arguments.output
    inputs = tempfile.mkdtemp()
    write_inputs(inputs)
    built = provenance(
        arguments.baseline_revision,
        arguments.candidate_revision,
        arguments.toolchain,
        inputs,
    )
    report = {"host": platform.platform(), **built, "binaries": {n: hashlib.sha256(open(f"{B}/{n}", "rb").read()).hexdigest() for n in NAMES},
              "rounds": 60, "sizes": {}}
    for size in ("20k", "200k", "2m"):
        path = f"{inputs}/{size}.ashe"
        repeats = {"20k": 200, "200k": 40, "2m": 7}[size]
        samples = {n: [] for n in NAMES}
        for r in range(63):
            order = NAMES[:]; random.Random(r).shuffle(order)
            for n in order:
                s = run(f"{B}/{n}", path, repeats, (PIECES if n == "lossless" else TOKENS)[size])
                if r >= 3: samples[n].append(s)
        report["sizes"][size] = {"bytes": os.path.getsize(path),
            **{n: {"ns": [s[0] for s in v], "count": v[0][1], "rss_mib": [round(s[2], 3) for s in v]} for n, v in samples.items()}}
    def boot(values):
        rng = random.Random(1); n = len(values)
        m = sorted(statistics.median(rng.choices(values, k=n)) for _ in range(5000))
        return m[125], m[4875]
    for size, row in report["sizes"].items():
        med = {n: (statistics.median(row[n]["ns"]), statistics.median(row[n]["rss_mib"])) for n in NAMES}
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


if __name__ == "__main__":
    main()
