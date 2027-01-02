"""Turn `results.json` into `tables.md`. Standard library only."""

import json
import math
from pathlib import Path

HERE = Path(__file__).resolve().parent
D = json.loads((HERE / "results.json").read_text())
TOKS = D["tokenizers"]
O2 = TOKS.index("o200k")
SIZES = list(D["sizes"])
ROWS = {(r["size"], r["task"], r["form"], r["protocol"], r["policy"]): r for r in D["rows"]}
FORMS = ["human", "minimal", "g1", "g1-complete", "g1.1-a", "g1c+alias-bound", "g1c+alias-rule"]
ARMS = [(f, p) for p in ("full", "search-replace") for f in FORMS] + \
       [("human", "unified-diff"), ("human", "handles"), ("minimal", "handles")]
out = []


def value(size, task, arm, policy="focused", key="unique", i=O2):
    row = ROWS.get((size, task, *arm, policy))
    return None if row is None else row[key][i]


def pct(new, base):
    return f"{(new - base) / base * 100:+.1f}%" if base else "-"


def section(title, note, head, rows):
    out.append(f"## {title}\n\n{note}\n\n| " + " | ".join(head) + " |\n|" + "---|" * len(head) + "\n"
               + "".join("| " + " | ".join(map(str, r)) + " |\n" for r in rows))


def arm_name(arm):
    return f"{arm[0]} / {arm[1]}"


def size_of_forms():
    totals = D["corpus"]["totals"]
    section("1. Size of each form, repository corpus",
            f"Measured. Total tokens of the {D['corpus']['files']} parsed `.ashe` files, comments removed in every "
            "compact form. Percentages: against `human` / against `minimal`.",
            ["form"] + TOKS,
            [[f] + [f"{totals[f][i]} ({pct(totals[f][i], totals['human'][i])} / {pct(totals[f][i], totals['minimal'][i])})"
                    for i in range(len(TOKS))] for f in FORMS])
    rows = []
    for size, info in D["sizes"].items():
        for f in FORMS:
            whole = info["whole"]
            rows.append([size, info["lines"], f] + [f"{whole[f][i]} ({pct(whole[f][i], whole['human'][i])})" for i in range(len(TOKS))])
    section("2. Size of each form, synthetic projects", "Measured on generated programs that pass `ashe check`.",
            ["size", "lines", "form"] + TOKS, rows)


def teaching():
    section("3. Teaching cost", "Measured size of the instructions of each arm. Whether they are enough to teach "
            "anything is not measured.", ["arm"] + TOKS,
            [[arm.replace(" + ", " / ")] + v for arm, v in D["teaching"].items()])


def tasks():
    names = ["generate", "query", "ownership", "modify", "insert", "delete", "multi-4", "multi-16", "rename",
             "fix-type", "fix-ownership", "fix-try"]
    for size in SIZES:
        rows = []
        for task in names:
            arms = [(f, "read") for f in FORMS] if task in ("query", "ownership") else ARMS
            policy = "none" if task == "generate" else "focused"
            base = value(size, task, arms[0] if task in ("query", "ownership") else ("human", "full"), policy)
            sr = value(size, task, ("human", "search-replace"), policy)
            for arm in arms:
                v = value(size, task, arm, policy)
                if v is None:
                    continue
                rows.append([task, arm_name(arm), v, v - base, pct(v, base), pct(v, sr) if sr else "-",
                             value(size, task, arm, policy, "output")])
        section(f"4.{SIZES.index(size) + 1} Cost per task, size {size} ({D['sizes'][size]['lines']} lines)",
                "Simulated. `o200k` tokens of one task: instructions, task, context read, answer and reply, each counted "
                "once. Differences are against `human / full` (`human / read` for queries) and `human / search-replace`.",
                ["task", "arm", "total", "vs base", "vs base %", "vs search-replace %", "output"], rows)
    rows = [[s, name.split(":")[-1], value(s, "query", ("cli", name.split(":")[-1]), "tool")]
            for s in SIZES for name in ("symbols-text", "symbols-json-min", "context-text", "references-text")]
    rows += [[s, "ownership view (estimate)", value(s, "ownership", ("estimate", "view"), "estimate")] for s in SIZES]
    section("5. Queries answered by a tool instead of reading", "The four `ashe` commands are measured outputs. The "
            "ownership view does not exist: its text was written by hand for one function.",
            ["size", "answer", "o200k total"], rows)


def context():
    rows = []
    for arm in ARMS:
        if arm[1] == "full" and arm[0] != "human":
            continue
        for size in SIZES:
            rows.append([size, arm_name(arm)] + [value(size, "modify", arm, p) for p in ("whole", "focused", "target")])
    section("6. Context cost: how much is read", "Simulated `modify`. `whole`: the file. `focused`: the first line of "
            "every declaration plus the target one. `target`: only the target declaration, as if a query had named it.",
            ["size", "arm", "whole", "focused", "target"], rows)


