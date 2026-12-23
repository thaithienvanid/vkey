#!/usr/bin/env python3
"""Write a CycloneDX 1.5 SBOM covering every Cargo lockfile in the repository.

Usage: sbom.py OUTPUT.json
"""

import json
import subprocess
import sys
import uuid
from datetime import datetime, timezone

MANIFESTS = {
    "ime-workspace": "Cargo.toml",
    "settings-backend": "app/src-tauri/Cargo.toml",
    "settings-ui": "app/ui/Cargo.toml",
}


def metadata(manifest: str) -> dict:
    return json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--locked", "--format-version", "1", "--manifest-path", manifest],
            text=True,
        )
    )


def main(output: str) -> None:
    components: dict[str, dict] = {}
    dependencies: dict[str, set[str]] = {}
    version = None
    for part, manifest in MANIFESTS.items():
        meta = metadata(manifest)
        purls = {p["id"]: f"pkg:cargo/{p['name']}@{p['version']}" for p in meta["packages"]}
        for package in meta["packages"]:
            if package["name"] == "vkey-engine":
                version = package["version"]
            ref = purls[package["id"]]
            entry = components.setdefault(
                ref,
                {
                    "type": "library",
                    "bom-ref": ref,
                    "name": package["name"],
                    "version": package["version"],
                    "purl": ref,
                    "properties": [],
                },
            )
            entry["properties"].append({"name": "vkey:used-by", "value": part})
            if package.get("license"):
                # "MIT/Apache-2.0" is the pre-SPDX spelling some crates still use.
                entry["licenses"] = [{"expression": package["license"].replace("/", " OR ")}]
        for node in meta["resolve"]["nodes"]:
            dependencies.setdefault(purls[node["id"]], set()).update(
                purls[d] for d in node["dependencies"]
            )

    bom = {
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "serialNumber": f"urn:uuid:{uuid.uuid4()}",
        "version": 1,
        "metadata": {
            "timestamp": datetime.now(timezone.utc).isoformat(timespec="seconds"),
            "component": {"type": "application", "name": "vkey", "version": version},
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
