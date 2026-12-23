# Horizon API gaps

What `horizon-mod-api` (SDK c666da0, Nightly 2026-12-20) lacks for a full AE2 port, found while porting the
missing items. Each gap was checked against the latest `horizon-rust/horizon` main before an issue was filed:
gaps already fixed there are marked "fixed upstream, waiting for a Nightly" and have no new issue.

| Feature (AE2) | What is missing | Workaround in this port | Issue |
| --- | --- | --- | --- |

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