def scale():
    rows = []
    for arm in ARMS:
        for size in ("M", "L", "XL"):
            cells = [value(size, "modify" if n == 1 else f"multi-{n}", arm, "target", "output") for n in (1, 2, 4, 8, 16)]
            rows.append([size, arm_name(arm)] + ["-" if c is None else c for c in cells])
    section("7. Scalability with the number of operations in one request",
            "Simulated. `o200k` **output** tokens for N equal changes in N functions.",
            ["size", "arm", "1", "2", "4", "8", "16"], rows)
    rows = []
    for size in SIZES:
        for n in (4, 16):
            for arm in ARMS:
                if value(size, f"sequential-{n}", arm) is None:
                    continue
                rows.append([size, n, arm_name(arm),
                             value(size, f"multi-{n}", arm, "focused"), value(size, f"sequential-{n}", arm),
                             value(size, f"sequential-{n}", arm, "target"),
                             value(size, f"sequential-{n}", arm, "focused", "processed"),
                             value(size, f"sequential-{n}", arm, "target", "processed")])
    section("8. One request against N requests", "Simulated. `processed` counts the history again at every model turn, "
            "with no prompt cache. Handles read the view again before every request.",
            ["size", "N", "arm", "one request", "N requests (focused)", "N requests (target)",
             "processed (focused)", "processed (target)"], rows)


def breakeven():
    """Tasks in one session after which an arm's extra instructions are repaid."""
    rows = []
    for arm in ARMS:
        for base_protocol in ("full", "search-replace"):
            base = ("human", base_protocol)
            if arm == base or (arm[1] == "full") != (base_protocol == "full"):
                continue
            for size in SIZES:
                cells = []
                for i, _ in enumerate(TOKS):
                    extra = D["teaching"][f"{arm[0]} + {arm[1]}"][i] - D["teaching"][f"{base[0]} + {base[1]}"][i]
                    # saving per task without instructions, mean of the single-request tasks
                    names = ["modify", "insert", "delete", "fix-try"]
                    saving = sum(value(size, t, base, "focused", "unique", i) - value(size, t, arm, "focused", "unique", i)
                                 for t in names) / len(names) + extra
                    cells.append("never" if saving <= 0 else max(1, math.ceil(extra / saving)))
                rows.append([arm_name(arm), base_protocol, size] + cells)
    section("9. Break-even against `human` with the same protocol family", "Derived from simulated costs. Number of "
            "tasks in one session, with instructions sent once, after which the arm is cheaper than the base. Saving per "
            "task is the mean of modify, insert, delete and fix-try. `never`: it costs more even before instructions.",
            ["arm", "base", "size"] + TOKS, rows)


def errors():
    for size in ("S", "L"):
        rows = []
        for arm in ARMS:
            for scenario in ("check-error", "malformed", "stale"):
                v = value(size, f"recover-{scenario}:modify", arm)
                if v is None:
                    continue
                rows.append([arm_name(arm), scenario, v, value(size, f"recover-{scenario}:modify", arm, "focused", "output"),
                             value(size, f"recover-{scenario}:modify", arm, "focused", "processed")])
        section(f"10.{1 if size == 'S' else 2} Correction cost, size {size}", "Scenarios, not observed error rates. "
                "Extra `o200k` tokens over the clean `modify` after one failed attempt.",
                ["arm", "scenario", "extra total", "extra output", "extra processed"], rows)


def tokenizer_differences():
    rows = []
    for size in ("S", "L"):
        for task, policy in (("modify", "target"), ("multi-4", "target"), ("generate", "none")):
            if value(size, task, ("human", "full"), policy) is None:
                continue
            for arm in ARMS:
                if value(size, task, arm, policy) is None:
                    continue
                base = ("human", arm[1])
                rows.append([size, task, arm_name(arm)] + [
                    pct(value(size, task, arm, policy, "unique", i), value(size, task, base, policy, "unique", i))
                    for i in range(len(TOKS))])
    section("11. Differences between tokenizers", "Change of total cost against `human` with the same protocol.",
            ["size", "task", "arm"] + TOKS, rows)


size_of_forms()
teaching()
tasks()
context()
scale()
breakeven()
errors()
tokenizer_differences()
(HERE / "tables.md").write_text(
    f"# AI-5 local simulation: tables\n\nGenerated by `report.py` from `results.json` ({D['ashe']}). "
    "No model was called. See `README.md` for what each number is and is not.\n\n" + "\n".join(out))
print(len(out), "tables")
