"""Run the simulation: `python run.py WORK_DIR`. No model is called.

Needs `ashe` and the `dump` binary; see README.md. Writes `results.json` and
`tables.md` beside this file."""

import collections
import json
import os
import statistics
import subprocess
import sys
import time
from pathlib import Path

import edits
import projects
from prompts import FORMS, PROTOCOLS, TASKS
from reps import FORM_NAMES, REPO, Source, dump, render, tokenizers
from reps import corpus as corpus_files

HERE = Path(__file__).resolve().parent
WORK = Path(sys.argv[1]).resolve()
ASHE = Path(os.environ.get("ASHE", REPO / "target/release/ashe"))
DUMP = Path(os.environ["DUMP"])
COUNT = tokenizers()
TOKS = list(COUNT)
START = time.monotonic()
PATH = edits.PATH
ARMS = [(f, p) for p in ("full", "search-replace") for f in FORM_NAMES] + \
       [("human", "unified-diff"), ("human", "handles"), ("minimal", "handles")]
_cache = {}


def count(text):
    if text not in _cache:
        _cache[text] = tuple(COUNT[t](text) for t in TOKS)
    return _cache[text]


def package(name, text):
    root = WORK / name
    (root / "Sources").mkdir(parents=True, exist_ok=True)
    (root / "Package.ashe").write_text('package "Simulated" {\n    version "0.1.0"\n}\n')
    (root / PATH).write_text(text)
    return root


def ashe(root, *args):
    return subprocess.run([str(ASHE), *args], cwd=root, capture_output=True, text=True)


def note(text):
    print(f"{time.monotonic() - START:7.1f}s {text}", file=sys.stderr, flush=True)


def load(texts):
    """`{name: Source}` for the given texts, dumped in one process."""
    paths = {}
    for name, text in texts.items():
        paths[name] = WORK / "dump" / f"{name}.ashe"
        paths[name].parent.mkdir(parents=True, exist_ok=True)
        paths[name].write_text(text)
    parsed = dump(paths.values(), DUMP)
    return {n: Source(texts[n], parsed[str(p)], COUNT["o200k"]) for n, p in paths.items()}


def add(*parts):
    return tuple(map(sum, zip(*parts)))


def cost(teaching, task, turns):
    """`turns` are `(model output, what comes back)`. `unique` counts each text
    once; `processed` counts the whole history again at every model turn."""
    history = count(teaching + task)
    unique, processed = history, (0,) * len(TOKS)
    for output, reply in turns:
        out, back = count(output), count(reply)
        processed = add(processed, history, out)
        history = add(history, out, back)
        unique = add(unique, out, back)
    return {"unique": unique, "processed": add(processed, history) if turns and turns[-1][1] else processed,
            "output": add((0,) * len(TOKS), *[count(o) for o, _ in turns])}


def teaching(form, protocol):
    return FORMS[form] + PROTOCOLS[protocol]


def find(source, kind, start, within=None):
    lo, hi = within or (0, len(source.bytes))
    return next((a, b) for a, b, k in source.units
                if k == kind and lo <= a and b <= hi and source.text[a:b].startswith(start))


def decl(source, a):
    return next((x, y) for x, y, _ in source.tops if x <= a < y)


def modification(source, i):
    n = projects.name(i)
    fn = find(source, "Function", f"fn total{n}(")
    a, b = find(source, "Assignment", "runningTotal = runningTotal", fn)
    return ("replace", a, b, source.text[a:b].replace("+ index", "* index"))


def view(source, form, protocol, ranges, policy):
    """What the agent reads before editing."""
    ids = protocol == "handles"
    if policy == "whole":
        return source.with_ids(form) if ids else source.whole(form)
    targets = sorted({decl(source, a) for a, _ in ranges})
    shown = "".join((source.with_ids(form, x, y) if ids else source.fragment(form, x, y)) + "\n" for x, y in targets)
    # "target" assumes a query already named the declaration: the best case.
    return shown if policy == "target" else source.outline(form, ids) + shown


