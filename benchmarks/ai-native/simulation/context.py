"""Second round, each part with one question. `python context.py WORK_DIR`, same
environment as `run.py`. Writes `context-tables.md`.

Executed here: node correspondence between two texts, two kinds of rename, and
the coverage of `ashe context`. Costs of handle requests remain simulated."""

import collections
import hashlib
import json
import re

import tiktoken
import tokenizers as hf

import edits
import projects
from prompts import PROTOCOLS, TASKS
from reps import QWEN, REPO, UNITS
from run import (ASHE, HERE, PATH, TOKS, WORK, ashe, count, edit_sets, find, load, modification, package,
                 statement, verified)

O2 = TOKS.index("o200k")
NS = (1, 4, 16, 64)
out = []


def n(text):
    return count(text)[O2]


def section(title, note, head, rows):
    out.append(f"## {title}\n\n{note}\n\n| " + " | ".join(head) + " |\n|" + "---|" * len(head) + "\n"
               + "".join("| " + " | ".join(map(str, r)) + " |\n" for r in rows))


def compact_json(value):
    return json.dumps(value, separators=(",", ":"))


def digest(text):
    return "sha256:" + hashlib.sha256(text.encode()).hexdigest()


# --- handles -----------------------------------------------------------------

def kind_name(kind):
    return re.sub(r"(?<!^)(?=[A-Z])", "_", kind).lower()


def units(source):
    """`{NodeId: (start, end, kind)}`. A `NodeId` is the node's place in the index."""
    return {i: node for i, node in enumerate(source.nodes) if node[2] in UNITS}


def view(source, a, b):
    """The protocol's view of one declaration: `#id` before each unit's line."""
    ids = collections.defaultdict(list)
    for i, (x, _, _) in units(source).items():
        if a <= x < b:
            ids[source.text.rfind("\n", 0, x) + 1].append(f"#{i}")
    offset, shown = source.text.rfind("\n", 0, a) + 1, []
    for line in source.text[offset:b].splitlines(True):
        shown.append((" ".join(ids[offset]) + " " if offset in ids else "") + line)
        offset += len(line)
    return "".join(shown).rstrip("\n") + "\n"


def index_view(source):
    lines = []
    for i, (x, y, kind) in units(source).items():
        if any((x, y) == (a, b) for a, b, _ in source.tops):
            end = y if kind in ("Struct", "Enum") else source.text.find("{", x, y)
            lines.append(f"#{i} {source.text[x:y if end < 0 else end].rstrip()}")
    return "\n".join(lines) + "\n"


def decl(source, at):
    return next((a, b) for a, b, _ in source.tops if a <= at < b)


def correspond(old, new, ranges):
    """`{old id: new id}` for units, from the edited byte ranges alone: no
    matching by content. Returns the map, the removed, the new and the ambiguous."""
    after = collections.defaultdict(list)
    for i, (x, y, kind) in units(new).items():
        after[(kind, x, y)].append(i)

    def shift(at):
        return sum((ny - nx) - (oy - ox) for (ox, oy), (nx, ny) in ranges if oy <= at)

    mapping, removed, ambiguous = {}, [], []
    for i, (x, y, kind) in units(old).items():
        inside = next((r for r in ranges if r[0][0] <= x and y <= r[0][1]), None)
        if inside:
            (ox, oy), (nx, ny) = inside
            key = (kind, nx, ny) if (ox, oy) == (x, y) else None  # the replaced node itself
        else:
            key = (kind, x + shift(x), y + shift(y))
        found = after.get(key, [])
        if len(found) == 1:
            mapping[i] = found[0]
            if not inside and not any(x <= ox and oy <= y for (ox, oy), _ in ranges):
                assert old.text[x:y] == new.text[key[1]:key[2]], "an untouched unit changed"
        elif found:
            ambiguous.append(i)
        else:
            removed.append(i)
    inserted = [i for i in units(new) if i not in set(mapping.values())]
    return mapping, removed, inserted, ambiguous


def moved_ranges(old, mapping):
    """Runs of consecutive units that moved by the same amount: `[first, last, by]`."""
    runs, previous = [], None
    for i in units(old):
        by = mapping[i] - i if i in mapping else None
        if by is not None and by == previous:
            runs[-1][1] = i
        elif by is not None:
            runs.append([i, i, by])
        previous = by
    return runs


