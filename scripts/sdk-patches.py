#!/usr/bin/env python3
"""Generate the minimal [patch.crates-io] block for open-audioctl SDK consumers.

Usage:
    python3 sdk-patches.py dev|archive DEST [--contract-only]
"""

from __future__ import annotations

import argparse
from collections import deque
import json
from pathlib import Path
import sys
import tomllib
from typing import Any

SDK_CRATES: dict[str, str] = {
    "open-audioctl-contract": "contract",
    "open-audioctl-transport": "contract",
    "open-audioctl-conformance": "contract",
    "open-audioctl-driver-runtime": "driver-common",
    "open-audioctl-transport-linux": "driver-common",
    "open-audioctl-airoha": "driver-common",
}


def load_toml(path: Path) -> dict[str, Any]:
    """Load and parse a UTF-8 TOML file.

    Args:
        path: Path to the TOML file.

    Returns:
        Parsed TOML document dictionary.

    Raises:
        SystemExit: If the file cannot be read or contains invalid TOML.
    """
    try:
        text = path.read_text(encoding="utf-8")
    except OSError as exc:
        raise SystemExit(f"error: failed to read manifest {path}: {exc}") from exc
    try:
        doc = tomllib.loads(text)
    except tomllib.TOMLDecodeError as exc:
        raise SystemExit(f"error: invalid TOML in {path}: {exc}") from exc
    if not isinstance(doc, dict):
        raise SystemExit(f"error: expected TOML table in {path}")
    return doc


def resolve_sdk_root(mode: str, dest: Path, owner: str) -> Path:
    """Resolve the filesystem root of an SDK owner repository.

    Args:
        mode: Either ``dev`` or ``archive``.
        dest: Consumer workspace root.
        owner: SDK owner name (``contract`` or ``driver-common``).

    Returns:
        Path to the SDK owner repository root.
    """
    if mode == "dev":
        contract_root = Path(__file__).resolve().parent.parent
        if owner == "contract":
            return contract_root
        return contract_root.parent / "driver-common"
    return dest / "vendor" / "open-audioctl" / owner


def format_patch_path(mode: str, dest: Path, crate: str) -> str:
    """Return the path value to emit in ``[patch.crates-io]`` for a crate.

    Args:
        mode: Either ``dev`` or ``archive``.
        dest: Consumer workspace root.
        crate: SDK crate name.

    Returns:
        Absolute path in ``dev`` mode or ``DEST``-relative path in ``archive`` mode.
    """
    owner = SDK_CRATES[crate]
    if mode == "dev":
        return str(resolve_sdk_root(mode, dest, owner) / "crates" / crate)
    return f"vendor/open-audioctl/{owner}/crates/{crate}"


def read_sdk_crate(
    mode: str,
    dest: Path,
    crate: str,
    contract_only: bool,
    cache: dict[str, tuple[str, dict[str, Any], dict[str, Any]]],
) -> tuple[str, dict[str, Any], dict[str, Any]]:
    """Load and validate an SDK crate manifest and its owner workspace dependencies.

    Args:
        mode: Either ``dev`` or ``archive``.
        dest: Consumer workspace root.
        crate: Required SDK crate name.
        contract_only: Whether ``driver-common`` crates are excluded.
        cache: Memoization cache keyed by crate name.

    Returns:
        Tuple of ``(crate_version, crate_manifest, owner_workspace_dependencies)``.

    Raises:
        SystemExit: If the crate is disallowed, missing, or has an invalid manifest.
    """
    if crate in cache:
        return cache[crate]

    owner = SDK_CRATES[crate]
    if contract_only and owner == "driver-common":
        raise SystemExit(
            f"error: required SDK crate '{crate}' belongs to driver-common, "
            "which is unavailable with --contract-only"
        )

    owner_root = resolve_sdk_root(mode, dest, owner)
    owner_manifest = owner_root / "Cargo.toml"
    crate_manifest = owner_root / "crates" / crate / "Cargo.toml"

    if not owner_manifest.is_file():
        raise SystemExit(
            f"error: missing SDK workspace manifest for '{crate}': {owner_manifest}"
        )
    if not crate_manifest.is_file():
        raise SystemExit(
            f"error: missing required SDK crate '{crate}' manifest: {crate_manifest}"
        )

    owner_doc = load_toml(owner_manifest)
    crate_doc = load_toml(crate_manifest)

    pkg = crate_doc.get("package")
    if not isinstance(pkg, dict):
        raise SystemExit(
            f"error: SDK crate '{crate}' manifest missing [package]: {crate_manifest}"
        )

    raw_ver = pkg.get("version")
    if isinstance(raw_ver, dict) and raw_ver.get("workspace") is True:
        ws_pkg = owner_doc.get("workspace", {}).get("package", {})
        raw_ver = ws_pkg.get("version") if isinstance(ws_pkg, dict) else None
    if not isinstance(raw_ver, str) or not raw_ver:
        raise SystemExit(
            f"error: SDK crate '{crate}' missing package version in {crate_manifest}"
        )

    ws_deps_raw = owner_doc.get("workspace", {}).get("dependencies", {})
    ws_deps = ws_deps_raw if isinstance(ws_deps_raw, dict) else {}

    entry = (raw_ver, crate_doc, ws_deps)
    cache[crate] = entry
    return entry


