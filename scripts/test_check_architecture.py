"""Positive and negative controls for scripts/check_architecture.py."""

from __future__ import annotations

import copy
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPTS))

import check_architecture as arch  # noqa: E402

REPO_ROOT = SCRIPTS.parent
# CI sets ASHE_ARCH_TOOLCHAIN to the pinned toolchain; local runs use the default cargo.
TOOLCHAIN = os.environ.get("ASHE_ARCH_TOOLCHAIN") or None


def package(name: str) -> dict:
    return {"id": f"{name} 0.1.0 (path)", "name": name}


def dep(name: str, kind: str | None = None, target: str | None = None) -> dict:
    return {"pkg": f"{name} 0.1.0 (path)" if name.startswith("ashe-") else f"{name} 1.0.0 (registry)",
            "dep_kinds": [{"kind": kind, "target": target}]}


def metadata(packages: list[str], external: list[str], deps: dict[str, list[dict]]) -> dict:
    """A minimal cargo-metadata shape: workspace crates plus external packages.

    Every external package referenced by a dependency is added, so a test only
    needs to name the workspace crates and the dependency edges.
    """
    referenced = {d["pkg"] for edges in deps.values() for d in edges}
    workspace_ids = {f"{name} 0.1.0 (path)" for name in packages}
    external_ids = sorted(
        {f"{name} 1.0.0 (registry)" for name in external} | (referenced - workspace_ids)
    )
    all_packages = [package(name) for name in packages]
    all_packages += [{"id": pid, "name": pid.split(" ")[0]} for pid in external_ids]
    nodes = []
    for name in packages:
        nodes.append({"id": f"{name} 0.1.0 (path)", "deps": copy.deepcopy(deps.get(name, []))})
    for pid in external_ids:
        name = pid.split(" ")[0]
        nodes.append({"id": pid, "deps": copy.deepcopy(deps.get(name, []))})
    return {
        "packages": all_packages,
        "workspace_members": [f"{name} 0.1.0 (path)" for name in packages],
        "resolve": {"nodes": nodes},
    }


FRONTEND = ["ashe-lexer", "ashe-ast", "ashe-parser", "ashe-modules", "ashe-package",
            "ashe-loader", "ashe-semantics", "ashe-ir", "ashe-codegen-llvm", "ashe-cli"]


def clean_graph() -> dict:
    """The allowed workspace shape, with a test-only edge and a CLI build edge."""
    return metadata(FRONTEND, ["tokio", "reqwest"], clean_graph_deps())


class PositiveControls(unittest.TestCase):
    def test_clean_graph_passes(self):
        violations, counts = arch.check(clean_graph())
        self.assertEqual(violations, [])
        self.assertEqual(counts["dev"], 4)

    def test_live_repository_graph_passes(self):
        command = [sys.executable, str(SCRIPTS / "check_architecture.py")]
        if TOOLCHAIN:
            command += ["--toolchain", TOOLCHAIN]
        completed = subprocess.run(command, cwd=REPO_ROOT, capture_output=True, text=True)
        self.assertEqual(completed.returncode, 0, completed.stdout + completed.stderr)
        self.assertIn("Architecture layering holds.", completed.stdout)


