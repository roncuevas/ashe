#!/usr/bin/env python3
"""Paired package manifest and dependency graph probes for two worktrees."""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import random
import re
import statistics
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
PROBE = Path(__file__).with_name("probe.rs")
FNV_OFFSET = 0xCBF29CE484222325
FNV_PRIME = 0x100000001B3
U64_MASK = (1 << 64) - 1


def digest(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def percentile(values: list[float], fraction: float) -> float:
    return sorted(values)[max(0, math.ceil(fraction * len(values)) - 1)]


def tool_version(command: list[str]) -> str | None:
    result = subprocess.run(command, capture_output=True, text=True, check=False)
    return (result.stdout or result.stderr).splitlines()[0] if result.returncode == 0 else None


def tree_metadata(tree: Path) -> dict[str, object]:
    revision = subprocess.check_output(
        ["git", "-C", str(tree), "rev-parse", "HEAD"], text=True
    ).strip()
    status = subprocess.check_output(
        ["git", "-C", str(tree), "status", "--porcelain", "--untracked-files=all"],
        text=True,
    ).splitlines()
    source_files = (
        "crates/ashe-package/src/manifest.rs",
        "crates/ashe-package/src/graph.rs",
        "crates/ashe-package/src/tests.rs",
    )
    return {
        "path": str(tree),
        "revision": revision,
        "working_tree_dirty": bool(status),
        "status": status,
        "source_files_sha256": {name: digest(tree / name) for name in source_files},
    }


def build(tree: Path, output: Path) -> Path:
    project = output / "harness"
    project.mkdir(parents=True)
    (project / "src").mkdir()
    (project / "src/main.rs").write_bytes(PROBE.read_bytes())
    package = (tree / "crates/ashe-package").as_posix()
    (project / "Cargo.toml").write_text(
        "[package]\nname = \"ashe-package-probe\"\nversion = \"0.0.0\"\n"
        "edition = \"2024\"\n\n[dependencies]\n"
        f"ashe-package = {{ path = {json.dumps(package)} }}\n",
        encoding="utf-8",
    )
    env = os.environ | {"CARGO_TARGET_DIR": str(output / "target")}
    subprocess.run(
        ["cargo", "generate-lockfile", "--offline", "--manifest-path", str(project / "Cargo.toml")],
        cwd=tree,
        env=env,
        check=True,
    )
    subprocess.run(
        ["cargo", "build", "--release", "--offline", "--locked", "--manifest-path", str(project / "Cargo.toml")],
        cwd=tree,
        env=env,
        check=True,
    )
    return output / "target/release/ashe-package-probe"


def write_manifest(path: Path, count: int) -> None:
    dependencies = " ".join(
        f'package "Dep{i}" path "deps/dep-{i}"' for i in range(count)
    )
    path.write_text(
        f'package "Root" {{ version "1" dependencies {{ {dependencies} }} }}',
        encoding="utf-8",
    )
    write_expected(path, expected_manifest_output(path))


def write_graph(root: Path, count: int, shape: str = "wide") -> None:
    deps = root / "deps"
    deps.mkdir(parents=True)
    for index in range(count):
        package = deps / f"dep-{index}"
        package.mkdir()
        dependency = (
            f' dependencies {{ package "Dep{index + 1}" path "../dep-{index + 1}" }}'
            if shape == "deep" and index + 1 < count
            else ""
        )
        (package / "Package.ashe").write_text(
            f'package "Dep{index}" {{ version "1"{dependency} }}', encoding="utf-8"
        )
    if shape == "deep":
        (root / "Package.ashe").write_text(
            'package "Root" { version "1" dependencies { package "Dep0" path "deps/dep-0" } }',
            encoding="utf-8",
        )
        write_expected(root / "Package.ashe", expected_deep_graph_output(root, count))
    elif shape == "wide":
        write_manifest(root / "Package.ashe", count)
        write_expected(root / "Package.ashe", expected_graph_output(root, count))
    else:
        raise ValueError(f"unknown graph shape: {shape}")


def write_expected(input_path: Path, expected: str) -> None:
    input_path.with_suffix(input_path.suffix + ".expected").write_text(
        expected + "\n", encoding="utf-8"
    )


def feed(state: int, value: bytes) -> int:
    for byte in value:
        state = ((state ^ byte) * FNV_PRIME) & U64_MASK
    return state


def feed_text(state: int, value: str) -> int:
    encoded = value.encode("utf-8")
    state = feed(state, len(encoded).to_bytes(8, "little"))
    return feed(state, encoded)


def dependency_spans(source: str) -> list[tuple[str, str, int, int, int, int]]:
    pattern = re.compile(r'package ("Dep([0-9]+)") path ("deps/dep-([0-9]+)")')
    dependencies = []
    for match in pattern.finditer(source):
        if match.group(2) != match.group(4):
            raise RuntimeError("generated dependency name and path do not match")
        dependencies.append(
            (
                f"Dep{match.group(2)}",
                f"deps/dep-{match.group(4)}",
                match.start(1),
                match.end(1),
                match.start(3),
                match.end(3),
            )
        )
    return dependencies


def expected_manifest_output(path: Path) -> str:
    source = path.read_text(encoding="utf-8")
    state = feed_text(FNV_OFFSET, "Root")
    state = feed_text(state, "1")
    for name, dependency_path, start, end, path_start, path_end in dependency_spans(source):
        state = feed_text(state, name)
        state = feed_text(state, dependency_path)
        state = feed(state, start.to_bytes(8, "little"))
        state = feed(state, end.to_bytes(8, "little"))
        state = feed(state, path_start.to_bytes(8, "little"))
        state = feed(state, path_end.to_bytes(8, "little"))
    return f"{state:016x}"


def expected_graph_output(root: Path, count: int) -> str:
    manifest_source = (root / "Package.ashe").read_text(encoding="utf-8")
    dependencies = dependency_spans(manifest_source)
    package_names = sorted([*(f"Dep{index}" for index in range(count)), "Root"])
    state = feed_text(FNV_OFFSET, "Root")
    for name in package_names:
        package_root = root if name == "Root" else root / "deps" / f"dep-{name[3:]}"
        state = feed_text(state, name)
        state = feed_text(state, "1")
        state = feed_text(state, str(package_root.resolve()))
        for dependency_name, dependency_path, start, end, path_start, path_end in (
            dependencies if name == "Root" else []
        ):
            state = feed_text(state, dependency_name)
            state = feed_text(state, dependency_path)
            state = feed(state, start.to_bytes(8, "little"))
            state = feed(state, end.to_bytes(8, "little"))
            state = feed(state, path_start.to_bytes(8, "little"))
            state = feed(state, path_end.to_bytes(8, "little"))

    edges = sorted(("Root", name, dependency_path) for name, dependency_path, *_ in dependencies)
    for source, target, dependency_path in edges:
        state = feed_text(state, source)
        state = feed_text(state, target)
        state = feed_text(state, dependency_path)

    for name in package_names:
        state = feed_text(state, name)
        for dependency_name in sorted(
            dependency_name for dependency_name, *_ in dependencies
        ) if name == "Root" else []:
            state = feed_text(state, dependency_name)

    lock_contents = "ashe-lock 1\n"
    lock_contents += "".join(
        f'package "{name}" version "1"\n' for name in package_names
    )
    lock_contents += "".join(
        f'dependency "{source}" -> "{target}" path "{dependency_path}"\n'
        for source, target, dependency_path in edges
    )
    return f"{feed_text(state, lock_contents):016x}"


def expected_deep_graph_output(root: Path, count: int) -> str:
    names = ["Root", *(f"Dep{index}" for index in range(count))]
    records = {}
    edges = []
    for index, name in enumerate(names):
        dependency = None
        if name == "Root":
            dependency = ("Dep0", "deps/dep-0")
        elif int(name[3:]) + 1 < count:
            next_index = int(name[3:]) + 1
            dependency = (f"Dep{next_index}", f"../dep-{next_index}")
        source = f'package "{name}" {{ version "1"'
        spans = []
        if dependency:
            dependency_name, dependency_path = dependency
            source += f' dependencies {{ package "{dependency_name}" path "{dependency_path}" }}'
            name_start = source.index(f'"{dependency_name}"')
            path_start = source.index(f'"{dependency_path}"')
            spans.append((dependency_name, dependency_path, name_start, name_start + len(dependency_name) + 2,
                          path_start, path_start + len(dependency_path) + 2))
        source += " }"
        records[name] = (spans, root if name == "Root" else root / "deps" / f"dep-{name[3:]}")
        if dependency:
            edges.append((name, dependency[0], dependency[1]))

    state = feed_text(FNV_OFFSET, "Root")
    for name in sorted(names):
        spans, package_root = records[name]
        state = feed_text(state, name)
        state = feed_text(state, "1")
        state = feed_text(state, str(package_root.resolve()))
        for dependency_name, dependency_path, start, end, path_start, path_end in spans:
            state = feed_text(state, dependency_name)
            state = feed_text(state, dependency_path)
            for value in (start, end, path_start, path_end):
                state = feed(state, value.to_bytes(8, "little"))
    edges.sort()
    for source, target, dependency_path in edges:
        state = feed_text(state, source)
        state = feed_text(state, target)
        state = feed_text(state, dependency_path)
    for name in sorted(names):
        state = feed_text(state, name)
        for dependency_name, *_ in records[name][0]:
            state = feed_text(state, dependency_name)
    lock_contents = "ashe-lock 1\n"
    lock_contents += "".join(f'package "{name}" version "1"\n' for name in sorted(names))
    lock_contents += "".join(
        f'dependency "{source}" -> "{target}" path "{dependency_path}"\n'
        for source, target, dependency_path in edges
    )
    return f"{feed_text(state, lock_contents):016x}"


def expected_path(mode: str, input_path: Path) -> Path:
    if mode == "graph":
        return input_path / "Package.ashe.expected"
    return input_path.with_suffix(input_path.suffix + ".expected")


def peak_rss(stderr: str) -> int | None:
    for line in stderr.splitlines():
        if "maximum resident set size" in line:
            return int(line.strip().split()[0])
        if "Maximum resident set size" in line:
            return int(line.split(":", 1)[1].strip()) * 1024
    return None


def require_clean_probe(result: subprocess.CompletedProcess[str], context: str) -> None:
    if result.returncode != 0:
        raise RuntimeError(
            f"{context} failed ({result.returncode}): {result.stderr}\n{result.stdout}"
        )
    if result.stderr:
        raise RuntimeError(f"{context} wrote to stderr: {result.stderr!r}")


def measured(binary: Path, mode: str, input_path: Path, warmups: int, samples: int) -> tuple[object, int | None, str]:
    command = [str(binary), mode, str(input_path), str(warmups), str(samples)]
    if platform.system() == "Darwin":
        worker = (
            "import json,resource,subprocess,sys; "
            "p=subprocess.run(sys.argv[1:],capture_output=True,text=True); "
            "u=resource.getrusage(resource.RUSAGE_CHILDREN); "
            "print(json.dumps({'code':p.returncode,'stdout':p.stdout,'stderr':p.stderr,'rss':u.ru_maxrss}))"
        )
        result = subprocess.run(
            ["python3", "-c", worker, *command], capture_output=True, text=True, check=True
        )
        if result.stderr:
            raise RuntimeError(f"measurement worker wrote to stderr: {result.stderr!r}")
        child = json.loads(result.stdout)
        if child["code"] != 0 or child["stderr"]:
            raise RuntimeError(
                f"probe failed ({child['code']}): stderr={child['stderr']!r}\n{child['stdout']}"
            )
        stdout = child["stdout"]
        rss = int(child["rss"])
    elif platform.system() == "Linux":
        with tempfile.NamedTemporaryFile(mode="r+", encoding="utf-8") as time_output:
            wrapped = ["/usr/bin/time", "-v", "-o", time_output.name, *command]
            result = subprocess.run(wrapped, capture_output=True, text=True, check=False)
            require_clean_probe(result, "probe")
            time_output.seek(0)
            stdout = result.stdout
            rss = peak_rss(time_output.read())
    else:
        result = subprocess.run(command, capture_output=True, text=True, check=False)
        require_clean_probe(result, "probe")
        stdout = result.stdout
        rss = None
    fingerprint, samples_output = stdout.strip().split("|", 1)
    if mode == "manifest":
        values = [int(value) for value in samples_output.split(",")]
        return values, rss, fingerprint
    resolve, teardown = samples_output.split(";")
    return (
        [int(value) for value in resolve.split(",")],
        [int(value) for value in teardown.split(",")],
    ), rss, fingerprint


def verify_exact_output(binaries: dict[str, Path], mode: str, input_path: Path) -> str:
    expected = expected_path(mode, input_path).read_text(encoding="utf-8")
    outputs = {}
    for variant, binary in binaries.items():
        result = subprocess.run(
            [str(binary), f"{mode}-output", str(input_path), "0", "1"],
            capture_output=True,
            text=True,
            check=False,
        )
        require_clean_probe(result, f"{variant} exact-output probe")
        if result.stdout != expected:
            raise RuntimeError(
                f"{variant} output differs from fixture expectation for {mode}:{input_path.name}: "
                f"expected {expected.strip()}, got {result.stdout.strip()}"
            )
        outputs[variant] = result.stdout
    if outputs["baseline"] != outputs["candidate"]:
        raise RuntimeError(f"exact output differs for {mode}:{input_path.name}")
    return hashlib.sha256(outputs["baseline"].encode()).hexdigest()


def stats(samples: list[float]) -> dict[str, float]:
    median = statistics.median(samples)
    return {
        "n": len(samples),
        "p50_ns": median,
        "p95_ns": percentile(samples, 0.95),
        "min_ns": min(samples),
        "max_ns": max(samples),
        "mad_ns": statistics.median([abs(value - median) for value in samples]),
        "samples_ns": samples,
    }


def bootstrap_median_interval(samples: list[float], seed: int, draws: int = 10_000) -> list[float]:
    rng = random.Random(seed)
    medians = [statistics.median(rng.choices(samples, k=len(samples))) for _ in range(draws)]
    return [percentile(medians, 0.025), percentile(medians, 0.975)]


def paired_process_deltas(sequence: list[dict[str, object]]) -> list[float]:
    pairs: dict[int, dict[str, float]] = {}
    for sample in sequence:
        pairs.setdefault(int(sample["pair"]), {})[str(sample["variant"])] = statistics.median(
            sample["primary_ns"]
        )
    if any(set(values) != {"baseline", "candidate"} for values in pairs.values()):
        raise ValueError("each benchmark pair must contain one sample from each variant")
    return [pairs[pair]["candidate"] - pairs[pair]["baseline"] for pair in sorted(pairs)]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", type=Path, required=True)
    parser.add_argument("--candidate", type=Path, default=ROOT)
    parser.add_argument("--manifest-sizes", default="100,1000,5000")
    parser.add_argument("--graph-sizes", default="100,500,1000")
    parser.add_argument("--graph-shapes", default="wide")
    parser.add_argument("--pairs", type=int, default=7)
    parser.add_argument("--warmups", type=int, default=2)
    parser.add_argument("--samples", type=int, default=5)
    parser.add_argument("--seed", type=int, default=20270113)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    baseline, candidate = args.baseline.resolve(), args.candidate.resolve()
    if args.pairs < 1 or args.samples < 1 or args.warmups < 0:
        parser.error("pairs and samples must be positive; warmups must be nonnegative")

    manifest_sizes = [int(value) for value in args.manifest_sizes.split(",")]
    graph_sizes = [int(value) for value in args.graph_sizes.split(",")]
    rng = random.Random(args.seed)
    raw: dict[str, dict[str, object]] = {}
    with tempfile.TemporaryDirectory(prefix="ashe-package-probes-") as temporary:
        temporary_path = Path(temporary)
        binaries = {
            "baseline": build(baseline, temporary_path / "baseline"),
            "candidate": build(candidate, temporary_path / "candidate"),
        }
        fixtures = temporary_path / "fixtures"
        fixtures.mkdir()
        manifests: dict[int, Path] = {}
        graphs: dict[str, Path] = {}
        for count in manifest_sizes:
            path = fixtures / f"manifest-{count}.ashe"
            write_manifest(path, count)
            manifests[count] = path
        graph_shapes = [shape for shape in args.graph_shapes.split(",") if shape]
        for shape in graph_shapes:
            for count in graph_sizes:
                path = fixtures / f"graph-{shape}-{count}"
                write_graph(path, count, shape)
                graphs[f"{shape}:{count}"] = path

        for mode, inputs in (("manifest", manifests), ("graph", graphs)):
            for count, input_path in inputs.items():
                key = f"graph:{count}" if mode == "graph" else f"{mode}:{count}"
                raw[key] = {"sequence": [], "variants": {}}
                exact_output_sha256 = verify_exact_output(binaries, mode, input_path)
                for _ in range(args.pairs):
                    order = ["baseline", "candidate"]
                    rng.shuffle(order)
                    for variant in order:
                        result, rss, fingerprint = measured(
                            binaries[variant], mode, input_path, args.warmups, args.samples
                        )
                        experiment = raw[key]
                        record = experiment["variants"].setdefault(
                            variant, {"primary_ns": [], "teardown_ns": [], "rss_bytes": [], "fingerprints": []}
                        )
                        if mode == "manifest":
                            record["primary_ns"].extend(result)
                            primary = result
                            teardown = []
                        else:
                            resolve, teardown = result
                            record["primary_ns"].extend(resolve)
                            record["teardown_ns"].extend(teardown)
                            primary = resolve
                        record["rss_bytes"].append(rss)
                        record["fingerprints"].append(fingerprint)
                        experiment["sequence"].append(
                            {
                                "pair": len(experiment["sequence"]) // 2,
                                "variant": variant,
                                "primary_ns": primary,
                                "teardown_ns": teardown,
                                "peak_rss_bytes": rss,
                                "fingerprint": fingerprint,
                            }
                        )

                fingerprints = {
                    fingerprint
                    for record in raw[key]["variants"].values()
                    for fingerprint in record["fingerprints"]
                }
                if len(fingerprints) != 1:
                    raise RuntimeError(f"baseline/candidate outputs differ for {mode}:{count}: {fingerprints}")
                raw[key]["exact_output_sha256"] = exact_output_sha256

        summary = {}
        for key, experiment in raw.items():
            variants = experiment["variants"]
            summary[key] = {}
            for variant, record in variants.items():
                primary = record["primary_ns"]
                process_samples = [
                    item["primary_ns"]
                    for item in experiment["sequence"]
                    if item["variant"] == variant
                ]
                summary[key][variant] = {
                    "operation": stats(primary),
                    "per_process_p50_ns": [statistics.median(values) for values in process_samples],
                    "teardown": stats(record["teardown_ns"]) if record["teardown_ns"] else None,
                    "peak_rss_bytes": record["rss_bytes"],
                    "peak_rss_p50_bytes": (
                        statistics.median([value for value in record["rss_bytes"] if value is not None])
                        if any(value is not None for value in record["rss_bytes"])
                        else None
                    ),
                }
            paired_deltas = paired_process_deltas(experiment["sequence"])
            summary[key]["paired_candidate_minus_baseline_ns"] = {
                "samples": paired_deltas,
                "median": statistics.median(paired_deltas),
                "bootstrap_95_percentile_interval": bootstrap_median_interval(
                    paired_deltas, args.seed + sum(key.encode("utf-8"))
                ),
            }
        output = {
            "schema_version": 1,
            "benchmark": "ashe-package manifest parse and dependency graph probes",
            "captured_at_utc": datetime.now(timezone.utc).isoformat(),
            "host": {"platform": platform.platform(), "machine": platform.machine()},
            "toolchain": {"rustc": tool_version(["rustc", "--version"]), "cargo": tool_version(["cargo", "--version"])},
            "baseline": tree_metadata(baseline),
            "candidate": tree_metadata(candidate),
            "binaries_sha256": {name: digest(binary) for name, binary in binaries.items()},
            "benchmark_source_sha256": {
                "run.py": digest(Path(__file__).resolve()),
                "probe.rs": digest(PROBE),
            },
            "fixture_hashes": {
                f"manifest:{count}": digest(path) for count, path in manifests.items()
            }
            | {
                f"manifest:{count}:expected": digest(
                    path.with_suffix(path.suffix + ".expected")
                )
                for count, path in manifests.items()
            }
            | {
                f"graph:{name}": hashlib.sha256(
                    b"".join(
                        sorted(p.read_bytes() for p in path.rglob("Package.ashe"))
                    )
                ).hexdigest()
                for name, path in graphs.items()
            }
            | {
                f"graph:{name}:expected": digest(
                    path / "Package.ashe.expected"
                )
                for name, path in graphs.items()
            },
            "parameters": {
                "manifest_sizes": manifest_sizes,
                "graph_sizes": graph_sizes,
                "graph_shapes": graph_shapes,
                "pairs": args.pairs,
                "warmups": args.warmups,
                "samples_per_process": args.samples,
                "seed": args.seed,
            },
            "raw": raw,
            "summary": summary,
        }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(output, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    print(args.output)
    print(hashlib.sha256(args.output.read_bytes()).hexdigest())
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