def iter_dep_tables(doc: dict[str, Any], include_dev: bool) -> list[dict[str, Any]]:
    """Collect dependency tables from a Cargo manifest document.

    Args:
        doc: Parsed Cargo.toml document.
        include_dev: Whether to include ``dev-dependencies`` tables.

    Returns:
        List of dependency table mappings.
    """
    sections = ["dependencies", "build-dependencies"]
    if include_dev:
        sections.append("dev-dependencies")

    tables: list[dict[str, Any]] = []
    for section in sections:
        table = doc.get(section)
        if isinstance(table, dict):
            tables.append(table)

    targets = doc.get("target")
    if isinstance(targets, dict):
        for target_cfg in targets.values():
            if not isinstance(target_cfg, dict):
                continue
            for section in sections:
                table = target_cfg.get(section)
                if isinstance(table, dict):
                    tables.append(table)
    return tables


def resolve_dep_spec(
    dep_key: str,
    raw_spec: Any,
    ws_deps: dict[str, Any],
    manifest_path: Path,
) -> tuple[str, str | None, bool]:
    """Resolve a single dependency entry into ``(crate_name, version_req, is_local_path)``.

    Args:
        dep_key: Key in the dependency table.
        raw_spec: String version or inline table value.
        ws_deps: Owning workspace's ``[workspace.dependencies]`` mapping.
        manifest_path: Manifest path for error context.

    Returns:
        Tuple of ``(crate_name, version_req, is_local_path)``.

    Raises:
        SystemExit: If ``workspace = true`` references a missing workspace dependency.
    """
    if isinstance(raw_spec, str):
        return dep_key, raw_spec, False
    if not isinstance(raw_spec, dict):
        return dep_key, None, False

    if raw_spec.get("workspace") is True:
        if dep_key not in ws_deps:
            raise SystemExit(
                f"error: {manifest_path}: workspace dependency '{dep_key}' "
                "is not defined in [workspace.dependencies]"
            )
        return resolve_dep_spec(dep_key, ws_deps[dep_key], {}, manifest_path)

    pkg_override = raw_spec.get("package")
    crate_name = pkg_override if isinstance(pkg_override, str) and pkg_override else dep_key
    is_local_path = "path" in raw_spec
    raw_ver = raw_spec.get("version")
    version_req = raw_ver if isinstance(raw_ver, str) else None
    return crate_name, version_req, is_local_path


def expand_workspace_paths(dest: Path, patterns: list[str]) -> list[Path]:
    """Expand Cargo workspace member/exclude patterns relative to ``dest``.

    Args:
        dest: Workspace root directory.
        patterns: Glob or literal relative directory paths.

    Returns:
        List of matching directory paths.
    """
    matched: list[Path] = []
    for pattern in patterns:
        if any(ch in pattern for ch in "*?["):
            matched.extend(sorted(p for p in dest.glob(pattern) if p.is_dir()))
        else:
            candidate = dest / pattern
            if candidate.is_dir():
                matched.append(candidate)
            else:
                raise SystemExit(f"error: workspace member directory not found: {candidate}")
    return matched


