#!/usr/bin/env python3
"""Instructions retired and peak memory footprint of `check`, `references` and
`context`, base against candidate, as `/usr/bin/time -l` reports them on macOS.

Supplementary evidence: it judges no budget. Instruction counts move little
with load, unlike times. Binaries alternate; the median of RUNS is kept.

Usage: counters.py BASE CANDIDATE OUTPUT.json
"""

from __future__ import annotations

import hashlib
import json
import re
import statistics
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))  # `-I` leaves the script's directory out
import ab_check_latency as ab  # noqa: E402
import measure_check_latency as mcl  # noqa: E402

RUNS = 7


def counters(command: list[str]) -> tuple[int, int, bytes]:
    result = subprocess.run(["/usr/bin/time", "-l", *command], check=True, capture_output=True)
    text = result.stderr.decode()
    instructions = int(re.search(r"(\d+)\s+instructions retired", text).group(1))
    footprint = int(re.search(r"(\d+)\s+peak memory footprint", text).group(1))
    return instructions, footprint, result.stdout


def main() -> int:
    base, candidate, output = (Path(a).resolve() for a in sys.argv[1:4])
    rows = {}
    with tempfile.TemporaryDirectory(prefix="ashe-counters-") as directory:
        work = Path(directory)
        large = mcl.write_files(work / "large", mcl.generated_large_project())
        hub = mcl.write_files(work / "hub", ab.hub_project(4000))
        cases = {"check-large": ["check", str(large)], "check-hub": ["check", str(hub)]}
        for name, target in (("large", large), ("hub", hub)):
            listing = ab.stdout_of([str(base), "symbols", "--format", "json", str(target)])
            symbol = json.loads(listing)["symbols"][0]
            for command in ("references", "references-position", "context"):
                cases[f"{command}-{name}"] = ab.query_command(str(base), command, target, symbol)[1:]
        for name, arguments in cases.items():
            samples = {"base": [], "candidate": []}
            said = set()
            for _ in range(RUNS):
                for side, binary in (("base", base), ("candidate", candidate)):
                    instructions, footprint, stdout = counters([str(binary), *arguments])
                    samples[side].append((instructions, footprint))
                    said.add(stdout)
            if len(said) != 1:
                raise RuntimeError(f"{name}: the two binaries do not print the same")
            row = {
                side: {
                    "instructions": statistics.median(s[0] for s in values),
                    "footprint": statistics.median(s[1] for s in values),
                    "all": values,
                }
                for side, values in samples.items()
            }
            rows[name] = row
            b, c = row["base"], row["candidate"]
            print(f"{name:26} instructions {b['instructions'] / 1e6:9.1f}M {100 * (c['instructions'] / b['instructions'] - 1):+6.2f}%"
                  f"  footprint {b['footprint'] / 1048576:7.2f} MiB {100 * (c['footprint'] / b['footprint'] - 1):+6.2f}%")
    output.write_text(json.dumps({
        "runs": RUNS,
        "binaries": {s: hashlib.sha256(p.read_bytes()).hexdigest() for s, p in (("base", base), ("candidate", candidate))},
        "cases": rows,
    }, indent=1) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
