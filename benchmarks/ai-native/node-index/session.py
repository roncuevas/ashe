#!/usr/bin/env python3
"""One session of budgets B2 and B4 of AI-4C: `check` and the queries of a base
binary against a candidate. Latency is `ab_check_latency.py`, once as an A/A
control and once A/B; peak RSS is `uuid_memory.py`. Every run is kept.

Usage: session.py BASE CANDIDATE OUTPUT_DIR
"""

from __future__ import annotations

import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
HARNESS = HERE.parent
sys.path.insert(0, str(HARNESS))  # `-I` leaves the script's directory out
import ab_check_latency as ab  # noqa: E402
import measure_check_latency as mcl  # noqa: E402

# (name, command, extra arguments of ab_check_latency.py)
LATENCY = [
    ("check", "check", []),
    ("check-10x", "check", ["--large-modules", "800"]),
    ("references", "references", []),
    ("references-position", "references-position", []),
    ("context", "context", []),
    ("references-hub", "references", ["--hub-users", "4000"]),
    ("references-position-hub", "references-position", ["--hub-users", "4000"]),
    ("context-hub", "context", ["--hub-users", "4000"]),
]


def script(name: str, *arguments: str) -> None:
    subprocess.run([sys.executable, "-I", "-c",
                    f"import sys,runpy; sys.path[:0]=[{str(HARNESS)!r},{str(HARNESS.parent)!r}]; "
                    f"sys.argv=[{name!r}]+sys.argv[1:]; runpy.run_path({str(HARNESS / name)!r}, run_name='__main__')",
                    *arguments], check=True)


def memory_cases(base: Path, work: Path):
    """The same inputs as the latency runs, as `(name, ashe arguments)`."""
    small = work / "small" / mcl.SMALL.name
    small.parent.mkdir()
    shutil.copyfile(mcl.SMALL, small)
    medium = work / "medium"
    shutil.copytree(mcl.MEDIUM, medium, ignore=shutil.ignore_patterns(".ashe"))
    large = mcl.write_files(work / "large", mcl.generated_large_project())
    larger = mcl.write_files(work / "large-10x", mcl.generated_large_project(800))
    hub = mcl.write_files(work / "hub", ab.hub_project(4000))
    for name, target in (("small", small), ("medium", medium), ("large", large), ("large-10x", larger)):
        yield f"check-{name}", ["check", str(target)]
    for name, target in (("medium", medium), ("large", large), ("hub", hub)):
        listing = ab.stdout_of([str(base), "symbols", "--format", "json", str(target)])
        symbol = ab.json.loads(listing)["symbols"][0]
        for command in ("references", "references-position", "context"):
            yield f"{command}-{name}", ab.query_command(str(base), command, target, symbol)[1:]


def main() -> int:
    base, candidate, output = (Path(a).resolve() for a in sys.argv[1:4])
    output.mkdir(parents=True)
    print(f"load at start: {os.getloadavg()}", flush=True)
    with tempfile.TemporaryDirectory(prefix="ashe-4c-") as directory:
        work = Path(directory)
        same = work / "base-again"
        shutil.copy2(base, same)
        for name, command, extra in LATENCY:
            for label, other, flags in (("aa", same, ["--same-binary"]), ("ab", candidate, [])):
                print(f"=== latency {name} {label}, load {os.getloadavg()[0]:.1f}", flush=True)
                script("ab_check_latency.py", "--baseline", str(base), "--candidate", str(other),
                       "--command", command, *extra, *flags,
                       "--output", str(output / f"latency-{name}-{label}.json"))
        for name, arguments in memory_cases(base, work):
            print(f"=== memory {name}", flush=True)
            script("uuid_memory.py", "--baseline", str(base), "--candidate", str(candidate),
                   "--output", str(output / f"memory-{name}.json"), "--", *arguments)
    print(f"load at end: {os.getloadavg()}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
