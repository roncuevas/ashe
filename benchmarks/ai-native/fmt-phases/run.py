#!/usr/bin/env python3
"""Per-phase cost of `ashe_fmt::format`: a diagnosis, not a budget. macOS only.

    run.py OUTPUT [--toolchain 1.100.1] [--names size-200k,size-2m] [--work DIR]

Builds HEAD with `instrumentation.patch` and `phases.rs` in a temporary
worktree, so the shipped formatter carries no instrumentation. Instructions,
cycles, page faults, allocations and bytes barely depend on the load; times do.
"""
import argparse, json, os, pathlib, platform, shutil, statistics, subprocess, sys, tempfile

HERE = pathlib.Path(__file__).resolve().parent
sys.path[:0] = [str(HERE.parent), str(HERE.parents[1])]
import fmt_cost  # noqa: E402
import lexer_cost  # noqa: E402

KEYS = "instructions cycles faults allocations bytes_requested reallocations bytes_moved peak_heap ns".split()
SERIES = (
    ("size-20k", "size-200k", "size-2m", "size-20m"),
    ("line-2k", "line-20k", "line-200k", "line-2m"),
    ("diag-200k", "diag-2m"),
    ("nest-50", "nest-500"),
)


def inputs(work):
    """The corpus of budgets P2-P4, and one more decade by size and line."""
    paths = fmt_cost.shapes(work)
    parts, total = [], 0
    while total < 20_000_000:
        parts.append(lexer_cost.unit(len(parts)))
        total += len(parts[-1].encode())
    extra = {
        "size-20m": "".join(parts),
        "line-2m": "fn main() {\n    const x = [" + "1," * 2_000_000 + "1]\n}\n",
    }
    for name, text in extra.items():
        paths[name] = work / f"{name}.ashe"
        paths[name].write_text(text)
    return paths


def output(*command, **options):
    return subprocess.run(command, check=True, capture_output=True, text=True, **options).stdout.strip()


def build(work, toolchain):
    root = pathlib.Path(output("git", "rev-parse", "--show-toplevel", cwd=HERE))
    tree = work / "tree"
    output("git", "worktree", "add", "-q", "--detach", str(tree), "HEAD", cwd=root)
    try:
        output("git", "apply", str(HERE / "instrumentation.patch"), cwd=tree)
        shutil.copy(HERE / "phases.rs", tree / "crates/ashe-fmt/examples/phases.rs")
        environment = {**os.environ, "CARGO_INCREMENTAL": "0", "CARGO_TARGET_DIR": str(work / "target")}
        output("cargo", f"+{toolchain}", "build", "-q", "--release", "--locked",
               "-p", "ashe-fmt", "--example", "phases", cwd=tree, env=environment)
    finally:
        output("git", "worktree", "remove", "--force", str(tree), cwd=root)
    return work / "target/release/examples/phases"


def measure(binary, path):
    """Peak RSS of one formatting, then six more in one process for phases."""
    _, rss, _ = fmt_cost.sample([str(binary), str(path), "1"], lambda out: bool(out))
    rows = {}
    for line in output(str(binary), str(path), "6").splitlines():
        iteration, phase, *values = line.split("|")
        rows.setdefault(phase, []).append(dict(zip(KEYS + ["output_bytes"], map(int, values))))
    return {"bytes": path.stat().st_size, "sha256": lexer_cost.sha256(path),
            "single_run_peak_rss_mib": round(rss, 1), "phases": rows}


def warm(result, key, phase=None):
    """Median of iterations 1 to 5; iteration 0 is the cold one."""
    rows = [result["phases"][phase]] if phase else list(result["phases"].values())
    return statistics.median(sum(row[i][key] for row in rows) for i in range(1, 6))


def report(results):
    print("name           bytes   out bytes  instr/B  cyc/B  allocations  peak heap MiB  RSS MiB  ms warm")
    for name, r in results.items():
        heap = max(row[1]["peak_heap"] for row in r["phases"].values()) / 2**20
        out = next(iter(r["phases"].values()))[0]["output_bytes"]
        print(f"{name:10}{r['bytes']:>10}{out:>12}{warm(r, 'instructions') / r['bytes']:>9.0f}"
              f"{warm(r, 'cycles') / r['bytes']:>7.0f}{warm(r, 'allocations'):>13.0f}{heap:>15.1f}"
              f"{r['single_run_peak_rss_mib']:>9}{warm(r, 'ns') / 1e6:>9.1f}")
    for names in SERIES:
        for low, high in zip(names, names[1:]):
            if low in results and high in results:
                print(f"\n{low} -> {high}: instructions, cycles, time (times as many)")
                for phase in [*sorted(results[low]["phases"])[:-1], None]:
                    ratios = [warm(results[high], k, phase) / max(warm(results[low], k, phase), 1)
                              for k in ("instructions", "cycles", "ns")]
                    print(f"  {phase or 'total':24}" + "".join(f"{x:8.2f}" for x in ratios))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("output")
    parser.add_argument("--toolchain", default="1.100.1")
    parser.add_argument("--names")
    arguments = parser.parse_args()
    with tempfile.TemporaryDirectory() as temporary:
        work = pathlib.Path(temporary)
        binary = build(work, arguments.toolchain)
        paths = inputs(work)
        names = arguments.names.split(",") if arguments.names else list(paths)
        data = {
            "host": platform.platform(),
            "revision": output("git", "rev-parse", "HEAD", cwd=HERE),
            "rustc": output("rustc", f"+{arguments.toolchain}", "-vV"),
            "binary": lexer_cost.sha256(binary),
            "power": [fmt_cost.power()],
            "loadavg": [os.getloadavg()],
        }
        data["inputs"] = {name: measure(binary, paths[name]) for name in names}
        data["power"].append(fmt_cost.power())
        data["loadavg"].append(os.getloadavg())
    report(data["inputs"])
    pathlib.Path(arguments.output).write_text(json.dumps(data) + "\n")


if __name__ == "__main__":
    main()
