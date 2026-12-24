# Horizon API gaps

Preview 8 targets SDK `ee172b7` (Nightly 2026-12-24, Minecraft 26.4.1).
Earlier feature notes below were first checked with `c666da0`.

## SDK changes used by preview 8

- Register relative energy faces with `block_energy_facing` after `block_energy`. This keeps
  the Charger and Growth Accelerator aligned with their placement, including vertical orientations.
- Use `slot_highlight_draw` for AE2 slot outlines and suppress the highlight on inactive workbench
  slots. A screen slot now gives its position directly.
- `compute_hand_fov` adjusts the first-person projection when holding a Matter Cannon or Color
  Applicator. It leaves the world camera and wider hand projections alone.
- The package supplies `icon.png` for the in-game mod list.

## Checked, not a gap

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
- **Spatial IO** (`SpatialIOPortBlockEntity`, `SpatialStorageHelper`, `SpatialStoragePlotManager`): the storage level
  is `Registrar::register_dimension` with an empty flat generator; `LevelRef::chunk_ref` plus `ChunkRef::set_forced`
  and `loaded` replace `loadEntityChunksSynchronously` (the move waits a few ticks for the chunks instead of loading
  them on the spot); blocks move with `remove_block_entity`, `set_block` (`SKIP_BLOCK_ENTITY_SIDE_EFFECTS`) and
  `BlockEntityRef::replace_data`; entities with `EntityRef::teleport_to_level`. The plot list is a level attachment of
  the storage level, written only from that level's own tick. Scheduled block ticks in the moved region are not
  carried over (AE2's `CachedPlane` moves them); minor, not filed.
- **Spatial Anchor** (`SpatialAnchorBlockEntity`): `ChunkRef::set_forced` holds the grid's chunks. It is the
  world's `/forceload` state rather than a ticket the mod owns, so the port releases the chunks itself when the
  anchor goes offline or is broken. The anchor's overlay and statistics screen are not ported.
- **Tiny TNT** uses a stationary block entity for the fuse in preview 8. The new SDK includes
  `general_entity_tick`. A moving primed entity would also need collision, rendering and a save/load
  test for a partially spent fuse.
