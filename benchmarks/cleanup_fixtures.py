"""Fixtures and IR metrics for the cleanup scaling experiment (roadmap unit A2)."""

from __future__ import annotations

from collections import Counter
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
sys.path.insert(0, str(ROOT / "docs" / "research" / "experiments"))
import cleanup_scaling  # noqa: E402
from benchmarks.profile_async_codegen import expected_stdout, llvm_counts, source_for  # noqa: E402


def calls(size: int, *, is_async: bool, throws: bool, owned: bool, live: int = 0) -> str:
    """`size` sequential calls in one function, after `live` owned bindings.

    The synchronous throwing shape without `live` is the historical fixture,
    reused byte for byte. Every other shape is new in A2.
    """
    if throws and not is_async and not live:
        return cleanup_scaling.ashe_source(size, owned)
    result, value = ("Array<Int>", "[i]") if owned else ("Int", "i")
    kind = "async " if is_async else ""
    failure = "throws E " if throws else ""
    guard = "    if i < 0 { throw E.x() }\n" if throws else ""
    call = ("try " if throws else "") + ("await " if is_async else "")
    held = "".join(f"    const held{i} = v({i})\n" for i in range(live))
    body = "".join(f"    const a{i} = {call}g({i})\n" for i in range(size))
    run = f"{call}h()\n    print(1)\n"
    if is_async:
        run = f"taskgroup {{\n    {run}    }}\n"
    if throws:
        run = f"do {{\n    {run}    }} catch error {{ print(0) }}\n"
    return (
        ("enum E { case x }\n" if throws else "")
        + f"{kind}fn g(i: {'copy ' if is_async else ''}Int) {failure}-> {result} {{\n{guard}    return {value}\n}}\n"
        + ("fn v(i: Int) -> Array<Int> { return [i] }\n" if live else "")
        + f"{kind}fn h() {failure}{{\n{held}{body}}}\n"
        + f"fn main() {{\n    {run}}}\n"
    )


FACTORIAL = {
    f"{'async' if a else 'sync'}_{'try' if t else 'call'}_{'owned' if o else 'int'}":
        {"is_async": a, "throws": t, "owned": o}
    for a in (False, True) for t in (False, True) for o in (False, True)
}
# Existing fixtures from profile_async_codegen.py; size is the child count.
TASKGROUP = ("taskgroup_await_all", "owned_cleanup", "throws_cleanup")


def fixture(workload: str, size: int, live: int = 0) -> tuple[str, str]:
    """Return (Ashe source, exact expected stdout)."""
    if workload in FACTORIAL:
        return calls(size, live=live, **FACTORIAL[workload]), "1\n"
    if workload == "early_returns":
        return cleanup_scaling.ashe_returns(size), "1\n"
    if workload in TASKGROUP:
        return source_for(size, workload), expected_stdout(size, workload)
    raise ValueError(f"unknown workload: {workload}")


def drop_sites_by_path(text: str) -> dict[str, int]:
    """Attribute each `ashe_drop_*` call to the last block that is not a drop guard."""
    sites: Counter[str] = Counter()
    path = "entry"
    for line in text.splitlines():
        label = re.match(r"([A-Za-z][A-Za-z_.]*?)(?:\.\d+)?:", line)
        if line.startswith("define "):
            path = "entry"
        elif label and not label.group(1).startswith("drop."):
            path = label.group(1)
        elif "call void @ashe_drop_" in line:
            sites[path] += 1
    return dict(sorted(sites.items()))


def ir_metrics(ir: bytes) -> dict:
    text = ir.decode()
    counts = llvm_counts(ir)
    counts["suspend_points"] = text.count("call i8 @llvm.coro.suspend")
    body = re.search(r"(?ms)^define [^\n]*@ashe_h\(.*?^}", text)
    if body:
        h = body.group(0)
        own = llvm_counts(h.encode())
        counts["h"] = {
            "blocks": own["blocks"], "instructions": own["instructions"],
            "suspend_points": h.count("call i8 @llvm.coro.suspend"),
            "drop_sites": h.count("call void @ashe_drop_"),
        }
    return {
        "bytes": len(ir), "drop_sites": text.count("call void @ashe_drop_"),
        "drop_sites_by_path": drop_sites_by_path(text), **counts,
    }
