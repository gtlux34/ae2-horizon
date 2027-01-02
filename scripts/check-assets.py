"""Check model and texture references using the game's prepared resource directory."""
import json
import os
import re
from pathlib import Path
import struct

root = Path(__file__).resolve().parents[1] / "assets"
prepared = os.environ.get("AE2_TEST_RESOURCES")
if not prepared and os.environ.get("APPDATA"):
    prepared = Path(os.environ["APPDATA"]) / "horizon-launcher/versions/nightly-2027-01-01-0632bb9/.local/horizon-client/26.4.1"
if not prepared or not (Path(prepared) / "assets/minecraft").is_dir():
    raise SystemExit("Set AE2_TEST_RESOURCES to Horizon's prepared 26.4.1 directory")
vanilla = Path(prepared) / "assets"
ae2 = root / "ae2"


def read(file):
    return json.loads(file.read_text(encoding="utf8"))


def asset(folder, key, ext=".json"):
    ns, sep, name = key.partition(":")
    if not sep:
        ns, name = "minecraft", ns
    return (vanilla if ns == "minecraft" else root) / ns / folder / (name + ext)


def references(value):
    if isinstance(value, list):
        for child in value:
            yield from references(child)
    elif isinstance(value, dict):
        for k, child in value.items():
            if k == "model" and isinstance(child, str):
                yield child
            yield from references(child)


def check_model(key):
    seen = set()
    textures = {}
    elements = None
    while key and key != "builtin/generated":
        path = asset("models", key)
        assert path not in seen, path
        seen.add(path)
        model = read(path)
        textures = {**model.get("textures", {}), **textures}
        if elements is None:
            elements = model.get("elements")
        key = model.get("parent")
    used = [face["texture"] for part in elements or [] for face in part["faces"].values()]
    for texture in used + list(textures.values()):
        aliases = set()
        while texture.startswith("#"):
            assert texture not in aliases and texture[1:] in textures, texture
            aliases.add(texture)
            texture = textures[texture[1:]]
        assert asset("textures", texture, ".png").is_file(), texture


models = set()
for folder in ("items", "blockstates"):
    for file in (ae2 / folder).glob("*.json"):
        models.update(references(read(file)))
# Standalone models include parts rendered from Rust. Base templates only
# receive their texture slots from children, so resolve them through those.
files = list((ae2 / "models").rglob("*.json"))
parents = {read(file).get("parent") for file in files}
for file in files:
    key = "ae2:" + file.relative_to(ae2 / "models").with_suffix("").as_posix()
    if key not in parents:
        models.add(key)
errors = []
for key in sorted(models):
    try:
        check_model(key)
    except (AssertionError, FileNotFoundError, KeyError) as error:
        errors.append((key, str(error)))
assert not errors, errors

# A coplanar indicator fights the casing in Horizon. Check both render paths.
parts = ae2 / "models/block/hz_part"
for panel in ("terminal", "crafting_terminal", "pattern_encoding_terminal", "pattern_access_terminal"):
    for mounted in (False, True):
        model = ("mounted_" if mounted else "") + panel
        elements = read(parts / f"{model}.json")["elements"]
        band, = [e for e in elements if e["faces"].get("east", {}).get("texture") == "#sidesStatus"]
        if mounted:
            stems = [e for e in elements if e["from"] == [6, 6, 4] and e["to"] == [10, 10, 6]]
            assert len(stems) == 1, model
            overlays = [f"{model}_{state}" for state in ("lit", "unlit")]
        else:
            overlays = ["terminal_status_" + state for state in ("off", "on", "has_channel")]
        for name in overlays:
            light, = read(parts / f"{name}.json")["elements"]
            for axis in (0, 1):
                assert 0 < band["from"][axis] - light["from"][axis] < 0.1, name
                assert 0 < light["to"][axis] - band["to"][axis] < 0.1, name

# 26.4.1 reads a single condition object. Legacy arrays silently drop protection.
for file in (root.parent / "data/ae2/loot_table").rglob("*.json"):
    for pool in read(file).get("pools", []):
        assert "conditions" not in pool and "functions" not in pool, file
        if "condition" in pool:
            assert isinstance(pool["condition"].get("type"), str), file

gui = set()
for file in (root.parent / "src").rglob("*.rs"):
    gui.update(re.findall(r'"(ae2:gui/[a-z0-9_./-]+)"', file.read_text(encoding="utf8")))
for key in gui:
    assert asset("textures", key, ".png").is_file(), key

# Resolve powder silhouettes from the player's game. Never redistribute the
# former recoloured sprites (Horizon catalogue review #4083).
for name in ("sky_dust", "ender_dust", "certus_quartz_dust"):
    assert not (ae2 / "textures/item" / f"{name}.png").exists(), name
    textures = read(ae2 / "models/item" / f"{name}.json")["textures"]
    assert textures["layer0"] in {"minecraft:item/gunpowder", "minecraft:item/sugar"}, name
    tints = read(ae2 / "items" / f"{name}.json")["model"]["tints"]
    assert tints[0]["type"] == "minecraft:constant" and tints[0]["value"] != -1, name

pngs = list((ae2 / "textures").rglob("*.png"))
for file in pngs:
    width, height = struct.unpack(">II", file.read_bytes()[16:24])
    meta = file.with_suffix(".png.mcmeta")
    if file.relative_to(ae2 / "textures").parts[0] in ("item", "block") and width != height:
        assert meta.is_file(), file
    if meta.is_file():
        anim = read(meta)["animation"]
        side = min(width, height)
        w, h = anim.get("width", side), anim.get("height", side)
        assert width % w == height % h == 0, file
        for frame in anim.get("frames", []):
            index = frame if isinstance(frame, int) else frame["index"]
            assert 0 <= index < width // w * (height // h), file
print(f"PASS - {len(models)} models, {len(gui)} GUI references, {len(pngs)} texture headers and animation metadata")
