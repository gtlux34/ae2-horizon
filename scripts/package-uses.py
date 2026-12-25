"""Attach a source scan to a local unsigned group package without changing its modules."""
import json
import sys
import tomllib
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED


def pack(package, scan, destination, source):
    data = scan.read_bytes()
    table = json.loads(data)
    if table.get("schema") != 1 or not table.get("entries"):
        raise ValueError("Missing Horizon API scan")
    with ZipFile(package) as original:
        files = original.namelist()
        if "uses.json" in files or len(files) != len(set(files)):
            raise ValueError("Expected one unsigned group package without uses.json")
        pin = tomllib.loads(original.read("Cargo.toml").decode())["package"]["metadata"]["horizon"]["sdk"]
        if table["made_for"] != pin:
            raise ValueError("The scan is for a different SDK")
        rust = {f.relative_to(source).as_posix() for f in (source / "src").rglob("*.rs")}
        if not rust or rust != {name for name in files if name.startswith("src/") and name.endswith(".rs")}:
            raise ValueError("Source file list mismatch")
        for name in rust | {"Cargo.toml", "horizon-mod.toml"}:
            if original.read(name) != (source / name).read_bytes():
                raise ValueError(f"Source mismatch in {name}")
        if destination.resolve() == package.resolve():
            raise ValueError("Use a separate destination")
        with ZipFile(destination, "w", compression=ZIP_DEFLATED) as out:
            for name in files:
                out.writestr(original.getinfo(name), original.read(name))
            out.writestr("uses.json", data)
    with ZipFile(package) as original, ZipFile(destination) as final:
        if any(original.read(name) != final.read(name) for name in files):
            raise ValueError("Package changed while attaching scan")


if __name__ == "__main__":
    pack(*map(Path, sys.argv[1:]))
