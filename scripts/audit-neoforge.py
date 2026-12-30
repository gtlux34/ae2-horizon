"""Compare AE2 NeoForge 26.4.1-alpha resources with this checkout, without extracting the jar."""
from collections import Counter
from pathlib import Path
import argparse
import csv
import hashlib
import json
import zipfile

ROOT = Path(__file__).resolve().parents[1]
SHA512 = ("c0ecbfed53d80fdd83154e3d7e7f2410662f13a50737a983a86be3f6f48b70e5"
          "d65aae0c1dedea135a8f7eb1d61764bcfd6a8aa47952d3d7a74ac423e1897e9d")
# These are review destinations, not an assertion that every behavior matches.
SPECIAL = {
    "ae2:charger": "crystal_processing",
    "ae2:inscriber": "inscriber",
    "ae2:storage_cell_upgrade": "cell_recipes",
    "ae2:storage_cell_disassembly": "cell_recipes",
    "ae2:crafting_unit_transform": "autocrafting",
    "ae2:add_item_upgrade": "cell_recipes",
    "ae2:remove_item_upgrade": "cell_recipes",
    "ae2:facade": "facade",
    "ae2:entropy": "tools",
    "ae2:transform": "quantum",
}
SCREENS = {
    "qnb": "quantum_link", "sky_chest": "sky_stone_chest",
    "spatial_anchor": "anchor_status", "crafting_cpu": "crafting_unit",
    "portable_item_cell": "portable_cell", "portable_fluid_cell": "portable_cell"
}
KINDS = {
    "item": "assets/ae2/items", "block": "assets/ae2/blockstates",
    "recipe": "data/ae2/recipe", "screen": "assets/ae2/screens",
    "loot": "data/ae2/loot_table", "advancement": "data/ae2/advancement",
    "model": "assets/ae2/models", "texture": "assets/ae2/textures",
    "tag": "data/ae2/tags", "worldgen": "data/ae2/worldgen",
}


def compare(jar, path, kind):
    local = ROOT / path
    name = local.stem
    if kind in ("item", "block", "screen"):
        category = "menu" if kind == "screen" else kind
        if kind == "screen":
            name = SCREENS.get(name, name)
        local = ROOT / "data/ae2/horizon" / category / (name + ".json")
        if kind == "item" and not local.is_file():
            local = local.parent.parent / "block" / local.name
        if local.is_file():
            return "definição", str(local.relative_to(ROOT).as_posix())
        if name.startswith("debug_"):
            return "depuração", ""
        if name in {"wrapped_generic_stack", "missing_content", "cable_bus"}:
            return "interno", ""
        if kind == "screen":
            return "sem menu direto", ""
        return "sem definição", ""
    if not local.is_file():
        if kind == "recipe":
            recipe = json.loads(jar.read(path))
            if recipe["type"] in SPECIAL:
                source = "src/" + SPECIAL[recipe["type"]] + ".rs"
                return "revisar em Rust", source
        return "sem arquivo direto", ""
    a = jar.read(path)
    b = local.read_bytes()
    if path.endswith(".json"):
        a, b = json.loads(a), json.loads(b)
        if kind == "recipe" and a != b:
            changed = sorted(k for k in a.keys() | b.keys() if a.get(k) != b.get(k))
            if "result" in changed or "pattern" in changed:
                return "revisar resultado ou formato", ", ".join(changed)
            return "adaptada", ", ".join(changed)
    return ("igual" if a == b else "diferente"), ""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("jar", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    if hashlib.sha512(args.jar.read_bytes()).hexdigest() != SHA512:
        raise SystemExit("Expected the NeoForge jar from Modrinth version 4pgZQmq7")
    errors = []
    with zipfile.ZipFile(args.jar) as jar, args.output.open("w", encoding="utf-8", newline="") as out:
        writer = csv.writer(out, lineterminator="\n")
        writer.writerow(["grupo", "arquivo_original", "comparação", "referência_ou_campos"])
        names = sorted(jar.namelist())
        for kind, folder in KINDS.items():
            totals = Counter()
            for name in names:
                if not name.startswith(folder + "/") or not name.endswith((".json", ".png")):
                    continue
                status, note = compare(jar, name, kind)
                if status in {"sem definição", "revisar resultado ou formato"}:
                    errors.append(name)
                totals[status] += 1
                writer.writerow([kind, name, status, note])
            print(kind, sum(totals.values()), dict(totals))
    if errors:
        raise SystemExit("Review: " + ", ".join(errors))


if __name__ == "__main__":
    main()