def update(new, removed, inserted, extra):
    return compact_json({"version": 1, "status": "applied", "digestAfter": digest(new.text), **extra,
                         "new": [{"id": i, "kind": kind_name(units(new)[i][2])} for i in inserted],
                         "removed": removed})


def status(new, ranges):
    return edits.handle_status(ranges, new)[:-1] + f',"digestAfter":"{digest(new.text)}"}}'


def request(old, ops, watch=()):
    rows = []
    for kind, a, b, code in sorted(ops, key=lambda o: o[1]):
        i = next(i for i, (x, y, _) in units(old).items() if (x, y) == (a, b))
        node = {"id": i, "kind": kind_name(units(old)[i][2])}
        if kind == "insert":
            rows.append({"op": "insert", "anchor": node, "position": "after", "code": code})
        else:
            rows.append({"op": kind, "node": node, **({"code": code} if kind == "replace" else {})})
    body = {"version": 1, "file": PATH, "digest": digest(old.text), "operations": rows}
    if watch:
        body["watch"] = list(watch)
    return compact_json(body)


def mixed(number, a, b, text):
    """Replace, insert, delete in turn, so that later ids really move."""
    if number % 3 == 0:
        return ("replace", a, b, text.replace("+", "*", 1))
    if number % 3 == 1:
        return ("insert", a, b, text.replace("+", "-", 1))
    return ("delete", a, b, None)


def target_in(source, i):
    fn = find(source, "Function", f"fn total{projects.name(i)}(")
    return fn, find(source, "Assignment", "runningTotal = runningTotal", fn)


def parse_one(name, text):
    verified(name, text)
    return load({name: text})[name]


def grouped(base):
    rows, stats = [], []
    for many in NS:
        ops = []
        for i in range(many):
            _, (a, b) = target_in(base, i)
            ops.append(mixed(i, a, b, base.text[a:b]))
        text, ranges = edits.apply(base.text, ops)
        new = parse_one(f"grouped-{many}", text)
        mapping, removed, inserted, ambiguous = correspond(base, new, ranges)
        affected = {decl(new, x) for _, (x, _) in ranges}
        views = "".join(view(new, a, b) for a, b in sorted(affected))
        held = [decl(base, a) for _, a, _, _ in ops]
        watch = [i for i, (x, y, _) in units(base).items() if i in mapping and any(a <= x and y <= b for a, b in held)]
        plain = status(new, ranges)
        cells = [
            n(plain) + n(index_view(new)) + n(views),
            n(plain) + n(views),
            n(update(new, removed, inserted, {"moved": moved_ranges(base, mapping)})),
            n(update(new, removed, inserted, {"pairs": [[i, mapping[i]] for i in watch]})),
        ]
        rows.append([many, n(request(base, ops))] + cells)
        stats.append([many, len(units(base)), len(mapping), len(removed), len(inserted), len(ambiguous),
                      len(moved_ranges(base, mapping))])
    section("1. One request with N mixed operations in N functions",
            "Simulated reply cost, `o200k` (XL project). Correspondence computed on the parsed trees. "
            "`pairs` lists every unit of the declarations the agent had read.",
            ["N", "request", "outline + affected", "affected only", "update: moved ranges", "update: pairs"], rows)
    section("2. Correspondence found (executed on the trees)",
            "Every unit whose bytes were not touched kept its text. `ambiguous`: more than one candidate.",
            ["N", "units before", "mapped", "removed", "new", "ambiguous", "ranges needed"], stats)


