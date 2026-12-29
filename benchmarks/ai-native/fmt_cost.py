#!/usr/bin/env python3
"""Cost of the formatter, for budgets P2-P4 of AI-4B
(docs/AI_NATIVE_AI4_DESIGN.md). macOS: peak RSS comes from wait4 in bytes.

    fmt_cost.py OUTPUT --ashe BIN --probe BIN --revision REV --toolchain 1.100.1

`--ashe` is the release command and `--probe` the `fmt_cost` example of
`ashe-fmt`, both built from REV. P2 runs `ashe fmt --check` and `ashe check` on
the 80-module fixture, formatted first; P3 and P4 run the probe on generated
files. A sample is kept only with the expected exit status, output and count.

Inputs whose parse takes seconds run fewer rounds (the report records them).
The `diag-` inputs are the size series without `struct` declarations; they are
a diagnosis of the parser's cost, not part of any budget.
"""
import argparse, json, os, pathlib, platform, random, re, shutil, statistics, subprocess, sys, tempfile, time

import lexer_cost

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))
import measure_check_latency  # noqa: E402

ROUNDS = 40
WARMUP = 3


def sample(command, stdout_is):
    """Wall time in ms and peak RSS in MiB of one successful, quiet run."""
    with tempfile.TemporaryFile() as out, tempfile.TemporaryFile() as err:
        started = time.perf_counter_ns()
        process = subprocess.Popen(command, stdout=out, stderr=err)
        _, status, usage = os.wait4(process.pid, 0)
        elapsed = (time.perf_counter_ns() - started) / 1e6
        process.returncode = os.waitstatus_to_exitcode(status)
        out.seek(0)
        err.seek(0)
        stdout, stderr = out.read(), err.read()
    if process.returncode != 0 or stderr or not stdout_is(stdout):
        raise RuntimeError(
            f"{command}: exit {process.returncode}, stdout {stdout[:200]!r}, "
            f"stderr {stderr[:200]!r}"
        )
    return elapsed, usage.ru_maxrss / 1048576, stdout


def interleaved(variants, rounds=ROUNDS):
    """`variants` maps a name to a function returning (value, rss)."""
    samples = {name: [] for name in variants}
    for round_index in range(rounds + WARMUP):
        order = list(variants)
        random.Random(round_index).shuffle(order)
        for name in order:
            result = variants[name]()
            if round_index >= WARMUP:
                samples[name].append(result)
    return {
        name: {"ms": [v[0] for v in values], "rss_mib": [round(v[1], 3) for v in values]}
        for name, values in samples.items()
    }


def interval(values):
    generator = random.Random(1)
    medians = sorted(
        statistics.median(generator.choices(values, k=len(values))) for _ in range(5000)
    )
    return medians[125], medians[4875]


def compare(row, baseline, candidate, label):
    deltas = [(b - a) / a * 100 for a, b in zip(row[baseline]["ms"], row[candidate]["ms"])]
    low, high = interval(deltas)
    ratio = statistics.median(row[candidate]["ms"]) / statistics.median(row[baseline]["ms"])
    rss = [statistics.median(row[name]["rss_mib"]) for name in (baseline, candidate)]
    print(
        f"{label:28} time ratio {ratio:6.3f} delta {statistics.median(deltas):+8.2f}% "
        f"CI[{low:+.2f},{high:+.2f}] rss {rss[0]:.2f}->{rss[1]:.2f} MiB (x{rss[1] / rss[0]:.2f})"
    )


def check_and_fmt(ashe, work):
    project = work / "project"
    measure_check_latency.write_files(project, measure_check_latency.generated_large_project())
    subprocess.run([ashe, "fmt", str(project)], check=True, capture_output=True)
    copy = work / "ashe-copy"
    shutil.copy(ashe, copy)

    def run(binary, *arguments):
        def once():
            quiet = (lambda out: out == b"") if arguments[0] == "fmt" else (lambda out: out.startswith(b"Checked "))
            return sample([str(binary), *arguments, str(project)], quiet)[:2]

        return once

    return interleaved(
        {
            "check": run(ashe, "check"),
            "check-copy": run(copy, "check"),
            "fmt-check": run(ashe, "fmt", "--check"),
        }
    )


def probe(binary, path, mode, repeats, expected):
    def once():
        stdout = sample(
            [str(binary), str(path), str(repeats), mode],
            lambda out: out.split()[1:] == [str(expected).encode()],
        )
        return int(stdout[2].split()[0]) / 1e6, stdout[1]

    return once


