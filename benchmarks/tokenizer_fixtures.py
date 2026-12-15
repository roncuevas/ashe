"""Shared manifest and discovery rules for tokenizer comparison fixtures."""

from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
FIXTURE_ROOT = ROOT / "benchmarks" / "fixtures" / "tokenizer"
TASKS = {
    "summary": {
        "description": "calculate two line totals and print their sum",
        "expected_stdout": "total=53.25\n",
    },
    "invoice": {
        "description": "sum line-item tuples and apply an optional coupon fallback",
        "expected_stdout": "subtotal=61.25\ntotal=56.25\n",
    },
    "generics": {
        "description": "pass integer and string arrays through one inferred generic identity function",
        "expected_stdout": "first=7,ashe,count=3,2\n",
    },
    "array_copy": {
        "description": "append to a copied array while preserving the original array value",
        "expected_stdout": "original=[1, 2, 3],changed=[1, 2, 3, 9]\n",
    },
    "protocols": {
        "description": "read a required identifier through a protocol-constrained generic function",
        "expected_stdout": "id=42\n",
    },
}
VARIANTS = frozenset(
    {"canonical", "canonical-commented", "compact", "compact-commented"}
)
LANGUAGE_EXTENSIONS = {
    "ashe": "ashe",
    "julia": "jl",
    "kotlin": "kt",
    "lua": "lua",
    "python": "py",
    "ruby": "rb",
    "rust": "rs",
    "swift": "swift",
}


def discover_fixtures(
    fixture_root: Path = FIXTURE_ROOT,
) -> tuple[list[tuple[str, str, str, Path]], list[str]]:
    """Return recognized fixtures and all manifest/coverage problems."""
    fixtures = []
    issues = []
    if not fixture_root.is_dir():
        return [], [f"fixture root is missing: {fixture_root}"]

    language_dirs = sorted(path for path in fixture_root.iterdir() if path.is_dir())
    present_languages = {path.name for path in language_dirs}
    for language_dir in language_dirs:
        language = language_dir.name
        extension = LANGUAGE_EXTENSIONS.get(language)
        if extension is None:
            issues.append(f"unrecognized language directory: {language_dir}")
            continue

        seen = set()
        for path in sorted(language_dir.iterdir()):
            if not path.is_file():
                issues.append(f"unexpected non-file fixture entry: {path}")
                continue
            parts = path.name.split(".")
            if len(parts) != 3:
                issues.append(f"invalid fixture filename: {path}")
                continue
            task, variant, actual_extension = parts
            if task not in TASKS:
                issues.append(f"unrecognized task in fixture filename: {path}")
                continue
            if variant not in VARIANTS:
                issues.append(f"unrecognized variant in fixture filename: {path}")
                continue
            if actual_extension != extension:
                issues.append(
                    f"expected .{extension} extension for {language} fixture: {path}"
                )
                continue
            try:
                path.read_text(encoding="utf-8")
            except UnicodeDecodeError:
                issues.append(f"fixture is not valid UTF-8: {path}")
                continue
            key = (task, variant)
            seen.add(key)
            fixtures.append((language, task, variant, path))

        expected = {(task, variant) for task in TASKS for variant in VARIANTS}
        for task, variant in sorted(expected - seen):
            issues.append(f"missing fixture for {language}: {task}.{variant}.{extension}")

    for language in sorted(LANGUAGE_EXTENSIONS.keys() - present_languages):
        issues.append(f"missing language fixture directory: {language}")

    if not language_dirs:
        issues.append(f"no language fixture directories found under {fixture_root}")
    return fixtures, issues
