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


ROOT = Path(__file__).resolve().parents[1]
FIXTURE_ROOT = ROOT / "benchmarks" / "fixtures" / "tokenizer"
EXPECTED_STDOUT = {
    "summary": "total=53.25\n",
    "invoice": "subtotal=61.25\ntotal=56.25\n",
    "generics": "first=7,ashe,count=3,2\n",
    "array_copy": "original=[1, 2, 3],changed=[1, 2, 3, 9]\n",
}
VARIANTS = {
    "canonical",
    "canonical-commented",
    "compact",
    "compact-commented",
}


def run(command: list[str], timeout: int = 60) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        command, capture_output=True, text=True, check=False, timeout=timeout
    )


def detect(language: str, ashe_binary: Path) -> tuple[str | None, list[str] | None, str | None]:
    commands = {
        "ashe": (str(ashe_binary), [str(ashe_binary), "--version"]),
        "ruby": ("ruby", ["ruby", "--version"]),
        "python": (sys.executable, [sys.executable, "--version"]),
        "julia": ("julia", ["julia", "--version"]),
        "lua": ("lua", ["lua", "-v"]),
        "swift": ("swift", ["swift", "--version"]),
        "rust": ("rustc", ["rustc", "--version"]),
        "kotlin": ("kotlinc", ["kotlinc", "-version"]),
    }
    executable, version_command = commands[language]
    if language == "ashe":
        if not ashe_binary.is_file():
            return None, None, "ashe CLI binary is absent; run `cargo build -p ashe-cli`"
        binary_hash = hashlib.sha256(ashe_binary.read_bytes()).hexdigest()
        return executable, None, f"version unavailable; binary sha256={binary_hash}"
    elif shutil.which(executable) is None:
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

    report: dict[str, object] = {
        "schema_version": 2,
        "tasks": {
            "summary": {
                "description": "calculate two line totals and print their sum",
                "expected_stdout": EXPECTED_STDOUT["summary"],
            },
            "invoice": {
                "description": "sum line-item tuples and apply an optional coupon fallback",
                "expected_stdout": EXPECTED_STDOUT["invoice"],
            },
            "generics": {
                "description": "pass integer and string arrays through one inferred generic identity function",
                "expected_stdout": EXPECTED_STDOUT["generics"],
            },
            "array_copy": {
                "description": "append to a copied array while preserving the original array value",
                "expected_stdout": EXPECTED_STDOUT["array_copy"],
            },
        },
        "captured_at_utc": datetime.now(timezone.utc).isoformat(),
        "platform": platform.platform(),
        "machine": platform.machine(),
        "languages": [],
    }
    any_failure = False
    for directory in sorted(item for item in FIXTURE_ROOT.iterdir() if item.is_dir()):
        language = directory.name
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
            found_variants = {task: set() for task in EXPECTED_STDOUT}
            for source in sorted(directory.glob("*.*.*")):
                task, *variant_parts, _ = source.name.split(".")
                if task not in EXPECTED_STDOUT:
                    continue
                variant = ".".join(variant_parts)
                if variant not in VARIANTS:
                    continue
                found_variants[task].add(variant)
                source_hash = hashlib.sha256(source.read_bytes()).hexdigest()
                with tempfile.TemporaryDirectory(prefix="ashe-token-fixture-") as temp_dir:
                    result = execute(language, source, Path(temp_dir), args.ashe_binary)
                expected_stdout = EXPECTED_STDOUT[task]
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
            missing = {
                task: sorted(VARIANTS - variants)
                for task, variants in found_variants.items()
                if VARIANTS - variants
            }
            if missing:
                any_failure = True
                entry["missing_variants"] = missing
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
