#!/usr/bin/env python3
"""Run the instrumented Ashe -> LLVM -> C -> Rust -> Tokio scale consumer."""

from __future__ import annotations

import argparse
import datetime as dt
import hashlib
import json
import os
import platform
import random
import statistics
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TEST = "crates/ashe-cli/tests/tokio_scale.rs"
FIXTURE = "crates/ashe-cli/tests/fixtures/tokio_scale.c"
BRIDGE = "crates/ashe-cli/src/io_bridge.rs"
PROVIDER = "crates/ashe-cli/src/tokio_provider.rs"


def command(*args: str) -> str:
    result = subprocess.run(args, cwd=ROOT, text=True, capture_output=True, check=True)
    return (result.stdout + result.stderr).strip()


def pct(values: list[int], percentile: float) -> int:
    ordered = sorted(values)
    return ordered[round((len(ordered) - 1) * percentile / 100)]


def median_ci(values: list[int], seed: int) -> list[int] | None:
    if len(values) < 3:
        return None
    rng = random.Random(seed)
    estimates = [statistics.median(rng.choices(values, k=len(values))) for _ in range(20_000)]
    return [int(pct(estimates, 2.5)), int(pct(estimates, 97.5))]


def summarize(records: list[dict]) -> list[dict]:
    grouped: dict[tuple[str, int], list[dict]] = {}
    for row in records:
        grouped.setdefault((row["mode"], row["operations"]), []).append(row)
    summaries = []
    for (mode, operations), rows in sorted(grouped.items()):
        reports = [row["consumer_report"] for row in rows]
        run_ns = [row["process_run_ns"] for row in rows]
        owner_ns = [report["owner_span_ns"] for report in reports]
        drain_latency = [value for report in reports for value in report["wake_drain_ns"]]
        resume_latency = [value for report in reports for value in report["wake_resume_ns"]]
        timer_latency = [
            value for report in reports for value in report["provider_start_to_poll_ns"]
        ]
        summaries.append(
            {
                "mode": mode,
                "operations_per_process": operations,
                "process_samples": len(rows),
                "ashe_compile_emit_ns": rows[0]["ashe_compile_emit_ns"],
                "clang_compile_link_ns": rows[0]["compile_link_ns"],
                "archive_bytes": rows[0]["archive_bytes"],
                "archive_sha256": rows[0]["archive_sha256"],
                "consumer_sha256s": sorted({row["consumer_sha256"] for row in rows}),
                "consumer_bytes": rows[0]["consumer_bytes"],
                "process_run_p50_ns": int(statistics.median(run_ns)),
                "process_run_p95_ns": pct(run_ns, 95) if len(run_ns) >= 20 else None,
                "process_run_median_95pct_bootstrap_ci_ns": median_ci(run_ns, operations),
                "owner_span_p50_ns": int(statistics.median(owner_ns)),
                "owner_span_median_95pct_bootstrap_ci_ns": median_ci(owner_ns, operations + 1),
                "timer_start_to_owner_ready_poll_ns": {
                    "n": len(timer_latency),
                    "p50": pct(timer_latency, 50),
                    "p95": pct(timer_latency, 95) if len(timer_latency) >= 20 else None,
                    "p99": pct(timer_latency, 99) if len(timer_latency) >= 100 else None,
                },
                "wake_to_sink_drain_ns": {
                    "n": len(drain_latency),
                    "p50": pct(drain_latency, 50),
                    "p95": pct(drain_latency, 95) if len(drain_latency) >= 20 else None,
                    "p99": pct(drain_latency, 99) if len(drain_latency) >= 100 else None,
                },
                "wake_to_ashe_continuation_ns": {
                    "n": len(resume_latency),
                    "p50": pct(resume_latency, 50),
                    "p95": pct(resume_latency, 95) if len(resume_latency) >= 20 else None,
                    "p99": pct(resume_latency, 99) if len(resume_latency) >= 100 else None,
                },
                "max_command_queue_depth": max(report["metrics"][9] for report in reports),
                "max_active_operations": max(report["metrics"][11] for report in reports),
                "peak_rss_bytes_p50": int(statistics.median(report["peak_rss_bytes"] for report in reports)),
                "process_cpu_ns_p50": int(statistics.median(report["process_cpu_ns"] for report in reports)),
                "runtime_count_per_process": max(report["metrics"][15] for report in reports),
                "driver_threads_created_per_process": max(report["metrics"][17] for report in reports),
                "driver_startup_ns_p50": int(statistics.median(report["metrics"][26] for report in reports)),
                "pending_bridge_handles": max(report["metrics"][28] for report in reports),
                "pending_resume_timestamps": max(report["metrics"][27] for report in reports),
                "all_resources_released": all(
                    report["operations"] == report["completed"]
                    and report["wake_resume_count"] == operations
                    and report["wrong_thread_resumes"] == 0
                    and report["metrics"][12] == operations
                    and report["handles_released"] == operations
                    and report["metrics"][8] == 0
                    and report["metrics"][10] == 0
                    and report["metrics"][16] == 0
                    and report["metrics"][18] == 0
                    and report["metrics"][27] == 0
                    and report["metrics"][28] == 0
                    for report in reports
                ),
            }
        )
    return summaries


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--runs", type=int, default=5)
    parser.add_argument("--bridge-profile", choices=("debug", "release"), default="release")
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="ashe-io2-5-") as temporary:
        raw_path = Path(temporary) / "samples.jsonl"
        environment = os.environ.copy()
        environment["ASHE_IO2_BENCH_INSTRUMENT"] = "1"
        environment["ASHE_IO2_BENCH_BRIDGE_PROFILE"] = args.bridge_profile
        environment["ASHE_IO2_SCALE_RUNS"] = str(args.runs)
        environment["ASHE_IO2_SCALE_OUTPUT"] = str(raw_path)
        run = subprocess.run(
            ["cargo", "test", "-p", "ashe-cli", "--test", "tokio_scale", "--", "--ignored", "--nocapture"],
            cwd=ROOT,
            env=environment,
            text=True,
            capture_output=True,
        )
        if run.returncode:
            raise SystemExit(f"benchmark failed ({run.returncode}):\n{run.stdout}\n{run.stderr}")
        records = [json.loads(line) for line in raw_path.read_text().splitlines() if line]
    metadata = {
        "schema_version": 1,
        "benchmark": "Ashe -> generated LLVM -> C runtime -> real Rust bridge -> wake sink -> Tokio timer -> Ashe resume",
        "captured_at_utc": dt.datetime.now(dt.timezone.utc).isoformat(),
        "source_commit": command("git", "rev-parse", "HEAD"),
        "worktree_dirty": bool(command("git", "status", "--porcelain")),
        "host": platform.platform(),
        "machine": platform.machine(),
        "toolchain": {
            "rustc": command("rustc", "--version"),
            "cargo": command("cargo", "--version"),
            "clang": command("clang", "--version").splitlines()[0],
        },
        "method": {
            "runs_per_size_and_mode": args.runs,
            "sizes": [1, 10, 100, 1000, 10000],
            "concurrent_shape": "nested Ashe taskgroups with a fixed 10-way fanout per level; all leaf timers are active together",
            "sequential_shape": "one Ashe async function awaits N timers serially",
            "timer_delay_ms": 2,
            "measurement_order": "all consumers are compiled before execution; each round runs workloads in forward then reverse order, alternating by round",
            "consumer_optimization": f"Clang -O2; bridge {args.bridge_profile} profile with the private benchmark cfg enabled",
            "wake_latency": "Rust records notify-to-owner-take_event and retains the per-operation monotonic start through retirement; an Ashe continuation calls a test-only private FFI hook immediately after await, which records notify-to-Ashe-continuation. The timer-start-to-owner-ready-poll interval is measured separately.",
            "mutex_metric": "elapsed lock acquisition duration around standard Mutex lock calls, including non-contended call overhead; not a kernel-only blocked-time counter",
            "queue_depth": "instrumented sends minus receives in the Tokio unbounded command channel; current and maximum observations are process-local",
            "cpu": "getrusage process CPU span from fixture constructor to process exit; includes owner and driver thread",
            "rss": "getrusage peak RSS normalized to bytes",
            "sample_note": "latency p95/p99 use individual timer observations, which share one provider/owner and are correlated; run-level p95 is omitted below 20 process samples",
            "instrumentation_cost": "benchmark-only relaxed atomic counters, Instant reads on locks and notifications, and a Rust Vec plus C hash table of per-operation timestamps; none compiled into normal bridge builds",
        },
        "source_sha256": {
            path: hashlib.sha256((ROOT / path).read_bytes()).hexdigest()
            for path in [
                TEST,
                FIXTURE,
                BRIDGE,
                PROVIDER,
                "crates/ashe-cli/src/io2_metrics.rs",
                "crates/ashe-cli/build.rs",
                "crates/ashe-cli/tests/common/mod.rs",
                "crates/ashe-cli/io-bridge/Cargo.toml.in",
                "crates/ashe-cli/io-bridge/Cargo.lock.in",
                "crates/ashe-cli/Cargo.toml",
                "Cargo.lock",
                "crates/ashe-cli/src/commands/io_runtime.c",
                "benchmarks/io2-tokio-scale/run_ashe_e2e.py",
            ]
        },
        "samples": records,
        "summary": summarize(records),
    }
    args.output.write_text(json.dumps(metadata, indent=2) + "\n")
    print(f"wrote {len(records)} raw samples to {args.output}")
    for item in metadata["summary"]:
        print(json.dumps(item, sort_keys=True))


if __name__ == "__main__":
    main()
