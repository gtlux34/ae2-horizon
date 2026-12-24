"""Check that the selected Horizon add-ons link to this exact build. Python 3.11+."""
import hashlib
import sys
import tomllib
import zipfile
from pathlib import Path


def manifest(path):
    with zipfile.ZipFile(path) as archive:
        metadata = tomllib.loads(archive.read("horizon-mod.toml").decode())
        actual = hashlib.sha512(archive.read("mod.wasm")).hexdigest()
        if actual != metadata["wasm"]["sha512"]:
            raise ValueError(f"{path.name} has a mismatched module hash")
        return metadata


def check(paths):
    mods = {}
    for path in paths:
        mod = manifest(path)
        if mod["id"] in mods:
            raise ValueError(f"Duplicate package {mod['id']}")
        mods[mod["id"]] = mod
    if "ae2_horizon" not in mods:
        raise ValueError("Include the AE2 Horizon package")
    for name, mod in mods.items():
        links = mod["wasm"].get("linked", {})
        if "ae2_horizon" in mod.get("dependencies", {}) and "ae2_horizon" not in links:
            raise ValueError(f"{name} is missing its link to AE2 Horizon")
        for dep, digest in links.items():
            if dep not in mods or mods[dep]["wasm"]["sha512"] != digest:
                raise ValueError(f"Rebuild {name} with {dep} and install the matching packages")
        print(name, mod["version"], "OK")


if __name__ == "__main__":
    try:
        check([Path(p) for p in sys.argv[1:]])
    except (KeyError, ValueError, OSError, zipfile.BadZipFile) as exc:
        sys.exit(str(exc))
