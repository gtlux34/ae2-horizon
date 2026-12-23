//! Portable item and fluid cells (`PortableCellItem`, `AbstractPortableCell`,
//! `PortableCellMenuHost`): a storage cell with its own battery, opened from the
//! hand as an ME terminal that only sees that cell.
//!
//! The cell payload uses the same `ae2:cell` custom data as an ordinary storage
//! cell, and the battery and energy cards the same keys as a wireless terminal
//! (`wireless::battery`), so the Charger and the terminal's card slots work
//! unchanged. Cell upgrades (inverter, fuzzy, void...) are set in the Cell
//! Workbench, like the ordinary cells.

use crate::core::{CellType, StorageTier};
use crate::power::Power;
use crate::terminal::Terminals;
use crate::wireless::{self, Battery};
use mod_api::*;
use std::sync::Arc;

const ITEM_PREFIX: &str = "ae2:portable_item_cell_";
const FLUID_PREFIX: &str = "ae2:portable_fluid_cell_";
/// Ten items: item and fluid cells in the five tiers.
pub(crate) const COUNT: usize = 10;

/// `AEConfig.portableCellBattery` (20,000 AE). The energy card is made with a
/// dense energy cell, so each one adds eight base batteries
/// (`AbstractPortableCell.onUpgradesChanged`).
pub(crate) const BATTERY: Battery = Battery { base: 20_000, per_card: 8 };

/// `PortableCellMenuHost.tick` → `consumeIdlePower`: the cell's idle drain, in
/// milli-AE a tick (`PortableCellItem.getIdleDrain`, 0.5 AE/t).
pub(crate) const IDLE_MILLI_AE: u32 = 500;

/// The cell kind of a portable cell item id.
pub(crate) fn cell_type(id: &str) -> Option<CellType> {
    let (size, fluid) = id.strip_prefix(ITEM_PREFIX).map(|size| (size, false))
        .or_else(|| id.strip_prefix(FLUID_PREFIX).map(|size| (size, true)))?;
    let tier = StorageTier::ALL.into_iter().find(|tier| tier.name_prefix == size)?;
    Some(if fluid { CellType::portable_fluid_cell(tier) } else { CellType::portable_item_cell(tier) })
}

/// Every portable cell id, item cells first (`AEItems.PORTABLE_*_CELL*`).
pub(crate) fn ids() -> impl Iterator<Item = String> {
    [ITEM_PREFIX, FLUID_PREFIX].into_iter()
        .flat_map(|prefix| StorageTier::ALL.into_iter().map(move |tier| format!("{prefix}{}", tier.name_prefix)))
}

pub(crate) fn is_cell(id: &str) -> bool { cell_type(id).is_some() }

/// The menus: the wireless terminal's screen and card panel, with the
/// portable cell's own ids so the client can tell them apart.
pub(crate) const MENU: &str = "ae2:portable_cell";
pub(crate) const MENU_SMALL: &str = "ae2:portable_cell_compact";
pub(crate) fn is_menu(id: &str) -> bool { matches!(id, MENU | MENU_SMALL) }

/// The portable cell a terminal session was opened from: the hotbar slot that
/// must keep holding it, and the game tick idle power was last paid for.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Held {
    pub slot: usize,
    pub item: ItemKey,
    pub paid_until: i64,
}

impl Held {
    /// The cell, if the player still holds it in the selected slot.
    pub(crate) fn held(self, host: &dyn Host, uuid: u128, level: LevelRef) -> Option<ItemStack> {
        let p = host.player(uuid)?;
        if p.level(host)? != level || p.selected_slot(host)? != self.slot { return None; }
        let stack = p.inventory_slots(host)?.into_iter().find(|(n, _)| *n == self.slot as u32)?.1;
        (stack.item() == self.item).then_some(stack)
    }