class NegativeControls(unittest.TestCase):
    def assertViolation(self, graph: dict, needle: str):
        violations, _ = arch.check(graph)
        self.assertTrue(
            any(needle in violation for violation in violations),
            f"expected a violation containing {needle!r}, got {violations}",
        )

    def test_direct_normal_dependency_on_denied_crate(self):
        graph = clean_graph()
        lexer = next(n for n in graph["resolve"]["nodes"] if n["id"] == "ashe-lexer 0.1.0 (path)")
        lexer["deps"].append(dep("tokio"))  # ashe-lexer -> tokio
        self.assertViolation(graph, "ashe-lexer reaches denied crate tokio")

    def test_transitive_path_through_external_crate(self):
        graph = metadata(FRONTEND, ["helper", "reqwest"], {
            **clean_graph_deps(),
            "ashe-parser": [dep("ashe-ast"), dep("ashe-lexer"), dep("helper")],
            "helper": [dep("reqwest")],
        })
        self.assertViolation(graph, "ashe-parser reaches denied crate reqwest: ashe-parser -> helper; helper -> reqwest")

    def test_platform_specific_dependency_is_reported_with_its_platform(self):
        deps = clean_graph_deps()
        deps["ashe-package"] = deps["ashe-package"] + [dep("rustls", None, "cfg(windows)")]
        graph = metadata(FRONTEND, ["rustls"], deps)
        self.assertViolation(graph, "ashe-package reaches denied crate rustls: ashe-package -> rustls (normal, cfg(windows))")

    def test_build_dependency_on_denied_crate(self):
        deps = clean_graph_deps()
        deps["ashe-ast"] = [dep("tokio", "build")]
        graph = metadata(FRONTEND, ["tokio"], deps)
        self.assertViolation(graph, "ashe-ast reaches denied crate tokio: ashe-ast -> tokio (build, all platforms)")

    def test_dev_dependency_on_denied_crate(self):
        deps = clean_graph_deps()
        deps["ashe-semantics"] = deps["ashe-semantics"] + [dep("tokio", "dev")]
        graph = metadata(FRONTEND, ["tokio"], deps)
        self.assertViolation(graph, "ashe-semantics reaches denied crate tokio: ashe-semantics -> tokio (dev, all platforms)")

    def test_frontend_depends_on_backend(self):
        deps = clean_graph_deps()
        deps["ashe-parser"] = deps["ashe-parser"] + [dep("ashe-codegen-llvm")]
        graph = metadata(FRONTEND, [], deps)
        self.assertViolation(graph, "ashe-parser -> ashe-codegen-llvm [normal, all platforms]: not an allowed workspace dependency")

    def test_backend_depends_on_cli(self):
        deps = clean_graph_deps()
        deps["ashe-codegen-llvm"] = deps["ashe-codegen-llvm"] + [dep("ashe-cli")]
        graph = metadata(FRONTEND, [], deps)
        self.assertViolation(graph, "ashe-codegen-llvm -> ashe-cli")

    def test_workspace_crate_reached_through_external_node_is_caught(self):
        # ashe-lexer -> helper (a non-member path crate, here an external node) -> ashe-codegen-llvm
        deps = clean_graph_deps()
        deps["ashe-lexer"] = [dep("helper")]
        deps["helper"] = [dep("ashe-codegen-llvm")]
        graph = metadata(FRONTEND, ["helper"], deps)
        self.assertViolation(
            graph,
            "ashe-lexer reaches workspace crate ashe-codegen-llvm: ashe-lexer -> helper; helper -> ashe-codegen-llvm",
        )

    def test_empty_workspace_fails_closed(self):
        graph = metadata(FRONTEND, [], clean_graph_deps())
        graph["workspace_members"] = []
        self.assertViolation(graph, "workspace has no members")

    def test_allowed_transitive_chain_passes(self):
        # ashe-loader's only direct dependency is ashe-parser; it reaches ashe-lexer
        # only through ashe-parser, which lies inside its allowed closure.
        deps = clean_graph_deps()
        deps["ashe-loader"] = [dep("ashe-parser")]
        violations, _ = arch.check(metadata(FRONTEND, [], deps))
        self.assertEqual(violations, [])

    def test_empty_dependency_kind_list_keeps_the_edge(self):
        deps = clean_graph_deps()
        deps["ashe-ast"] = [{"pkg": "tokio 1.0.0 (registry)", "dep_kinds": []}]
        self.assertViolation(metadata(FRONTEND, ["tokio"], deps), "ashe-ast reaches denied crate tokio")

    def test_async_std_is_denied(self):
        deps = clean_graph_deps()
        deps["ashe-package"] = [dep("async-std")]
        self.assertViolation(metadata(FRONTEND, ["async-std"], deps), "ashe-package reaches denied crate async-std")

    def test_native_tls_is_denied(self):
        deps = clean_graph_deps()
        deps["ashe-lexer"] = [dep("native-tls")]
        self.assertViolation(metadata(FRONTEND, ["native-tls"], deps), "ashe-lexer reaches denied crate native-tls")

    def test_denied_crate_is_reported_once_per_source(self):
        deps = clean_graph_deps()
        deps["ashe-parser"] = [dep("ashe-ast"), dep("ashe-lexer"), dep("helper")]
        deps["helper"] = [dep("tokio")]
        deps["ashe-ast"] = [dep("tokio")]
        violations, _ = arch.check(metadata(FRONTEND, ["helper", "tokio"], deps))
        hits = [v for v in violations if v.startswith("ashe-parser reaches denied crate tokio")]
        self.assertEqual(len(hits), 1, hits)

    def test_ureq_is_denied(self):
        deps = clean_graph_deps()
        deps["ashe-package"] = [dep("ureq")]
        graph = metadata(FRONTEND, ["ureq"], deps)
        self.assertViolation(graph, "ashe-package reaches denied crate ureq")

    def test_unclassified_workspace_crate_fails_closed(self):
        graph = metadata(FRONTEND + ["ashe-new"], [], clean_graph_deps())
        self.assertViolation(graph, "ashe-new: no layer rule")

    def test_llvm_binding_inkwell_is_denied(self):
        deps = clean_graph_deps()
        deps["ashe-ir"] = deps["ashe-ir"] + [dep("inkwell")]
        graph = metadata(FRONTEND, ["inkwell"], deps)
        self.assertViolation(graph, "ashe-ir reaches denied crate inkwell")

    def test_tokio_prefix_crates_are_denied(self):
        deps = clean_graph_deps()
        deps["ashe-lexer"] = [dep("tokio-util")]
        graph = metadata(FRONTEND, ["tokio-util"], deps)
        self.assertViolation(graph, "ashe-lexer reaches denied crate tokio-util")