def collect_workspace_manifests(
    dest: Path,
    root_doc: dict[str, Any],
    root_manifest: Path,
) -> tuple[list[tuple[Path, dict[str, Any]]], set[str], dict[str, Any]]:
    """Collect all member manifests, local package names, and workspace dependencies.

    Args:
        dest: Consumer workspace root.
        root_doc: Parsed root ``Cargo.toml``.
        root_manifest: Path to root ``Cargo.toml``.

    Returns:
        Tuple of ``(manifests, local_package_names, workspace_dependencies)``.
    """
    manifests: list[tuple[Path, dict[str, Any]]] = []
    local_packages: set[str] = set()
    seen_paths: set[Path] = set()

    root_pkg = root_doc.get("package")
    if isinstance(root_pkg, dict):
        manifests.append((root_manifest, root_doc))
        seen_paths.add(root_manifest.resolve())
        name = root_pkg.get("name")
        if isinstance(name, str) and name:
            local_packages.add(name)

    ws = root_doc.get("workspace")
    ws_deps: dict[str, Any] = {}
    if isinstance(ws, dict):
        raw_ws_deps = ws.get("dependencies")
        if isinstance(raw_ws_deps, dict):
            ws_deps = raw_ws_deps

        raw_excludes = ws.get("exclude", [])
        excluded: set[Path] = set()
        if isinstance(raw_excludes, list):
            for pat in raw_excludes:
                if not isinstance(pat, str):
                    continue
                if any(ch in pat for ch in "*?["):
                    for p in dest.glob(pat):
                        excluded.add(p.resolve())
                else:
                    excluded.add((dest / pat).resolve())

        raw_members = ws.get("members", [])
        if isinstance(raw_members, list):
            member_patterns = [m for m in raw_members if isinstance(m, str)]
            for member_dir in expand_workspace_paths(dest, member_patterns):
                if member_dir.resolve() in excluded:
                    continue
                member_manifest = member_dir / "Cargo.toml"
                resolved_manifest = member_manifest.resolve()
                if resolved_manifest in seen_paths:
                    continue
                if not member_manifest.is_file():
                    raise SystemExit(
                        f"error: workspace member manifest not found: {member_manifest}"
                    )
                member_doc = load_toml(member_manifest)
                manifests.append((member_manifest, member_doc))
                seen_paths.add(resolved_manifest)
                pkg = member_doc.get("package")
                if isinstance(pkg, dict):
                    name = pkg.get("name")
                    if isinstance(name, str) and name:
                        local_packages.add(name)

    return manifests, local_packages, ws_deps


def check_version_pin(
    crate: str,
    version_req: str | None,
    sdk_version: str,
    source_manifest: Path,
) -> None:
    """Validate that a consumer or SDK dependency pins the exact SDK version.

    Args:
        crate: SDK crate name.
        version_req: Version requirement declared in the manifest.
        sdk_version: Actual version of the SDK crate.
        source_manifest: Manifest where the dependency was declared.

    Raises:
        SystemExit: If ``version_req`` does not exactly match ``={sdk_version}``.
    """
    expected = f"={sdk_version}"
    if version_req != expected:
        raise SystemExit(
            f"error: SDK crate '{crate}' version pin mismatch in {source_manifest}: "
            f"got {version_req!r}, expected {expected!r}"
        )