def statement(old, new, ops, ranges, form, protocol):
    if protocol == "full":
        return new.whole(form), "written"
    if protocol == "search-replace":
        return edits.search_replace(old, new, ranges, form), "applied"
    if protocol == "unified-diff":
        return edits.unified_diff(old, new), "applied"
    return edits.handle_request(old, new, ops, ranges, form), edits.handle_status(ranges, new)


def edit_task(task, old, new, ops, ranges, arm, policy):
    form, protocol = arm
    old_ranges = [(a, b) for _, a, b, _ in ops]
    request, status = statement(old, new, ops, ranges, form, protocol)
    context = view(old, form, protocol, old_ranges, policy)
    return cost(teaching(form, protocol), TASKS[task], [(f"read {PATH}", context), (request, status)])


def verified(name, text, ok=True):
    root = package(name, text)
    result = ashe(root, "check", str(root / PATH), "--diagnostics", "json")
    assert (result.returncode == 0) == ok, (name, result.stdout[:2000], result.stderr[:2000])
    # The work directory is an accident of this run, not part of a diagnostic.
    return result.stdout.replace(str(root) + "/", "")


def edit_sets(source, blocks):
    mid = blocks // 2
    n = projects.name(mid)
    total = find(source, "Function", f"fn total{n}(")
    unused = find(source, "Function", f"fn unused{n}(")
    bigger = "fn larger(first: Int, second: Int) -> Int {\n    if first > second {\n        return first\n    }\n    return second\n}"
    sets = {
        "modify": [modification(source, mid)],
        "insert": [("insert", *total, bigger)],
        "delete": [("delete", *unused, None)],
    }
    for many in (2, 4, 8, 16):
        if many <= blocks:
            sets[f"multi-{many}"] = [modification(source, i) for i in range(many)]
    calls = []
    for a, b, k in source.units:
        text = source.text[a:b]
        if k == "Return" and "bounded(" in text:
            calls.append(("replace", a, b, text.replace("bounded(", "clamped(")))
    head = find(source, "Function", "fn bounded(")
    sets["rename"] = [("replace", *head, source.text[head[0]:head[1]].replace("fn bounded", "fn clamped"))] + calls
    return sets


FIXES = {
    "fix-type": ("    return remaining\n", '    return "done"\n', "Return"),
    "fix-ownership": ("(count: own Int) -> Int {\n    const doubled", "(count: Int) -> Int {\n    const doubled", "Function"),
    "fix-try": ("const checked = try check", "const checked = check", "Binding"),
}


def simulate(size, blocks, results):
    text = projects.generate(blocks)
    formatted = package(size, text)
    assert ashe(formatted, "fmt", PATH).returncode == 0
    text = (formatted / PATH).read_text()
    verified(size, text)
    base = load({size: text})[size]
    sets = edit_sets(base, blocks)
    applied = {name: edits.apply(text, ops) for name, ops in sets.items()}
    for name, (new, _) in applied.items():
        verified(f"{size}-{name}", new)
    news = load({f"{size}-{name}": new for name, (new, _) in applied.items()})

    def row(task, arm, policy, value):
        results.append({"size": size, "task": task, "form": arm[0], "protocol": arm[1], "policy": policy, **value})

    note(size + " edits verified")
    for arm in ARMS:
        note(f"{size} {arm}")
        if arm[1] != "handles" and arm[1] != "unified-diff":
            form, protocol = arm
            row("generate", arm, "none", cost(teaching(*arm), TASKS["generate"], [(base.whole(form), "")]))
        for task, ops in sets.items():
            for policy in ("whole", "focused", "target"):
                row(task, arm, policy, edit_task(task.split("-")[0], base, news[f"{size}-{task}"], ops,
                                                 applied[task][1], arm, policy))
        recovery(size, base, sets, applied, news, arm, row)
    note(size + " sequential")
    sequential(size, base, blocks, row)
    repairs(size, text, blocks, row)
    queries(size, base, blocks, row)
    return {"lines": text.count("\n"), "blocks": blocks, "rename_sites": len(sets["rename"]),
            "whole": {f: count(base.whole(f)) for f in FORM_NAMES}}


