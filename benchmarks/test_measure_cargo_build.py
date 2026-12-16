import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from measure_cargo_build import (
    cargo_config_hash,
    copy_workspace,
    repository_revision,
    resolve_revision,
    source_hash,
    summarize,
)


class MeasureCargoBuildTests(unittest.TestCase):
    def test_copy_excludes_generated_targets_and_git_metadata(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "source"
            source.mkdir()
            (source / ".git").mkdir()
            (source / "target").mkdir()
            (source / "crates").mkdir()
            (source / "Cargo.toml").write_text("[workspace]\n", encoding="utf-8")
            (source / "crates" / "unit.rs").write_text("pub fn value() {}\n", encoding="utf-8")
            (source / ".git" / "state").write_text("ignored", encoding="utf-8")
            (source / "target" / "artifact").write_text("ignored", encoding="utf-8")

            destination = root / "copy"
            copy_workspace(source, destination)

            self.assertTrue((destination / "crates" / "unit.rs").is_file())
            self.assertFalse((destination / ".git").exists())
            self.assertFalse((destination / "target").exists())

    def test_copy_from_git_archive_uses_only_the_recorded_commit(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "source"
            source.mkdir()

            def git(*arguments):
                return subprocess.run(
                    ["git", *arguments], cwd=source, check=True, capture_output=True, text=True
                ).stdout.strip()

            git("init", "-q")
            git("config", "user.name", "Ashe Test")
            git("config", "user.email", "ashe-test@example.invalid")
            (source / "Cargo.toml").write_text("[workspace]\n", encoding="utf-8")
            (source / "Cargo.lock").write_text("version = 4\n", encoding="utf-8")
            tracked_source = source / "crates" / "compiler.rs"
            tracked_source.parent.mkdir()
            tracked_source.write_text("committed source\n", encoding="utf-8")
            git("add", "Cargo.toml", "Cargo.lock", "crates/compiler.rs")
            git("commit", "-qm", "baseline")
            revision = git("rev-parse", "HEAD")
            committed_hash = source_hash(source)

            tracked_source.write_text("uncommitted source\n", encoding="utf-8")
            (source / "crates" / "ignored.rs").write_text("untracked source\n", encoding="utf-8")
            destination = root / "copy"
            copy_workspace(source, destination, revision)

            self.assertEqual(
                (destination / "crates" / "compiler.rs").read_text(encoding="utf-8"),
                "committed source\n",
            )
            self.assertFalse((destination / "crates" / "ignored.rs").exists())
            self.assertEqual(source_hash(destination), committed_hash)

    def test_source_hash_tracks_cargo_and_crate_inputs(self):
        with tempfile.TemporaryDirectory() as temporary:
            workspace = Path(temporary)
            crates = workspace / "crates" / "compiler"
            crates.mkdir(parents=True)
            (workspace / "Cargo.toml").write_text("[workspace]\n", encoding="utf-8")
            (workspace / "Cargo.lock").write_text("version = 4\n", encoding="utf-8")
            source = crates / "lib.rs"
            source.write_text("pub fn value() {}\n", encoding="utf-8")

            initial = source_hash(workspace)
            self.assertEqual(source_hash(workspace), initial)
            source.write_text("pub fn value() { 1 + 1; }\n", encoding="utf-8")
            self.assertNotEqual(source_hash(workspace), initial)

    def test_workspace_cargo_config_is_fingerprinted_separately(self):
        with tempfile.TemporaryDirectory() as temporary:
            workspace = Path(temporary)
            (workspace / "Cargo.toml").write_text("[workspace]\n", encoding="utf-8")
            (workspace / "Cargo.lock").write_text("version = 4\n", encoding="utf-8")
            (workspace / "crates").mkdir()
            source_digest = source_hash(workspace)
            self.assertIsNone(cargo_config_hash(workspace))

            config = workspace / ".cargo" / "config.toml"
            config.parent.mkdir()
            config.write_text("[build]\njobs = 2\n", encoding="utf-8")

            self.assertEqual(source_hash(workspace), source_digest)
            first_config_digest = cargo_config_hash(workspace)
            config.write_text("[build]\njobs = 3\n", encoding="utf-8")
            self.assertNotEqual(cargo_config_hash(workspace), first_config_digest)

    def test_summarize_keeps_samples_and_uses_medians(self):
        result = summarize(
            [
                {"elapsed_seconds": 1.0, "peak_rss_bytes": 100},
                {"elapsed_seconds": 3.0, "peak_rss_bytes": 300},
            ]
        )

        self.assertEqual(result["samples_seconds"], [1.0, 3.0])
        self.assertEqual(result["p50_seconds"], 2.0)
        self.assertEqual(result["p50_peak_rss_bytes"], 200)

    def test_repository_revision_is_optional_without_git(self):
        with tempfile.TemporaryDirectory() as temporary:
            with patch("measure_cargo_build.shutil.which", return_value=None):
                self.assertIsNone(repository_revision(Path(temporary)))

    def test_resolves_tagged_release_to_commit(self):
        with tempfile.TemporaryDirectory() as temporary:
            workspace = Path(temporary)
            subprocess.run(["git", "init", "-q"], cwd=workspace, check=True)
            subprocess.run(
                ["git", "config", "user.name", "Ashe Test"],
                cwd=workspace,
                check=True,
            )
            subprocess.run(
                ["git", "config", "user.email", "ashe-test@example.invalid"],
                cwd=workspace,
                check=True,
            )
            subprocess.run(
                ["git", "commit", "--allow-empty", "-qm", "tag fixture"],
                cwd=workspace,
                check=True,
            )
            subprocess.run(["git", "tag", "v0.1.0"], cwd=workspace, check=True)

            revision = resolve_revision("v0.1.0", workspace)

        self.assertIsNotNone(revision)
        self.assertEqual(len(revision), 40)

    def test_unknown_revision_is_rejected(self):
        self.assertIsNone(resolve_revision("missing-release-tag"))


if __name__ == "__main__":
    unittest.main()