def chain(base, choose, many, label):
    """N requests, one operation each. `choose(source, k)` gives the k-th target
    of the original text; later ids are followed through the correspondence,
    which also shows that they can be."""
    targets = [choose(base, k) for k in range(many)]
    held = sorted({decl(base, a) for a, _ in targets})
    ids = [next(i for i, (x, y, _) in units(base).items() if (x, y) == t) for t in targets]
    first_read = sum(n(view(base, a, b)) for a, b in held)
    totals = collections.Counter()
    current = base
    for k in range(many):
        a, b, _ = units(current)[ids[k]]
        op = mixed(k, a, b, current.text[a:b])
        text, ranges = edits.apply(current.text, [op])
        new = load({"chain": text})["chain"]
        mapping, removed, inserted, ambiguous = correspond(current, new, ranges)
        assert not ambiguous and all(i in mapping for i in ids[k + 1:]), (label, k)
        plain, sent = status(new, ranges), n(request(current, [op]))
        left = ids[k + 1:]
        if left:
            next_decl = decl(new, units(new)[mapping[left[0]]][0])
            reread = n(view(new, *next_decl))
            index = n(index_view(new))
        else:
            reread = index = 0
        totals["reread outline + function"] += sent + n(plain) + index + reread
        totals["reread function"] += sent + n(plain) + reread
        totals["update: moved ranges"] += sent + n(update(new, removed, inserted, {"moved": moved_ranges(current, mapping)}))
        totals["update: watched"] += n(request(current, [op], left)) + \
            n(update(new, removed, inserted, {"pairs": [[i, mapping[i]] for i in left]}))
        totals["read on demand"] += sent + n(plain)
        ids[k + 1:] = [mapping[i] for i in left]
        current = new
    verified(f"chain-{label}-{many}", current.text)
    instructions = n(PROTOCOLS["handles"] + TASKS["multi"])
    cells = [instructions + first_read + totals[key] for key in
             ("reread outline + function", "reread function", "update: moved ranges", "update: watched")]
    # Reading on demand reads the same declarations, each just before its edit.
    demand = instructions + first_read + totals["read on demand"] if len(held) == many else "-"
    return [label, many, len(held)] + cells + [demand]


def big_function(statements):
    body = "".join(f"    total = total + {i}\n" for i in range(statements))
    return ("fn accumulate(seed: Int) -> Int {\n    var total = seed\n" + body
            + "    return total\n}\n\nfn main() {\n    print(accumulate(1))\n}\n")


def exact(source, statement_text):
    return next((a, b) for a, b, k in source.units if k == "Assignment" and source.text[a:b] == statement_text)


def consecutive(base):
    rows = [chain(base, lambda s, k: target_in(s, k)[1], many, "N functions") for many in NS]
    for statements, counts in ((20, (1, 4, 16)), (80, NS)):
        big = parse_one(f"big-{statements}", big_function(statements))
        rows += [chain(big, lambda s, k: exact(s, f"total = total + {k}"),
                       many, f"one function, {statements} statements") for many in counts]
    section("3. N consecutive requests, one operation each",
            "Simulated `o200k` total: instructions, first read of the targets, every request and reply. `watched`: the "
            "request names the ids still needed and the reply translates only those. `read on demand`: each function is "
            "read just before its edit, so nothing has to be translated.",
            ["targets", "N", "declarations read", "reread outline + function", "reread function",
             "update: moved ranges", "update: watched", "read on demand"], rows)


# --- rename ------------------------------------------------------------------

def run_program(name, text):
    root = package(name, text)
    result = ashe(root, "run", str(root / PATH))
    return result.returncode, result.stdout


def references(name, offset):
    root = WORK / name
    result = ashe(root, "references", "--format", "text", ".", "--file", PATH, "--offset", str(offset))
    assert result.returncode == 0, result.stdout + result.stderr
    uses = [(int(p[3]), int(p[4])) for p in (line.split() for line in result.stdout.splitlines()) if p[0] == "use"]
    return uses, result.stdout


def replace_ranges(text, ranges, name):
    for a, b in sorted(ranges, reverse=True):
        text = text[:a] + name + text[b:]
    return text


def rename_executed():
    """A program where the name also means other things."""
    text = projects.generate(6).replace("fn main() {\n", """fn collide(seed: Int) -> Int {
    var bounded = seed
    bounded = bounded + 1
    return bounded
}

fn main() {
    print("bounded result follows")
    print(collide(1))
    print("inside a string \\(bounded(900, 7))")
""")
    original = run_program("rename-original", text)
    assert original[0] == 0, original
    at = text.index("fn bounded") + 3
    uses, response = references("rename-original", at)
    semantic = replace_ranges(text, uses + [(at, at + len("bounded"))], "clamped")
    textual = re.sub(r"\bbounded\b", "clamped", text)
    rows = []
    for label, changed in (("ranges from `ashe references`", semantic), ("textual replace all", textual)):
        code, stdout = run_program("rename-" + label.split()[0], changed)
        rows.append([label, changed.count("clamped"), "yes" if code == 0 else "no",
                     "same" if stdout == original[1] else "DIFFERENT"])
    section("4. Rename, executed",
            "A 6-block project plus a local variable and two string literals that use the same name, one of them with a "
            "call inside an interpolation.", ["method", "occurrences changed", "runs", "output"], rows)