    /// `PortableCellMenuHost.updateLinkStatus`: the cell's storage while its
    /// battery can pay the idle drain.
    pub(crate) fn access(self, host: &mut dyn ServerHost, uuid: u128, level: LevelRef) -> Option<crate::power::PoweredStorage> {
        self.held(host, uuid, level)?;
        let pending = idle_cost(self.paid_until, level.game_time(host)?);
        (wireless::held_charge(host, uuid).saturating_mul(1000) >= pending.max(IDLE_MILLI_AE))
            .then(|| crate::power::PoweredStorage::portable(uuid))
    }

    /// `consumeIdlePower(MODULATE)` for the ticks since the last payment.
    /// Returns whether the battery paid.
    pub(crate) fn consume(&mut self, host: &mut dyn ServerHost, uuid: u128, tick: i64) -> bool {
        if self.paid_until == 0 || self.paid_until > tick + 1200 { self.paid_until = tick; }
        let ae = idle_cost(self.paid_until, tick).div_ceil(1000);
        if ae == 0 { return true; }
        let paid = host.transaction(|host, tx| {
            if wireless::drain(host, tx, uuid, ae) == ae { Ok(()) } else { Err(()) }
        }).is_ok();
        if paid { self.paid_until = paid_ticks(self.paid_until, tick, ae); }
        paid
    }
}

/// The idle power owed from `paid_until` to `tick`, in milli-AE. A long pause
/// (a frozen or lagging server) is capped at a minute.
fn idle_cost(paid_until: i64, tick: i64) -> u32 {
    if paid_until == 0 { return 0; }
    u32::try_from((tick - paid_until).clamp(0, 1200)).unwrap_or(0) * IDLE_MILLI_AE
}

/// Whole AE are taken from the battery, so a payment can cover a tick or two
/// past `tick`.
fn paid_ticks(paid_until: i64, tick: i64, ae: u32) -> i64 {
    paid_until.max(tick - 1200) + i64::from(ae * 1000 / IDLE_MILLI_AE)
}

/// `StorageCellStateTintSource`: a cell's LED in the colour of its state.
pub(crate) const CELL_STATE_TINT: &str = "ae2:storage_cell_state";
/// `PortableCellColorTintSource`: the portable cell's screen colour.
pub(crate) const COLOR_TINT: &str = "ae2:portable_cell_color";
/// `AEItems.makePortable*Cell`'s default colour.
const DEFAULT_COLOR: u32 = 0x80caff;

/// Both item tint sources, for ordinary and portable cells.
pub(crate) fn tint(host: &dyn ClientHost, event: &mut ItemTintSourceEvent<'_>) {
    let id = event.stack.item().id(host);
    match event.source {
        CELL_STATE_TINT => {
            let state = cell_state(host, &id, event.stack);
            event.color = 0xff00_0000 | state.state_color();
        }
        COLOR_TINT if is_cell(&id) => event.color = 0xff00_0000 | DEFAULT_COLOR,
        _ => {}
    }
}

/// `StorageCellStateTintSource.getCellState`: a portable cell out of power
/// shows no light; a cell the port can't read shows empty.
fn cell_state(host: &dyn Host, id: &str, stack: &ItemStack) -> crate::core::CellState {
    use crate::core::CellState;
    if is_cell(id) && wireless::energy(BATTERY, stack).0 <= 0 { return CellState::Absent; }
    crate::storage::read_inventory(host, stack).map_or(CellState::Empty, |cell| cell.status())
}

pub(crate) fn register(r: &mut dyn Registrar, terminals: Arc<Terminals>, power: Arc<Power>) {
    for id in ids() {
        let item = r.item_key(&id);
        r.item_part(item, Portable(terminals.clone(), power.clone()));
    }
    for (id, rows) in [(MENU, 6), (MENU_SMALL, 3)] {
        r.menu_part(id, PortableMenu(rows));
    }
}

struct PortableMenu(usize);

#[mod_api::horizon_part]
impl MenuPart for PortableMenu {
    fn menu_screen(&self, _: &dyn ClientHost, _: &mut MenuScreenEvent<'_>) -> Option<Screen> {
        Some(crate::crafting_terminal::layout(self.0, false, true))
    }
}

struct Portable(Arc<Terminals>, Arc<Power>);

