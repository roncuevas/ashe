#!/usr/bin/env python3
"""Follow-up controls for roadmap unit A2. Linux only; run after the baseline.

`control`    times a few cases with both compilers, interleaved.
`compare`    captures the LLVM IR of every baseline case from two compilers.
`intervene`  compiles the generated IR, and edited copies of it, with clang.
`passes`     attributes the release compile time left after sharing the tails.
`extend`     builds the async series past the baseline sizes, under limits.

The edits are diagnostic counterfactuals on emitted IR. They are not a compiler
change and not a cleanup design.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import random
import re
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from benchmarks import cleanup_fixtures as fixtures  # noqa: E402
from benchmarks import measure_cleanup_scaling as baseline  # noqa: E402
from benchmarks.measure_cli import measure_command  # noqa: E402

CAPTURE_ONLY = """#!{python}
import shutil, sys
for a in sys.argv[1:]:
    if a.endswith(".ll"):
        shutil.copy(a, {keep!r})
sys.exit(1)
"""
INTERVENTIONS = (
    ("async_call_int", 100, 3), ("async_call_int", 200, 3), ("async_try_int", 200, 3),
    ("async_try_owned", 100, 3), ("async_try_owned", 200, 2),
)
CONTROL_CASES = (
    ("sync_try_owned", 200, "release"), ("async_call_int", 100, "debug"),
    ("async_call_int", 100, "release"), ("async_try_owned", 100, "debug"),
)
CONTROL_REPEATS = 7
EXTENDED_SIZES = (250, 300, 400)
EXTENDED_WORKLOADS = ("async_call_int", "async_try_int", "async_try_owned")
CANCEL_LABEL = re.compile(r"await\.cleanup\.\d+")


def share_cancel_tails(ir: str) -> str:
    """Send every await cancellation edge to the function's last cleanup tail.

    Each tail drops the temporaries registered so far, behind live flags that
    start false, so the longest tail is correct on every earlier edge. The
    shorter tails become unreachable and are removed.
    """
    out: list[str] = []
    for function in re.split(r"(?m)^(?=define )", ir):
        labels = re.findall(rf"(?m)^({CANCEL_LABEL.pattern}):", function)
        if len(labels) < 2:
            out.append(function)
            continue
        kept, lines, skipping = labels[-1], [], False
        for line in function.split("\n"):
            label = line.split(":")[0]
            if CANCEL_LABEL.fullmatch(label) and line.startswith(label + ":"):
                skipping = label != kept
            if not skipping:
                lines.append(re.sub(rf"label %{CANCEL_LABEL.pattern}\b", f"label %{kept}", line))
            elif re.match(r"\s*br label %async\.final", line):
                skipping = False
        out.append("\n".join(lines))
    return "".join(out)


def strip_debug(ir: str) -> str:
    """Remove every debug location, record and metadata node."""
    lines = [
        re.sub(r",? !dbg !\d+", "", line) for line in ir.split("\n")
        if not line.startswith("!") and "llvm.dbg" not in line and "#dbg_" not in line
    ]
    return "\n".join(lines)


VARIANTS = {
    "original": lambda ir: ir,
    "shared_cancel_tail": share_cancel_tails,
    "no_debug_info": strip_debug,
}


def emit(log, kind: str, record: dict) -> None:
    log.write(json.dumps({"type": kind, **record}, separators=(",", ":")) + "\n")
    log.flush()


def capture_ir(binary: Path, directory: Path, source: str, flags: list[str]) -> bytes:
    """The IR `binary` hands to clang, without compiling it."""
    wrapper, captured = directory / "clang", directory / "captured.ll"
    wrapper.write_text(CAPTURE_ONLY.format(python=sys.executable, keep=str(captured)))
    wrapper.chmod(0o755)
    (directory / "program.ashe").write_text(source)
    captured.unlink(missing_ok=True)
    subprocess.run(
        [str(binary), "build", str(directory / "program.ashe"), "-o", str(directory / "program"), *flags],
        env=dict(os.environ, PATH=f"{directory}{os.pathsep}{os.environ['PATH']}"),
        capture_output=True, timeout=120,
    )
    return captured.read_bytes()


def compare(args, log, work: Path) -> None:
    for case in baseline.specs():
        source, _ = fixtures.fixture(case["workload"], case["size"], case["live"])
        flags = baseline.PROFILES[case["profile"]][1]
        hashes = [
            hashlib.sha256(capture_ir(binary, work, source, flags)).hexdigest()
            for binary in (args.binary, args.other)
        ]
        emit(log, "ir", dict(case, base=hashes[0], other=hashes[1], identical=hashes[0] == hashes[1]))


def control(args, log, work: Path) -> None:
    generator = random.Random(args.seed)
    jobs = [
        (case, label, binary)
        for case in CONTROL_CASES
        for label, binary in (("base", args.binary), ("other", args.other))
    ]
    for round_index in range(CONTROL_REPEATS):
        generator.shuffle(jobs)
        for (workload, size, profile), label, binary in jobs:
            source, expected = fixtures.fixture(workload, size)
            (work / "program.ashe").write_text(source)
            output = work / "program"
            output.unlink(missing_ok=True)
            record = baseline.limited_build(
                args,
                [str(binary), "build", str(work / "program.ashe"), "-o", str(output),
                 *baseline.PROFILES[profile][1]],
                dict(os.environ, ASHE_PROFILE_TIMINGS="1"))
            if record["status"] == "ok":
                record.update(baseline.run_exact(output, expected))
            emit(log, "control", dict(
                record, compiler=label, workload=workload, size=size, profile=profile,
                round=round_index))


def intervene(args, log, work: Path) -> None:
    jobs = []
    for workload, size, repeats in INTERVENTIONS:
        source, expected = fixtures.fixture(workload, size)
        ir = capture_ir(args.binary, work, source, []).decode()
        for variant, edit in VARIANTS.items():
            path = work / f"{workload}-{size}-{variant}.ll"
            path.write_text(edit(ir))
            identity = {"workload": workload, "size": size, "variant": variant}
            emit(log, "variant", dict(identity, **fixtures.ir_metrics(path.read_bytes())))
            for optimization in ("-O0", "-O2"):
                jobs.append((dict(identity, optimization=optimization), path, expected, repeats))
    generator = random.Random(args.seed)
    censored = set()
    for round_index in range(max(job[3] for job in jobs)):
        order = [job for job in jobs if round_index < job[3]]
        generator.shuffle(order)
        for identity, path, expected, _ in order:
            key = tuple(identity.values())
            if key in censored:
                continue
            object_file = work / "program.o"
            record = baseline.limited_build(
                args, ["clang", identity["optimization"], "-Wno-override-module", "-x", "ir",
                       "-c", str(path), "-o", str(object_file)], dict(os.environ))
            del record["stages_ns"]
            emit(log, "compile", dict(identity, round=round_index, **record))
            if record["status"] != "ok":
                censored.add(key)


def verify_variants(args, log, work: Path) -> None:
    """Each edited IR must still link with the runtime and print the same output."""
    for workload in EXTENDED_WORKLOADS:
        source, expected = fixtures.fixture(workload, 25)
        directory = work / workload
        directory.mkdir()
        wrapper = directory / "clang"
        wrapper.write_text(
            f"#!{sys.executable}\nimport json, os, shutil, sys\n"
            "for a in sys.argv[1:]:\n"
            "    if a.endswith('.ll'):\n"
            f"        shutil.copy(a, {str(directory / 'build.ll')!r})\n"
            "    if a.endswith(('.c', '.a')):\n"
            f"        shutil.copy(a, {str(directory)!r})\n"
            f"json.dump(sys.argv[1:], open({str(directory / 'argv.json')!r}, 'w'))\n"
            f"os.execv({shutil.which('clang')!r}, ['clang'] + sys.argv[1:])\n")
        wrapper.chmod(0o755)
        (directory / "program.ashe").write_text(source)
        subprocess.run(
            [str(args.binary), "build", str(directory / "program.ashe"), "-o", str(directory / "program")],
            env=dict(os.environ, PATH=f"{directory}{os.pathsep}{os.environ['PATH']}"),
            check=True, capture_output=True, timeout=300)
        arguments = json.loads((directory / "argv.json").read_text())
        ir = (directory / "build.ll").read_text()
        for variant, edit in VARIANTS.items():
            (directory / "variant.ll").write_text(edit(ir))
            command = [
                str(directory / "variant.ll") if a.endswith(".ll")
                else str(directory / Path(a).name) if a.endswith((".c", ".a")) else a
                for a in arguments
            ]
            command[command.index("-o") + 1] = str(directory / "variant")
            subprocess.run(["clang", *command], check=True, capture_output=True, timeout=300)
            done = subprocess.run([str(directory / "variant")], capture_output=True, timeout=60)
            ok = done.returncode == 0 and done.stdout == expected.encode() and not done.stderr
            emit(log, "behavior", {"workload": workload, "size": 25, "variant": variant, "ok": ok})


def passes(args, log, work: Path) -> None:
    """LLVM pass times for original and shared-tail IR, and with the scheduler off."""
    for workload in ("async_call_int", "async_try_owned"):
        for size in (50, 100, 200):
            source, _ = fixtures.fixture(workload, size)
            ir = capture_ir(args.binary, work, source, []).decode()
            for variant in ("original", "shared_cancel_tail"):
                path = work / f"{variant}.ll"
                path.write_text(VARIANTS[variant](ir))
                for scheduler, extra in (("default", []), ("no_misched", ["-mllvm", "-enable-misched=false"])):
                    done = measure_command(
                        ["timeout", "-k", "5", str(args.time_limit), "clang", "-O2", "-ftime-report", *extra,
                         "-Wno-override-module", "-x", "ir", "-c", str(path), "-o", str(work / "program.o")])
                    emit(log, "passes", {
                        "workload": workload, "size": size, "variant": variant, "scheduler": scheduler,
                        "returncode": done["returncode"], "conditions": baseline.conditions(),
                        "build_seconds": done["elapsed_seconds"],
                        "passes_seconds": baseline.time_report(done["stderr"]),
                    })


def extend(args, log, work: Path) -> None:
    for workload in EXTENDED_WORKLOADS:
        for profile, (_, flags) in baseline.PROFILES.items():
            for size in EXTENDED_SIZES:
                source, expected = fixtures.fixture(workload, size)
                (work / "program.ashe").write_text(source)
                output = work / "program"
                output.unlink(missing_ok=True)
                record = baseline.limited_build(
                    args,
                    [str(args.binary), "build", str(work / "program.ashe"), "-o", str(output), *flags],
                    dict(os.environ, ASHE_PROFILE_TIMINGS="1"))
                if record["status"] == "ok":
                    record.update(baseline.run_exact(output, expected))
                ir = capture_ir(args.binary, work, source, flags)
                emit(log, "extended", dict(
                    record, workload=workload, size=size, profile=profile,
                    llvm=fixtures.ir_metrics(ir)))
                if record["status"] != "ok":
                    break


COMMANDS = {"control": control, "compare": compare, "intervene": intervene, "verify": verify_variants, "passes": passes,
            "extend": extend}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=COMMANDS)
    parser.add_argument("--binary", type=Path, default=ROOT / "target" / "release" / "ashe")
    parser.add_argument("--other", type=Path, help="second compiler, for compare")
    parser.add_argument("--time-limit", type=int, default=600, help="seconds per build")
    parser.add_argument("--process-memory-gib", type=int, default=5)
    parser.add_argument("--seed", type=int, default=2)
    parser.add_argument("--source-commit", required=True)
    parser.add_argument("--other-commit")
    parser.add_argument("--host-label", required=True)
    parser.add_argument("--output", type=Path, required=True, help="new .jsonl file")
    args = parser.parse_args()
    if sys.platform != "linux":
        parser.error("this experiment characterizes Linux only")
    limit = baseline.memory_events() and (baseline.CGROUP / "memory.max").read_text().strip()
    if not limit or limit == "max":
        parser.error("run inside a memory-limited cgroup, so an OOM cannot reach the whole machine")
    if args.command in ("compare", "control") and not (args.other and args.other_commit):
        parser.error(f"{args.command} needs --other and --other-commit")
    if args.other:
        args.other = args.other.resolve()
    args.binary = args.binary.resolve()
    with tempfile.TemporaryDirectory(prefix="ashe-a2-") as temporary, args.output.open("x") as log:
        meta = baseline.metadata(args)
        meta["method"].pop("repeats")
        if args.other:
            meta["other"] = {
                "source_commit": args.other_commit,
                "compiler_binary_sha256": hashlib.sha256(args.other.read_bytes()).hexdigest(),
            }
        meta["probe_sha256"] = hashlib.sha256(Path(__file__).read_bytes()).hexdigest()
        emit(log, "meta", meta)
        COMMANDS[args.command](args, log, Path(temporary))
        emit(log, "end", {"cgroup_memory_events": baseline.memory_events(), "conditions": baseline.conditions()})
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