def rename_cost(size, base):
    at = base.text.index("fn bounded") + 3
    uses, response = references(size, at)
    sets = edit_sets(base, projects.SIZES[size])
    assert len(sets["rename"]) == len(uses) + 1
    head = next(i for i, (x, y, k) in units(base).items() if base.text[x:y].startswith("fn bounded"))
    envelope = {"version": 1, "file": PATH, "digest": digest(base.text)}
    intent = compact_json({**envelope, "operations": [
        {"op": "rename", "node": {"id": head, "kind": "function"}, "name": "clamped"}]})
    textual = compact_json({**envelope, "operations": [{"op": "replace_all", "old": "bounded", "new": "clamped"}]})
    reply = compact_json({"version": 1, "status": "applied", "digestAfter": digest(base.text), "sites": len(uses) + 1})
    individual = request(base, sets["rename"])
    return [[size, len(uses) + 1, "one replacement per site (handles)", n(individual), "`references` " + str(n(response))],
            [size, len(uses) + 1, "hypothetical `rename` operation", n(intent) + n(reply), "-"],
            [size, len(uses) + 1, "hypothetical textual replace-all (not correct, see 4)", n(textual) + n(reply), "-"]]


# --- context -----------------------------------------------------------------

def context_items(root, symbol):
    result = ashe(root, "context", "--format", "text", ".", "--symbol", symbol, "--budget", "1000000")
    assert result.returncode == 0, result.stdout[:500] + result.stderr[:500]
    return result.stdout


