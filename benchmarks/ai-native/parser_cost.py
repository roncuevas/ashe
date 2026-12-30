#!/usr/bin/env python3
"""Cost of parsing files with structs, for issue #171 (docs/performance.md).

The bin directory holds `parse-base` and `parse-new` (the `parse_cost` example
of `ashe-parser` built at each revision, the example copied into the baseline
checkout) and `parse-base-copy` (the A/A control). macOS: peak RSS comes from
wait4 in bytes. The inputs are generated and deterministic.

Usage:

    parser_cost.py BIN OUTPUT --baseline-revision REV --candidate-revision REV \
        --toolchain 1.100.1

A sample is kept only if the probe succeeds, writes nothing to stderr and
reports the declaration count expected for that input.
"""
import argparse, json, os, platform, random, statistics, subprocess, tempfile

from lexer_cost import sha256

SHAPES = {  # name: (structs, calls, interpolations), each times n
    "structs-interp": (1, 0, 1),
    "structs-calls": (1, 1, 0),
    "mixed": (1, 1, 1),
    "control": (0, 1, 1),
}
SIZES = (1_000, 10_000, 100_000)
NAMES = ("parse-base", "parse-base-copy", "parse-new")
# (rounds, warmup, repeats per process) for each size.
PLAN = {1_000: (40, 3, 7), 10_000: (20, 2, 1), 100_000: (10, 1, 1)}


def skip_baseline(shape, n):
    """The baseline copies every struct name for every interpolation."""
    return n == 100_000 and SHAPES[shape][0] and SHAPES[shape][2]


def source(shape, n):
    structs, calls, interpolations = (n * factor for factor in SHAPES[shape])
    parts = [f"struct S{i} {{\n    value: Int\n}}\n" for i in range(structs)]
    parts.append("fn f(value: Int) -> Int {\n    return value\n}\nfn main() {\n")
    parts += [f"    const a{i} = f({i})\n" for i in range(calls)]
    parts += [f'    print("\\({i})")\n' for i in range(interpolations)]
    parts.append("}\n")
    return "".join(parts), structs + 2


def run(binary, path, repeats, items):
    with tempfile.TemporaryFile() as out, tempfile.TemporaryFile() as err:
        child = subprocess.Popen([binary, path, str(repeats)], stdout=out, stderr=err)
        _, status, usage = os.wait4(child.pid, 0)
        child.returncode = os.waitstatus_to_exitcode(status)
        out.seek(0)
        err.seek(0)
        stdout, stderr = out.read(), err.read()
    fields = stdout.split()
    if (
        child.returncode != 0
        or stderr
        or len(fields) != 4
        or not all(field.isdigit() for field in fields)
        or int(fields[3]) != items
    ):
        raise RuntimeError(
            f"{binary} on {path}: exit {child.returncode}, stdout {stdout!r}, "
            f"stderr {stderr!r}, expected {items} declarations"
        )
    ns, allocations, allocated = (int(field) for field in fields[:3])
    return ns, allocations, allocated, usage.ru_maxrss / 1048576


def interval(values):
    generator = random.Random(1)
    medians = sorted(
        statistics.median(generator.choices(values, k=len(values))) for _ in range(5000)
    )
    return medians[125], medians[4875]


def measure(binaries, path, n, items, names):
    rounds, warmup, repeats = PLAN[n]
    samples = {name: [] for name in names}
    for round_index in range(rounds + warmup):
        order = list(names)
        random.Random(round_index).shuffle(order)
        for name in order:
            sample = run(os.path.join(binaries, name), path, repeats, items)
            if round_index >= warmup:
                samples[name].append(sample)
    return {
        name: {
            "ns": [s[0] for s in values],
            "allocations": values[0][1],
            "allocated_bytes": values[0][2],
            "rss_mib": [round(s[3], 3) for s in values],
        }
        for name, values in samples.items()
    }


def summarize(report):
    for key, row in report["inputs"].items():
        for label, a, b in (("A/A", "parse-base", "parse-base-copy"), ("new/base", "parse-base", "parse-new")):
            if a not in row:
                continue
            deltas = [(y - x) / x * 100 for x, y in zip(row[a]["ns"], row[b]["ns"])]
            low, high = interval(deltas)
            rss = statistics.median(row[b]["rss_mib"]) - statistics.median(row[a]["rss_mib"])
            print(f"{key:24} {label:8} time {statistics.median(deltas):+8.2f}% CI[{low:+.2f},{high:+.2f}] rss {rss:+.3f} MiB")
        new = row["parse-new"]
        print(f"{key:24} new      {statistics.median(new['ns']) / 1e6:10.3f} ms allocations {new['allocations']} bytes {new['allocated_bytes']}"
              + (f" (base {row['parse-base']['allocations']}, {row['parse-base']['allocated_bytes']})" if "parse-base" in row else " (base not run)"))
    for shape in SHAPES:
        for small, large in zip(SIZES, SIZES[1:]):
            a, b = (report["inputs"][f"{shape}-{n}"]["parse-new"] for n in (small, large))
            print(f"{shape} {small}->{large}: time x{statistics.median(b['ns']) / statistics.median(a['ns']):.2f} "
                  f"allocations x{b['allocations'] / a['allocations']:.2f} bytes x{b['allocated_bytes'] / a['allocated_bytes']:.2f}")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("bin")
    parser.add_argument("output")
    parser.add_argument("--baseline-revision", required=True)
    parser.add_argument("--candidate-revision", required=True)
    parser.add_argument("--toolchain", required=True)
    arguments = parser.parse_args()
    root = os.path.dirname(os.path.abspath(__file__))

    def output(*command):
        return subprocess.run(command, cwd=root, check=True, capture_output=True, text=True).stdout.strip()

    report = {
        "host": platform.platform(),
        "revisions": {
            side: output("git", "rev-parse", "--verify", f"{revision}^{{commit}}")
            for side, revision in (("baseline", arguments.baseline_revision), ("candidate", arguments.candidate_revision))
        },
        "rustc": output("rustc", f"+{arguments.toolchain}", "-vV"),
        "profile": "release, CARGO_INCREMENTAL=0, --locked",
        "probe_source": sha256(os.path.join(root, "../../crates/ashe-parser/examples/parse_cost.rs")),
        "binaries": {name: sha256(os.path.join(arguments.bin, name)) for name in NAMES},
        "inputs": {},
    }
    with tempfile.TemporaryDirectory() as directory:
        for shape in SHAPES:
            for n in SIZES:
                text, items = source(shape, n)
                path = os.path.join(directory, f"{shape}-{n}.ashe")
                with open(path, "w", encoding="utf-8") as file:
                    file.write(text)
                names = ("parse-new",) if skip_baseline(shape, n) else NAMES
                report["inputs"][f"{shape}-{n}"] = {
                    "bytes": os.path.getsize(path),
                    "sha256": sha256(path),
                    **measure(arguments.bin, path, n, items, names),
                }
                print(f"measured {shape}-{n}", flush=True)
    with open(arguments.output, "w") as file:
        json.dump(report, file)
    summarize(report)


if __name__ == "__main__":
    main()
