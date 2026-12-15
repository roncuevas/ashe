#!/usr/bin/env python3
"""Check local Cargo archives for complete licenses and publishable dependencies."""

from pathlib import Path
import tarfile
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


manifests = sorted((ROOT / "crates").glob("*/Cargo.toml"))
if not manifests:
    raise SystemExit("no workspace crate manifests found")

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

print(f"Validated {len(manifests)} crate archives and their licenses/dependencies.")