def context_cost(base):
    mid = projects.name(projects.SIZES["L"] // 2)
    root = WORK / "L"
    symbols = ashe(root, "symbols", "--format", "text", ".").stdout
    rows = []
    for label, fn in (("leaf", f"unused{mid}"), ("ordinary", f"total{mid}"), ("caller of many", f"report{mid}"),
                      ("used by 60", "bounded")):
        a, b = find(base, "Function", f"fn {fn}(")
        full = context_items(root, f"Simulated.main#function:{fn}")
        rows.append([label, n(view(base, a, b)), n(base.text[a:b]), n(full)])
    section("6. Reading one function, 2,021 lines (measured)",
            f"`ashe symbols --format text` costs {n(symbols)} tokens; with the module and the name already known the id "
            "can be written without it.", ["target", "view with ids", "source alone", "`ashe context`, all tiers"], rows)
    a, b = find(base, "Function", f"fn report{mid}(")
    alone = n(view(base, a, b))
    full = n(context_items(root, f"Simulated.main#function:report{mid}"))
    broken = base.text[:a] + base.text[a:b].replace("const record", "const unusedValue = missingName\n    const record") + base.text[b:]
    diagnostic = verified("insufficient", broken, ok=False)
    old_fn = find(base, "Binding", "const record", (a, b))
    retry = request(base, [("insert", *old_fn, "print(1)")])
    extra, failed = full - alone, n(retry) + n(diagnostic) + full
    section("7. Reading too little (derived, no frequency assumed)",
            "Reading the dependencies up front costs `extra` on every task. Reading the function alone costs `failed` "
            "more only when that was not enough. Up front is cheaper when the chance of failing exceeds `extra/failed`.",
            ["function alone", "with dependencies", "extra", "failed attempt", "threshold"],
            [[alone, full, extra, failed, f"{extra / failed:.0%}"]])


def coverage():
    """Does `ashe context` return every top-level declaration the target names?"""
    generated = projects.generate(6)
    package("coverage", generated)
    verified("coverage", generated)
    rows = []
    roots = [("generated, 6 blocks", WORK / "coverage")]
    roots += [(p.parent.name, p.parent) for p in sorted(REPO.glob("benchmarks/ai-native/corpus/project/*/Package.ashe"))]
    for label, root in roots:
        listed = ashe(root, "symbols", "--format", "json", ".")
        if listed.returncode:
            rows.append([label, "-", "-", "not analyzable as checked out"])
            continue
        symbols = json.loads(listed.stdout)["symbols"]
        by_name = collections.defaultdict(list)
        for s in symbols:
            by_name[s["name"]].append(s["id"])
        targets = needed = 0
        missing = []
        for s in symbols:
            if s["kind"] != "function":
                continue
            text = (root / s["file"]).read_bytes()
            body = text[s["range"]["start"]:s["range"]["end"]].decode()
            body = re.sub(r'"(?:[^"\\]|\\.)*"', '""', re.sub(r"//.*", "", body))
            answer = context_items(root, s["id"])
            targets += 1
            for name in set(re.findall(r"(?<![.\w])[A-Za-z_]\w*(?!\s*:)", body)):
                ids = by_name.get(name, [])
                if len(ids) == 1 and ids[0] != s["id"]:
                    needed += 1
                    if ids[0] not in answer:
                        missing.append(f"{s['name']} → {name}")
        rows.append([label, targets, needed, ", ".join(missing[:4]) or "none"])
    section("8. What `ashe context` leaves out (executed)",
            "For each function, every top-level name its text spells (found with a regular expression, so a lower bound "
            "on what it depends on) looked up in the response.", ["package", "functions", "names needed", "missing"], rows)


# --- less repetitive code ----------------------------------------------------

def repetition():
    blocks = projects.SIZES["L"]
    plain = projects.generate(blocks)
    parts = plain.split("+ index\n")
    assert len(parts) == blocks + 1
    distinct = parts[0] + "".join(f"+ index + {i}\n{part}" for i, part in enumerate(parts[1:]))
    rows = []
    for label, text in (("equal lines", plain), ("each total line unique", distinct)):
        base = parse_one("rep-" + label.split()[0], text)
        for many in (1, 2, 4, 8, 16):
            ops = [modification(base, i) for i in range(many)]
            new_text, ranges = edits.apply(base.text, ops)
            new = parse_one(f"rep-{label.split()[0]}-{many}", new_text)
            cells = []
            for protocol in ("search-replace", "handles"):
                sent, reply = statement(base, new, ops, ranges, "human", protocol)
                shown = "".join(base.with_ids("human", *decl(base, a)) if protocol == "handles"
                                else base.fragment("human", *decl(base, a)) + "\n" for _, a, _, _ in ops)
                cells += [n(sent), n(PROTOCOLS[protocol] + TASKS["multi"]) + n(shown) + n(sent) + n(reply)]
            rows.append([label, many] + cells)
    section("9. Does repetition explain where handles win?", "Simulated, 2,021 lines, only the targets read.",
            ["code", "N", "search/replace output", "search/replace total", "handles output", "handles total"], rows)


def main():
    xl = projects.generate(projects.SIZES["XL"])
    large = projects.generate(projects.SIZES["L"])
    base_xl, base_l = parse_one("XL", xl), parse_one("L", large)
    grouped(base_xl)
    consecutive(base_xl)
    rename_executed()
    section("5. Rename, cost of stating it", "Simulated `o200k`: request and reply. Neither hypothetical operation exists.",
            ["size", "sites", "how", "tokens", "also read"], rename_cost("L", base_l) + rename_cost("XL", base_xl))
    context_cost(base_l)
    coverage()
    repetition()
    envelope = compact_json({"version": 1, "file": PATH, "digest": digest(large), "operations": []})
    fixtures = {f"{k}.ashe": hashlib.sha256(projects.generate(v).encode()).hexdigest()[:16] for k, v in projects.SIZES.items()}
    header = (f"# AI-5 local simulation: context, handle updates, rename\n\nGenerated by `context.py`. No model was "
              f"called. tiktoken {tiktoken.__version__}, tokenizers {hf.__version__}, Qwen file SHA-256 "
              f"`{hashlib.sha256(QWEN.read_bytes()).hexdigest()[:16]}…`, "
              f"{ashe(WORK, '--version').stdout.strip()}. Generated fixtures before `ashe fmt` "
              f"(SHA-256 prefixes): {', '.join(f'{k} `{v}`' for k, v in fixtures.items())}. The handle envelope, paid "
              f"once per file in a request, is {n(envelope)} `o200k` tokens.\n\n")
    (HERE / "context-tables.md").write_text(header + "\n".join(out))
    print(len(out), "tables")


main()
