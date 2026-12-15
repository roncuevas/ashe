#!/usr/bin/env python3
"""Check packaged licenses, publishable dependencies, and compilable archive sources."""

import json
import os
from pathlib import Path
import subprocess
import tarfile
import tempfile
import tomllib


ROOT = Path(__file__).resolve().parents[1]
ARCHIVE_DIR = ROOT / "target" / "package"
LICENSES = ("LICENSE-MIT", "LICENSE-APACHE")
DEPENDENCY_SECTIONS = ("dependencies", "dev-dependencies", "build-dependencies")


def read_member(archive: tarfile.TarFile, suffix: str, package: str) -> bytes:
    member = next(
        (item for item in archive.getmembers() if item.name.endswith(suffix)), None
    )
    if member is None:
        raise SystemExit(f"{package}: archive is missing {suffix}")
    stream = archive.extractfile(member)
    if stream is None:
        raise SystemExit(f"{package}: cannot read {suffix}")
    return stream.read()


def extract_package(archive: tarfile.TarFile, destination: Path, package: str) -> None:
    root = destination.resolve()
    members = archive.getmembers()
    for member in members:
        member_path = Path(member.name)
        target = (root / member_path).resolve()
        if not target.is_relative_to(root):
            raise SystemExit(f"{package}: archive contains an unsafe path")
        if member.issym() or member.islnk():
            raise SystemExit(f"{package}: archive contains an unsupported link")
        if not member.isfile() and not member.isdir():
            raise SystemExit(f"{package}: archive contains an unsupported file type")
    archive.extractall(root, members=members)


manifests = sorted((ROOT / "crates").glob("*/Cargo.toml"))
if not manifests:
    raise SystemExit("no workspace crate manifests found")

extracted_packages = {}
for manifest_path in manifests:
    package_data = tomllib.loads(manifest_path.read_text())
    package = package_data["package"]
    name = package["name"]
    version = package["version"]
    archive_path = ARCHIVE_DIR / f"{name}-{version}.crate"
    if not archive_path.is_file():
        raise SystemExit(f"missing package archive: {archive_path.name}")

    with tarfile.open(archive_path, "r:gz") as archive:
        for license_name in LICENSES:
            archived_license = read_member(archive, f"/{license_name}", name)
            if archived_license != (ROOT / license_name).read_bytes():
                raise SystemExit(f"{name}: packaged {license_name} differs from root copy")

        archived_manifest = tomllib.loads(
            read_member(archive, "/Cargo.toml", name).decode("utf-8")
        )
        for section in DEPENDENCY_SECTIONS:
            for dependency_name, dependency in archived_manifest.get(section, {}).items():
                if not dependency_name.startswith("ashe-"):
                    continue
                if isinstance(dependency, str):
                    continue
                if "version" not in dependency or "path" in dependency:
                    raise SystemExit(
                        f"{name}: packaged dependency {dependency_name} must use a version, not a path"
                    )

    extracted_packages[name] = archive_path

with tempfile.TemporaryDirectory(prefix="ashe-package-verification-") as temp:
    temp_root = Path(temp)
    package_root = temp_root / "packages"
    package_root.mkdir()
    package_manifests = {}

    for name, archive_path in extracted_packages.items():
        package_directory = package_root / archive_path.stem
        package_directory.mkdir()
        with tarfile.open(archive_path, "r:gz") as archive:
            extract_package(archive, package_directory, name)
        package_manifests[name] = package_directory / archive_path.stem / "Cargo.toml"

    config_path = temp_root / "cargo-config.toml"
    config_lines = ["[patch.crates-io]"]
    for name, manifest in sorted(package_manifests.items()):
        config_lines.append(f"{name} = {{ path = {json.dumps(str(manifest.parent))} }}")
    config_path.write_text("\n".join(config_lines) + "\n")

    environment = os.environ.copy()
    environment["CARGO_TARGET_DIR"] = str(temp_root / "cargo-target")
    for name, manifest in package_manifests.items():
        result = subprocess.run(
            [
                "cargo",
                "check",
                "--offline",
                "--manifest-path",
                str(manifest),
                "--config",
                str(config_path),
            ],
            cwd=temp_root,
            env=environment,
            check=False,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
        )
        if result.returncode:
            raise SystemExit(f"{name}: packaged source failed Cargo verification:\n{result.stdout}")

print(
    f"Validated {len(manifests)} crate archives, licenses, dependencies, and packaged source builds."
)