def compute_required_sdk_crates(mode: str, dest: Path, contract_only: bool) -> list[str]:
    """Compute the sorted list of external SDK crates required by ``dest``.

    Args:
        mode: Either ``dev`` or ``archive``.
        dest: Consumer workspace root.
        contract_only: Whether ``driver-common`` crates are excluded.

    Returns:
        Sorted list of required SDK crate names.
    """
    sdk_cache: dict[str, tuple[str, dict[str, Any], dict[str, Any]]] = {}
    root_manifest = dest / "Cargo.toml"

    if not root_manifest.is_file():
        if mode == "dev":
            fallback = sorted(
                crate
                for crate, owner in SDK_CRATES.items()
                if not (contract_only and owner == "driver-common")
            )
            for crate in fallback:
                read_sdk_crate(mode, dest, crate, contract_only, sdk_cache)
            return fallback
        raise SystemExit(f"error: missing Cargo.toml in {dest}")

    root_doc = load_toml(root_manifest)
    manifests, local_packages, ws_deps = collect_workspace_manifests(
        dest, root_doc, root_manifest
    )

    queue: deque[tuple[str, str | None, Path]] = deque()

    # Validate explicit non-path SDK entries declared in [workspace.dependencies].
    for dep_key, raw_spec in ws_deps.items():
        crate_name, version_req, is_local = resolve_dep_spec(
            dep_key, raw_spec, {}, root_manifest
        )
        if crate_name in SDK_CRATES and not is_local and crate_name not in local_packages:
            sdk_ver, _, _ = read_sdk_crate(
                mode, dest, crate_name, contract_only, sdk_cache
            )
            check_version_pin(crate_name, version_req, sdk_ver, root_manifest)

    # Seed traversal from actual workspace member dependencies (normal, dev, build).
    for manifest_path, doc in manifests:
        for table in iter_dep_tables(doc, include_dev=True):
            for dep_key, raw_spec in table.items():
                crate_name, version_req, is_local = resolve_dep_spec(
                    dep_key, raw_spec, ws_deps, manifest_path
                )
                if (
                    crate_name in SDK_CRATES
                    and not is_local
                    and crate_name not in local_packages
                ):
                    queue.append((crate_name, version_req, manifest_path))

    selected: set[str] = set()
    while queue:
        crate_name, version_req, source_manifest = queue.popleft()
        sdk_ver, sdk_doc, sdk_ws_deps = read_sdk_crate(
            mode, dest, crate_name, contract_only, sdk_cache
        )
        check_version_pin(crate_name, version_req, sdk_ver, source_manifest)

        if crate_name in selected:
            continue
        selected.add(crate_name)

        sdk_manifest = (
            resolve_sdk_root(mode, dest, SDK_CRATES[crate_name])
            / "crates"
            / crate_name
            / "Cargo.toml"
        )
        for table in iter_dep_tables(sdk_doc, include_dev=False):
            for dep_key, raw_spec in table.items():
                dep_crate, dep_ver, is_local = resolve_dep_spec(
                    dep_key, raw_spec, sdk_ws_deps, sdk_manifest
                )
                if (
                    dep_crate in SDK_CRATES
                    and not is_local
                    and dep_crate not in local_packages
                ):
                    queue.append((dep_crate, dep_ver, sdk_manifest))

    return sorted(selected)


def parse_args(argv: list[str]) -> argparse.Namespace:
    """Parse CLI arguments.

    Args:
        argv: Command-line arguments excluding argv[0].

    Returns:
        Parsed namespace with ``mode``, ``dest``, and ``contract_only``.
    """
    parser = argparse.ArgumentParser(
        description="Emit minimal [patch.crates-io] entries for open-audioctl SDK consumers."
    )
    parser.add_argument("mode", choices=("dev", "archive"))
    parser.add_argument("dest", type=Path)
    parser.add_argument("--contract-only", action="store_true")
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    """Entry point.

    Args:
        argv: Optional argument list; defaults to ``sys.argv[1:]``.

    Returns:
        Exit status code (0 on success).
    """
    args = parse_args(sys.argv[1:] if argv is None else argv)
    dest = args.dest.resolve()
    crates = compute_required_sdk_crates(args.mode, dest, args.contract_only)

    print("[patch.crates-io]")
    for crate in crates:
        encoded = json.dumps(format_patch_path(args.mode, dest, crate), ensure_ascii=False)
        print(f"{crate} = {{ path = {encoded} }}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
