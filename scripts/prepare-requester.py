"""Prepare a fresh copy of ME Requester Lite for the local AE2 SDK, without editing its checkout."""
import shutil
import subprocess
import sys
import tomllib
from pathlib import Path

root = Path(__file__).resolve().parents[1]
revision = "6535c291eb9552d5c41d3c98ca24ec09f4455062"
if len(sys.argv) != 2:
    sys.exit("Usage: python scripts/prepare-requester.py PATH_TO_REQUESTER_CHECKOUT")
source = Path(sys.argv[1]).resolve()
if subprocess.check_output(["git", "-C", str(source), "rev-parse", "HEAD"], text=True).strip() != revision:
    sys.exit(f"Use ME Requester Lite commit {revision}")
if subprocess.check_output(["git", "-C", str(source), "status", "--porcelain"]):
    sys.exit("Use a clean checkout of ME Requester Lite")
sdk = tomllib.loads((root / "Cargo.toml").read_text())["package"]["metadata"]["horizon"]["sdk"]
version = tomllib.loads((root / "horizon-mod.toml").read_text())["version"]
destination = root / "target" / "requester-lite"
destination.mkdir(exist_ok=False, parents=True)
for name in ("src", "data", "assets"):
    shutil.copytree(source / name, destination / name)
for name in ("README.md", "LICENSE", "COPYING.GPL-3.0"):
    shutil.copyfile(source / name, destination / name)
shutil.copyfile(root / "Cargo.lock", destination / "Cargo.lock")
cargo = (source / "Cargo.toml").read_text(encoding="utf-8")
cargo = cargo.replace("../ae2-horizon", root.as_posix()).replace(
    "c666da0ce8ba97d5542e9d321d40f9df10455e29", sdk)
manifest = (source / "horizon-mod.toml").read_text(encoding="utf-8")
manifest = manifest.split("[wasm]")[0].replace(">=0.8.7-preview.8", ">=" + version)
(destination / "Cargo.toml").write_text(cargo, encoding="utf-8")
(destination / "horizon-mod.toml").write_text(manifest, encoding="utf-8")
print(destination)
