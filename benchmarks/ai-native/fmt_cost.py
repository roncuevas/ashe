#!/usr/bin/env python3
"""Cost of the formatter, for budgets P2-P4 of AI-4B
(docs/AI_NATIVE_AI4_DESIGN.md). macOS: peak RSS comes from wait4 in bytes.

    fmt_cost.py OUTPUT --ashe BIN --probe BIN --revision REV --toolchain 1.100.1

`--ashe` is the release command and `--probe` the `fmt_cost` example of
`ashe-fmt`, both built from REV. P2 runs `ashe fmt --check` and `ashe check` on
the 80-module fixture, formatted first; P3 and P4 run the probe on generated
files. A sample is kept only with the expected exit status, output and count.

The 2 MB inputs run fewer rounds, spread over the session. Every round runs all
inputs in a shuffled order, so a change of load reaches all sizes alike. The
report says why a session is not valid, if it is not (`invalid_reasons`); that
does not depend on any ratio between sizes. The `diag-` inputs are the size series without `struct` declarations; they are
a diagnosis of the parser's cost, not part of any budget.
"""
import argparse, json, os, pathlib, platform, random, re, shutil, statistics, subprocess, sys, tempfile, time

import lexer_cost

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))
import measure_check_latency  # noqa: E402

ROUNDS = 40
FILE_ROUNDS = 20
SLOW_ROUNDS = 8
WARMUP = 3
# Validity of a session, fixed before measuring.
MEDIAN_LOAD_LIMIT = 5.0
MAX_LOAD_LIMIT = 8.0
AA_LIMIT = 0.05
SPREAD_LIMIT = 0.20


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


def interleaved(variants, rounds=ROUNDS, on_round=lambda: None):
    """`variants` maps a name to a function returning (value, rss). `rounds`
    is one count for all, or one per name; a name with fewer rounds runs in
    rounds spread evenly over the session. Every name is warmed up."""
    counts = rounds if isinstance(rounds, dict) else dict.fromkeys(variants, rounds)
    total = max(counts.values())
    chosen = {
        name: {index * total // counts[name] for index in range(counts[name])}
        for name in variants
    }
    samples = {name: [] for name in variants}
    for round_index in range(total + WARMUP):
        measured = round_index - WARMUP
        order = [name for name in variants if measured < 0 or measured in chosen[name]]
        random.Random(round_index).shuffle(order)
        on_round()
        for name in order:
            result = variants[name]()
            if measured >= 0:
                samples[name].append(result)
    return {
        name: {"ms": [v[0] for v in values], "rss_mib": [round(v[1], 3) for v in values]}
        for name, values in samples.items()
    }


def summary(values):
    """Median, nearest-rank 95th percentile and relative interquartile range."""
    low, middle, high = statistics.quantiles(values, n=4, method="inclusive")
    ranked = sorted(values)
    return {
        "p50": middle,
        "p95": ranked[(95 * len(ranked) + 99) // 100 - 1],
        "relative_iqr": (high - low) / middle,
    }


def invalid_reasons(report):
    """Why the session cannot judge a budget; empty if it can."""
    reasons = [
        "power: battery or low power mode"
        for state in report["power"]
        if not state["ac"] or state["low_power"]
    ][:1]
    loads = report["loads"]
    if statistics.median(loads) > MEDIAN_LOAD_LIMIT or max(loads) > MAX_LOAD_LIMIT:
        reasons.append(f"load: median {statistics.median(loads):.1f}, max {max(loads):.1f}")
    pairs = [("fixture check", report["fixture"], "check", "check-copy")]
    for name, row in report["files"].items():
        pairs.append((f"{name} parse", row, "parse", "parse-again"))
        pairs.append((f"{name} format", row, "format", "format-again"))
        spread = summary(row["format"]["ms"])["relative_iqr"]
        if spread > SPREAD_LIMIT:
            reasons.append(f"spread: {name} format {spread:.0%}")
    for label, row, first, second in pairs:
        off = statistics.median(row[second]["ms"]) / statistics.median(row[first]["ms"]) - 1
        if abs(off) > AA_LIMIT:
            reasons.append(f"A/A: {label} {off:+.1%}")
    return reasons


def power():
    """macOS power state: AC, and low power mode off."""
    def pmset(*arguments):
        return subprocess.run(
            ["pmset", *arguments], check=True, capture_output=True, text=True
        ).stdout

    return {
        "ac": "'AC Power'" in pmset("-g", "batt"),
        "low_power": re.search(r"lowpowermode\s+1", pmset("-g")) is not None,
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
            "tree_clean": output("git", "status", "--porcelain", "--untracked-files=no") == "",
            "power": [power()],
            "loads": [],
        }

        def sample_load():
            report["loads"].append(os.getloadavg()[0])

        report["fixture"] = check_and_fmt(str(ashe), work)
        compare(report["fixture"], "check", "check-copy", "A/A check")
        compare(report["fixture"], "check", "fmt-check", "P2 fmt --check / check")
        variants, rounds, report["files"] = {}, {}, {}
        for name, path in paths.items():
            slow = name == "size-2m"
            repeats = 1 if slow else 20
            report["files"][name] = {"bytes": path.stat().st_size, "repeats": repeats}
            for mode in ("parse", "format"):
                run = probe(probe_binary, path, mode, repeats, expected_count(probe_binary, path, mode))
                for variant in (mode, f"{mode}-again"):
                    variants[name, variant] = run
                    rounds[name, variant] = SLOW_ROUNDS if slow else FILE_ROUNDS
        for (name, variant), samples in interleaved(variants, rounds, sample_load).items():
            report["files"][name][variant] = samples
            report["files"][name].setdefault("summary", {})[variant] = summary(samples["ms"])
        for name, row in report["files"].items():
            compare(row, "parse", "parse-again", f"{name} A/A parse")
            compare(row, "format", "format-again", f"{name} A/A format")
            compare(row, "parse", "format", f"{name} format/parse")
        report["loadavg"].append(os.getloadavg())
        report["power"].append(power())
    report["invalid_reasons"] = invalid_reasons(report)
    print("session", "INVALID: " + "; ".join(report["invalid_reasons"]) if report["invalid_reasons"] else "valid")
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
