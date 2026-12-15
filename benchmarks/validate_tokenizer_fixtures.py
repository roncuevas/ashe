#!/usr/bin/env python3
"""Run available language fixtures and compare their observable output."""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import hashlib
import json
import platform
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from tokenizer_fixtures import (
    FIXTURE_ROOT,
    LANGUAGE_EXTENSIONS,
    TASKS,
    discover_fixtures,
)


ROOT = Path(__file__).resolve().parents[1]


def run(command: list[str], timeout: int = 60) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        command, capture_output=True, text=True, check=False, timeout=timeout
    )


def detect(language: str, ashe_binary: Path) -> tuple[str | None, list[str] | None, str | None]:
    commands = {
        "ruby": ("ruby", ["ruby", "--version"]),
        "python": (sys.executable, [sys.executable, "--version"]),
        "julia": ("julia", ["julia", "--version"]),
        "lua": ("lua", ["lua", "-v"]),
        "swift": ("swift", ["swift", "--version"]),
        "rust": ("rustc", ["rustc", "--version"]),
        "kotlin": ("kotlinc", ["kotlinc", "-version"]),
    }
    if language == "ashe":
        if not ashe_binary.is_file():
            return None, None, "ashe CLI binary is absent; run `cargo build -p ashe-cli`"
        binary_hash = hashlib.sha256(ashe_binary.read_bytes()).hexdigest()
        version_result = run([str(ashe_binary), "--version"])
        version_lines = (version_result.stdout or version_result.stderr).splitlines()
        version = (
            version_lines[0]
            if version_result.returncode == 0 and version_lines
            else "version unavailable"
        )
        return str(ashe_binary), None, f"{version}; binary sha256={binary_hash}"
    executable, version_command = commands[language]
    if shutil.which(executable) is None:
        return None, None, f"{executable} is not installed"
    if language == "kotlin" and shutil.which("java") is None:
        return None, None, "java is required to run the compiled Kotlin fixture"
    version_result = run(version_command)
    version = (version_result.stdout or version_result.stderr).splitlines()
    return executable, version_command, version[0] if version else "version unavailable"


def execute(language: str, source: Path, temp: Path, ashe_binary: Path) -> subprocess.CompletedProcess[str]:
    if language == "ashe":
        return run([str(ashe_binary), "run", str(source)])
    if language == "ruby":
        return run(["ruby", str(source)])
    if language == "python":
        return run([sys.executable, str(source)])
    if language == "julia":
        return run(["julia", str(source)])
    if language == "lua":
        return run(["lua", str(source)])
    if language == "swift":
        cache = temp / "swift-module-cache"
        cache.mkdir(exist_ok=True)
        return run(["swift", "-module-cache-path", str(cache), str(source)])
    if language == "rust":
        binary = temp / "fixture"
        crate_name = "tokenizer_fixture"
        compile_result = run(
            ["rustc", "--crate-name", crate_name, str(source), "-o", str(binary)]
        )
        if compile_result.returncode:
            return compile_result
        return run([str(binary)])
    if language == "kotlin":
        jar = temp / "fixture.jar"
        compile_result = run(["kotlinc", str(source), "-include-runtime", "-d", str(jar)])
        if compile_result.returncode:
            return compile_result
        return run(["java", "-jar", str(jar)])
    raise ValueError(f"unsupported fixture language: {language}")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ashe-binary", type=Path, default=ROOT / "target/debug/ashe")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()

    fixtures, fixture_issues = discover_fixtures()
    fixtures_by_language: dict[str, list[tuple[str, str, str, Path]]] = {}
    for fixture in fixtures:
        fixtures_by_language.setdefault(fixture[0], []).append(fixture)

    report: dict[str, object] = {
        "schema_version": 2,
        "tasks": TASKS,
        "captured_at_utc": datetime.now(timezone.utc).isoformat(),
        "platform": platform.platform(),
        "machine": platform.machine(),
        "languages": [],
    }
    if fixture_issues:
        report["fixture_issues"] = fixture_issues
    any_failure = bool(fixture_issues)
    for language in sorted(LANGUAGE_EXTENSIONS):
        executable, _, version_or_reason = detect(language, args.ashe_binary)
        entry: dict[str, object] = {
            "language": language,
            "available": executable is not None,
        }
        if executable is None:
            entry["skip_reason"] = version_or_reason
        else:
            entry["tool_version"] = version_or_reason
            variants = []
            for _, task, variant, source in fixtures_by_language.get(language, []):
                source_hash = hashlib.sha256(source.read_bytes()).hexdigest()
                with tempfile.TemporaryDirectory(prefix="ashe-token-fixture-") as temp_dir:
                    result = execute(language, source, Path(temp_dir), args.ashe_binary)
                expected_stdout = TASKS[task]["expected_stdout"]
                passed = result.returncode == 0 and result.stdout == expected_stdout
                if not passed:
                    any_failure = True
                variants.append(
                    {
                        "task": task,
                        "variant": variant,
                        "source": source.relative_to(ROOT).as_posix(),
                        "source_sha256": source_hash,
                        "passed": passed,
                        "stdout": result.stdout,
                        "stderr": result.stderr,
                        "exit_code": result.returncode,
                    }
                )
            entry["variants"] = variants
        report["languages"].append(entry)  # type: ignore[union-attr]

    rendered = json.dumps(report, indent=2, sort_keys=True) + "\n"
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(rendered, encoding="utf-8")
    else:
        print(rendered, end="")
    return 1 if any_failure else 0


if __name__ == "__main__":
    raise SystemExit(main())
