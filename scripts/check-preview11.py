"""Check AE2 progression, tag references, guide translations and special recipe data."""
from pathlib import Path
import json
import re

root = Path(__file__).resolve().parents[1]
data = root / 'data/ae2'


def read(file):
    return json.loads(file.read_text(encoding="utf-8"))


def records(folder):
    return {path.relative_to(folder).with_suffix("").as_posix(): read(path)
            for path in folder.rglob("*.json")}


advancements = records(data / "advancement")
recipes = records(data / "recipe")
main = {k: v for k, v in advancements.items() if k.startswith("main/")}
unlocks = set()
for key, value in advancements.items():
    parent = value.get("parent")
    if parent and parent.startswith("ae2:"):
        assert parent[4:] in advancements, key
    for group in value["requirements"]:
        assert group and all(x in value["criteria"] for x in group), key
    for ns, tag in re.findall(r'"#([a-z0-9_]+):([a-z0-9_/]+)"', json.dumps(value)):
        assert (root / f"data/{ns}/tags/item/{tag}.json").is_file(), (key, ns, tag)
    for reward in value.get("rewards", {}).get("recipes", []):
        assert reward[4:] in recipes and reward not in unlocks, key
        unlocks.add(reward)

assert len(main) == 27 and len(unlocks) == 381
for locale in ["en_us", "pt_br"]:
    lang = read(root / f"assets/ae2/lang/{locale}.json")
    for value in main.values():
        for field in ("title", "description"):
            assert lang[value["display"][field]["translate"]]
    for chapter in range(25):
        for field in ("title", "body"):
            assert lang[f"gui.ae2.horizon.book.{chapter}.{field}"]

ammo = [v for v in recipes.values() if v["type"] == "ae2:matter_cannon"]
assert len(ammo) == 68 and all(0 < v["weight"] <= 1_000_000 for v in ammo)
water = [v for v in recipes.values() if v["type"] == "ae2:transform"]
assert len(water) == 6
for recipe in water:
    assert recipe["ingredients"].count("ae2:charged_certus_quartz_crystal") == 1
    assert recipe["result"]["id"] != "ae2:flawless_budding_quartz"
print("PASS - 27 milestones, 381 unlocks, 25 bilingual chapters, 68 ammo rules, 6 water recipes")
