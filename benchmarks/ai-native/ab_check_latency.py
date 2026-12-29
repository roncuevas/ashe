#!/usr/bin/env python3
"""Interleaved A/B latency of an `ashe` command for two binaries.

Per round and per workload class, both binaries run back to back; the order
alternates each round to cancel position effects. Reports p50/p95 per binary,
peak RSS, and a 95% bootstrap interval for the median paired difference
(candidate minus baseline). Each report records the SHA-256 of both binaries,
the repository revision and the host, so a result can be tied to its inputs.

For `run`, `references`, `references-position`, `types` and `context` the
expected output is the baseline's, and both binaries must print it byte for
byte. The queries ask about the first declaration `symbols` lists.
`--large-modules` grows the large class to see how costs scale, and
`--hub-users N` measures one package whose first declaration N others use.

`--baseline-command` runs the baseline side with another query, to compare two
commands of one build (`context` against `references`); each side must then
repeat its own first output.

Usage:
  ab_check_latency.py --baseline BIN --candidate BIN --output OUT.json
                      [--command NAME] [--baseline-command NAME]
                      [--large-modules N] [--hub-users N] [--same-binary]
                      [--warmup 5] [--repeats 60]
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import random
import shutil
import statistics
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
BENCH = HERE.parent
ROOT = BENCH.parent

import sys  # noqa: E402

sys.path.insert(0, str(BENCH))
sys.path.insert(0, str(HERE))
import measure_cli  # noqa: E402
import measure_check_latency as mcl  # noqa: E402
import measure_symbols  # noqa: E402


def bootstrap_median_ci(values: list[float], iterations: int = 10000, seed: int = 20261225):
    rng = random.Random(seed)
    n = len(values)
    medians = sorted(statistics.median(rng.choices(values, k=n)) for _ in range(iterations))
    return medians[int(0.025 * iterations)], medians[int(0.975 * iterations)]


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


QUERIES = ("references", "references-position", "types", "context")
# Larger than any fixture's context, so `context` returns everything.
CONTEXT_BUDGET = 100_000_000
COMMANDS = ("check", "build", "run", "symbols", *QUERIES)


def query_command(binary: str, command: str, target: Path, symbol: dict) -> list[str]:
    """The query `command` about one record of the `symbols` document."""
    if command == "context":
        return [binary, "context", "--format", "json", str(target),
                "--symbol", symbol["id"], "--budget", str(CONTEXT_BUDGET)]
    if command == "types":
        return [binary, "types", "--format", "json", str(target), "--file", symbol["file"]]
    argv = [binary, "references", "--format", "json", str(target)]
    if command == "references":
        return [*argv, "--symbol", symbol["id"]]
    # A position may name a local, so it takes the analyzer's recording path.
    source = (target / symbol["file"]).read_bytes()
    offset = source.index(symbol["name"].encode(), symbol["range"]["start"])
    return [*argv, "--file", symbol["file"], "--offset", str(offset)]


def hub_project(users: int) -> dict[str, str]:
    """A package whose first declaration `users` functions call."""
    lines = ["fn hub(_ n: copy Int) -> Int { return n }"]
    lines += [f"fn user{i}() -> Int {{ return hub({i}) }}" for i in range(users)]
    lines.append("fn main() { print(user0()) }")
    return {
        "Package.ashe": 'package "Hub" {\n    version "0.1.0"\n}\n',
        "Sources/main.ashe": "\n".join(lines) + "\n",
    }


def stdout_of(command: list[str]) -> str:
    measurement = measure_cli.measure_command(command)
    measure_cli.require_success(measurement, command)
    return str(measurement["stdout"])


def binary_hashes(binaries: dict[str, Path], same_binary: bool) -> dict[str, str]:
    """SHA-256 of both binaries, refusing a comparison that is not what it says.

    Two equal binaries are a control (A/A, or two commands of one build) and must
    be declared with `--same-binary`; otherwise they are a build mistake.
    """
    hashes = {label: sha256_file(path) for label, path in binaries.items()}
    equal = hashes["baseline"] == hashes["candidate"]
    if equal and not same_binary:
        raise ValueError("baseline and candidate are the same binary; "
                         "pass --same-binary for an intended A/A control")
    if same_binary and not equal:
        raise ValueError("--same-binary was passed, but the binaries differ")
    return hashes


def main(argv: list[str] | None = None) -> int:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--baseline", type=Path, required=True)
    p.add_argument("--candidate", type=Path, required=True)
    p.add_argument("--command", choices=COMMANDS, default="check")
    p.add_argument("--baseline-command", choices=QUERIES)
    p.add_argument("--large-modules", type=int, default=mcl.LARGE_MODULES)
    p.add_argument("--hub-users", type=int, default=0)
    p.add_argument("--warmup", type=int, default=5)
    p.add_argument("--repeats", type=int, default=60)
    p.add_argument("--output", type=Path, required=True)
    p.add_argument("--same-binary", action="store_true",
                   help="the two binaries are intentionally identical (A/A control)")
    a = p.parse_args(argv)
    if a.repeats < 1 or a.warmup < 0:
        p.error("--repeats must be at least 1 and --warmup at least 0")
    if a.baseline_command and a.command not in QUERIES:
        p.error("--baseline-command compares two queries")
    if a.hub_users and a.command not in QUERIES:
        p.error("--hub-users is for queries")
    commands = {"baseline": a.baseline_command or a.command, "candidate": a.command}
    for flag, path in (("--baseline", a.baseline), ("--candidate", a.candidate)):
        if not path.is_file():
            p.error(f"{flag} is not a file: {path}")
    binaries = {"baseline": a.baseline.resolve(), "candidate": a.candidate.resolve()}
    try:
        hashes = binary_hashes(binaries, a.same_binary)
    except ValueError as error:
        p.error(str(error))

    with tempfile.TemporaryDirectory(prefix="ashe-ab-") as d:
        work = Path(d)
        large = mcl.write_files(work / "large", mcl.generated_large_project(a.large_modules))
        small = work / "small" / mcl.SMALL.name
        small.parent.mkdir()
        shutil.copyfile(mcl.SMALL, small)
        medium = work / "medium"
        shutil.copytree(mcl.MEDIUM, medium, ignore=shutil.ignore_patterns(".ashe"))
        classes = {"small": small, "medium": medium, "large": large}
        if a.hub_users:
            classes = {"hub": mcl.write_files(work / "hub", hub_project(a.hub_users))}
        expected: dict[str, bytes] = {}
        if a.command == "symbols":
            # `symbols` reads packages only; the expected documents do not come
            # from the binaries under test.
            package = work / "small-package"
            mcl.write_files(package, {
                "Package.ashe": 'package "SmallSymbols" {\n    version "0.1.0"\n}\n',
                "Sources/main.ashe": mcl.SMALL.read_text(),
            })
            classes["small"] = package
            expected = measure_symbols.expected_outputs()
            if a.large_modules != mcl.LARGE_MODULES:
                # The committed expected document is for the default size only.
                expected["large"] = stdout_of(
                    measure_symbols.symbols_command(binaries["baseline"], large)
                ).encode()
            for name, target in classes.items():
                for binary in binaries.values():
                    measure_symbols.verify(binary, target, expected[name])
        elif a.command in QUERIES and not a.hub_users:
            package = work / "small-package"
            mcl.write_files(package, {
                "Package.ashe": 'package "SmallQueries" {\n    version "0.1.0"\n}\n',
                "Sources/main.ashe": mcl.SMALL.read_text(),
            })
            classes["small"] = package
        elif a.command == "run" or a.command in QUERIES:
            pass  # The expected output is the baseline's, taken below.
        else:
            for target in classes.values():
                for binary in binaries.values():
                    mcl.verify_class(binary, target, None)

        asked: dict[str, dict] = {}
        if a.command in QUERIES:
            for name, target in classes.items():
                listing = stdout_of([str(binaries["baseline"]), "symbols", "--format", "json", str(target)])
                asked[name] = json.loads(listing)["symbols"][0]

        def invocation(label: str, name: str, target: Path) -> tuple[list[str], str]:
            binary = str(binaries[label])
            if a.command in QUERIES:
                return (query_command(binary, commands[label], target, asked[name]),
                        expected[label, name])
            if a.command == "run":
                return [binary, "run", str(target)], expected[label, name]
            if a.command == "symbols":
                return measure_symbols.symbols_command(binaries[label], target), expected[name].decode()
            if a.command == "build":
                output = work / f"built-{name}-{label}"
                return [binary, "build", str(target), "-o", str(output)], f"Built {output}\n"
            return [binary, "check", str(target)], f"Checked {target}\n"

        if a.command == "run" or a.command in QUERIES:
            for name, target in classes.items():
                # Two commands each repeat their own output; otherwise the
                # candidate must print the baseline's.
                own = {}
                for label in binaries:
                    expected[label, name] = ""
                    own[label] = stdout_of(invocation(label, name, target)[0])
                for label in binaries:
                    same_command = commands["baseline"] == commands["candidate"]
                    expected[label, name] = own["baseline" if same_command else label]

        pairs: dict[str, list[float]] = {name: [] for name in classes}
        rss_pairs: dict[str, list[float]] = {name: [] for name in classes}
        samples: dict[str, dict[str, list[dict]]] = {
            name: {"baseline": [], "candidate": []} for name in classes
        }
        load_before = list(os.getloadavg())
        for r in range(a.warmup + a.repeats):
            order = ["baseline", "candidate"] if r % 2 == 0 else ["candidate", "baseline"]
            for name, target in classes.items():
                times = {}
                for label in order:
                    cmd, stdout = invocation(label, name, target)
                    m = measure_cli.measure_command(cmd)
                    mcl.require_exact(m, cmd, stdout)
                    times[label] = m
                if r >= a.warmup:
                    samples[name]["baseline"].append(times["baseline"])
                    samples[name]["candidate"].append(times["candidate"])
                    pairs[name].append(
                        (times["candidate"]["elapsed_seconds"] - times["baseline"]["elapsed_seconds"]) * 1000
                    )
                    rss_pairs[name].append(
                        (times["candidate"]["peak_rss_bytes"] - times["baseline"]["peak_rss_bytes"])
                        / (1024 * 1024)
                    )

        report: dict = {
            "command": a.command,
            "baseline_command": commands["baseline"],
            "hub_users": a.hub_users,
            "large_modules": a.large_modules,
            "same_binary": a.same_binary,
            "loadavg_before_run": load_before,
            "repeats": a.repeats,
            "warmup": a.warmup,
            "provenance": {
                "repository_revision": measure_cli.repository_revision(ROOT),
                "host": platform.platform(),
                "machine": platform.machine(),
                "binaries": {label: {"path": str(path), "sha256": hashes[label]}
                             for label, path in binaries.items()},
            },
            "classes": {},
        }
        for name in classes:
            row: dict = {}
            for label in binaries:
                secs = [s["elapsed_seconds"] * 1000 for s in samples[name][label]]
                rss = [s["peak_rss_bytes"] / (1024 * 1024) for s in samples[name][label]]
                row[label] = {
                    "p50_ms": measure_cli.percentile(secs, 0.5),
                    "p95_ms": measure_cli.percentile(secs, 0.95),
                    "median_rss_mib": statistics.median(rss),
                    "p95_rss_mib": measure_cli.percentile(rss, 0.95),
                    "all_ms": [round(x, 3) for x in secs],
                    "all_rss_mib": [round(x, 3) for x in rss],
                }
            lo, hi = bootstrap_median_ci(pairs[name])
            row["paired_median_delta_ms"] = statistics.median(pairs[name])
            row["paired_median_delta_ci95_ms"] = [lo, hi]
            rss_lo, rss_hi = bootstrap_median_ci(rss_pairs[name])
            row["paired_median_rss_delta_mib"] = statistics.median(rss_pairs[name])
            row["paired_median_rss_delta_ci95_mib"] = [rss_lo, rss_hi]
            report["classes"][name] = row

    report["loadavg_after_run"] = list(os.getloadavg())
    a.output.write_text(json.dumps(report, indent=2) + "\n")
    for name, row in report["classes"].items():
        b, c = row["baseline"], row["candidate"]
        print(f"{name:7} base p50={b['p50_ms']:.2f} p95={b['p95_ms']:.2f} rss={b['median_rss_mib']:.2f} | "
              f"cand p50={c['p50_ms']:.2f} p95={c['p95_ms']:.2f} rss={c['median_rss_mib']:.2f} | "
              f"paired median delta={row['paired_median_delta_ms']:+.3f} ms "
              f"CI95=[{row['paired_median_delta_ci95_ms'][0]:+.3f},{row['paired_median_delta_ci95_ms'][1]:+.3f}] | "
              f"paired RSS delta={row['paired_median_rss_delta_mib']:+.3f} MiB "
              f"CI95=[{row['paired_median_rss_delta_ci95_mib'][0]:+.3f},{row['paired_median_rss_delta_ci95_mib'][1]:+.3f}]")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
