"""Create the runnable example outside the AE2 package source paths."""
from pathlib import Path
import sys
import shutil

root = Path(__file__).resolve().parents[1]
template = root / "examples" / "ae2_lab"
destination = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else root / "target" / "ae2_lab"
if destination.is_relative_to(root) and not destination.is_relative_to(root / "target"):
    sys.exit("Choose a sibling directory or a directory inside target")
destination.mkdir(parents=True, exist_ok=False)
for source in template.rglob("*"):
    if not source.is_file():
        continue
    out = destination / source.relative_to(template)
    out.parent.mkdir(parents=True, exist_ok=True)
    if out.suffix == ".in":
        text = source.read_text(encoding="utf-8")
        if out.name == "Cargo.toml.in":
            text = text.replace("../..", root.as_posix())
        out.with_suffix("").write_text(text, encoding="utf-8")
    else:
        shutil.copyfile(source, out)
shutil.copyfile(root / "Cargo.lock", destination / "Cargo.lock")
print(destination)
