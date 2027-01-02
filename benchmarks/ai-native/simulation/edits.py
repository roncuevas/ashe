"""The deterministic edits of each task, and how each protocol would state them."""

import difflib
import hashlib
import json

from reps import render

PATH = "Sources/main.ashe"


def line_start(text, at):
    return text.rfind("\n", 0, at) + 1


def line_end(text, at):
    end = text.find("\n", at)
    return len(text) if end < 0 else end + 1


def apply(text, ops):
    """`ops` are `(kind, a, b, code)` over `text`; returns the new text and, per
    op, the old range and the new range that differ."""
    out, ranges, last, shift = [], [], 0, 0
    for kind, a, b, code in sorted(ops, key=lambda o: o[1]):
        if kind == "replace":
            start, end, new = a, b, code
        elif kind == "delete":
            start, end, new = line_start(text, a), line_end(text, b - 1), ""
        else:
            start = end = line_end(text, b - 1)
            indent = text[line_start(text, a):a]
            new = ("\n" if code.startswith("fn ") else "") + indent + code + "\n"
        out += [text[last:start], new]
        ranges.append(((start, end), (start + shift, start + shift + len(new))))
        shift += len(new) - (end - start)
        last = end
    return "".join(out + [text[last:]]), ranges


def _unique_window(items, whole, i, j, joined):
    """Widen `items[i:j]` until its text appears once in the whole."""
    left = True
    while j <= i or whole.count(joined(items[i:j])) > 1:
        if i == 0 and j == len(items):
            break
        if (left and i > 0) or j == len(items):
            i -= 1
        else:
            j += 1
        left = not left
    return i, j


def hunks(old, new, ranges, form):
    """Search and replace blocks: `(search, replacement)` pairs."""
    if form == "human":
        a, b = old.text.splitlines(True), new.text.splitlines(True)
        joined = "".join

        def span(source, x, y):
            i = source.text.count("\n", 0, x)
            return i, i + source.text[x:y].count("\n") + (0 if y == x or source.text[y - 1] == "\n" else 1)
    else:
        a = [w for w, _ in old.pieces(form)]
        b = [w for w, _ in new.pieces(form)]
        joined = render

        def span(source, x, y):
            return source.within(form, x, y)
    found, whole = [], joined(a)
    for (ox, oy), (nx, ny) in ranges:
        i, j = span(old, ox, oy)
        k, m = span(new, nx, ny)
        while i < j and k < m and a[i] == b[k]:
            i, k = i + 1, k + 1
        while i < j and k < m and a[j - 1] == b[m - 1]:
            j, m = j - 1, m - 1
        if i == j and k == m:
            continue
        x, y = _unique_window(a, whole, i, j, joined)
        k, m = k - (i - x), m + (y - j)
        if found and x < found[-1][1]:
            px, py, pk, pm = found.pop()
            x, y, k, m = px, max(py, y), pk, max(pm, m)
        found.append((x, y, k, m))
    return [(joined(a[i:j]), joined(b[k:m])) for i, j, k, m in found]


def search_replace(old, new, ranges, form):
    def block(s, r):
        s, r = s.rstrip("\n"), r.rstrip("\n")
        return f"<<<<<<< SEARCH\n{s}\n=======\n{r}\n>>>>>>> REPLACE\n"

    return PATH + "\n" + "".join(block(s, r) for s, r in hunks(old, new, ranges, form))


def unified_diff(old, new):
    return "".join(difflib.unified_diff(old.text.splitlines(True), new.text.splitlines(True), "a/" + PATH, "b/" + PATH))


def kind_of(source, a, b):
    kind = next(k for x, y, k in source.units if (x, y) == (a, b))
    return "".join("_" + c.lower() if c.isupper() else c for c in kind).lstrip("_")


def handle_request(old, new, ops, ranges, form, digits=64):
    out = []
    for (kind, a, b, code), (_, (x, y)) in zip(sorted(ops, key=lambda o: o[1]), ranges):
        node = {"id": old.unit_id(a, b), "kind": kind_of(old, a, b)}
        if kind != "delete" and form == "minimal":
            code = new.fragment("minimal", x, y)
        if kind == "replace":
            out.append({"op": "replace", "node": node, "code": code})
        elif kind == "delete":
            out.append({"op": "delete", "node": node})
        else:
            out.append({"op": "insert", "anchor": node, "position": "after", "code": code.strip()})
    digest = hashlib.sha256(old.bytes).hexdigest()[:digits]
    return json.dumps({"version": 1, "file": PATH, "digest": "sha256:" + digest, "operations": out},
                      separators=(",", ":"))


def handle_status(ranges, new):
    changed = [{"operation": n, "firstLine": new.text.count("\n", 0, x) + 1, "lastLine": new.text.count("\n", 0, y) + 1}
               for n, (_, (x, y)) in enumerate(ranges)]
    return json.dumps({"version": 1, "status": "applied", "changed": changed}, separators=(",", ":"))
