// Public API for add-on mods (ME Requester, ExtendedAE, Applied Mekanistics, ...).
//
// Horizon publishes a code mod's root crate to the mods that depend on it: an add-on lists
// `ae2_horizon` under `[dependencies]` in its horizon-mod.toml and the crate in its Cargo.toml,
// and calls these functions directly. Everything outside this module stays private to the port,
// so only what is here is a promise. The API follows semver on `API_VERSION`, separately from the
// mod's version: removing or changing anything here is a new major API version.
//
// A WebAssembly add-on runs in one dependency group with this mod (one memory, one copy of this
// crate), so these calls reach the same network the port's own blocks use. Networks, cells,
// settings and crafting jobs already live in the world (block states, block entity data and item
// components), so they survive a save and every mod sees the same ones.
//
// Names follow AE2's `appeng.api` (AEKey, MEStorage, IGridNode, ICraftingService, ICellHandler,
// Upgrades), without the inheritance. Server side only. No `//!` comments: module payloads can't
// hold inner attributes.

use crate::autocrafting::{self, Requester};
use crate::power::{self, PoweredStorage};
use crate::storage::{self, Storage};
use mod_api::*;
use std::sync::Mutex;

pub use crate::core::{Actionable, AeKey, AmountFormat, FuzzyMode, KeyType};

/// The version of this API (not of the mod). Semver: a new minor version only adds.
pub const API_VERSION: &str = "0.7.0";
mod resources;
pub use resources::*;
mod ports;
pub use ports::*;
mod status;
mod service;
pub use service::{ME_NETWORK, MeNetworkService};
pub use status::{ME_GRID_STATUS, MeGridStatus};

mod extensions;
pub use extensions::*;
mod monitoring;
pub use monitoring::*;
mod jobs;
pub use jobs::*;
pub use crate::core::CellState;

/// Does this installation implement the requested major and minor version?
pub fn compatible(major:u16, minor:u16)->bool {
    major == 0 && (1..=7).contains(&minor)
}

/// A failed transfer is distinct from a successful move of zero units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferError {
    Offline,
    InvalidTransaction,
    Energy,
    Persistence,
}

pub type TransferResult = Result<i64, TransferError>;

/// A block position.
pub type Pos = [i32; 3];

// ---- Keys (appeng.api.stacks) ---------------------------------------------------------------

/// `AEItemKey.of(stack)`: the key of an item stack (its count is dropped).
pub fn key_for_item(host: &dyn Host, stack: &ItemStack) -> Option<AeKey> {
    storage::key_for_stack(host, stack)
}

/// `AEItemKey.toStack(count)`: a stack of an item key; none for a fluid key or an unknown item.
pub fn item_for_key(host: &dyn Host, key: &AeKey, count: u32) -> Option<ItemStack> {
    (key.key_type() == KeyType::Items).then(|| storage::stack_for_key(host, key, count)).flatten()
}

/// `AEFluidKey.of(fluid)`: the key of a fluid.
pub fn key_for_fluid(host: &dyn Host, fluid: &FluidResource) -> Option<AeKey> {
    storage::key_for_fluid(host, fluid)
}

/// `AEFluidKey.toStack`: the fluid of a fluid key; none for an item key.
pub fn fluid_for_key(host: &dyn Host, key: &AeKey) -> Option<FluidResource> {
    storage::fluid_for_key(host, key)
}

// ---- Grid nodes (appeng.api.networking.IGridNode) ---------------------------------------------

/// How an add-on block joins ME networks (`GridFlags`, `setIdlePowerUsage`). The block connects to
/// cables and devices on every side.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct GridNode {
    /// AE per tick the network pays while the block is on it.
    pub idle_power: f64,
    /// `GridFlags.REQUIRE_CHANNEL`: the block is only online with a channel.
    pub requires_channel: bool,
}

impl GridNode {
    /// A device that needs a channel, as AE2's buses and terminals.
    pub fn device(idle_power: f64) -> Self { Self { idle_power, requires_channel: true } }
    /// A node without a channel, as AE2's energy cells.
    pub fn passive(idle_power: f64) -> Self { Self { idle_power, requires_channel: false } }
}

