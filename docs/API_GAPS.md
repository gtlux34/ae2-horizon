# Horizon API gaps

What `horizon-mod-api` (SDK c666da0, Nightly 2026-12-20) lacks for a full AE2 port, found while porting the
missing items. Each gap was checked against the latest `horizon-rust/horizon` main before an issue was filed:
gaps already fixed there are marked "fixed upstream, waiting for a Nightly" and have no new issue.

| Feature (AE2) | What is missing | Workaround in this port | Issue |
| --- | --- | --- | --- |
| Add-ons on the other target (`appeng.api` used by Applied Mekanistics, which also needs native Mekanism) | A wasm mod can't depend on a native mod (refused at load: "mixed native and wasm dependencies aren't supported yet"), so an add-on can't use this wasm port and a native library together. | `ae2_horizon::api` serves wasm add-ons, which link this crate in one dependency group. | [horizon#27537](https://github.com/horizon-rust/horizon/issues/27537) |
| `AECapabilities.ME_STORAGE` as a block capability | c666da0 stops a wasm mod that registers a block or block entity capability provider (`discoverable_*_capability`, Decode(Eof) at Load). | `api::me_storage_at(host, level, pos)` gives the interface's ME storage as a plain call; machines use `capabilities::register` (acquisition only). | Fixed upstream, waiting for a Nightly: [horizon#25828](https://github.com/horizon-rust/horizon/issues/25828) |

## Checked, not a gap

- **Add-on API for wasm add-ons** (`appeng.api`): a code mod's root crate is its API. A wasm add-on lists
  `ae2_horizon` under `[dependencies]` and the crate in its Cargo.toml; `cargo horizon-mod build --wasm` links both
  into one dependency group (one memory, one copy of this crate), so `ae2_horizon::api` calls reach the same
  networks. Checked on c666da0 with ME Requester Lite (a separate mod): it joins a network as a grid node, reads
  stock and gets a crafting job run. Both crates must use the same SDK copy (Cargo refuses two `horizon-core`s).

- **Cell LEDs and the portable cell colour** (`ae2:storage_cell_state`, `ae2:portable_cell_color`): c666da0 already
  has `Hooks::register_item_tint_sources` and `Hooks::item_tint_source`. Both sources are registered in
  `src/portable.rs`, and the storage cells use AE2's own item models again.
- **P2P tunnels** (`appeng.parts.p2p`): item, fluid and energy capabilities per face, `block_signal`,
  `is_signal_source`, `light_emission` with `LevelRef::check_light`, and `update_neighbors` cover every tunnel.
- **Annihilation plane** (`ItemPickupStrategy`, `FluidPickupStrategy`): `LevelRef::block_drops` and
  `destroy_block(.., collect)` with a diamond tool, `entities_in` for item entities, and the transactional
  `LevelRef::pickup_fluid`.
- **Formation plane** (`ItemPlacementStrategy`, `FluidPlacementStrategy`): `LevelRef::use_item_on_block` places a
  block item as a player would, and `LevelRef::place_fluid` empties a bucket's worth in a transaction.
- **Storage and conversion monitors** (`MonitorRenderer`): `BlockEntityDrawContext::item` and `text` draw the item
  and its amount on the part; `Hooks::left_click_block` gives the conversion monitor's left click.
- **Matter Condenser** (`CondenserBlockEntity`): `block_container` and `block_fluids` take items and fluids from
  pipes and buses, and the block entity tick turns them into power.
- **Entangled singularities** (`TransformLogic`, explosion recipes): `Hooks::explosion_detonate` lists the item
  entities an explosion is about to hit, so the singularity and the ender pearl or dust can be swapped for the
  result and kept out of the blast. AE2's own `ae2:transform` recipe type is not loaded; the two recipes are in code.
- **Quantum Network Bridge** (`QuantumBridgeBlockEntity`): a link chamber's block entity tick finds its ring, and
  `set_block_property_with` shows the `formed` state. Bridges in two different dimensions don't link yet, because
  this port computes a grid one dimension at a time; that is this port's limit, not the API's.
- **Light Detecting Fixture** (`LightDetectorBlock`): `LevelRef::brightness` and `get_sky_darken` give
  `getMaxLocalRawBrightness`; `block_signal` and `update_neighbors` give the signal.
- **AE2's own recipe types** (`ae2:entropy`, `ae2:transform`, `ae2:quartz_cutting`): Horizon has
  `Registrar::register_recipe_type` and read-only recipe serializers, so these could be loaded as data. This
  port keeps the handful of recipes in code for now (entropy, entangled singularity) and turns
  `cable_anchor` into a shapeless craft whose knife survives through `ItemPart::crafting_remainder`.
- **Charged Staff and Entropy Manipulator** (`ChargedStaffItem`, `EntropyManipulatorItem`): `ItemPart::hurt_enemy`,
  `EntityRef::hurt`, `set_remaining_fire_ticks`, `pick_with_fluids`, `LevelRef::recipe_for` (smelting) and
  `block_drops` cover them.
- **Tiny TNT** (`TinyTNTPrimedEntity`), not ported yet: the pinned SDK has general entity types, and
  `Hooks::general_entity_tick` (for the fuse) is on horizon main, so it is waiting for a Nightly rather than a gap.
