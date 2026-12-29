#!/usr/bin/env python3
"""Write a CycloneDX 1.5 SBOM of what the packages contain: the crates that are compiled into the
input method and the settings app on any supported system, without tools and test dependencies.

Usage: sbom.py OUTPUT.json
"""

import json
import subprocess
import sys
import tomllib
import uuid
from datetime import datetime, timezone
from pathlib import Path

NATIVE = [
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "x86_64-unknown-linux-gnu",
    "aarch64-unknown-linux-gnu",
    "x86_64-pc-windows-msvc",
    "i686-pc-windows-msvc",
]
# Part, manifest, shipped packages and the systems they are built for.
PARTS = [
    (
        "ime-workspace",
        "Cargo.toml",
        ["vkey-macos-imk", "vkey-windows-tsf", "vkey-linux-ibus", "vkey-linux-fcitx5"],
        NATIVE,
    ),
    ("settings-backend", "app/src-tauri/Cargo.toml", ["vkey-settings"], NATIVE[:-1]),
    ("settings-ui", "app/ui/Cargo.toml", ["vkey-ui"], ["wasm32-unknown-unknown"]),
]


def metadata(manifest: str, target: str) -> dict:
    command = ["cargo", "metadata", "--locked", "--format-version", "1"]
    command += ["--manifest-path", manifest, "--filter-platform", target]
    return json.loads(subprocess.check_output(command, text=True))


def checksums(manifest: str) -> dict[tuple[str, str], str]:
    lock = tomllib.loads(Path(manifest).with_name("Cargo.lock").read_text(encoding="utf-8"))
    return {(p["name"], p["version"]): p["checksum"] for p in lock["package"] if "checksum" in p}


def reference(package: dict) -> str:
    """Our own crates are not on crates.io, so they get no package URL of that registry."""
    name = f"{package['name']}@{package['version']}"
    return f"pkg:cargo/{name}" if package["source"] else name


def component(package: dict, hashes: dict[tuple[str, str], str]) -> dict:
    ref = reference(package)
    entry = {
        "type": "library",
        "bom-ref": ref,
        "name": package["name"],
        "version": package["version"],
        "properties": [],
    }
    if package["source"]:
        entry["purl"] = ref
    if checksum := hashes.get((package["name"], package["version"])):
        entry["hashes"] = [{"alg": "SHA-256", "content": checksum}]
    if package.get("license"):
        # "MIT/Apache-2.0" is the pre-SPDX spelling some crates still use.
        entry["licenses"] = [{"expression": package["license"].replace("/", " OR ")}]
    return entry


def word_list() -> dict:
    return {
        "type": "data",
        "bom-ref": "scowl",
        "name": "SCOWL",
        "description": "English words with double letters, generated from this list",
        "licenses": [
            {
                "license": {
                    "name": "SCOWL",
                    "text": {
                        "content": Path("tests/corpus/dictionary-LICENCE.txt").read_text(
                            encoding="utf-8"
                        )
                    },
                }
            }
        ],
    }


def main(output: str) -> None:
    components: dict[str, dict] = {}
    dependencies: dict[str, set[str]] = {"vkey": set()}
    version = None
    for part, manifest, shipped, targets in PARTS:
        hashes = checksums(manifest)
        for target in targets:
            meta = metadata(manifest, target)
            packages = {p["id"]: p for p in meta["packages"]}
            nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
            todo = [id for id, package in packages.items() if package["name"] in shipped]
            if len(todo) != len(shipped):
                raise SystemExit(f"{manifest}: not every one of {shipped} was found")
            dependencies["vkey"].update(reference(packages[id]) for id in todo)
            seen = set(todo)
            while todo:
                id = todo.pop()
                package = packages[id]
                ref = reference(package)
                if package["name"] == "vkey-engine":
                    version = package["version"]
                entry = components.setdefault(ref, component(package, hashes))
                used_by = {"name": "vkey:used-by", "value": part}
                if used_by not in entry["properties"]:
                    entry["properties"].append(used_by)
                needed = {
                    dep["pkg"]
                    for dep in nodes[id]["deps"]
                    # `None` is a normal dependency; the others only build or test.
                    if any(kind["kind"] is None for kind in dep["dep_kinds"])
                }
                dependencies.setdefault(ref, set()).update(reference(packages[d]) for d in needed)
                todo += needed - seen
                seen |= needed

    scowl = word_list()
    components[scowl["bom-ref"]] = scowl
    dependencies[scowl["bom-ref"]] = set()
    dependencies[f"vkey-engine@{version}"].add(scowl["bom-ref"])

    bom = {
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "serialNumber": f"urn:uuid:{uuid.uuid4()}",
        "version": 1,
        "metadata": {
            "timestamp": datetime.now(timezone.utc).isoformat(timespec="seconds"),
            "component": {
                "type": "application",
                "bom-ref": "vkey",
                "name": "vkey",
                "version": version,
                "licenses": [{"expression": "MIT OR Apache-2.0"}],
            },
        },
        "components": [components[k] for k in sorted(components)],
        "dependencies": [
            {"ref": k, "dependsOn": sorted(v)} for k, v in sorted(dependencies.items())
        ],
    }
    with open(output, "w", encoding="utf-8") as f:
        json.dump(bom, f, indent=2)
    print(f"{output}: {len(components)} components")


if __name__ == "__main__":
    main(sys.argv[1])