def clean_graph_deps() -> dict:
    """The dependency map of clean_graph(), for tests that edit it."""
    return {
        "ashe-parser": [dep("ashe-ast"), dep("ashe-lexer")],
        "ashe-modules": [dep("ashe-ast"), dep("ashe-lexer"), dep("ashe-parser", "dev")],
        "ashe-package": [dep("ashe-lexer")],
        "ashe-loader": [dep("ashe-modules"), dep("ashe-package"), dep("ashe-parser")],
        "ashe-semantics": [dep("ashe-ast"), dep("ashe-parser", "dev")],
        "ashe-ir": [dep("ashe-ast"), dep("ashe-semantics"), dep("ashe-parser", "dev")],
        "ashe-codegen-llvm": [dep("ashe-ir")],
        "ashe-cli": [dep(name) for name in ("ashe-codegen-llvm", "ashe-ir", "ashe-lexer",
                                            "ashe-loader", "ashe-modules", "ashe-package",
                                            "ashe-parser", "ashe-semantics")]
        + [dep("tokio", "build"), dep("tokio", "dev"), dep("reqwest")],
    }


class QueryControls(unittest.TestCase):
    """ashe-query is classified in LAYERS: its allowed edges pass, and reaching
    IR or code generation fails."""

    def query_graph(self, query_deps):
        deps = clean_graph_deps()
        deps["ashe-query"] = query_deps
        return metadata(FRONTEND + ["ashe-query"], ["tokio", "reqwest"], deps)

    def test_query_with_allowed_dependencies_passes(self):
        allowed = [dep("ashe-ast"), dep("ashe-loader"), dep("ashe-modules"),
                   dep("ashe-package"), dep("ashe-semantics"), dep("ashe-parser", "dev")]
        violations, _ = arch.check(self.query_graph(allowed))
        self.assertEqual(violations, [])

    def test_query_reaching_codegen_fails(self):
        graph = self.query_graph([dep("ashe-loader"), dep("ashe-codegen-llvm")])
        violations, _ = arch.check(graph)
        self.assertTrue(any("ashe-query -> ashe-codegen-llvm" in v for v in violations), violations)

    def test_query_reaching_ir_fails(self):
        graph = self.query_graph([dep("ashe-ir")])
        violations, _ = arch.check(graph)
        self.assertTrue(any("ashe-query -> ashe-ir" in v for v in violations), violations)


class RealGraphInjection(unittest.TestCase):
    """Injects a violation into the real `cargo metadata` output, so the negative
    control runs on the same data the CI check reads."""

    @classmethod
    def setUpClass(cls):
        cargo = ["cargo"] if TOOLCHAIN is None else ["cargo", f"+{TOOLCHAIN}"]
        completed = subprocess.run(
            cargo + ["metadata", "--format-version", "1", "--all-features", "--locked"],
            cwd=REPO_ROOT, capture_output=True, text=True, check=True,
        )
        cls.real = json.loads(completed.stdout)

    def run_with(self, metadata: dict) -> subprocess.CompletedProcess:
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "metadata.json"
            path.write_text(json.dumps(metadata), encoding="utf-8")
            return subprocess.run(
                [sys.executable, str(SCRIPTS / "check_architecture.py"), "--metadata-file", str(path)],
                capture_output=True, text=True,
            )

    def test_real_graph_with_frontend_to_tokio_edge_fails(self):
        metadata = copy.deepcopy(self.real)
        names = {p["id"]: p["name"] for p in metadata["packages"]}
        tokio_id = next(i for i, n in names.items() if n == "tokio")
        lexer_node = next(n for n in metadata["resolve"]["nodes"] if names[n["id"]] == "ashe-lexer")
        lexer_node["deps"].append({"name": "tokio", "pkg": tokio_id,
                                   "dep_kinds": [{"kind": None, "target": None}]})
        completed = self.run_with(metadata)
        self.assertEqual(completed.returncode, 1, completed.stdout)
        self.assertIn("ashe-lexer reaches denied crate tokio", completed.stdout)

    def test_real_graph_unchanged_passes(self):
        completed = self.run_with(copy.deepcopy(self.real))
        self.assertEqual(completed.returncode, 0, completed.stdout)


