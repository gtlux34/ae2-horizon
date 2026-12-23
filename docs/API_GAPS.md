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
