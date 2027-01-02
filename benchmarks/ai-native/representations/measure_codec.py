#!/usr/bin/env python3
"""C9 and C10 of AI-5.2c (`docs/AI_NATIVE_AI5_2C_DESIGN.md`, section 7).

C9 counts the tokens of each form of every source that checks, and of the
instructions of each form. C10 compares, on the same program, one process of the
same binary reading the agent text (`check-agent`) with one reading the
canonical human source (`check-source`): wall time and peak memory, interleaved
and paired by round. Neither includes encoding, printing or code generation: both
run analysis and lowering with `--no-emit`.

Usage, with `benchmarks/requirements-tokenizers.txt` installed:
measure_codec.py --tool ashe-representations --output OUT.json
"""

from __future__ import annotations

import argparse
import hashlib
import json
import platform
import statistics
import subprocess
import sys
import tempfile
from datetime import datetime, timezone
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE.parent.parent))
sys.path.insert(0, str(HERE.parent / "simulation"))
import response_analysis  # noqa: E402
from measure_responses import run  # noqa: E402
from projects import SIZES, generate  # noqa: E402
from prompts import FORMS  # noqa: E402
from reps import REPO, tokenizers  # noqa: E402

BUDGET = 1.5
COMMANDS = {"human": "check-source", "agent": "check-agent"}


def text_of(tool: Path, command: str, path: Path) -> str | None:
    done = subprocess.run([str(tool), command, str(path)], capture_output=True, text=True)
    return done.stdout if done.returncode == 0 else None


def forms(tool: Path, path: Path, work: Path, name: str) -> dict[str, Path] | None:
    """The human, compact and agent files of a source, if it checks."""
    written = {}
    for form, command in (("human", "print"), ("minimal", "compact"), ("agent", "encode")):
        text = text_of(tool, command, path)
        if text is None:
            return None
        written[form] = work / f"{name}.{form}"
        written[form].write_text(text, encoding="utf-8")
    if text_of(tool, "check-source", written["human"]) is None:
        return None
    return written


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--tool", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--rounds", type=int, default=30)
    args = parser.parse_args()
    tool = args.tool.resolve()
    count = tokenizers()
    tracked = subprocess.run(["git", "-C", str(REPO), "ls-files", "*.ashe"], capture_output=True,
                             text=True, check=True).stdout.split()
    with tempfile.TemporaryDirectory() as directory:
        work = Path(directory)
        corpus, hashes = [], {}
        for number, name in enumerate(tracked):
            found = forms(tool, REPO / name, work, str(number))
            if found:
                corpus.append(found)
                hashes[name] = hashlib.sha256((REPO / name).read_bytes()).hexdigest()
        inputs = {"corpus": corpus}
        for label in ("L", "XL"):
            path = work / f"{label}.ashe"
            path.write_text(generate(SIZES[label]), encoding="utf-8")
            inputs[label] = [forms(tool, path, work, label)]
            assert inputs[label][0], f"{label} does not check"

        tokens = {}
        for label, files in inputs.items():
            tokens[label] = {
                form: {name: sum(f(file[key].read_text(encoding="utf-8")) for file in files)
                       for name, f in count.items()}
                for form, key in (("human", "human"), ("minimal", "minimal"), ("g1-complete", "agent"))}
        instructions = {form: {name: f(FORMS[form]) for name, f in count.items()}
                        for form in ("human", "minimal", "g1-complete")}

        timings = {label: {form: [] for form in COMMANDS} for label in inputs}
        for round_ in range(args.rounds):
            order = list(COMMANDS)[:: 1 if round_ % 2 == 0 else -1]
            for label, files in inputs.items():
                spent = {form: [0, 0] for form in COMMANDS}
                for file in files:
                    for form in order:
                        measured = run([str(tool), COMMANDS[form], str(file[form]), "--no-emit"])
                        if measured["stdout"]:
                            raise SystemExit(f"{label}: a check printed something")
                        spent[form][0] += measured["wall_ns"]
                        spent[form][1] = max(spent[form][1], measured["peak_rss"])
                for form, (wall, rss) in spent.items():
                    timings[label][form].append({"wall_ns": wall, "peak_rss": rss})

    measures = {}
    for label in inputs:
        for field in ("wall_ns", "peak_rss"):
            def ratio(at, label=label, field=field):
                value = {form: statistics.median(timings[label][form][i][field] for i in at)
                         for form in COMMANDS}
                return value["agent"] / value["human"]

            low, high = response_analysis.interval(ratio, args.rounds)
            verdict = "met" if high <= BUDGET else "exceeded" if low > BUDGET else "inconclusive"
            measures[f"{field} {label}"] = {
                "estimate": ratio(range(args.rounds)), "ci95": [low, high], "verdict": verdict,
                "p50": {form: statistics.median(s[field] for s in timings[label][form])
                        for form in COMMANDS}}
    report = {
        "captured": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "host": {"platform": platform.platform(), "machine": platform.machine()},
        "rustc": subprocess.run(["rustc", "--version"], capture_output=True, text=True).stdout.strip(),
        "tool_sha256": hashlib.sha256(tool.read_bytes()).hexdigest(),
        "budget": BUDGET, "rounds": args.rounds, "sources": hashes,
        "files": {label: len(files) for label, files in inputs.items()},
        "tokens": tokens, "instructions": instructions, "measures": measures, "timings": timings,
    }
    args.output.write_text(json.dumps(report, indent=1, sort_keys=True) + "\n", encoding="utf-8")
    for label, found in tokens.items():
        for form, counted in found.items():
            print(f"tokens {label} {form}: " + " ".join(
                f"{name} {n} ({100 * (n / found['human'][name] - 1):+.1f}%)" for name, n in counted.items()))
    for form, counted in instructions.items():
        print(f"instructions {form}: {counted}")
    for name, found in measures.items():
        print(f"{name}: {found['estimate']:.3f} [{found['ci95'][0]:.3f}, {found['ci95'][1]:.3f}] "
              f"{found['verdict']} p50 {found['p50']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
