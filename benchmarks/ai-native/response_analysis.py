"""Distributions, paired bootstrap intervals and budget verdicts of the raw
samples of `measure_responses.py`."""

from __future__ import annotations

import math
import random
import statistics

LIMITS = {"T1": 1.05, "T2": 1.05, "T3": 1.5, "T4": 20.0, "M1": 1.05, "M2": 1.02}
RESAMPLES = 2000
BUDGETED = ("symbols", "context")


def percentile(values: list[float], share: float) -> float:
    """Nearest rank."""
    ordered = sorted(values)
    return ordered[max(0, math.ceil(share * len(ordered)) - 1)]


def interval(statistic, size: int) -> list[float]:
    """95 % bootstrap interval of `statistic(indices)`; the seed is fixed."""
    random_ = random.Random(20261231)
    drawn = [statistic([random_.randrange(size) for _ in range(size)]) for _ in range(RESAMPLES)]
    return [percentile(drawn, 0.025), percentile(drawn, 0.975)]


def paired(timed: dict, key: str, of: str, field: str = "wall_ns") -> dict:
    """`key` against `of`, round by round."""
    a = [s[field] for s in timed[key]["samples"]]
    b = [s[field] for s in timed[of]["samples"]]
    ratios = [x / y for x, y in zip(a, b)]
    deltas = [x - y for x, y in zip(a, b)]
    return {
        "ratio": statistics.median(ratios),
        "ratio_ci95": interval(lambda at: statistics.median(ratios[i] for i in at), len(ratios)),
        "delta": statistics.median(deltas),
        "delta_ci95": interval(lambda at: statistics.median(deltas[i] for i in at), len(deltas)),
    }


def classify(cases: list[tuple[str, float, list[float]]], limit: float) -> dict:
    """Met when every interval is within the limit, missed when one is wholly
    above it, inconclusive (`met` is null) otherwise."""
    missed = [where for where, _, (low, _high) in cases if low > limit]
    open_ = [where for where, _, (low, high) in cases if low <= limit < high]
    where, value, bounds = max(cases, key=lambda case: case[1])
    return {"limit": limit, "worst": value, "worst_ci95": bounds, "where": where,
            "met": False if missed else None if open_ else True,
            "missed": missed, "inconclusive": open_}


def analyze(report: dict) -> dict:
    timed, counted = report["timings"], report["allocations"]
    distributions = {
        label: {key: {field: {"p50": statistics.median(s[field] for s in row["samples"]),
                              "p95": percentile([s[field] for s in row["samples"]], 0.95)}
                      for field in ("wall_ns", "peak_rss")}
                for key, row in rows.items()}
        for label, rows in timed.items()
    }
    cases: dict[str, list] = {name: [] for name in LIMITS}
    comparisons: dict[str, dict] = {}

    def compare(budget: str, label: str, key: str, of: str, field: str = "wall_ns") -> None:
        result = paired(timed[label], key, of, field)
        comparisons[f"{budget} {label} {key} / {of}"] = result
        cases[budget].append((f"{label} {key}", result["ratio"], result["ratio_ci95"]))

    for label, rows in timed.items():
        for name in ("symbols", "context", "references", "types"):
            compare("T1", label, f"{name} json", f"{name} base")
            compare("M1", label, f"{name} json", f"{name} base", "peak_rss")
            for fmt in ("json-min", "text"):
                compare("T2", label, f"{name} {fmt}", f"{name} json")
                compare("M1", label, f"{name} {fmt}", f"{name} json", "peak_rss")
            if name in BUDGETED:
                for fmt in ("json", "json-min", "text"):
                    compare("T3", label, f"{name} {fmt}-budget", f"{name} {fmt}")
            if counted:
                for field in ("allocations", "bytes"):
                    value = counted[label][f"{name} json"][field] / counted[label][f"{name} base"][field]
                    cases["M2"].append((f"{label} {name} {field}", value, [value, value]))
    for key in timed["generated-1x"]:
        small, large = ([s["wall_ns"] for s in timed[f"generated-{n}"][key]["samples"]] for n in ("1x", "16x"))
        ratio = lambda at: statistics.median(large[i] for i in at) / statistics.median(small[i] for i in at)
        cases["T4"].append((key, statistics.median(large) / statistics.median(small), interval(ratio, len(small))))

    verdicts = {name: classify(found, LIMITS[name]) for name, found in cases.items() if found}
    for budget, fmt, limit in (("S1", "json-min", 0.25), ("S2", "text", 0.40)):
        value, where = min(
            (1 - counts[fmt] / counts["json"], f"{label} {name} {tokenizer}")
            for label, commands in report["tokens"].items()
            for name, per in commands.items() if name in BUDGETED
            for tokenizer, counts in per.items() if tokenizer != "bytes")
        verdicts[budget] = {"limit": limit, "worst": value, "where": where, "met": value >= limit}
    verdicts["P1"] = {"met": not report["differing_default"], "differing": report["differing_default"]}
    return {"verdicts": verdicts, "comparisons": comparisons, "distributions": distributions}
