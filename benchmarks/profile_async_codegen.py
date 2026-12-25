#!/usr/bin/env python3
"""Profile source and LLVM growth for fixed async source shapes."""

from __future__ import annotations

import argparse
import gzip
import hashlib
import json
import os
import platform
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time
from datetime import datetime, timezone

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from benchmarks.measure_cli import compiler_source_hash, measure_command, repository_revision


DEFAULT_SIZES = (1, 2, 4, 8, 16, 24, 32, 48, 64)
WORKLOADS = (
    "sync_unrolled",
    "async_no_await",
    "await_sequential",
    "await_loop",
    "taskgroup_await_all",
    "taskgroup_async_child_await_all",
    "taskgroup_nested",
    "owned_cleanup",
    "throws_cleanup",
)


def source_for(size: int, workload: str) -> str:
    if size < 1 or workload not in WORKLOADS:
        raise ValueError("size must be positive and workload must be supported")
    if workload == "sync_unrolled":
        statements = "\n".join(
            f"    const value_{i} = {i}\n    total = total + value_{i}"
            for i in range(1, size + 1)
        )
        return f"fn main() {{\n    var total = 0\n{statements}\n    print(total)\n}}\n"

    leaf = "async fn leaf(value: copy Int) -> Int { return value }\n"
    if workload == "async_no_await":
        children = "\n".join(
            f"        async const child_{i} = leaf({i})" for i in range(1, size + 1)
        )
        return leaf + f"fn main() {{ taskgroup {{\n{children}\n}} }}\n"
    if workload == "await_sequential":
        awaits = "\n".join(
            f"    const value_{i} = await leaf({i})" for i in range(1, size + 1)
        )
        return leaf + (
            "async fn sequence() -> Int {\n"
            f"{awaits}\n    return {size}\n}}\n"
            "fn main() { taskgroup { print(await sequence()) } }\n"
        )
    if workload == "await_loop":
        return leaf + (
            "async fn sequence() -> Int {\n"
            "    var index = 1\n    var total = 0\n"
            f"    while index <= {size} {{\n"
            "        const value = await leaf(index)\n"
            "        total = total + value\n        index = index + 1\n"
            "    }\n    return total\n}\n"
            "fn main() { taskgroup { print(await sequence()) } }\n"
        )
    if workload == "taskgroup_await_all":
        children = "\n".join(
            f"        async const child_{i} = leaf({i})" for i in range(1, size + 1)
        )
        awaits = " + ".join(f"await child_{i}" for i in range(1, size + 1))
        return leaf + f"fn main() {{ taskgroup {{\n{children}\n        print({awaits})\n}} }}\n"
    if workload == "taskgroup_async_child_await_all":
        children = "\n".join(
            f"        async const request{i} = fetch({i})" for i in range(1, size + 1)
        )
        awaits = " + ".join(f"await request{i}" for i in range(1, size + 1))
        return (
            "async fn ready(value: copy Int) -> Int { return value }\n"
            "async fn fetch(id: copy Int) -> Int { return await ready(id) }\n"
            f"fn main() {{ taskgroup {{\n{children}\nprint({awaits})\n}} }}\n"
        )
    if workload == "taskgroup_nested":
        definitions = ["async fn nested_0() -> Int { return 1 }\n"]
        for depth in range(1, size + 1):
            definitions.append(
                f"async fn nested_{depth}() -> Int {{\n"
                "    taskgroup {\n"
                f"        async const child = nested_{depth - 1}()\n"
                "        print(await child)\n"
                "    }\n"
                "    return 1\n}\n"
            )
        return "".join(definitions) + (
            "fn main() { taskgroup {\n"
            f"    async const root = nested_{size}()\n"
            "    print(await root)\n"
            "} }\n"
        )
    if workload == "owned_cleanup":
        children = "\n".join(
            f'        async const child_{i} = owned("value-{i}")' for i in range(1, size + 1)
        )
        awaits = " + ".join(f"await child_{i}" for i in range(1, size + 1))
        return (
            'async fn owned(value: copy String) -> Int { return 1 }\n'
            f"fn main() {{ taskgroup {{\n{children}\n        print({awaits})\n}} }}\n"
        )

    children = "\n".join(
        f"        async const child_{i} = fallible({str(i == size).lower()})"
        for i in range(1, size + 1)
    )
    awaits = " + ".join(f"try await child_{i}" for i in range(1, size + 1))
    return (
        "enum Failure { case failed }\n"
        "async fn fallible(fail: copy Bool) throws Failure -> Int {\n"
        "    if fail { throw Failure.failed() }\n    return 1\n}\n"
        "fn main() { do { taskgroup {\n"
        f"{children}\n        print({awaits})\n"
        "} } catch error { print(0) } }\n"
    )


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def parse_profile_stages(stderr: str) -> dict[str, int]:
    stages: dict[str, int] = {}
    for line in stderr.splitlines():
        if not line.startswith("ASHE_PROFILE_STAGE\t"):
            continue
        _, name, elapsed = line.split("\t", maxsplit=2)
        if name in stages:
            raise RuntimeError(f"duplicate compiler profiling stage: {name}")
        stages[name] = int(elapsed)
    return stages


