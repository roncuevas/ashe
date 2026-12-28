#!/usr/bin/env python3
"""Cost of recording references, one binary, variants interleaved per round.

`medium`, `large` and `dense` compare `ashe symbols` with `ashe references` of a
top-level declaration (the resolver records). `locals` compares `references` of
a local (the analyzer records too) with `references` of its function (it does
not), on the same package.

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
    keyword = "struct" if "#struct:" in symbol else "fn"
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
        "target": {**target, "id": symbol, "kind": "struct" if "#struct:" in symbol else "function", "name": name},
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
    a = p.parse_args(argv)
    if not a.binary.is_file():
        p.error(f"--binary is not a file: {a.binary}")
    if a.repeats < 1 or a.warmup < 0:
        p.error("--repeats must be at least 1 and --warmup at least 0")
    binary = a.binary.resolve()

    with tempfile.TemporaryDirectory(prefix="ashe-references-") as d:
        cases = fixtures(Path(d))
        report: dict = {
            "loadavg_before_run": list(os.getloadavg()),
            "warmup": a.warmup,
            "repeats": a.repeats,
            "provenance": {
                "repository_revision": measure_cli.repository_revision(ROOT),
                "host": platform.platform(),
                "binary_sha256": ab.sha256_file(binary),
            },
            "classes": {},
        }
        for name, (root, symbol, references, symbols, *baseline) in cases.items():
            commands = {"references": (references_command(binary, root, symbol), references.decode())}
            if symbols is not None:
                commands["symbols"] = (measure_symbols.symbols_command(binary, root), symbols.decode())
            for function, document in baseline:
                commands["top_level"] = (references_command(binary, root, function), document.decode())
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
            reference_point = "symbols" if "symbols" in samples else "top_level"
            if reference_point in samples:
                row["paired_against"] = reference_point
                deltas = [
                    (on["elapsed_seconds"] - off["elapsed_seconds"]) * 1000
                    for on, off in zip(samples["references"], samples[reference_point])
                ]
                row["paired_median_delta_ms"] = statistics.median(deltas)
                row["paired_median_delta_ci95_ms"] = list(ab.bootstrap_median_ci(deltas))
            report["classes"][name] = row
    report["loadavg_after_run"] = list(os.getloadavg())
    a.output.write_text(json.dumps(report, indent=2) + "\n")
    for name, row in report["classes"].items():
        for label in ("symbols", "references"):
            if label in row:
                m = row[label]
                print(f"{name:7} {label:10} p50={m['p50_ms']:.2f} p95={m['p95_ms']:.2f} "
                      f"rss={m['median_rss_mib']:.2f} bytes={row['output_bytes'][label]}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
