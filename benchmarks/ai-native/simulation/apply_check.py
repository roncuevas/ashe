"""A9 of AI-5.2b: every edit of the simulation goes through `apply` and gives the
expected text. `python apply_check.py WORK_DIR`; needs `ASHE`, `DUMP` and `TOOL`
(the `ashe-representations` binary). No model is called."""

import hashlib
import json
import os
import subprocess
import sys
from pathlib import Path

import edits
import projects
import run
from reps import UNITS

TOOL = Path(os.environ["TOOL"]).resolve()


def applied(directory, text, ids, ops):
    """The text `apply` returns for `ops`, `(kind, a, b, code)` over `text`."""
    (directory / "case.ashe").write_text(text)
    operations = []
    for kind, a, b, code in ops:
        node_id, node_kind = ids[(a, b)]
        node = {"id": node_id, "kind": node_kind}
        if kind == "insert":
            operations.append({"op": "insert", "anchor": node, "position": "after", "code": code})
        elif kind == "replace":
            operations.append({"op": "replace", "node": node, "code": code})
        else:
            operations.append({"op": "delete", "node": node})
    request = {"version": 1, "file": "case.ashe",
               "digest": "sha256:" + hashlib.sha256(text.encode()).hexdigest(), "operations": operations}
    out = subprocess.run([str(TOOL), "apply", "case.ashe", "-"], cwd=directory, input=json.dumps(request),
                         capture_output=True, text=True)
    response = json.loads(out.stdout)
    if len(operations) > 64:
        untouched = (directory / "case.ashe").read_text() == text
        print("over the limit:", len(operations), "operations; exit", out.returncode, "; keys", sorted(response),
              "; codes", [e["code"] for e in response["errors"]], "; file unchanged", untouched)
        assert response["status"] == "rejected" and "source" not in response and untouched
    return response


def handles(source):
    ids = {}
    for number, (a, b, kind) in enumerate(source.nodes):
        if kind in UNITS:
            ids.setdefault((a, b), (number, "".join("_" + c.lower() if c.isupper() else c for c in kind).lstrip("_")))
    return ids


def check(label, directory, source, ops, expected, results):
    response = applied(directory, source.text, handles(source), ops)
    if response["status"] != "applied":
        results["rejected"].append((label, response["errors"][0]["code"], response["errors"][0]["message"]))
    elif response["source"] != expected:
        results["different"].append(label)
    else:
        results["equal"].append(label)


def main():
    results = {"equal": [], "different": [], "rejected": []}
    directory = run.WORK / "apply"
    directory.mkdir(parents=True, exist_ok=True)
    for size, blocks in projects.SIZES.items():
        root = run.package(size, projects.generate(blocks))
        assert run.ashe(root, "fmt", run.PATH).returncode == 0
        text = (root / run.PATH).read_text()
        base = run.load({size: text})[size]
        for name, ops in run.edit_sets(base, blocks).items():
            expected, _ = edits.apply(text, ops)
            check(f"{size} {name}", directory, base, ops, expected, results)
        n = projects.name(blocks // 2)
        for task, (good, bad, kind) in run.FIXES.items():
            header = {"fix-type": f"fn unused{n}(", "fix-ownership": f"async fn gather{n}(",
                      "fix-try": f"fn report{n}("}[task]
            at = text.index(header)
            where = text.index(good, at) if good in text[at:] else text.index(good.split("\n")[0], at)
            broken_text = text[:where] + bad + text[where + len(good):]
            broken = run.load({f"{size}-{task}": broken_text})[f"{size}-{task}"]
            fn = run.find(broken, "Function", header)
            if kind == "Function":
                a, b = fn
                code = broken.text[a:b].replace("(count: Int)", "(count: own Int)")
            else:
                a, b = next((x, y) for x, y, k in broken.units if k == kind and fn[0] <= x and y <= fn[1]
                            and bad.strip() in broken.text[x:y] or k == kind and fn[0] <= x and y <= fn[1]
                            and broken.text[x:y] in bad)
                code = broken.text[a:b].replace(bad.strip(), good.strip())
            check(f"{size} {task}", directory, broken, [("replace", a, b, code)], text, results)
    print(json.dumps({key: len(value) for key, value in results.items()}))
    for key in ("different", "rejected"):
        for row in results[key]:
            print(key, row)


if __name__ == "__main__":
    main()