def expected_count(binary, path, mode):
    """The count of a first run, which every sample must then repeat. What
    the text becomes is tested in `ashe-fmt`; here it only has to be stable."""
    run = subprocess.run(
        [str(binary), str(path), "1", mode], check=True, capture_output=True
    )
    return int(run.stdout.split()[1])


def shapes(work):
    """Generated inputs: size, nesting and line length, each grown apart."""
    files = {}
    for name, size in (("size-20k", 20_000), ("size-200k", 200_000), ("size-2m", 2_000_000)):
        parts, total, index = [], 0, 0
        while total < size:
            parts.append(lexer_cost.unit(index))
            total += len(parts[-1].encode())
            index += 1
        files[name] = "".join(parts)
    for name in ("size-200k", "size-2m"):
        files[f"diag-{name[5:]}"] = re.sub(r"(?m)^struct .*$", "// no struct", files[name])
    for name, depth in (("nest-50", 50), ("nest-500", 500)):
        body = "".join("if true {\n" for _ in range(depth)) + "}\n" * depth
        files[name] = "fn main() {\n" + body * (5000 // depth) + "}\n"
    for name, items in (("line-2k", 2_000), ("line-20k", 20_000), ("line-200k", 200_000)):
        files[name] = "fn main() {\n    const x = [" + "1," * items + "1]\n}\n"
    paths = {}
    for name, text in files.items():
        paths[name] = work / f"{name}.ashe"
        paths[name].write_text(text)
    return paths


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("output")
    for name in ("--ashe", "--probe", "--revision", "--toolchain"):
        parser.add_argument(name, required=True)
    arguments = parser.parse_args()
    ashe = pathlib.Path(arguments.ashe).resolve()
    probe_binary = pathlib.Path(arguments.probe).resolve()

    def output(*command):
        return subprocess.run(command, check=True, capture_output=True, text=True).stdout.strip()

    with tempfile.TemporaryDirectory() as temporary:
        work = pathlib.Path(temporary)
        paths = shapes(work)
        report = {
            "host": platform.platform(),
            "revision": output("git", "rev-parse", "--verify", f"{arguments.revision}^{{commit}}"),
            "rustc": output("rustc", f"+{arguments.toolchain}", "-vV"),
            "profile": "release, CARGO_INCREMENTAL=0, --locked",
            "binaries": {"ashe": lexer_cost.sha256(ashe), "probe": lexer_cost.sha256(probe_binary)},
            "inputs": {name: lexer_cost.sha256(path) for name, path in paths.items()},
            "loadavg": [os.getloadavg()],
            "rounds": ROUNDS,
        }
        report["fixture"] = check_and_fmt(str(ashe), work)
        compare(report["fixture"], "check", "check-copy", "A/A check")
        compare(report["fixture"], "check", "fmt-check", "P2 fmt --check / check")
        report["files"] = {}
        for name, path in paths.items():
            slow = name == "size-2m"
            repeats, rounds = (1, 8) if slow else (20, 20)
            parsed = probe(probe_binary, path, "parse", repeats, expected_count(probe_binary, path, "parse"))
            variants = {
                "parse": parsed,
                "parse-again": parsed,
                "format": probe(probe_binary, path, "format", repeats, expected_count(probe_binary, path, "format")),
            }
            row = report["files"][name] = {
                "bytes": path.stat().st_size,
                "repeats": repeats,
                **interleaved(variants, rounds),
            }
            compare(row, "parse", "parse-again", f"{name} A/A")
            compare(row, "parse", "format", f"{name} format/parse")
        report["loadavg"].append(os.getloadavg())
    times = {name: statistics.median(row["format"]["ms"]) for name, row in report["files"].items()}
    for low, high in (
        ("size-20k", "size-200k"), ("size-200k", "size-2m"),
        ("line-2k", "line-20k"), ("line-20k", "line-200k"),
        ("nest-50", "nest-500"), ("diag-200k", "diag-2m"),
    ):
        grown = report["files"][high]["bytes"] / report["files"][low]["bytes"]
        print(f"P4 {low}->{high}: input x{grown:.2f} time x{times[high] / times[low]:.2f}")
    pathlib.Path(arguments.output).write_text(json.dumps(report) + "\n")


if __name__ == "__main__":
    main()