def expected_stdout(size: int, workload: str) -> str:
    if workload == "sync_unrolled":
        return f"{size * (size + 1) // 2}\n"
    if workload == "async_no_await":
        return ""
    if workload == "await_sequential":
        return f"{size}\n"
    if workload == "await_loop":
        return f"{size * (size + 1) // 2}\n"
    if workload in ("taskgroup_await_all", "taskgroup_async_child_await_all", "owned_cleanup"):
        total = size * (size + 1) // 2 if workload != "owned_cleanup" else size
        return f"{total}\n"
    if workload == "taskgroup_nested":
        return "1\n" * (size + 1)
    return "0\n"


def llvm_counts(llvm: bytes) -> dict[str, int]:
    text = llvm.decode("utf-8")
    blocks = re.findall(r"(?m)^\s*[A-Za-z0-9$._-]+:\s*(?:;.*)?$", text)
    instruction_lines = re.findall(
        r"(?m)^  (?! )(?:(?:%[-A-Za-z$._0-9]+|%\"[^\"]+\")\s*=\s*)?[a-z][a-z0-9.]*\b",
        text,
    )
    return {
        "functions": text.count("\ndefine ") + text.startswith("define "),
        "blocks": len(blocks),
        "instructions": len(instruction_lines),
        "suspend_points": text.count("@llvm.coro.suspend"),
        "await_cancel_labels": text.count("await.cancel"),
        "taskgroup_cancel_labels": text.count("taskgroup.cancel"),
        "temporary_assignments": len(re.findall(r"(?m)^\s{2,}%[-A-Za-z$._0-9]+\s*=", text)),
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=ROOT / "target/debug/ashe")
    parser.add_argument(
        "--emitter", type=Path, default=ROOT / "target/debug/examples/emit_llvm_fixture"
    )
    parser.add_argument("--sizes", default=",".join(map(str, DEFAULT_SIZES)))
    parser.add_argument("--workloads", default=",".join(WORKLOADS))
    parser.add_argument("--repeats", type=int, default=5)
    parser.add_argument("--clang-profile-size", type=int)
    parser.add_argument("--clang", default="clang")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    sizes = tuple(int(item) for item in args.sizes.split(","))
    workloads = tuple(args.workloads.split(","))
    if tuple(sorted(set(sizes))) != sizes or any(size < 1 for size in sizes):
        parser.error("sizes must be positive, unique, and increasing")
    if not workloads or any(workload not in WORKLOADS for workload in workloads):
        parser.error("unknown workload")
    if args.repeats < 1:
        parser.error("repeats must be positive")
    if args.clang_profile_size is not None and (
        args.clang_profile_size not in sizes or "taskgroup_async_child_await_all" not in workloads
    ):
        parser.error("Clang profiling requires a selected taskgroup_async_child_await_all case")
    if not args.binary.is_file() or not args.emitter.is_file():
        parser.error("build ashe and the emit_llvm_fixture example first")
    clang_path = shutil.which(args.clang)
    if clang_path is None:
        parser.error(f"Clang executable not found: {args.clang}")
    clang_path = os.path.abspath(clang_path)
    records = []
    with tempfile.TemporaryDirectory(prefix="ashe-async-codegen-") as temporary:
        directory = Path(temporary)
        # The native CLI invokes the literal name clang, even for --clang clang-22.
        (directory / "clang").symlink_to(clang_path)
        tool_env = os.environ.copy()
        tool_env["PATH"] = os.pathsep.join((temporary, str(Path(clang_path).parent), tool_env["PATH"]))
        verification_env = tool_env.copy()
        verification_env.pop("ASHE_PROFILE_TIMINGS", None)
        case_files = {}
        for workload in workloads:
            for size in sizes:
                source = source_for(size, workload)
                source_path = directory / f"{workload}-{size}.ashe"
                llvm_path = directory / f"{workload}-{size}.ll"
                source_bytes = source.encode()
                source_path.write_bytes(source_bytes)
                source_path.with_suffix(".stdout").write_text(
                    expected_stdout(size, workload), encoding="utf-8"
                )
                expected = source_path.with_suffix(".stdout").read_bytes()
                run = subprocess.run(
                    [str(args.binary.resolve()), "run", str(source_path)],
                    capture_output=True, env=verification_env, timeout=1800,
                )
                if (run.returncode or run.stdout != expected or run.stderr
                        or source_path.read_bytes() != source_bytes):
                    raise RuntimeError(
                        f"{workload}/{size} failed exact-output run verification: "
                        f"status={run.returncode} stdout={run.stdout!r} "
                        f"expected={expected!r} stderr={run.stderr!r}"
                    )
                emit_environment = tool_env.copy()
                emit_environment["ASHE_PROFILE_TIMINGS"] = "1"
                emit_started = time.perf_counter_ns()
                emitted = subprocess.run(
                    [str(args.emitter.resolve()), str(source_path)],
                    capture_output=True,
                    check=False,
                    env=emit_environment,
                )
                emit_wall_ns = time.perf_counter_ns() - emit_started
                if emitted.returncode:
                    raise RuntimeError(
                        f"{workload}/{size} failed to emit: "
                        + emitted.stderr.decode(errors="replace")
                    )
                llvm_path.write_bytes(emitted.stdout)
                llvm = emitted.stdout
                case_files[(workload, size)] = {
                    "workload": workload,
                    "size": size,
                    "source_path": source_path,
                    "validation": {"command": "ashe run", "profile": "CLI default",
                                   "source_sha256": sha256(source_bytes),
                                   "stdout_sha256": sha256(run.stdout)},
                    "source_bytes": len(source_bytes),
                    "source_sha256": sha256(source_bytes),
                    "generated_bindings": size if workload != "sync_unrolled" else size,
                    "generated_awaits": source.count("await "),
                    "llvm_bytes": len(llvm),
                    "llvm_sha256": sha256(llvm),
                    "llvm": llvm_counts(llvm),
                    "emitter_process_wall_ns": emit_wall_ns,
                    "emitter_stages_ns": parse_profile_stages(
                        emitted.stderr.decode(errors="replace")
                    ),
                }

        samples = {case: [] for case in case_files}
        sample_order = []
        cases = list(case_files)
        profile_env = tool_env.copy()
        profile_env["ASHE_PROFILE_TIMINGS"] = "1"
        for round_index in range(args.repeats):
            order = cases if round_index % 2 == 0 else list(reversed(cases))
            sample_order.append([f"{workload}:{size}" for workload, size in order])
            for workload, size in order:
                source_path = case_files[(workload, size)]["source_path"]
                profiled = measure_command(
                    [str(args.binary.resolve()), "check", str(source_path)], env=profile_env
                )
                if sha256(source_path.read_bytes()) != case_files[(workload, size)]["source_sha256"]:
                    raise RuntimeError(f"{workload}/{size} source changed after validation")
                if profiled["returncode"]:
                    raise RuntimeError(
                        profiled["stderr"] or profiled["stdout"] or "profile failed"
                    )
                stages = parse_profile_stages(str(profiled["stderr"]))
                if not stages:
                    raise RuntimeError(f"no compiler stage profile for {workload}/{size}")
                samples[(workload, size)].append(
                    {
                        "elapsed_seconds": profiled["elapsed_seconds"],
                        "peak_rss_bytes": profiled["peak_rss_bytes"],
                        "compiler_stages_ns": stages,
                    }
                )

        for case, record in case_files.items():
            record["compiler_profile_samples"] = samples[case]
            del record["source_path"]
            records.append(record)

        clang_profile = None
        if args.clang_profile_size is not None:
            size = args.clang_profile_size
            workload = "taskgroup_async_child_await_all"
            source_path = directory / f"{workload}-{size}.ashe"
            llvm_path = directory / f"{workload}-{size}.ll"
            case = case_files[(workload, size)]
            if (sha256(source_path.read_bytes()) != case["source_sha256"]
                    or sha256(llvm_path.read_bytes()) != case["llvm_sha256"]):
                raise RuntimeError("Clang input changed since validation")
            optimized_path = directory / f"{workload}-{size}.optimized.ll"
            report = subprocess.run(
                [clang_path, "-O2", "-ftime-report=per-pass", "-Wno-override-module", "-S", "-emit-llvm", "-x", "ir", str(llvm_path), "-o", str(optimized_path)],
                capture_output=True,
                text=True,
                check=True,
            )
            raw_path = args.output.with_suffix(".clang-time-report.txt.gz")
            raw_path.parent.mkdir(parents=True, exist_ok=True)
            raw = report.stderr.encode()
            raw_path.write_bytes(gzip.compress(raw, mtime=0))
            clang_profile = {
                "workload": workload,
                "size": size,
                "llvm_bytes": case["llvm_bytes"],
                "llvm_sha256": sha256(llvm_path.read_bytes()),
                "optimized_llvm_bytes": optimized_path.stat().st_size,
                "optimized_llvm_sha256": sha256(optimized_path.read_bytes()),
                "optimized_llvm": llvm_counts(optimized_path.read_bytes()),
                "raw_report": raw_path.name,
                "raw_report_sha256": sha256(raw),
                "clang": subprocess.check_output(
                    [clang_path, "--version"], text=True
                ).splitlines()[0],
            }

    result = {
        "benchmark": "async code generation growth diagnostic",
        "captured_at_utc": datetime.now(timezone.utc).isoformat(),
        "source_commit": repository_revision(ROOT),
        "working_tree_dirty": bool(
            subprocess.check_output(["git", "status", "--porcelain"], cwd=ROOT, text=True).strip()
        ),
        "host": {
            "platform": platform.platform(),
            "machine": platform.machine(),
            "python": platform.python_version(),
        },
        "inputs": {
            "compiler_source_sha256": compiler_source_hash(ROOT),
            "cli_sha256": sha256(args.binary.read_bytes()),
            "emitter_sha256": sha256(args.emitter.read_bytes()),
            "harness_sha256": sha256(Path(__file__).read_bytes()),
            "harness_test_sha256": sha256(Path(__file__).with_name("test_profile_async_codegen.py").read_bytes()),
        },
        "toolchain": {
            "rustc": subprocess.check_output(["rustc", "--version"], cwd=ROOT, text=True).strip(),
            "clang": subprocess.check_output([clang_path, "--version"], cwd=ROOT, text=True).splitlines()[0],
        },
        "method": {
            "phase_profile": "existing ashe check profiler for lexer, parser, semantics and IR lowering; instrumented internal emitter example for LLVM emission",
            "parse_notes": "CLI lexer and parser timings are separate; IR lowering includes specialization; emitter timings exclude subprocess startup except emitter_process_wall_ns",
            "llvm_counts": "functions, basic blocks and instruction lines are counted from the emitted textual LLVM module",
            "runtime": "not measured; existing timer and HTTP results remain separate end-to-end evidence",
            "sample_order": sample_order,
            "clang_profile": clang_profile,
        },
        "records": records,
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