#[mod_api::horizon_part]
impl ItemPart for Portable {
    /// `AbstractPortableCell.use`: open the cell's terminal from the main hand.
    fn use_item(&self, side: HostSide<'_>, e: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        if e.hand != Hand::Main { return None; }
        if let HostSide::Server(host) = side {
            if let Some(result) = crate::cell_recipes::disassemble(host, e) { return Some(result); }
            let held = Held { slot: host.player(e.player)?.selected_slot(host)?, item: e.stack.item(), paid_until: 0 };
            return self.0.start_portable(host, &self.1, e.player, e.hand, held);
        }
        Some(InteractionResult::Consume)
    }

    fn item_bar(&self, _: &dyn ClientHost, e: &mut ItemBarEvent<'_>) {
        *e.bar = Some(wireless::charge_bar(BATTERY, e.stack));
    }

    /// `PortableCellItem.appendHoverText`: the battery, then the cell's bytes,
    /// types and idle drain like an ordinary cell.
    fn tooltip(&self, host: &dyn ClientHost, e: &mut TooltipEvent<'_>) {
        wireless::battery_tooltip(host, BATTERY, e.stack, e.lines);
        let Some(cell) = crate::storage::read_inventory(host, e.stack) else { return };
        for (key, a, b) in [("bytes", cell.used_bytes(), cell.total_bytes()), ("types", cell.stored_item_types(), cell.total_item_types())] {
            e.lines.push((Text::translate(&format!("gui.ae2.horizon.cell_{key}"), vec![Text::literal(a.to_string()), Text::literal(b.to_string())]), 0xffaaaaaa));
        }
        e.lines.push((Text::literal(format!("{} AE/t", cell.idle_drain())), 0xff55ffff));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::KeyType;

    #[test]
    fn portable_cells_follow_ae2_sizes() {
        // PortableCellItem.getBytes: half the tier; AEItems: 63 - index * 9 item types.
        let item = cell_type("ae2:portable_item_cell_1k").unwrap();
        assert_eq!((item.total_bytes, item.bytes_per_type, item.total_types), (512, 8, 54));
        let big = cell_type("ae2:portable_item_cell_256k").unwrap();
        assert_eq!((big.total_bytes, big.bytes_per_type, big.total_types), (131_072, 2048, 18));
        let fluid = cell_type("ae2:portable_fluid_cell_4k").unwrap();
        assert_eq!((fluid.key_type, fluid.total_bytes, fluid.total_types), (KeyType::Fluids, 2048, 18));
        assert_eq!(item.idle_drain, 0.5);
        assert_eq!(item.upgrade_slots(), 4);
        assert_eq!(fluid.upgrade_slots(), 3);
        assert!(cell_type("ae2:item_storage_cell_1k").is_none());
        assert!(cell_type("ae2:portable_item_cell_2k").is_none());
    }

    #[test]
    fn every_portable_cell_id_is_listed_once() {
        let ids: Vec<_> = ids().collect();
        assert_eq!(ids.len(), COUNT);
        assert!(ids.iter().all(|id| is_cell(id)));
        assert_eq!(ids[0], "ae2:portable_item_cell_1k");
        assert_eq!(ids[9], "ae2:portable_fluid_cell_256k");
    }

    #[test]
    fn idle_drain_is_half_an_ae_per_tick() {
        assert_eq!(idle_cost(0, 100), 0);
        assert_eq!(idle_cost(100, 100), 0);
        assert_eq!(idle_cost(100, 104), 2_000);
        assert_eq!(idle_cost(100, 100_000), 600_000);
        // Paying 2 AE for four ticks moves the paid mark by exactly four ticks,
        // and 1 AE for an odd three ticks prepays the fourth.
        assert_eq!(paid_ticks(100, 104, 2), 104);
        assert_eq!(paid_ticks(100, 103, 2), 104);
        let (mut paid, mut spent) = (100, 0);
        for tick in (104..=500).step_by(4) {
            let ae = idle_cost(paid, tick).div_ceil(1000);
            spent += ae;
            paid = paid_ticks(paid, tick, ae);
        }
        assert_eq!(spent, 200);
    }
}
