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
        bridge_metrics_enabled = all(report["bridge_metrics_enabled"] for report in reports)
        runtime_diagnostics_enabled = all(
            report["runtime_diagnostics_enabled"] for report in reports
        )
        provider_metrics_available = bridge_metrics_enabled and all(
            len(report.get("provider_metrics", [])) == 14
            and report["provider_metrics"][9] > 0
            for report in reports
        )
        bridge_profile_metrics_available = (
            bridge_metrics_enabled
            and runtime_diagnostics_enabled
            and all("profile_metrics" in report for report in reports)
        )
        profile_names = [
            "mutex_lock_count",
            "mutex_wait_ns",
            "operation_identity_checks",
            "group_operation_checks",
            "pending_retain_items",
            "register_ns",
            "retire_ns",
        ]
        runtime_names = [
            "ready_enqueue_scans",
            "ready_remove_scans",
            "ready_dequeue_moves",
            "group_completion_scans",
            "operation_release_scans",
            "frame_lookup_scans",
            "sink_event_group_scans",
            "sink_event_slot_scans",
            "sink_events",
            "sink_event_ns",
            "owner_event_polls",
            "owner_event_poll_ns",
            "mutex_lock_count",
            "mutex_wait_ns",
            "frame_resumes",
            "frame_resume_ns",
            "lookup_index_probes",
            "resume_timing_dropped",
            "frame_index_lookups",
            "frame_index_probes",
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
                    "p50": pct(timer_latency, 50) if timer_latency else None,
                    "p95": pct(timer_latency, 95) if len(timer_latency) >= 20 else None,
                    "p99": pct(timer_latency, 99) if len(timer_latency) >= 100 else None,
                },
                "wake_to_sink_drain_ns": {
                    "n": len(drain_latency),
                    "p50": pct(drain_latency, 50) if drain_latency else None,
                    "p95": pct(drain_latency, 95) if len(drain_latency) >= 20 else None,
                    "p99": pct(drain_latency, 99) if len(drain_latency) >= 100 else None,
                },
                "wake_to_ashe_continuation_ns": {
                    "n": len(resume_latency),
                    "p50": pct(resume_latency, 50) if resume_latency else None,
                    "p95": pct(resume_latency, 95) if len(resume_latency) >= 20 else None,
                    "p99": pct(resume_latency, 99) if len(resume_latency) >= 100 else None,
                },
                "max_command_queue_depth": max(report["metrics"][9] for report in reports)
                if bridge_metrics_enabled
                else None,
                "max_active_operations": max(report["metrics"][11] for report in reports)
                if bridge_metrics_enabled
                else None,
                "provider_metrics_p50": {
                    name: pct([report["provider_metrics"][index] for report in reports], 50)
                    for index, name in enumerate(
                        [
                            "active_operations",
                            "active_operations_max",
                            "admitted_operations",
                            "rejected_operations",
                            "work_queue_depth_max",
                            "control_queue_depth_max",
                            "control_send_rejected",
                            "work_queue_depth_final",
                            "control_queue_depth_final",
                            "operation_capacity",
                            "work_queue_capacity",
                            "control_queue_capacity",
                            "provider_registry_mutex_locks",
                            "provider_registry_mutex_wait_ns",
                        ]
                    )
                }
                if provider_metrics_available
                else None,
                "peak_rss_bytes_p50": int(statistics.median(report["peak_rss_bytes"] for report in reports)),
                "process_cpu_ns_p50": int(statistics.median(report["process_cpu_ns"] for report in reports)),
                "bridge_profile_p50": {
                    name: pct([report["profile_metrics"][index] for report in reports], 50)
                    for index, name in enumerate(profile_names)
                } if bridge_profile_metrics_available else None,
                "runtime_profile_p50": {
                    name: pct([report["runtime_metrics"][index] for report in reports], 50)
                    for index, name in enumerate(runtime_names)
                } if runtime_diagnostics_enabled else None,
                "runtime_count_per_process": max(report["metrics"][15] for report in reports)
                if bridge_metrics_enabled
                else None,
                "driver_threads_created_per_process": max(report["metrics"][17] for report in reports)
                if bridge_metrics_enabled
                else None,
                "driver_startup_ns_p50": int(statistics.median(report["metrics"][26] for report in reports))
                if bridge_metrics_enabled
                else None,
                "pending_bridge_handles": max(report["metrics"][28] for report in reports)
                if bridge_metrics_enabled
                else None,
                "pending_resume_timestamps": max(report["metrics"][27] for report in reports)
                if bridge_metrics_enabled
                else None,
                "all_resources_released": all(
                    report["operations"]
                    == report["completed"] + report["admission_rejected"]
                    and report["wake_resume_count"] == report["completed"]
                    and report["wrong_thread_resumes"] == 0
                    and report["metrics"][12] == report["completed"]
                    and report["handles_released"] == operations
                    and report["metrics"][8] == 0
                    and report["metrics"][10] == 0
                    and report["metrics"][16] == 0
                    and report["metrics"][18] == 0
                    and report["metrics"][27] == 0
                    and report["metrics"][28] == 0
                    and (
                        len(report.get("provider_metrics", [])) != 14
                        or report["provider_metrics"][9] == 0
                        or (
                            report["provider_metrics"][0] == 0
                            and report["provider_metrics"][2] == report["completed"]
                            and report["provider_metrics"][3] == report["admission_rejected"]
                            and report["provider_metrics"][6] == 0
                            and report["provider_metrics"][7] == 0
                            and report["provider_metrics"][8] == 0
                        )
                    )
                    for report in reports
                ) if bridge_metrics_enabled else None,
                "all_observable_resources_released": all(
                    report["operations"]
                    == report["completed"] + report["admission_rejected"]
                    and report["wake_resume_count"] == report["completed"]
                    and report["wrong_thread_resumes"] == 0
                    and report["handles_released"] == operations
                    for report in reports
                ),
                "bridge_metrics_enabled": bridge_metrics_enabled,
                "runtime_diagnostics_enabled": runtime_diagnostics_enabled,
            }
        )
    return summaries


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--runs", type=int, default=5)
    parser.add_argument("--bridge-profile", choices=("debug", "release"), default="release")
    parser.add_argument("--only", help="run one workload, e.g. concurrent:1000")
    parser.add_argument("--bridge-metrics", choices=("on", "off"), default="on")
    parser.add_argument("--runtime-diagnostics", choices=("on", "off"), default="on")
    parser.add_argument("--allocation-tracking", choices=("on", "off"), default="on")
    parser.add_argument(
        "--operation-capacity",
        type=int,
        choices=(64, 256, 1024, 4096, 16384),
        default=16384,
    )
    parser.add_argument("--timer-delay-ms", type=int, default=2)
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="ashe-io2-5-") as temporary:
        raw_path = Path(temporary) / "samples.jsonl"
        environment = os.environ.copy()
        environment["ASHE_IO2_BENCH_INSTRUMENT"] = "1" if args.bridge_metrics == "on" else "0"
        environment["ASHE_IO2_DIAGNOSTICS"] = "1" if args.runtime_diagnostics == "on" else "0"
        environment["ASHE_IO2_ALLOCATION_TRACKING"] = "1" if args.allocation_tracking == "on" else "0"
        environment["ASHE_IO2_BENCH_BRIDGE_PROFILE"] = args.bridge_profile
        environment["ASHE_IO2_SCALE_RUNS"] = str(args.runs)
        environment["ASHE_IO2_SCALE_OUTPUT"] = str(raw_path)
        environment["ASHE_IO2_OPERATION_CAPACITY"] = str(args.operation_capacity)
        environment["ASHE_IO2_SCALE_TIMER_DELAY_MS"] = str(args.timer_delay_ms)
        if args.only:
            environment["ASHE_IO2_SCALE_ONLY"] = args.only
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
            "sizes": [1, 10, 100, 250, 500, 1000, 2000, 5000, 10000],
            "only": args.only,
            "concurrent_shape": "generated exact fanout in nested Ashe taskgroups, with at most ten children per group and all leaf timers active together",
            "sequential_shape": "one Ashe async function awaits N timers serially",
            "timer_delay_ms": args.timer_delay_ms,
            "measurement_order": "all consumers are compiled before execution; each round runs workloads in forward then reverse order, alternating by round",
            "consumer_optimization": f"Clang -O2; bridge {args.bridge_profile} profile with the private benchmark cfg enabled",
            "bridge_metrics": args.bridge_metrics,
            "runtime_diagnostics": args.runtime_diagnostics,
            "allocation_tracking": args.allocation_tracking,
            "operation_capacity": args.operation_capacity,
            "wake_latency": "Rust records notify-to-owner-take_event and retains the per-operation monotonic start through retirement; an Ashe continuation calls a test-only private FFI hook immediately after await, which records notify-to-Ashe-continuation. The timer-start-to-owner-ready-poll interval is measured separately.",
            "mutex_metric": "elapsed lock acquisition duration around standard Mutex lock calls, including non-contended call overhead; not a kernel-only blocked-time counter",
            "queue_depth": "separate bounded Tokio work/control channel depths; active-operation and work-queue capacities both use the selected per-driver operation capacity, while control capacity is exactly 2*operation_capacity+1 to reserve one Cancel and one Retire per admitted operation plus Shutdown",
            "cpu": "getrusage process CPU span from fixture constructor to process exit; includes owner and driver thread",
            "rss": "getrusage peak RSS normalized to bytes",
            "sample_note": "latency p95/p99 use individual timer observations, which share one provider/owner and are correlated; run-level p95 is omitted below 20 process samples",
            "instrumentation_cost": "benchmark-only relaxed atomic counters, Instant reads on locks and notifications, and a Rust Vec plus C hash table of per-operation timestamps; none compiled into normal bridge builds",
            "diagnostic_metrics": {
                "bridge_profile_metrics": [
                    "mutex_lock_count", "mutex_wait_ns", "operation_identity_checks",
                    "group_operation_checks", "pending_retain_items", "register_ns", "retire_ns",
                ],
                "runtime_profile_metrics": [
                    "ready_enqueue_scans", "ready_remove_scans", "ready_dequeue_moves",
                    "group_completion_scans", "operation_release_scans", "frame_lookup_scans",
                    "sink_event_group_scans", "sink_event_slot_scans", "sink_events",
                    "sink_event_ns", "owner_event_polls", "owner_event_poll_ns",
                    "mutex_lock_count", "mutex_wait_ns", "frame_resumes", "frame_resume_ns",
                    "lookup_index_probes",
                    "resume_timing_dropped",
                    "frame_index_lookups", "frame_index_probes",
                ],
                "note": "C diagnostic counters are compiled only in the scale test consumer with ASHE_IO2_DIAGNOSTICS; time includes clock and atomic counter overhead",
            },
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
                "crates/ashe-codegen-llvm/src/lib.rs",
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
