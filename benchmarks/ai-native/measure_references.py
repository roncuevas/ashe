#!/usr/bin/env python3
"""Cost of recording references, one binary, variants interleaved per round.

`medium`, `large` and `dense` compare `ashe symbols` with `ashe references` of a
top-level declaration (the resolver records). `locals` compares `references` of
a local (the analyzer records too) with `references` of its function (it does
not), on the same package. `field` and `requirement` compare a member with its
owner in the same way; they are the `--suite members` cases. `--suite scale` and
`--suite calls` are exploratory: one field, or one function, with 100 to 20 000
uses. `--suite declarations` is also exploratory: `symbols` and `references` over
one file of 100 to 20 000 structs. `--suite types` compares `types`, for one
offset and for a whole file of 1000 typed expressions, with `symbols`.

`--baseline` adds the same `references` query on a second binary and pairs
against it, which separates one change's effect from another's.

Each sample must print exactly the expected document. The `references`
documents are computed here from the fixture text, never by the binary under
test. The two commands print different documents, so the difference covers
recording, name lookup, hashing and rendering together.

Usage:
  measure_references.py --binary BIN --output OUT.json [--warmup 5] [--repeats 60]
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import shutil
import statistics
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
BENCH = HERE.parent
ROOT = BENCH.parent
sys.path.insert(0, str(BENCH))
sys.path.insert(0, str(HERE))
import ab_check_latency as ab  # noqa: E402
import measure_check_latency as mcl  # noqa: E402
import measure_cli  # noqa: E402
import measure_symbols  # noqa: E402

DENSE_CALLS = 2000


def dense_project(calls: int = DENSE_CALLS) -> dict[str, str]:
    """One function used `calls` times in another module."""
    body = "".join("    print(target())\n" for _ in range(calls))
    return {
        "Package.ashe": 'package "Dense" {\n    version "0.1.0"\n}\n',
        "Sources/Lib.ashe": "public fn target() -> Int { return 1 }\n",
        "Sources/main.ashe": "import Lib\n\nfn main() {\n" + body + "}\n",
    }


def _place(file: str, text: str, start: int, name: str) -> dict:
    before = text[:start]
    return {
        "file": file,
        "location": {
            "column": len(before) - before.rfind("\n"),
            "line": before.count("\n") + 1,
        },
        "origin": "source",
        "range": {"end": start + len(name), "start": start},
    }


def expected_document(
    files: dict[str, str], symbol: str, declared_in: str, uses: list[tuple[str, str]]
) -> bytes:
    """`uses` lists `(file, marker)`: every occurrence of the marker, which ends
    where the name ends or starts with it. Fixtures are ASCII, so character and
    byte offsets agree."""
    name = symbol.rsplit(":", 1)[1]
    declaration = files[declared_in]
    kind = symbol.split("#", 1)[1].split(":", 1)[0]
    keyword = {"struct": "struct", "protocol": "protocol", "function": "fn"}[kind]
    target = _place(
        declared_in, declaration, declaration.index(f"{keyword} {name}") + len(keyword) + 1, name
    )
    references = []
    for file, marker in uses:
        text, start = files[file], 0
        while (found := text.find(marker, start)) >= 0:
            references.append(_place(file, text, found + marker.index(name), name))
            start = found + len(marker)
    references.sort(key=lambda place: (place["file"], place["range"]["start"]))
    mentioned = sorted({target["file"], *(place["file"] for place in references)})
    document = {
        "command": "references",
        "files": [
            {"file": file, "sha256": hashlib.sha256(files[file].encode()).hexdigest()}
            for file in mentioned
        ],
        "references": references,
        "schemaVersion": 1,
        "success": True,
        "target": {**target, "id": symbol, "kind": kind, "name": name},
    }
    return (json.dumps(document, indent=2, sort_keys=True) + "\n").encode()


LOCALS = 1000


def locals_project(count: int = LOCALS) -> dict[str, str]:
    """One function with `count` bindings, each used twice."""
    body = "".join(f"    const v{i:04} = {i}\n    print(v{i:04} + v{i:04})\n" for i in range(count))
    return {
        "Package.ashe": 'package "Locals" {\n    version "0.1.0"\n}\n',
        "Sources/main.ashe": "fn main() {\n" + body + "}\n",
    }


def expected_local_document(files: dict[str, str], name: str) -> tuple[str, bytes]:
    """The id and document of the local `name` of `main`."""
    file = "Sources/main.ashe"
    text = files[file]
    definition = text.index(f"const {name}") + len("const ")
    first = text.index(f"print({name}") + len("print(")
    symbol = f"Locals.main#function:main/local:{name}@{definition}"
    document = {
        "command": "references",
        "files": [{"file": file, "sha256": hashlib.sha256(text.encode()).hexdigest()}],
        "references": [
            _place(file, text, first, name),
            _place(file, text, first + len(name) + len(" + "), name),
        ],
        "schemaVersion": 1,
        "success": True,
        "target": {**_place(file, text, definition, name), "id": symbol, "kind": "local", "name": name},
    }
    return symbol, (json.dumps(document, indent=2, sort_keys=True) + "\n").encode()


FIELD_USES = 1000
CONFORMERS = 100
SCALE = (100, 1000, 10000, 20000)


def field_project(uses: int = FIELD_USES) -> dict[str, str]:
    """One struct field read `uses` times."""
    body = "".join("    print(holder.value)\n" for _ in range(uses))
    return {
        "Package.ashe": 'package "Fields" {\n    version "0.1.0"\n}\n',
        "Sources/main.ashe": "struct Holder { value: Int }\n\nfn main() {\n"
        "    const holder = Holder(value: 1)\n" + body + "}\n",
    }


def requirement_project(count: int = CONFORMERS) -> dict[str, str]:
    """`count` structs satisfying one requirement, read once through a bound."""
    structs = "".join(f"struct S{i:03}: Shape {{ area: Int }}\n" for i in range(count))
    return {
        "Package.ashe": 'package "Shapes" {\n    version "0.1.0"\n}\n',
        "Sources/main.ashe": "protocol Shape { var area: Int { get } }\n" + structs
        + "fn read<T: Shape>(_ v: borrow T) -> Int { return v.area }\n"
        "fn main() {\n    print(read(S000(area: 1)))\n}\n",
    }


def _member_document(files: dict[str, str], target: dict, references: list, related: list) -> bytes:
    file = "Sources/main.ashe"
    document = {
        "command": "references",
        "files": [{"file": file, "sha256": hashlib.sha256(files[file].encode()).hexdigest()}],
        "references": references,
        "relatedTo": related,
        "schemaVersion": 1,
        "success": True,
        "target": target,
    }
    return (json.dumps(document, indent=2, sort_keys=True) + "\n").encode()


def expected_field_document(files: dict[str, str]) -> tuple[str, bytes]:
    file = "Sources/main.ashe"
    text = files[file]
    symbol = "Fields.main#struct:Holder.value"

    def place(start: int) -> dict:
        return _place(file, text, start, "value")

    declaration = place(text.index("value: Int"))
    # The literal's label, then every read.
    starts = [text.index("Holder(value") + len("Holder(")]
    found = 0
    while (found := text.find("holder.value", found)) >= 0:
        starts.append(found + len("holder."))
        found += 1
    target = {**declaration, "id": symbol, "kind": "field", "name": "value"}
    return symbol, _member_document(files, target, [place(s) for s in starts], [])


def expected_requirement_document(files: dict[str, str]) -> tuple[str, bytes]:
    file = "Sources/main.ashe"
    text = files[file]
    symbol = "Shapes.main#protocol:Shape.area"

    def place(start: int) -> dict:
        return _place(file, text, start, "area")

    declaration = place(text.index("var area") + len("var "))
    related, found = [], 0
    while (found := text.find(": Shape {", found)) >= 0:
        struct = text[text.rindex("struct ", 0, found) + len("struct "):found]
        related.append({
            **place(text.index("area", found)),
            "id": f"Shapes.main#struct:{struct}.area",
            "kind": "field",
            "name": "area",
            "relation": "satisfiedBy",
        })
        found += 1
    related.sort(key=lambda entry: entry["id"])
    target = {**declaration, "id": symbol, "kind": "requirement", "name": "area"}
    use = place(text.index("v.area") + len("v."))
    return symbol, _member_document(files, target, [use], related)


def declarations_project(count: int) -> dict[str, str]:
    """One file of `count` structs, the last one used once."""
    structs = "".join(f"struct S{i:05} {{ value: Int }}\n" for i in range(count))
    return {
        "Package.ashe": 'package "Declarations" {\n    version "0.1.0"\n}\n',
        "Sources/main.ashe": structs
        + f"fn main() {{\n    print(S{count - 1:05}(value: 1).value)\n}}\n",
    }


def expected_declarations(files: dict[str, str], count: int) -> bytes:
    """The `symbols` document of `declarations_project(count)`."""
    file = "Sources/main.ashe"
    text = files[file]

    def record(kind: str, name: str, head: str, signature: str | None) -> dict:
        start = text.index(f"{head} {name}")
        end = text.index("}", start) + 1
        place = _place(file, text, start, name)
        return {
            "abi": None,
            "file": file,
            "id": f"Declarations.main#{kind}:{name}",
            "kind": kind,
            "library": None,
            "location": place["location"],
            "module": "main",
            "name": name,
            "namespace": "value" if kind == "function" else "type",
            "package": "Declarations",
            "range": {"end": end, "start": start},
            "signature": signature,
            "visibility": "private",
        }

    records = [record("struct", f"S{i:05}", "struct", None) for i in range(count)]
    records.append(record("function", "main", "fn", "fn main()"))
    document = {"command": "symbols", "schemaVersion": 1, "success": True, "symbols": records}
    return (json.dumps(document, indent=2, sort_keys=True) + "\n").encode()


TYPED_LINES = 500


def types_project(lines: int = TYPED_LINES) -> dict[str, str]:
    """Each line holds two typed expressions, the call and its argument."""
    return {
        "Package.ashe": 'package "Typed" {\n    version "0.1.0"\n}\n',
        "Sources/main.ashe": "fn main() {\n" + "    print(1)\n" * lines + "}\n",
    }


def expected_types(files: dict[str, str], offset: int | None = None) -> bytes:
    """The `types` document of `types_project`, for one offset or all."""
    file = "Sources/main.ashe"
    text = files[file]

    def entry(start: int, end: int, type_: str) -> dict:
        place = _place(file, text, start, text[start:end])
        return {
            "location": place["location"],
            "range": place["range"],
            "symbols": [],
            "type": type_,
        }

    entries, found = [], 0
    while (found := text.find("print(1)", found)) >= 0:
        entries.append(entry(found, found + len("print(1)"), "Unit"))
        entries.append(entry(found + 6, found + 7, "Int"))
        found += 1
    if offset is not None:
        inside = [e for e in entries if e["range"]["start"] <= offset < e["range"]["end"]]
        entries = [min(inside, key=lambda e: e["range"]["end"] - e["range"]["start"])]
    document = {
        "command": "types",
        "files": [{"file": file, "sha256": hashlib.sha256(text.encode()).hexdigest()}],
        "schemaVersion": 1,
        "success": True,
        "total": len(entries),
        "truncated": False,
        "types": entries,
    }
    return (json.dumps(document, indent=2, sort_keys=True) + "\n").encode()


def expected_main_symbols(files: dict[str, str]) -> bytes:
    """The `symbols` document of a package holding only `fn main`."""
    file = "Sources/main.ashe"
    text = files[file]
    start = text.index("fn main")
    record = {
        "abi": None,
        "file": file,
        "id": "Typed.main#function:main",
        "kind": "function",
        "library": None,
        "location": _place(file, text, start, "fn")["location"],
        "module": "main",
        "name": "main",
        "namespace": "value",
        "package": "Typed",
        "range": {"end": text.rindex("}") + 1, "start": start},
        "signature": "fn main()",
        "visibility": "private",
    }
    document = {"command": "symbols", "schemaVersion": 1, "success": True, "symbols": [record]}
    return (json.dumps(document, indent=2, sort_keys=True) + "\n").encode()


def types_fixtures(work: Path) -> dict[str, tuple]:
    """The same shape as `fixtures`; a list selects `types`."""
    files = types_project()
    root = mcl.write_files(work / "typed", files)
    offset = files["Sources/main.ashe"].index("print(1)") + 6 + 13 * (TYPED_LINES // 2)
    symbols = expected_main_symbols(files)
    return {
        "types_offset": (root, ["--offset", str(offset)], expected_types(files, offset), symbols),
        "types_file": (root, [], expected_types(files), symbols),
    }


def member_fixtures(work: Path, suite: str) -> dict[str, tuple]:
    """The same shape as `fixtures`, with the owner as the baseline."""
    cases = {}
    if suite == "members":
        field = field_project()
        requirement = requirement_project()
        holder = "Fields.main#struct:Holder"
        shape = "Shapes.main#protocol:Shape"
        for name, files, expected, owner, uses in (
            ("field", field, expected_field_document(field), holder, "Holder("),
            ("requirement", requirement, expected_requirement_document(requirement), shape, ": Shape"),
        ):
            owned = expected_document(files, owner, "Sources/main.ashe", [("Sources/main.ashe", uses)])
            root = mcl.write_files(work / name, files)
            cases[name] = (root, expected[0], expected[1], None, (owner, owned))
    elif suite == "declarations":
        for count in (*SCALE[:2], 5000, *SCALE[2:]):
            files = declarations_project(count)
            root = mcl.write_files(work / f"declarations{count}", files)
            cases[f"symbols{count}"] = (root, None, expected_declarations(files, count), None)
            symbol = f"Declarations.main#struct:S{count - 1:05}"
            document = expected_document(
                files, symbol, "Sources/main.ashe",
                [("Sources/main.ashe", f"print(S{count - 1:05}")],
            )
            cases[f"references{count}"] = (root, symbol, document, None)
    elif suite == "calls":
        for count in SCALE:
            files = dense_project(count)
            symbol = "Dense.Lib#function:target"
            document = expected_document(
                files, symbol, "Sources/Lib.ashe", [("Sources/main.ashe", "target()")]
            )
            root = mcl.write_files(work / f"calls{count}", files)
            cases[f"calls{count}"] = (root, symbol, document, None)
    else:
        for count in SCALE:
            files = field_project(count)
            symbol, document = expected_field_document(files)
            holder = "Fields.main#struct:Holder"
            owned = expected_document(files, holder, "Sources/main.ashe", [("Sources/main.ashe", "Holder(")])
            root = mcl.write_files(work / f"uses{count}", files)
            cases[f"uses{count}"] = (root, symbol, document, None, (holder, owned))
    return cases


def tree_files(root: Path) -> dict[str, str]:
    return {
        path.relative_to(root).as_posix(): path.read_text(encoding="utf-8")
        for path in root.rglob("*.ashe")
    }


def fixtures(work: Path) -> dict[str, tuple]:
    """`name -> (root, symbol, expected references, expected symbols[, baseline])`."""
    medium = work / "medium"
    shutil.copytree(mcl.MEDIUM, medium, ignore=shutil.ignore_patterns(".ashe"))
    large = mcl.write_files(work / "large", mcl.generated_large_project())
    dense = mcl.write_files(work / "dense", dense_project())
    many = mcl.write_files(work / "locals", locals_project())
    local_symbol, local_document = expected_local_document(locals_project(), "v0500")
    function_symbol = "Locals.main#function:main"
    function_document = expected_document(
        locals_project(), function_symbol, "Sources/main.ashe", []
    )
    medium_symbol = "ModulesBasic.Geometry.Point#struct:Point"
    large_symbol = "LargeGenerated.Gen.M000#function:f000_00"
    dense_symbol = "Dense.Lib#function:target"
    listed = measure_symbols.expected_outputs()
    return {
        "medium": (
            medium,
            medium_symbol,
            expected_document(
                tree_files(medium),
                medium_symbol,
                "Sources/Geometry/Point.ashe",
                [
                    ("Sources/Geometry/Point.ashe", "-> Point"),
                    ("Sources/Geometry/Point.ashe", "return Point"),
                    ("Sources/Geometry/Point.ashe", "borrow Point"),
                    ("Sources/main.ashe", "= Point"),
                ],
            ),
            listed["medium"],
        ),
        "large": (
            large,
            large_symbol,
            expected_document(
                tree_files(large), large_symbol, "Sources/Gen/M000.ashe",
                [("Sources/main.ashe", "f000_00(")],
            ),
            listed["large"],
        ),
        "dense": (
            dense,
            dense_symbol,
            expected_document(
                tree_files(dense), dense_symbol, "Sources/Lib.ashe",
                [("Sources/main.ashe", "target()")],
            ),
            None,
        ),
        "locals": (many, local_symbol, local_document, None, (function_symbol, function_document)),
    }


def references_command(binary: Path, target: Path, symbol: str) -> list[str]:
    return [str(binary), "references", "--format", "json", str(target), "--symbol", symbol]


def main(argv: list[str] | None = None) -> int:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--binary", type=Path, required=True)
    p.add_argument("--output", type=Path, required=True)
    p.add_argument("--warmup", type=int, default=5)
    p.add_argument("--repeats", type=int, default=60)
    p.add_argument("--suite", choices=("default", "members", "scale", "calls", "declarations", "types"), default="default")
    p.add_argument("--baseline", type=Path)
    a = p.parse_args(argv)
    if not a.binary.is_file():
        p.error(f"--binary is not a file: {a.binary}")
    if a.repeats < 1 or a.warmup < 0:
        p.error("--repeats must be at least 1 and --warmup at least 0")
    if a.baseline is not None and not a.baseline.is_file():
        p.error(f"--baseline is not a file: {a.baseline}")
    binary = a.binary.resolve()

    with tempfile.TemporaryDirectory(prefix="ashe-references-") as d:
        if a.suite == "default":
            cases = fixtures(Path(d))
        elif a.suite == "types":
            cases = types_fixtures(Path(d))
        else:
            cases = member_fixtures(Path(d), a.suite)
        report: dict = {
            "loadavg_before_run": list(os.getloadavg()),
            "warmup": a.warmup,
            "repeats": a.repeats,
            "provenance": {
                "repository_revision": measure_cli.repository_revision(ROOT),
                "host": platform.platform(),
                "binary_sha256": ab.sha256_file(binary),
                "baseline_sha256": a.baseline and ab.sha256_file(a.baseline),
            },
            "classes": {},
        }
        for name, (root, symbol, references, symbols, *baseline) in cases.items():
            def query(under_test: Path) -> list[str]:
                if symbol is None:
                    return measure_symbols.symbols_command(under_test, root)
                if isinstance(symbol, list):
                    return [str(under_test), "types", "--format", "json", str(root),
                            "--file", "Sources/main.ashe", *symbol]
                return references_command(under_test, root, symbol)

            if isinstance(symbol, list):
                subject = "types"
            else:
                subject = "symbols" if symbol is None else "references"
            commands = {subject: (query(binary), references.decode())}
            if symbols is not None:
                commands["symbols"] = (measure_symbols.symbols_command(binary, root), symbols.decode())
            for function, document in baseline:
                commands["top_level"] = (references_command(binary, root, function), document.decode())
            if a.baseline is not None:
                commands["baseline"] = (query(a.baseline.resolve()), references.decode())
            samples: dict[str, list[dict]] = {label: [] for label in commands}
            for r in range(a.warmup + a.repeats):
                order = list(commands) if r % 2 == 0 else list(reversed(commands))
                for label in order:
                    command, stdout = commands[label]
                    measured = measure_cli.measure_command(command)
                    mcl.require_exact(measured, command, stdout)
                    if r >= a.warmup:
                        samples[label].append(measured)
            row: dict = {"output_bytes": {label: len(out) for label, (_, out) in commands.items()}}
            for label, taken in samples.items():
                ms = [s["elapsed_seconds"] * 1000 for s in taken]
                rss = [s["peak_rss_bytes"] / (1024 * 1024) for s in taken]
                row[label] = {
                    "p50_ms": measure_cli.percentile(ms, 0.5),
                    "p95_ms": measure_cli.percentile(ms, 0.95),
                    "median_rss_mib": statistics.median(rss),
                    "all_ms": [round(x, 3) for x in ms],
                    "all_rss_mib": [round(x, 3) for x in rss],
                }
            reference_point = next(
                (
                    name
                    for name in ("baseline", "symbols", "top_level")
                    if name in samples and name != subject
                ),
                None,
            )
            if reference_point in samples:
                row["paired_against"] = reference_point
                deltas = [
                    (on["elapsed_seconds"] - off["elapsed_seconds"]) * 1000
                    for on, off in zip(samples[subject], samples[reference_point])
                ]
                row["paired_median_delta_ms"] = statistics.median(deltas)
                row["paired_median_delta_ci95_ms"] = list(ab.bootstrap_median_ci(deltas))
                memory = [
                    (on["peak_rss_bytes"] - off["peak_rss_bytes"]) / (1024 * 1024)
                    for on, off in zip(samples[subject], samples[reference_point])
                ]
                row["paired_median_rss_delta_mib"] = statistics.median(memory)
                row["paired_median_rss_delta_ci95_mib"] = list(ab.bootstrap_median_ci(memory))
            report["classes"][name] = row
    report["loadavg_after_run"] = list(os.getloadavg())
    a.output.write_text(json.dumps(report, indent=2) + "\n")
    for name, row in report["classes"].items():
        for label in ("symbols", "references", "types"):
            if label in row:
                m = row[label]
                print(f"{name:7} {label:10} p50={m['p50_ms']:.2f} p95={m['p95_ms']:.2f} "
                      f"rss={m['median_rss_mib']:.2f} bytes={row['output_bytes'][label]}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
