# Horizon API gaps

Preview 14 builds with SDK `050b304` and targets Minecraft 26.4.1. The newer
`fbf1ec3` SDK has Wasm consumer support for [ItemStorage::page](https://github.com/horizon-rust/horizon/pull/30681),
region exchange, menu_quick_move_v2 and local remeshing. See [the audit](AUDITORIA_14.md)
for adoption checks. Cross-level transfers still need a shared transaction.

Preview 12 targets SDK `0342a42` (Nightly 2026-12-25, Minecraft 26.4.1).
Earlier feature notes below were first checked with `c666da0`.

## SDK changes used by preview 8

- Register relative energy faces with `block_energy_facing` after `block_energy`. This keeps
  the Charger and Growth Accelerator aligned with their placement, including vertical orientations.
- Use `slot_highlight_draw` for AE2 slot outlines and suppress the highlight on inactive workbench
  slots. A screen slot now gives its position directly.
- `compute_hand_fov` adjusts the first-person projection when holding a Matter Cannon or Color
  Applicator. It leaves the world camera and wider hand projections alone.
- The package supplies `icon.png` for the in-game mod list.

| Feature (AE2) | What is missing | Workaround in this port | Issue |
| --- | --- | --- | --- |
| Independent add-ons | The full Rust API requires a shared WebAssembly group. | SDK 0342a42 introduces cross-target extensions. The ME Interface exposes read-only [grid status](API_04.md). Transfers and jobs still use the linked API. | [horizon#27537](https://github.com/horizon-rust/horizon/issues/27537) |
| `AECapabilities.ME_STORAGE` | The SDK exports block discovery as of [#25830](https://github.com/horizon-rust/horizon/pull/25830). A custom ME trait is still shared by the linked Rust group. | Charger and Inscriber use discoverable item providers. Dynamic multipart handlers keep per-face acquisition. Use `me_storage_on` and `register_me_access` for ME storage. | Tested on ee172b7 |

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
  result and kept out of the blast. The explosion recipes run in Rust. Six water transformations ship as synchronized recipe data and run in Rust.
- **Quantum Network Bridge** pairs two loaded chambers by frequency across dimensions.
  Same-level endpoints join the grid. Across levels, a terminal reads powered drives and ME
  chests once per address. Both endpoints must be powered and the rings and singularities
  are checked again before each read. On ee172b7 a cross-level slot write failed while the
  same local transfer succeeded. Remote counts are isolated from planning, API stock,
  automation, and writable storage. No items are queued between levels. See [the transfer request](https://github.com/horizon-rust/horizon/issues/31148).
- **Light Detecting Fixture** (`LightDetectorBlock`): `LevelRef::brightness` and `get_sky_darken` give
  `getMaxLocalRawBrightness`; `block_signal` and `update_neighbors` give the signal.
- **AE2's own recipe types** (`ae2:entropy`, `ae2:transform`, `ae2:quartz_cutting`): Horizon has
  `Registrar::register_recipe_type` and read-only recipe serializers, so these could be loaded as data. This
  port keeps the handful of recipes in code for now (entropy, entangled singularity) and turns
  `cable_anchor` into a shapeless craft whose knife survives through `ItemPart::crafting_remainder`.
- **Charged Staff and Entropy Manipulator** (`ChargedStaffItem`, `EntropyManipulatorItem`): `ItemPart::hurt_enemy`,
  `EntityRef::hurt`, `set_remaining_fire_ticks`, `pick_with_fluids`, `LevelRef::recipe_for` (smelting) and
  `block_drops` cover them.
- **Spatial IO** uses `ae2_horizon:spatial_storage`. Horizon prefixes dimensions with the mod ID.
  Block writes and entity lookups require the level in place. The transfer preflights both regions,
  stages the plot on its tick, verifies the snapshots, then commits the source, power and inventory
  on the source tick. Block writes are manually reversible. Preview 12 writes a per-world
  NBT record before the first block change, up to 8 MiB. Plot writes run in batches of 128.
  Recovery checks the port, plot table and both regions before undoing staging or accepting
  a completed swap. Conflicts block subsequent requests. A missing port or unloaded source
  can defer recovery. This does not provide atomic disk saves across levels. Occupied boxes are
  rejected because a cross-level teleport can report true on cancellation and replaces the handle.
  Pending block ticks are not copied. Preview 14 allows 8,192 positions with up to 4,096 distinct pairs.
  See [region exchange](https://github.com/horizon-rust/horizon/pull/31016) in SDK fbf1ec3.
- **Spatial Anchor** uses per-block `TicketOwner` entries on AE2's registered ticket controller.
  Temporary spatial operations request transient tickets. A newly created dimension may need a
  bootstrap through the server's fixed `execute in` command. Only a bootstrap reservation created
  by this request is released. Use an empty hand to open the
  11×11 map with chunk counts, node count and cost. Sneak-use shows nearby corners.
- **Tiny TNT** falls one block through air every four ticks. The fuse stays in block entity NBT.
  Smooth movement, collisions with entities and horizontal knockback are still pending.
- **Advancements** include 21 original inventory milestones, three channel thresholds checked on
  network inspection, a Certus milestone and 381 recipe unlocks. Recursive networking and spatial
  explorer still require gameplay triggers. The bilingual guide covers 20 topics.
- **Recipe viewers** can read synchronized ammunition and water recipes through
  `recipes_of_type`. Displaying both as JEI categories requires viewer support.
- **Planning** shares a budget of 40,000 solver steps per level tick and 20,000 per plan.
  Exhausted computations return a refusal. They do not resume on a later tick. Catalog indexing
  and inventory scans are outside this budget. Preview displays are limited to 256 lines.
