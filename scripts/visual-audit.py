"""Capture AE2 blocks and menus in a new, disposable Horizon world (no personal saves)."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess

ROOT = Path(__file__).resolve().parents[1]
STATES = ROOT / "assets/ae2/blockstates"
MENUS = ROOT / "data/ae2/horizon/menu"
BLOCKS = ROOT / "data/ae2/horizon/block"
SPECIAL = {"anchor_status": "spatial_anchor", "network_status": "controller"}
MOUNTED = ("formation_plane", "cable_pattern_provider")
HELD = ("certus_quartz_cutting_knife", "nether_quartz_cutting_knife", "guide", "network_tool", "portable_item_cell_1k", "portable_fluid_cell_1k",
        "wireless_terminal", "wireless_crafting_terminal")


def block(name, gallery=False):
    state = (STATES / f"{name}.json").read_text(encoding="utf8")
    up = name.endswith("_bud") or name in {"quartz_cluster", "quartz_fixture", "paint", "lumen_paint", "crank"}
    face = "up" if up else "south"
    if gallery and name.endswith("_stairs"):
        face = "north"
    return "ae2:" + name + (f"[facing={face}]" if "facing" in state else "")


def gallery():
    yield from ("tp 1.8 140 3.5", "look-at 0.5 140.5 1.5", "key f1 tap")
    for path in sorted(BLOCKS.glob("*.json")):
        yield "setblock 0 140 1 " + block(path.stem, True)
        yield "wait 4"
        yield f"screenshot b_{path.stem}.png"


def panels(scale, terminals_only=False):
    yield from (f"options-set guiScale {scale}", "command clear @s", "select 9", "tp 0.5 140 3.5",
                "look-at 0.5 140.5 1.5", "setblock 0 140 -1 ae2:creative_energy_cell",
                "setblock 0 140 0 ae2:fluix_glass_cable",
                "setblock 1 140 0 ae2:drive[facing=south]", "wait 15")
    names = [p.stem for p in sorted(MENUS.glob("*.json")) if (BLOCKS / p.name).exists()]
    if terminals_only:
        for name in ("crafting_terminal", "pattern_encoding_terminal"):
            yield "setblock 0 140 1 " + block(name)
            yield from ("wait 6", "interact 0 140 1 south")
            yield from capture(name, scale)
        return
    for name in names + list(SPECIAL.values()) + ["terminal"]:
        yield "setblock 0 140 1 " + block(name)
        if name == "cell_workbench":
            yield "command item replace block 0 140 1 container.0 with ae2:item_storage_cell_1k"
        yield from ("wait 6", "interact 0 140 1 south")
        yield from capture(name, scale)
    for name in MOUNTED:
        yield from ("setblock 0 140 1 air", "wait 3", "setblock 0 140 1 ae2:fluix_glass_cable",
                    "select 1", f"give ae2:{name} 1", "wait 6", "interact 0 140 1 south", "wait 5")
        if name == "formation_plane":
            yield from ("select 8", "wait 4", "interact 0 140 1 south")
        yield from capture(name, scale)
        yield "command clear @s"
    yield from ("setblock 0 140 1 ae2:wireless_access_point", "look 180 -50", "select 1", "wait 20")
    for name in HELD:
        stack = "ae2:" + name
        if name.startswith("wireless"):
            stack += '[minecraft:custom_data={ae2_dim:"minecraft:overworld",ae2_link:[I;0,140,1],ae2_battery:1000000}]'
        yield f"command item replace entity @s weapon.mainhand with '{stack}'"
        yield from ("wait 8", "use-item")
        yield from capture(name, scale)


def capture(name, scale):
    yield "wait 16" if "terminal" in name else "wait 4"
    yield "state"
    yield f"screenshot ui_{name}_{scale}.png"
    yield from ("close", "wait 2")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("runtime", type=Path)
    parser.add_argument("package", type=Path)
    parser.add_argument("output", type=Path, help="A new directory")
    parser.add_argument("--terminals-only", action="store_true",
                        help="Only recheck the crafting and pattern terminal layouts at all four scales")
    args = parser.parse_args()
    out = args.output.resolve()
    game = out / "game"
    views = out / "views"
    runtime = args.runtime.resolve()
    resources = Path(os.environ.get("AE2_TEST_RESOURCES", runtime / ".local/horizon-client/26.4.1")).resolve(strict=True)
    out.mkdir()
    views.mkdir()
    (game / "horizon-mods").mkdir(parents=True)
    shutil.copyfile(args.package, game / "horizon-mods/ae2.hmod")
    (game / "horizon-mods.txt").write_text("mod.ae2_horizon:true\n")
    (game / "options.txt").write_text("lang:pt_br\ntutorialStep:none\nchatVisibility:2\ngamma:1.0\n")
    env = dict(os.environ, HORIZON_HOME=str(game), HORIZON_NO_AUDIO="1",
               HORIZON_TICK_SCRIPT=str(out / "clicks.json"))
    ctl = [runtime / "horizon-ctl.exe", "--socket", out / "horizon.json", "--timeout", "150"]

    def run(*args):
        return subprocess.run([*ctl, *args], env=env, capture_output=True, check=True).stdout

    def batch(label, commands):
        todo = list(commands)
        for i, cmd in enumerate(todo):
            if cmd.startswith("screenshot "):
                todo[i] = f"screenshot '{(views / cmd.split()[1]).as_posix()}'"
        script = out / f"{label}.txt"
        script.write_text("\n".join(todo), encoding="utf8")
        result = run("script", script, "--keep-going")
        (out / f"{label}.log").write_bytes(result)
        replies = [json.loads(line) for line in result.splitlines()]
        errors = []
        for i, (cmd, r) in enumerate(zip(todo, replies, strict=True)):
            if "error" in r and not cmd.startswith("command clear"):
                errors.append((cmd, r["error"]))
            if cmd == "state" and r.get("screen") != "container":
                errors.append((todo[i+1], "menu did not open"))
        print(label, len(errors), errors[:8], flush=True)
        return errors

    run("launch", "--game", runtime / "horizon-client.exe", "--world", "AE2Gallery",
        "--creative", "--seed", "17", "--wait", "--offscreen", "--resources", resources,
        "--game-dir", game, "--home", game, "--render-distance", "3", "--width", "1280", "--height", "960")
    try:
        errors = batch("init", ("tp 1.8 140 3.5", "wait 10", "fill -15 139 -15 15 139 15 minecraft:smooth_stone",
                                "command time set noon", "command weather clear", "command gamerule minecraft:advance_time false"))
        for scale in (4, 1, 2, 3):
            errors += batch(f"scale{scale}", panels(scale, args.terminals_only))
        if not args.terminals_only:
            errors += batch("blocks", ["command clear @s", "setblock 0 140 0 air", "setblock 1 140 0 air", *gallery()])
        if errors:
            raise SystemExit("Review failed commands in the capture logs")
        print(f"Inspect {len(list(views.glob('*.png')))} images in {views}")
    finally:
        run("quit")


if __name__ == "__main__":
    main()