static GRID_NODES: Mutex<Vec<(&'static str, GridNode)>> = Mutex::new(Vec::new());

/// Make a block of yours a grid node. Call it from your `register` hook; registering a block again
/// replaces its node.
pub fn register_grid_node(block: &'static str, node: GridNode) {
    let mut nodes = GRID_NODES.lock().unwrap();
    match nodes.iter_mut().find(|(id, _)| *id == block) {
        Some(entry) => entry.1 = node,
        None => nodes.push((block, node)),
    }
}

/// The add-on grid nodes, in registration order; `power.rs` reads them as `Kind::Addon(index)`.
pub(crate) fn grid_nodes() -> Vec<(&'static str, GridNode)> {
    GRID_NODES.lock().unwrap().clone()
}

/// What a grid node at a position sees of its network (`IGridNode.isActive`, `isPowered`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct NodeState {
    /// The network has energy to spend.
    pub powered: bool,
    /// The node is online: powered and, if it needs one, holding a channel.
    pub online: bool,
}

/// The state of the grid node at `pos`; none when no grid node is there.
pub fn node_state(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Option<NodeState> {
    let (powered, active) = power::node_state(host, level, pos)?;
    Some(NodeState { powered, online: powered && active })
}

// ---- The network (IGrid, IStorageService, ICraftingService) -----------------------------------

/// An ME network, seen from one of its grid nodes. It is a snapshot of the network's shape when it
/// was taken: get a new one each time you work (once a tick at most is plenty).
pub struct MeNetwork {
    level: LevelRef,
    pos: Pos,
    network: PoweredStorage,
}

/// The network of the online grid node at `pos` (an AE2 device or a block registered with
/// [`register_grid_node`]): none when nothing is there, the network has no energy, or the node
/// needs a channel and has none.
pub fn network_at(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Option<MeNetwork> {
    let network = power::autocrafting_network(host, level, pos)?;
    Some(MeNetwork { level, pos, network })
}

/// Why a crafting request was refused (`CraftingSubmitErrorCode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum CraftingError {
    /// The amount is 0 or above what one request may ask (65,535).
    InvalidAmount,
    /// No pattern or emitter on the network makes the key.
    NotCraftable,
    /// The network has no crafting CPU.
    NoCpu,
    /// This requester already has a job running.
    AlreadyRequested,
    /// The plan can't run now: ingredients missing, or no free CPU large enough.
    Rejected,
}

impl MeNetwork {
    /// The level the network was found in.
    pub fn level(&self) -> LevelRef { self.level }

    /// The position it was found from.
    pub fn pos(&self) -> Pos { self.pos }

    /// The AE the network has stored (`IEnergyService.getStoredPower`).
    pub fn stored_energy(&self, host: &mut dyn ServerHost) -> i64 { self.network.energy(host) }

    /// Everything the network stores (`MEStorage.getAvailableStacks`), sorted by key.
    pub fn stacks(&self, host: &mut dyn ServerHost) -> Vec<(AeKey, i64)> {
        Storage::from_network(host, self.level, &self.network).entries()
    }

    /// How much of `key` the network stores.
    pub fn amount(&self, host: &mut dyn ServerHost, key: &AeKey) -> i64 {
        let mut storage = Storage::from_network(host, self.level, &self.network);
        storage.amount(key)
    }

    /// `MEStorage.insert`: put up to `amount` of `key` into the network, in your transaction, and
    /// pay its energy (`StorageHelper.poweredInsert`). Returns how much went in. With
    /// `Actionable::Simulate` nothing changes. A result below what you need means you should
    /// abort your transaction rather than commit part of a move.
    pub fn insert(&self, host: &mut dyn ServerHost, tx: &Transaction, key: &AeKey, amount: i64, mode: Actionable) -> TransferResult {
        let wanted = self.affordable(host, key, clamp(amount));
        if wanted == 0 { return Ok(0); }
        let mut storage = Storage::from_network(host, self.level, &self.network);
        let moved = storage.insert_mode(host,key,wanted,mode);
        self.finish(host, tx, storage, key, moved, mode)
    }

    /// `MEStorage.extract`: take up to `amount` of `key` out of the network, in your transaction,
    /// and pay its energy (`StorageHelper.poweredExtraction`). Returns how much came out; put it
    /// somewhere in the same transaction.
    pub fn extract(&self, host: &mut dyn ServerHost, tx: &Transaction, key: &AeKey, amount: i64, mode: Actionable) -> TransferResult {
        let wanted = self.affordable(host, key, clamp(amount));
        if wanted == 0 { return Ok(0); }
        let mut storage = Storage::from_network(host, self.level, &self.network);
        let moved = storage.extract(key, wanted, mode);
        self.finish(host, tx, storage, key, moved, mode)
    }

    fn affordable(&self, host: &mut dyn ServerHost, key: &AeKey, amount: u32) -> u32 {
        match key.key_type() {
            KeyType::Fluids => self.network.fluid_limit(host, amount),
            kind @ KeyType::Custom(_) => {
                let per = kind.amount_per_operation() as u32;
                self.network.item_limit(host, amount.div_ceil(per)).saturating_mul(per).min(amount)
            }
            _ => self.network.item_limit(host, amount),
        }
    }

    fn finish(&self, host: &mut dyn ServerHost, tx: &Transaction, mut storage: Storage, key: &AeKey, moved: u32, mode: Actionable) -> TransferResult {
        if moved == 0 || mode == Actionable::Simulate { return Ok(i64::from(moved)); }
        commit_transfer(host, tx, |host, nested| {
            let paid = match key.key_type() {
                KeyType::Fluids => self.network.pay_fluid(host, nested, moved),
                kind @ KeyType::Custom(_) => self.network.pay(host,nested,moved.div_ceil(kind.amount_per_operation() as u32)),
                _ => self.network.pay(host, nested, moved),
            };
            if !paid { return Err(TransferError::Energy); }
            let changed = storage.write(host, nested).map_err(|_| TransferError::Persistence)?;
            for entity in changed {
                entity.set_changed(host).map_err(|_| TransferError::Persistence)?;
            }
            Ok(i64::from(moved))
        })
    }

    /// `ICraftingService.isCraftable`: a pattern (or a level emitter with a crafting card) on the
    /// network makes `key`.
    pub fn is_craftable(&self, host: &mut dyn ServerHost, key: &AeKey) -> bool {
        autocrafting::craftables(&*host, self.level, &self.network).any(|craftable| craftable == *key)
    }

    /// `ICraftingService.getCraftables`: every key the network can craft, sorted, without repeats.
    pub fn craftables(&self, host: &mut dyn ServerHost) -> Vec<AeKey> {
        let mut keys: Vec<_> = autocrafting::craftables(&*host, self.level, &self.network).collect();
        keys.sort_unstable();
        keys.dedup();
        keys
    }

    /// `ICraftingService.isRequesting`: a running job makes or waits for `key`.
    pub fn is_crafting(&self, host: &mut dyn ServerHost, key: &AeKey) -> bool {
        autocrafting::crafting_now(&*host, self.level, &self.network, key)
    }

    /// `beginCraftingCalculation` + `submitJob`: craft `amount` of `key` on the smallest free CPU
    /// that fits, as a terminal's request does; the result goes into the network's storage.
    /// `requester` (`ICraftingRequester`) is your block's position: while a job it asked for runs,
    /// another request from it is refused, so a block can ask every few ticks without stacking jobs.
    pub fn request_crafting(&self, host: &mut dyn ServerHost, key: &AeKey, amount: i64, requester: Option<Pos>) -> Result<(), CraftingError> {
        let amount = u32::try_from(amount).ok().filter(|amount| (1..=autocrafting::MAX_REQUEST).contains(amount))
            .ok_or(CraftingError::InvalidAmount)?;
        if self.network.cpus.is_empty() { return Err(CraftingError::NoCpu); }
        if !self.is_craftable(host, key) { return Err(CraftingError::NotCraftable); }
        let requester = requester.map(|pos| Requester { pos, face: Direction::Down, mounted: false });
        if let Some(requester) = requester && autocrafting::requested_by(&*host, self.level, &self.network, requester) {
            return Err(CraftingError::AlreadyRequested);
        }
        if autocrafting::request(host, self.level, &self.network, key, amount, requester) { Ok(()) } else { Err(CraftingError::Rejected) }
    }
}

// Require the caller's transaction as parent. The nested transaction rolls
// back even when the caller handles a persistence error and commits other work.
fn commit_transfer(host: &mut dyn ServerHost, tx: &Transaction,
    transfer: impl FnOnce(&mut dyn ServerHost, &Transaction) -> TransferResult,
) -> TransferResult {
    if host.transaction_current().as_ref() != Some(tx) {
        return Err(TransferError::InvalidTransaction);
    }
    host.transaction(|h, nested| transfer(h, nested))
}

fn clamp(amount: i64) -> u32 {
    amount.clamp(0, i64::from(u32::MAX)) as u32
}

// ---- ME storage of a block (AECapabilities.ME_STORAGE) ----------------------------------------

/// `MEStorage` as AE2's `ME_STORAGE` block capability answers it. The ME Interface answers with its
/// network's storage, as in AE2, so a block of yours next to an interface can reach the network
/// without being a grid node. Each call works in your transaction.
pub trait MeStorageAccess {
    /// `MEStorage.insert`: how much of `amount` went in.
    fn insert(&self, host: &mut dyn ServerHost, tx: &Transaction, key: &AeKey, amount: i64, mode: Actionable) -> TransferResult;
    /// `MEStorage.extract`: how much of `amount` came out.
    fn extract(&self, host: &mut dyn ServerHost, tx: &Transaction, key: &AeKey, amount: i64, mode: Actionable) -> TransferResult;
    /// `MEStorage.getAvailableStacks`.
    fn stacks(&self, host: &mut dyn ServerHost) -> Vec<(AeKey, i64)>;
}

/// `level.getCapability(AECapabilities.ME_STORAGE, pos, side)`: the ME storage of the block at
/// `pos` (today an ME Interface, block or flat), or none.
///
/// A function rather than a Horizon capability key for now: a wasm mod's own capability type
/// can't be answered across the wasm boundary yet (see docs/API_GAPS.md). When Horizon can, the
/// key `ae2:me_storage` can be added beside this without breaking callers.
pub fn me_storage_at(host: &dyn Host, level: LevelRef, pos: Pos) -> Option<Box<dyn MeStorageAccess>> {
    me_storage_on(host,BlockSide{level,pos,side:None})
}

/// The interface's ME storage: the network of the interface at `at`, looked up on each
/// call, so the handler never holds a stale network.
struct InterfaceStorage(BlockSide);

impl InterfaceStorage {
    fn network(&self, host: &mut dyn ServerHost) -> Option<MeNetwork> {
        let BlockSide { level, pos, .. } = self.0;
        let network = power::access_network(host, level, pos)?;
        Some(MeNetwork { level, pos, network })
    }
}

impl MeStorageAccess for InterfaceStorage {
    fn insert(&self, host: &mut dyn ServerHost, tx: &Transaction, key: &AeKey, amount: i64, mode: Actionable) -> TransferResult {
        self.network(host).ok_or(TransferError::Offline)?.insert(host, tx, key, amount, mode)
    }
    fn extract(&self, host: &mut dyn ServerHost, tx: &Transaction, key: &AeKey, amount: i64, mode: Actionable) -> TransferResult {
        self.network(host).ok_or(TransferError::Offline)?.extract(host, tx, key, amount, mode)
    }
    fn stacks(&self, host: &mut dyn ServerHost) -> Vec<(AeKey, i64)> {
        self.network(host).map_or_else(Vec::new, |network| network.stacks(host))
    }
}

// ---- Upgrades (appeng.api.upgrades.Upgrades) --------------------------------------------------

static UPGRADES: Mutex<Vec<(&'static str, &'static str, usize)>> = Mutex::new(Vec::new());

/// `Upgrades.add(card, upgradable, maxSupported)`: let up to `max` of the card item `card` into the
/// upgrade slots of `device` (a block or item id). Works both ways: an add-on's card in an AE2
/// machine, or AE2's cards (`ae2:speed_card`...) in an add-on machine. Call it from `register`.
pub fn register_upgrade(card: &'static str, device: &'static str, max: usize) {
    let mut upgrades = UPGRADES.lock().unwrap();
    match upgrades.iter_mut().find(|(c, d, _)| *c == card && *d == device) {
        Some(entry) => entry.2 = max,
        None => upgrades.push((card, device, max)),
    }
}

/// `Upgrades.getMaxInstallable`: how many of `card` fit in `device`, AE2's own and registered.
pub fn max_upgrades(card: &str, device: &str) -> usize {
    let own = crate::upgrades::Card::from_id(card).map_or(0, |known| known.limit(device));
    let added = UPGRADES.lock().unwrap().iter().filter(|(c, d, _)| *c == card && *d == device).map(|e| e.2).max();
    own.max(added.unwrap_or(0))
}

/// The upgrade slot rule AE2's machines use, for your menu's slots `start..end`: one card per
/// slot, only cards [`max_upgrades`] allows for the menu's id, and no more of a kind than that.
pub fn upgrade_slot_rule(host: &dyn Host, event: &mut MenuSlotRulesEvent<'_>, start: usize, end: usize) {
    crate::upgrades::slot_rule(host, event, start, end);
}

// ---- Storage cells (appeng.api.storage.cells.ICellHandler) ------------------------------------

/// `StorageCell`: an open cell of an add-on's own kind, mounted in a drive or ME chest.
pub trait StorageCell {
    /// `insert`: how much of `amount` it takes.
    fn insert(&mut self, key: &AeKey, amount: i64, mode: Actionable) -> i64;
    /// `extract`: how much of `amount` it gives.
    fn extract(&mut self, key: &AeKey, amount: i64, mode: Actionable) -> i64;
    /// `getAvailableStacks`.
    fn stacks(&self) -> Vec<(AeKey, i64)>;
    /// `isPreferredStorageFor`: tried before other storage of its priority.
    fn is_preferred_for(&self, key: &AeKey) -> bool { let _ = key; false }
    /// `persist`: write what changed back into the cell's stack (its components). False when the
    /// stack can't hold it, which cancels the whole network operation.
    fn persist(&mut self, host: &dyn Host, stack: &mut ItemStack) -> bool;
    fn status(&self) -> CellState {
        if self.stacks().iter().any(|(_,n)|*n>0) { CellState::NotEmpty } else { CellState::Empty }
    }
    /// Select the resource kind moved by the IO port.
    fn io_kind(&self) -> KeyType { KeyType::Items }
    fn capacity(&self) -> Option<i64> { None }
}

/// `ICellHandler`: recognises an add-on's cell items and opens them.
pub trait CellHandler: Send + Sync {
    /// `isCell`. No host: keep the item keys you registered.
    fn is_cell(&self, stack: &ItemStack) -> bool;
    fn idle_milli_ae(&self, _stack:&ItemStack) -> u32 { 0 }
    /// Opt in to the standard workbench settings format.
    fn configurable(&self) -> bool { false }
    fn resource_cell(&self) -> Option<ResourceCell> { None }
    fn indicator(&self,_stack:&ItemStack)->CellState { CellState::NotEmpty }
    /// `getCellInventory`: the open cell, or none if the stack isn't a working cell.
    fn open(&self, host: &dyn Host, stack: &ItemStack) -> Option<Box<dyn StorageCell>>;
}

static CELL_HANDLERS: Mutex<Vec<(&'static str, std::sync::Arc<dyn CellHandler>)>> = Mutex::new(Vec::new());

/// `StorageCells.addCellHandler`: drives and ME chests accept and mount your cells. `name` (your
/// mod id, or `mod:kind`) keeps a second registration from adding the handler twice.
pub fn register_cell_handler(name: &'static str, handler: impl CellHandler + 'static) {
    let mut handlers = CELL_HANDLERS.lock().unwrap();
    let handler: std::sync::Arc<dyn CellHandler> = std::sync::Arc::new(handler);
    match handlers.iter_mut().find(|(n, _)| *n == name) {
        Some(entry) => entry.1 = handler,
        None => handlers.push((name, handler)),
    }
}

/// The handler of an add-on cell, if `stack` is one.
pub(crate) fn cell_handler(stack: &ItemStack) -> Option<std::sync::Arc<dyn CellHandler>> {
    let handlers = CELL_HANDLERS.lock().unwrap().clone();
    handlers.into_iter().find(|(_, handler)| handler.is_cell(stack)).map(|(_, handler)| handler)
}

/// An add-on cell as one of the network's storages.
pub(crate) struct AddonCell(pub(crate) Box<dyn StorageCell>);

impl crate::grid::MeStorage for AddonCell {
    fn insert(&mut self, what: &AeKey, amount: i64, mode: Actionable) -> i64 { self.0.insert(what, amount, mode) }
    fn extract(&mut self, what: &AeKey, amount: i64, mode: Actionable) -> i64 { self.0.extract(what, amount, mode) }
    fn available_stacks(&self, out: &mut crate::core::KeyCounter) {
        for (key, amount) in self.0.stacks() { out.add(&key, amount); }
    }
    fn is_preferred_for(&self, what: &AeKey) -> bool { self.0.is_preferred_for(what) }
    fn as_any(&mut self) -> &mut dyn std::any::Any { self }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_persistence_undoes_charge_even_if_parent_commits() {
        static CHARGE: AttachmentType<u32> = AttachmentType {
            namespace: "ae2", name: "test_charge", default: || 0,
            codec: None, copy_on_death: false, sync: false,
        };
        let pos = [2,64,3];
        let holder = Holder::BlockEntity(pos);
        let mut fake = mod_api::testing::FakeHost::new();
        fake.level.block_entity(pos);
        let server: &mut dyn ServerHost = &mut fake;
        server.transaction(|host, outer| {
            CHARGE.set(host, holder, 100).unwrap();
            let failed = commit_transfer(host, outer, |h, _| {
                CHARGE.set(h, holder, 25).unwrap();
                Err(TransferError::Persistence)
            });
            assert_eq!(failed, Err(TransferError::Persistence));
            assert_eq!(commit_transfer(host, outer, |_, _| Ok(0)), Ok(0));
            Ok::<_, ()>(())
        }).unwrap();
        assert_eq!(CHARGE.get(server, holder).unwrap(), 100);
    }

    #[test]
    fn grid_nodes_register_once_per_block() {
        register_grid_node("test_addon:node", GridNode::device(1.0));
        register_grid_node("test_addon:node", GridNode::passive(2.0));
        let nodes: Vec<_> = grid_nodes().into_iter().filter(|(id, _)| *id == "test_addon:node").collect();
        assert_eq!(nodes, vec![("test_addon:node", GridNode::passive(2.0))]);
    }

    #[test]
    fn registered_upgrades_add_to_ae2_limits() {
        assert_eq!(max_upgrades("ae2:speed_card", crate::buses::IMPORT), 4);
        assert_eq!(max_upgrades("ae2:speed_card", "test_addon:machine"), 0);
        register_upgrade("ae2:speed_card", "test_addon:machine", 2);
        register_upgrade("test_addon:magnet_card", crate::buses::IMPORT, 1);
        register_upgrade("ae2:speed_card", "test_addon:machine", 3);
        assert_eq!(max_upgrades("ae2:speed_card", "test_addon:machine"), 3);
        assert_eq!(max_upgrades("test_addon:magnet_card", crate::buses::IMPORT), 1);
        // A registration never lowers AE2's own limit.
        register_upgrade("ae2:speed_card", crate::buses::IMPORT, 1);
        assert_eq!(max_upgrades("ae2:speed_card", crate::buses::IMPORT), 4);
    }

    #[test]
    fn amounts_clamp_to_what_storage_moves() {
        assert_eq!(clamp(-5), 0);
        assert_eq!(clamp(64), 64);
        assert_eq!(clamp(i64::MAX), u32::MAX);
    }

    struct Bag(Vec<(AeKey, i64)>);
    impl StorageCell for Bag {
        fn insert(&mut self, key: &AeKey, amount: i64, mode: Actionable) -> i64 {
            if mode == Actionable::Modulate { self.0.push((key.clone(), amount)); }
            amount
        }
        fn extract(&mut self, _: &AeKey, _: i64, _: Actionable) -> i64 { 0 }
        fn stacks(&self) -> Vec<(AeKey, i64)> { self.0.clone() }
        fn is_preferred_for(&self, key: &AeKey) -> bool { key.id() == "minecraft:dirt" }
        fn persist(&mut self, _: &dyn Host, _: &mut ItemStack) -> bool { true }
    }

    #[test]
    fn addon_cells_join_network_storage() {
        use crate::grid::{MeStorage, NetworkStorage};
        let dirt = AeKey::item("minecraft:dirt", "", 0, 0);
        let mut network: NetworkStorage<Box<dyn MeStorage>> = NetworkStorage::new();
        network.mount(0, 0, Box::new(AddonCell(Box::new(Bag(Vec::new())))));
        assert_eq!(network.insert(&dirt, 10, Actionable::Modulate), 10);
        assert_eq!(network.contents().get(&dirt), 10);
        let cell = network.get_mut(0).unwrap();
        assert!(cell.as_any().downcast_mut::<AddonCell>().is_some());
    }
}