def ext(name: str) -> dict:
    """A dependency on an external (registry) package, even when its name starts with ashe-."""
    return {"pkg": f"{name} 1.0.0 (registry)", "dep_kinds": [{"kind": None, "target": None}]}


def bridge_graph(deps: list[dict], external: list[str]) -> dict:
    """A synthetic bridge graph: one member, the bridge, with the given root dependencies."""
    return metadata(["ashe-io-bridge"], external, {"ashe-io-bridge": deps})


class BridgeControls(unittest.TestCase):
    def violations(self, graph, variant):
        found, _ = arch.check_bridge(graph, variant)
        return found

    def test_plain_bridge_with_tokio_only_passes(self):
        graph = bridge_graph([dep("tokio")], ["tokio"])
        self.assertEqual(self.violations(graph, "plain"), [])

    def test_http_bridge_with_tokio_and_reqwest_passes(self):
        graph = bridge_graph([dep("tokio"), dep("reqwest")], ["tokio", "reqwest"])
        self.assertEqual(self.violations(graph, "http"), [])

    def test_plain_bridge_reaching_reqwest_fails(self):
        graph = bridge_graph([dep("tokio"), dep("reqwest")], ["tokio", "reqwest"])
        self.assertTrue(any("reaches HTTP or TLS crate reqwest" in v for v in self.violations(graph, "plain")))

    def test_plain_bridge_transitively_reaching_tls_or_http_providers_fails(self):
        for crate in ("native-tls", "openssl", "isahc"):
            graph = bridge_graph([dep("tokio")], ["tokio", crate])
            self.assertTrue(
                any(f"reaches HTTP or TLS crate {crate}" in v for v in self.violations(graph, "plain")),
                crate,
            )

    def test_bridge_http_tls_list_is_denied_externally(self):
        missing = [name for name in arch.BRIDGE_HTTP_TLS if name not in arch.DENIED_EXTERNAL]
        self.assertEqual(missing, [])

    def test_unclassified_direct_dependency_fails(self):
        graph = bridge_graph([dep("tokio"), dep("ureq")], ["tokio", "ureq"])
        self.assertTrue(any("ureq" in v and "not classified" in v for v in self.violations(graph, "http")))

    def test_bridge_dev_dependency_fails(self):
        graph = bridge_graph([dep("tokio"), dep("tokio", "dev")], ["tokio"])
        self.assertTrue(any("must be a normal dependency" in v for v in self.violations(graph, "plain")))

    def test_bridge_reaching_workspace_crate_through_external_node_fails(self):
        graph = bridge_graph([dep("tokio"), dep("helper")], ["tokio", "helper", "ashe-lexer"])
        graph["resolve"]["nodes"] = [
            {**node, "deps": node["deps"] + [ext("ashe-lexer")]} if node["id"] == "helper 1.0.0 (registry)" else node
            for node in graph["resolve"]["nodes"]
        ]
        self.assertTrue(any("reaches workspace crate ashe-lexer" in v for v in self.violations(graph, "plain")))

    def test_bridge_reaching_llvm_binding_fails(self):
        graph = bridge_graph([dep("tokio"), dep("helper")], ["tokio", "helper", "inkwell"])
        graph["resolve"]["nodes"] = [
            {**node, "deps": node["deps"] + [ext("inkwell")]} if node["id"] == "helper 1.0.0 (registry)" else node
            for node in graph["resolve"]["nodes"]
        ]
        self.assertTrue(any("reaches LLVM binding inkwell" in v for v in self.violations(graph, "plain")))

    def test_wrong_member_fails_closed(self):
        graph = metadata(["ashe-io-bridge", "ashe-lexer"], ["tokio"], {})
        self.assertTrue(any("expected one member" in v for v in self.violations(graph, "plain")))

    def test_live_plain_bridge_passes_and_http_graph_fails_plain_rules(self):
        plain = arch.bridge_metadata("plain", TOOLCHAIN)
        http = arch.bridge_metadata("http", TOOLCHAIN)
        self.assertEqual(arch.check_bridge(plain, "plain")[0], [])
        self.assertEqual(arch.check_bridge(http, "http")[0], [])
        # Real data: the HTTP graph evaluated with the plain rules must fail.
        found, _ = arch.check_bridge(http, "plain")
        self.assertTrue(any("reqwest" in v for v in found), found[:3])
        self.assertTrue(any("hyper" in v for v in found), found[:3])


if __name__ == "__main__":
    unittest.main()