def recovery(size, base, sets, applied, news, arm, row):
    """Extra cost of one controlled failure after a first attempt."""
    form, protocol = arm
    for task in ("modify", "multi-8"):
        if task not in sets:
            continue
        ops, new, ranges = sets[task], news[f"{size}-{task}"], applied[task][1]
        request, status = statement(base, new, ops, ranges, form, protocol)
        read = (f"read {PATH}", view(base, form, protocol, [(a, b) for _, a, b, _ in ops], "focused"))
        clean = cost(teaching(*arm), TASKS["multi"], [read, (request, status)])
        broken_ops = [(ops[0][0], ops[0][1], ops[0][2], ops[0][3].replace("record.", "record.missing_"))] + ops[1:]
        broken_text, broken_ranges = edits.apply(base.text, broken_ops)
        diagnostic = verified(f"{size}-{task}-broken", broken_text, ok=False)
        broken = load({f"{size}-{task}-broken": broken_text})[f"{size}-{task}-broken"]
        first, _ = statement(base, broken, broken_ops, broken_ranges, form, protocol)
        if protocol in ("handles", "full"):
            # Handles are atomic and the file is unchanged; a rewrite is resent whole.
            repair = request
        else:
            one = edits.apply(broken_text, [(ops[0][0], ops[0][1], broken_ranges[0][1][1], ops[0][3])])[1]
            repair, _ = statement(broken, new, [ops[0]], one, form, protocol) if protocol == "search-replace" \
                else (edits.unified_diff(broken, new), "")
        scenarios = {
            "check-error": [read, (first, diagnostic), (repair, status)],
            "malformed": [read, (request, "rejected: the edit could not be read"), (request, status)],
            "stale": [read, (request, "rejected: the file changed since it was read"), read, (request, status)]
            if protocol == "handles" else None,
        }
        for name, turns in scenarios.items():
            if turns:
                value = cost(teaching(*arm), TASKS["multi"], turns)
                row(f"recover-{name}:{task}", arm, "focused",
                    {k: tuple(a - b for a, b in zip(value[k], clean[k])) for k in value})


def sequential(size, base, blocks, row):
    """The same edits as `multi-N`, one request each."""
    for many in (4, 16):
        if many > blocks:
            continue
        texts = {f"{size}-seq{many}-0": base.text}
        steps, text = [], base.text
        for i in range(many):
            current = load({"step": text})["step"]
            op = modification(current, i)
            text, ranges = edits.apply(text, [op])
            steps.append((current, load({"next": text})["next"], [op], ranges))
        for arm, policy in [(arm, policy) for arm in ARMS for policy in ("focused", "target")]:
            form, protocol = arm
            turns = []
            for number, (old, new, ops, ranges) in enumerate(steps):
                request, status = statement(old, new, ops, ranges, form, protocol)
                # Handles are stale after a change, so the view is read again.
                if number == 0 or protocol == "handles":
                    where = [(ops[0][1], ops[0][2])] if protocol == "handles" else \
                        [(a, b) for _, a, b, _ in [modification(old, i) for i in range(many)]]
                    turns.append((f"read {PATH}", view(old, form, protocol, where, policy)))
                turns.append((request, status))
            row(f"sequential-{many}", arm, policy, cost(teaching(*arm), TASKS["multi"], turns))


def repairs(size, text, blocks, row):
    n = projects.name(blocks // 2)
    for task, (good, bad, kind) in FIXES.items():
        header = {"fix-type": f"fn unused{n}(", "fix-ownership": f"async fn gather{n}(", "fix-try": f"fn report{n}("}[task]
        at = text.index(header)
        where = text.index(good, at) if good in text[at:] else text.index(good.split("\n")[0], at)
        broken_text = text[:where] + bad + text[where + len(good):]
        diagnostic = verified(f"{size}-{task}", broken_text, ok=False)
        broken, fixed = load({f"{size}-{task}": broken_text, f"{size}-{task}-fixed": text}).values()
        fn = find(broken, "Function", header)
        if kind == "Function":
            a, b = fn
            code = broken.text[a:b].replace("(count: Int)", "(count: own Int)")
        else:
            a, b = next((x, y) for x, y, k in broken.units if k == kind and fn[0] <= x and y <= fn[1]
                        and bad.strip() in broken.text[x:y] or k == kind and fn[0] <= x and y <= fn[1]
                        and broken.text[x:y] in bad)
            code = broken.text[a:b].replace(bad.strip(), good.strip())
        ops = [("replace", a, b, code)]
        new_text, ranges = edits.apply(broken.text, ops)
        assert new_text == text, task
        for arm in ARMS:
            form, protocol = arm
            request, status = statement(broken, fixed, ops, ranges, form, protocol)
            context = view(broken, form, protocol, [(a, b)], "focused")
            row(task, arm, "focused", cost(teaching(*arm), TASKS["fix"],
                                           [("check", diagnostic), (f"read {PATH}", context), (request, status)]))


def queries(size, base, blocks, row):
    n = projects.name(blocks // 2)
    root = WORK / size
    gather = find(base, "Function", f"async fn gather{n}(")
    double = find(base, "Function", f"async fn double{n}(")
    for form in FORM_NAMES:
        arm = (form, "read")
        for task, where, label in (("query", [find(base, "Function", f"fn total{n}(")], "query"),
                                   ("ownership", [gather, double], "ownership")):
            for policy, reply in (("whole", base.whole(form)), ("focused", view(base, form, "read", where, "focused"))):
                row(label, arm, policy, cost(FORMS[form], TASKS[task], [(f"read {PATH}", reply)]))
    # The compiler's own query responses, the same whatever form the code takes.
    offset = str(base.text.index(f"total{n}("))
    commands = {
        "symbols-text": ("symbols", "--format", "text", "."),
        "symbols-json-min": ("symbols", "--format", "json-min", "."),
        "context-text": ("context", "--format", "text", ".", "--file", PATH, "--offset", offset, "--budget", "4000"),
        "references-text": ("references", "--format", "text", ".", "--file", PATH, "--offset", offset),
    }
    for name, args in commands.items():
        result = ashe(root, *args)
        assert result.returncode == 0, (name, result.stdout[:1000])
        row("query", ("cli", name), "tool", cost("", TASKS["query"], [(" ".join(("ashe",) + args), result.stdout)]))
    # Estimate: the view does not exist. Text written after the design's example.
    sketch = (f"fn gather{n}\n  count: own Int [signature]\n  call double{n}(value: count) own -> moved [signature]\n"
              f"  await double{n} suspends [syntax]\n  partial: borrows and copies not shown\n")
    row("ownership", ("estimate", "view"), "estimate", cost("", TASKS["ownership"], [("ownership gather", sketch)]))


def corpus():
    """Size of each form over the repository's `.ashe` files, comments removed."""
    files = corpus_files()
    parsed = dump([REPO / f for f in files], DUMP)
    sources = [Source((REPO / f).read_text(), parsed[str(REPO / f)], COUNT["o200k"])
               for f in files if str(REPO / f) in parsed]
    totals = {f: add(*[count(s.whole(f)) for s in sources]) for f in FORM_NAMES}
    return len(sources), totals


def table(head, rows):
    return "\n".join(["| " + " | ".join(head) + " |", "|" + "---|" * len(head)]
                     + ["| " + " | ".join(map(str, r)) + " |" for r in rows]) + "\n"


def main():
    WORK.mkdir(parents=True, exist_ok=True)
    results, sizes = [], {}
    for size, blocks in projects.SIZES.items():
        sizes[size] = simulate(size, blocks, results)
        print(size, "done", file=sys.stderr)
    files, totals = corpus()
    teach = {f"{f} + {p}": count(teaching(f, p)) for f, p in ARMS}
    (HERE / "results.json").write_text(json.dumps({
        "tokenizers": TOKS, "sizes": sizes, "teaching": teach, "corpus": {"files": files, "totals": totals},
        "ashe": subprocess.run([str(ASHE), "--version"], capture_output=True, text=True).stdout.strip(),
        "rows": results}, separators=(",", ":")) + "\n")
    print("rows", len(results))


if __name__ == "__main__":
    main()
