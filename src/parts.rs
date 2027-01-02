//! Cable parts beyond the buses and tunnels: illuminated panels
//! (`AbstractPanelPart`), the cable anchor (`CableAnchorPart`), toggle buses
//! (`ToggleBusPart`, `InvertedToggleBusPart`), the annihilation and formation
//! planes (`AnnihilationPlanePart`, `FormationPlanePart`) and the storage and
//! conversion monitors (`StorageMonitorPart`, `ConversionMonitorPart`).
//!
//! They are mounted on an ME cable's face like the other parts
//! (`cables::attach`), so they share its block entity data, drops and models.

use crate::buses::Kind;
use crate::core::{Actionable, AeKey, AmountFormat, KeyType};
use crate::core::KeyCounter;
use crate::grid::MeStorage;
use crate::placement::face_name;
use crate::power::PoweredStorage;
use crate::storage::Storage;
use mod_api::*;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

type Pos = [i32; 3];

pub(crate) const MONITOR: &str = "ae2:monitor";
pub(crate) const SEMI_DARK_MONITOR: &str = "ae2:semi_dark_monitor";
pub(crate) const DARK_MONITOR: &str = "ae2:dark_monitor";
pub(crate) const ANCHOR: &str = "ae2:cable_anchor";
pub(crate) const TOGGLE: &str = "ae2:toggle_bus";
pub(crate) const INVERTED_TOGGLE: &str = "ae2:inverted_toggle_bus";
pub(crate) const ANNIHILATION: &str = "ae2:annihilation_plane";
pub(crate) const FORMATION: &str = "ae2:formation_plane";
pub(crate) const STORAGE_MONITOR: &str = "ae2:storage_monitor";
pub(crate) const CONVERSION_MONITOR: &str = "ae2:conversion_monitor";

/// `ItemPickupStrategy.BLOCK_BLACKLIST` / `ITEM_BLACKLIST`.
const BLOCK_BLACKLIST: &str = "ae2:blacklisted/annihilation_plane";
const ITEM_BLACKLIST: &str = "ae2:blacklisted/annihilation_plane";

/// Idle drain in milli-AE (`AbstractReportingPart`: 1/16 AE/t for panels,
/// 1/2 for monitors; toggle buses and the anchor draw nothing).
pub(crate) fn idle(kind: Kind) -> Option<u32> {
    match kind {
        Kind::Monitor | Kind::SemiDarkMonitor | Kind::DarkMonitor => Some(62),
        Kind::StorageMonitor | Kind::ConversionMonitor => Some(500),
        Kind::Anchor | Kind::Toggle | Kind::InvertedToggle => Some(0),
        _ => None,
    }
}

fn online(data: &Compound, face: Direction) -> bool {
    matches!(data.get(&crate::smart_cables::ONLINE_FACES.into()), Some(Tag::Byte(bits)) if (*bits as u8) & (1 << face as u8) != 0)
}

/// `ToggleBusPart.isEnabled`: a toggle bus joins its cable to what it faces
/// while the cable has a redstone signal; the inverted one while it has none.
pub(crate) fn toggle_on(host: &dyn Host, level: LevelRef, pos: Pos, kind: Kind) -> bool {
    let powered = level.has_neighbor_signal(host, pos);
    match kind { Kind::Toggle => powered, Kind::InvertedToggle => !powered, _ => false }
}

/// The toggle bus on `face` of the cable at `pos`, if it is on.
pub(crate) fn toggle_open(host: &dyn Host, level: LevelRef, pos: Pos, face: Direction) -> bool {
    crate::cables::data_at(host, level, pos)
        .and_then(|data| crate::cables::installed(&data, face))
        .is_some_and(|kind| kind.toggle() && toggle_on(host, level, pos, kind))
}

/// `AbstractReportingPart.getLightLevel`: 15 from a powered panel, and the
/// light tunnels' output (`CableBusContainer.getLightValue` takes the brightest).
pub(crate) fn light_of(data: &Compound) -> u8 {
    let panels = Direction::ALL.into_iter()
        .any(|face| crate::cables::installed(data, face).is_some_and(Kind::panel) && online(data, face));
    if panels { 15 } else { crate::p2p::light_of(data) }
}

/// The light a mounted cable gives (`light_emission`), read from its synced data.
pub(crate) fn light(host: &dyn Host, pos: Pos) -> Option<u8> {
    let level = host.level(host.dimension())?;
    let data = host.block_entity(level, pos)?.data(host)?;
    Some(light_of(&data)).filter(|&light| light > 0)
}

static LIGHTS: LazyLock<Mutex<HashMap<(&'static str, Pos), u8>>> = LazyLock::new(Default::default);

pub(crate) fn reset() { LIGHTS.lock().unwrap().clear(); }

/// Every tick of a mounted cable: relight when its panels or light tunnels changed.
pub(crate) fn tick(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, data: &Compound) {
    let light = light_of(data);
    let key = (host.dimension(), pos);
    let old = {
        let mut lights=LIGHTS.lock().unwrap();
        if light==0 { lights.remove(&key) } else { lights.insert(key, light) }
    };
    if old.unwrap_or(0) != light { let _ = level.check_light(host, pos); }
}

// ---- Annihilation plane --------------------------------------------------

/// `ItemPickupStrategy.calculateEnergyUsage` without enchantments: 1 AE, plus
/// the block's hardness, plus one per dropped item; in milli-AE.
pub(crate) fn break_cost(hardness: f32, items: u32) -> u32 {
    ((1.0 + hardness.max(0.0)) * 1000.0) as u32 + items * 1000
}

/// `ItemPickupStrategy.createHarvestTool`: a diamond tool of the kind the
/// block is mined with, else a pickaxe.
fn harvest_tool(host: &dyn Host, block: BlockKey) -> Option<ItemStack> {
    let tool = [("minecraft:mineable/axe", "minecraft:diamond_axe"), ("minecraft:mineable/shovel", "minecraft:diamond_shovel"),
        ("minecraft:mineable/hoe", "minecraft:diamond_hoe")].into_iter()
        .find(|(tag, _)| host.block_in_tag(block, tag) == Some(true)).map_or("minecraft:diamond_pickaxe", |(_, tool)| tool);
    crate::storage::item_stack(host, tool, 1)
}

/// The capture box of an annihilation plane: the part of the block in front
/// of it nearest the plane (`AnnihilationPlanePart.onEntityCollision`).
pub(crate) fn capture_box(pos: Pos, face: Direction) -> ([f64; 3], [f64; 3]) {
    let mut min = pos.map(f64::from);
    let mut max = pos.map(|c| f64::from(c) + 1.0);
    let n = face.normal();
    for axis in 0..3 {
        match n[axis] {
            1 => { min[axis] = f64::from(pos[axis]) + 0.9; max[axis] = f64::from(pos[axis]) + 1.5; }
            -1 => { min[axis] = f64::from(pos[axis]) - 0.5; max[axis] = f64::from(pos[axis]) + 0.1; }
            _ => {}
        }
    }
    (min, max)
}

pub(crate) fn plane_key(face:Direction)->String { format!("ae2_plane_enchants_{}",face as u8) }

pub(crate) fn retain_enchants(data:&Compound,face:Direction,stack:&mut ItemStack){
    if let Some(tag)=data.get(&plane_key(face).as_str().into()){
        let mut patch=stack.components().map(Compound::from).unwrap_or_default();
        patch.insert("minecraft:enchantments".into(),tag.clone());
        let _=stack.set_components(patch);
    }
}

fn enchanted_cost(base:u32,levels:&Compound,roll:impl FnOnce(i32)->i32)->u32 {
    let mut other=0;
    let mut efficiency=0;
    let mut unbreaking=0;
    for (id,v) in levels {
        let Tag::Int(n)=v else{continue};
        let n=(*n).clamp(0,255);
        match id.to_string().ok().as_deref(){
            Some("minecraft:efficiency")=>efficiency=n,
            Some("minecraft:unbreaking")=>unbreaking=n,
            _=>other+=n,
        }
    }
    if unbreaking>0 && roll(unbreaking+1)!=0{return 0;}
    (base as f64 * (8*other).max(1) as f64 * 0.85f64.powi(efficiency)).ceil() as u32
}
#[test]
fn plane_enchantment_energy(){
    let mut levels=Compound::new();
    levels.insert("minecraft:fortune".into(),Tag::Int(3));
    assert_eq!(enchanted_cost(1000,&levels,|_|0),24000);
    levels.insert("minecraft:efficiency".into(),Tag::Int(1));
    assert_eq!(enchanted_cost(1000,&levels,|_|0),20400);
    levels.insert("minecraft:unbreaking".into(),Tag::Int(2));
    assert_eq!(enchanted_cost(1000,&levels,|n|n-1),0);
}

fn annihilate(host: &mut dyn ServerHost, level: LevelRef, network: &PoweredStorage, pos: Pos, face: Direction,data:&Compound) {
    // Item entities touching the plane (ItemPickupStrategy.pickUpEntity).
    let (min, max) = capture_box(pos, face);
    for entity in level.entities_in(host, min, max).unwrap_or_default() {
        let Some(stack) = host.item_entity(entity).and_then(|item| item.stack(host)) else { continue };
        if host.tags().key(&Identifier::parse(ITEM_BLACKLIST).ok().unwrap_or_else(|| Identifier::parse("ae2:none").unwrap()))
            .and_then(|tag| host.tags().is_in_tag(stack.item(), tag)) == Some(true) { continue; }
        let Some(key) = crate::storage::key_for_stack(host, &stack) else { continue };
        let offered = network.item_limit(host, stack.count());
        if offered == 0 { return; }
        let mut storage = Storage::from_network(host, level, network);
        let resource = ItemResource::of(&stack);
        let id = entity.id();
        let update = host.transaction(|host, tx| {
            let amount = storage.insert(host, &key, offered);
            if amount == 0 || (ItemPlace::ItemEntity { id }).extract(host, tx, &resource, amount) != amount || !network.pay(host, tx, amount) { return Err(()); }
            storage.write(host, tx)
        });
        crate::terminal::mark_changed(host, update);
    }
    // The block in front (ItemPickupStrategy.tryPickup).
    let front = crate::autocrafting::neighbor(pos, face);
    let Some(state) = level.block_state(host, front) else { return };
    let states = host.block_states();
    if states.is_air(state) == Some(true) { return; }
    let block = state.block();
    if host.block_in_tag(block, BLOCK_BLACKLIST) == Some(true) { return; }
    // A liquid block (`state.liquid()`) is the fluid strategy's; a waterlogged block is broken.
    if let Some(fluid) = level.fluid_state(host, front).filter(|fluid| !fluid.is_empty())
        && states.replaceable(state) == Some(true) {
        pick_fluid(host, level, network, front, fluid);
        return;
    }
    let Some(hardness) = states.destroy_speed(state).filter(|&hardness| hardness >= 0.0) else { return };
    let mut tool = harvest_tool(host, block);
    if let Some(stack)=tool.as_mut(){retain_enchants(data,face,stack);}
    let Ok(Some(drops)) = level.block_drops(host, front, tool.as_ref(), None) else { return };
    let drops: Vec<_> = drops.into_iter().filter(|stack| stack.count() > 0).collect();
    let items: u32 = drops.iter().map(ItemStack::count).sum();
    let mut cost = break_cost(hardness, items);
    if let Some(Tag::Compound(levels))=data.get(&plane_key(face).as_str().into()){
        cost=enchanted_cost(cost,levels,|n|level.random(host).and_then(|mut r|r.next_int_bound(n).ok()).unwrap_or(0));
    }
    if network.item_limit(host, cost.div_ceil(1000)) < cost.div_ceil(1000) { return; }
    // canStoreItemStacks: every drop must fit.
    let mut probe = Storage::from_network(host, level, network);
    for stack in &drops {
        let Some(key) = crate::storage::key_for_stack(host, stack) else { return };
        if probe.insert(host, &key, stack.count()) != stack.count() { return; }
    }
    let Ok(Some(collected)) = level.destroy_block(host, front, true, tool.as_ref(), true) else { return };
    let mut storage = Storage::from_network(host, level, network);
    let mut leftovers = Vec::new();
    let update = host.transaction(|host, tx| {
        for stack in &collected {
            let Some(key) = crate::storage::key_for_stack(host, stack) else { leftovers.push(stack.clone()); continue };
            let stored = storage.insert(host, &key, stack.count());
            if stored < stack.count() && let Some(rest) = crate::storage::stack_for_key(host, &key, stack.count() - stored) { leftovers.push(rest); }
        }
        if cost>0 && !network.pay(host, tx, cost.div_ceil(1000)) { return Err(()); }
        storage.write(host, tx)
    });
    if update.is_err() { leftovers = collected; }
    crate::terminal::mark_changed(host, update);
    let at = front.map(|c| f64::from(c) + 0.5);
    for stack in leftovers { let _ = level.spawn_item(host, at[0], at[1], at[2], stack, 10); }
}

/// `FluidPickupStrategy`: a fluid source in front goes into the network as
/// a bucket's worth, as an empty bucket would take it.
fn pick_fluid(host: &mut dyn ServerHost, level: LevelRef, network: &PoweredStorage, front: Pos, fluid: FluidState) {
    if !fluid.is_source() || network.fluid_limit(host, 1000) < 1000 { return; }
    let Some(key) = crate::storage::key_for_fluid(host, &FluidResource::of(&FluidStack::new(fluid.fluid, 1))) else { return };
    let mut probe = Storage::from_network(host, level, network);
    if probe.insert(host, &key, 1000) != 1000 { return; }
    let mut storage = Storage::from_network(host, level, network);
    let update = host.transaction(|host, tx| {
        let picked = level.pickup_fluid(host, front, None, tx).ok_or(())?;
        let key = crate::storage::key_for_fluid(host, &FluidResource::of(&picked)).ok_or(())?;
        if storage.insert(host, &key, picked.amount) != picked.amount || !network.pay_fluid(host, tx, picked.amount) { return Err(()); }
        storage.write(host, tx)
    });
    crate::terminal::mark_changed(host, update);
}

/// Every 5 ticks of a mounted cable with its network: the annihilation planes work.
pub(crate) fn tick_planes(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, data: &Compound, network: &PoweredStorage, mask: u8) {
    for face in Direction::ALL {
        if mask & (1 << face as u8) == 0 { continue; }
        match crate::cables::installed(data, face) {
            Some(Kind::Annihilation) => annihilate(host, level, network, pos, face,data),
            Some(Kind::StorageMonitor | Kind::ConversionMonitor) => update_monitor(host, level, network, pos, face, data),
            _ => {}
        }
    }
}

// ---- Formation plane -----------------------------------------------------

/// `FormationPlanePart` as a network storage: insert-only, placing what it is
/// given in front of it (a block item as its block, a fluid as its source
/// block, anything else as an item entity). The placements wait in `pending`
/// until `Storage::write`.
pub(crate) struct FormationStorage {
    pub(crate) config: crate::buses::StorageBusConfig,
    pub(crate) front: Pos,
    pub(crate) face: Direction,
    /// Whether the space in front is free (air or replaceable).
    free: bool,
    /// The key last prepared, and how it would be placed.
    prepared: Option<(AeKey, Placement)>,
    pending: Vec<(AeKey, u32, Placement)>,
    level: Option<LevelRef>,
}

impl FormationStorage {
    pub(crate) fn new(host: &dyn Host, level: LevelRef, pos: Pos, face: Direction, config: crate::buses::StorageBusConfig) -> Self {
        let front = crate::autocrafting::neighbor(pos, face);
        let free = level.block_state(host, front).is_some_and(|state| {
            host.block_states().is_air(state) == Some(true) || host.block_states().replaceable(state) == Some(true)
        }) && level.fluid_state(host, front).is_none_or(|fluid| fluid.is_empty());
        Self { config, front, face, free, prepared: None, pending: Vec::new(), level: Some(level) }
    }

    fn accepts(&self, key: &AeKey) -> bool {
        self.config.filter.is_empty() || self.config.filter.is_listed(key) != self.config.inverted
    }

    pub(crate) fn prepare_insert(&mut self, host: &dyn Host, key: &AeKey) {
        self.prepared = Some((key.clone(), Placement::of(host, key)));
    }

    /// Place what was inserted (`PlacementStrategy.placeInWorld`).
    pub(crate) fn write(&mut self, host: &mut dyn ServerHost, tx: &Transaction) -> Result<(), ()> {
        let Some(level) = self.level else { return Ok(()) };
        let at = self.front.map(|c| f64::from(c) + 0.5);
        for (key, amount, placement) in std::mem::take(&mut self.pending) {
            match placement {
                Placement::Fluid => {
                    let fluid = host.fluid_key(key.id()).ok_or(())?;
                    if !level.place_fluid(host, self.front, fluid, None, true, tx) { return Err(()); }
                }
                Placement::Block => {
                    let one = crate::storage::stack_for_key(host, &key, 1).ok_or(())?;
                    if level.use_item_on_block(host, self.front, one, self.face.opposite()) != Ok(InteractionResult::Success) {
                        let stack = crate::storage::stack_for_key(host, &key, amount).ok_or(())?;
                        level.spawn_item(host, at[0], at[1], at[2], stack, 0).ok().flatten().ok_or(())?;
                    }
                }
                Placement::Item => {
                    let stack = crate::storage::stack_for_key(host, &key, amount).ok_or(())?;
                    level.spawn_item(host, at[0], at[1], at[2], stack, 0).ok().flatten().ok_or(())?;
                }
                Placement::None => {}
            }
        }
        Ok(())
    }
}

/// How a formation plane puts a key into the world.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Placement { Block, Item, Fluid, None }

impl Placement {
    fn of(host: &dyn Host, key: &AeKey) -> Self {
        match key.key_type() {
            KeyType::Items if host.block_key(key.id()).is_some() => Self::Block,
            KeyType::Items => Self::Item,
            KeyType::Fluids if host.fluid_key(key.id()).is_some() => Self::Fluid,
            _ => Self::None,
        }
    }
}

impl MeStorage for FormationStorage {
    fn insert(&mut self, key: &AeKey, amount: i64, action: Actionable) -> i64 {
        if !self.free || !self.pending.is_empty() || !self.config.insert || !self.accepts(key) || amount <= 0 { return 0; }
        let placement = self.prepared.as_ref().filter(|(prepared, _)| prepared == key).map_or(Placement::None, |(_, placement)| *placement);
        let accepted = match placement {
            Placement::Fluid if amount >= 1000 => 1000,
            Placement::Block => 1,
            Placement::Item => amount.min(64),
            _ => 0,
        };
        if accepted > 0 && action == Actionable::Modulate { self.pending.push((key.clone(), accepted as u32, placement)); }
        accepted
    }
    fn extract(&mut self, _: &AeKey, _: i64, _: Actionable) -> i64 { 0 }
    fn available_stacks(&self, _: &mut KeyCounter) {}
    fn is_preferred_for(&self, key: &AeKey) -> bool { !self.config.filter.is_empty() && self.accepts(key) }
    fn as_any(&mut self) -> &mut dyn std::any::Any { self }
}

// ---- Storage and conversion monitors ------------------------------------

fn monitor_key(face: Direction) -> String { format!("ae2_monitor_{}", face_name(face)) }

/// What a monitor shows: `configuredItem`, its stored `amount` and `isLocked`.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Monitor { pub key: Option<AeKey>, pub amount: i64, pub locked: bool }

pub(crate) fn read_monitor(data: &Compound, face: Direction) -> Monitor {
    let Some(Tag::Compound(m)) = data.get(&monitor_key(face).as_str().into()) else { return Monitor::default() };
    Monitor {
        key: match m.get(&"key".into()) { Some(Tag::String(text)) => text.to_string().ok().and_then(|t| crate::storage::parse_key(&t)), _ => None },
        amount: match m.get(&"amount".into()) { Some(Tag::Long(n)) => *n, _ => 0 },
        locked: matches!(m.get(&"locked".into()), Some(Tag::Byte(1))),
    }
}

fn monitor_patch(face: Direction, monitor: &Monitor) -> Compound {
    let mut m = Compound::new();
    if let Some(key) = &monitor.key { m.insert("key".into(), Tag::String(crate::storage::key_text(key).as_str().into())); }
    m.insert("amount".into(), Tag::Long(monitor.amount));
    m.insert("locked".into(), Tag::Byte(i8::from(monitor.locked)));
    let mut patch = Compound::new();
    patch.insert(monitor_key(face).as_str().into(), Tag::Compound(m));
    patch
}

pub(crate) fn clear(data: &mut Compound, face: Direction) { data.remove(&monitor_key(face).as_str().into()); }

/// The saved keys a client needs to draw the monitors.
pub(crate) fn sync_keys() -> impl Iterator<Item = String> { Direction::ALL.into_iter().map(monitor_key) }

/// `AbstractMonitorPart.updateReportingValue`: the stored amount of the
/// configured key, kept in the cable's data for its renderer.
fn update_monitor(host: &mut dyn ServerHost, level: LevelRef, network: &PoweredStorage, pos: Pos, face: Direction, data: &Compound) {
    let mut monitor = read_monitor(data, face);
    let Some(key) = monitor.key.clone() else { return };
    let mut storage = Storage::from_network(host, level, network);
    let amount = storage.amount(&key);
    if amount == monitor.amount { return; }
    monitor.amount = amount;
    if let Some(entity) = host.block_entity(level, pos) { let _ = entity.merge_data(host, monitor_patch(face, &monitor)); }
}

fn notify(host: &mut dyn ServerHost, player: u128, key: &str) {
    if let Some(p) = host.player(player) { let _ = p.action_bar(host, Text::translate(key, Vec::new())); }
}

/// A right-click on a monitor (`AbstractMonitorPart.onUseItemOn`,
/// `onUseWithoutItem`, `ConversionMonitorPart.onUseItemOn`): sneak with an
/// empty hand locks or unlocks it; an unlocked monitor takes the held item as
/// what it shows; a conversion monitor stores the held stack (or, locked and
/// empty-handed, every matching stack in the inventory).
pub(crate) fn use_monitor(host: &mut dyn ServerHost, click: &BlockClick<'_>, level: LevelRef, face: Direction, kind: Kind) -> Option<InteractionResult> {
    if click.hand != Hand::Main { return None; }
    let player = host.player(click.player)?;
    let entity = host.block_entity(level, click.pos)?;
    let data = entity.data(host)?;
    let mut monitor = read_monitor(&data, face);
    let (network, mask) = crate::power::access_mounted(host, level, click.pos)?;
    if mask & (1 << face as u8) == 0 { return Some(InteractionResult::Fail); }
    let sneaking = player.is_secondary_use_active(host) == Some(true);
    let held = click.stack.filter(|stack| stack.count() > 0);
    let wrench = held.is_some_and(|stack| crate::cables::WRENCHES.contains(&stack.item().id(host).as_str()));
    if wrench { return None; }
    let key = held.and_then(|stack| crate::storage::key_for_stack(host, stack));
    match (held, sneaking) {
        (None, true) => {
            monitor.locked = !monitor.locked;
            notify(host, click.player, if monitor.locked { "chat.ae2.isNowLocked" } else { "chat.ae2.isNowUnlocked" });
        }
        (None, false) if kind == Kind::ConversionMonitor && monitor.locked => {
            if let Some(key) = monitor.key.clone() { insert_all(host, level, &network, click.player, &key); }
            return Some(crate::swing_and_consume(host, click.player, click.hand));
        }
        (Some(stack), false) if kind == Kind::ConversionMonitor && (monitor.locked || monitor.key == key) && key.is_some() => {
            let key = key?;
            if monitor.key.as_ref() == Some(&key) { insert_held(host, level, &network, click.player, click.hand, stack, &key); }
            return Some(crate::swing_and_consume(host, click.player, click.hand));
        }
        (Some(_), false) if !monitor.locked => {
            if monitor.key == key { return Some(InteractionResult::Consume); }
            monitor.key = key;
            monitor.amount = -1;
        }
        _ => return None,
    }
    let _ = entity.merge_data(host, monitor_patch(face, &monitor));
    Some(crate::swing_and_consume(host, click.player, click.hand))
}

fn insert_held(host: &mut dyn ServerHost, level: LevelRef, network: &PoweredStorage, player: u128, hand: Hand, stack: &ItemStack, key: &AeKey) {
    let offered = network.item_limit(host, stack.count());
    let mut storage = Storage::from_network(host, level, network);
    let resource = ItemResource::of(stack);
    let place = ItemPlace::PlayerHand { player, hand };
    let update = host.transaction(|host, tx| {
        let amount = storage.insert(host, key, offered);
        if amount == 0 || place.extract(host, tx, &resource, amount) != amount || !network.pay(host, tx, amount) { return Err(()); }
        storage.write(host, tx)
    });
    crate::terminal::mark_changed(host, update);
}

/// `ConversionMonitorPart.insertAllItem`.
fn insert_all(host: &mut dyn ServerHost, level: LevelRef, network: &PoweredStorage, player: u128, key: &AeKey) {
    let Some(p) = host.player(player) else { return };
    let slots = p.inventory_slots(host).unwrap_or_default();
    for (slot, stack) in slots {
        if crate::storage::key_for_stack(host, &stack).as_ref() != Some(key) { continue; }
        let offered = network.item_limit(host, stack.count());
        if offered == 0 { return; }
        let mut storage = Storage::from_network(host, level, network);
        let resource = ItemResource::of(&stack);
        let place = ItemPlace::PlayerSlot { player, slot: slot as i32 };
        let update = host.transaction(|host, tx| {
            let amount = storage.insert(host, key, offered);
            if amount == 0 || place.extract(host, tx, &resource, amount) != amount || !network.pay(host, tx, amount) { return Err(()); }
            storage.write(host, tx)
        });
        crate::terminal::mark_changed(host, update);
    }
}

/// `ConversionMonitorPart.onClicked` / `onShiftClicked`: a left click takes a
/// stack of the shown item, a sneaking one takes one.
pub(crate) fn left_click(host: &mut dyn ServerHost, pos: Pos, face: [i32; 3]) -> bool {
    let Some(player) = host.acting_player() else { return false };
    let Some(level) = player.level(host) else { return false };
    let Some(face) = Direction::ALL.into_iter().find(|side| side.normal() == face) else { return false };
    let Some(data) = crate::cables::data_at(host, level, pos) else { return false };
    if crate::cables::installed(&data, face) != Some(Kind::ConversionMonitor) { return false; }
    let Some(key) = read_monitor(&data, face).key.filter(|key| key.key_type() == KeyType::Items) else { return true };
    if player.may_build(host) != Some(true) { return true; }
    let Some((network, mask)) = crate::power::access_mounted(host, level, pos) else { return true };
    if mask & (1 << face as u8) == 0 { return true; }
    let Some(one) = crate::storage::stack_for_key(host, &key, 1) else { return true };
    let wanted = if player.is_secondary_use_active(host) == Some(true) { 1 } else { host.max_stack_size(one.item()).unwrap_or(64) };
    let wanted = network.item_limit(host, wanted);
    let mut storage = Storage::from_network(host, level, &network);
    let amount = storage.extract(&key, wanted, Actionable::Modulate);
    if amount == 0 { return true; }
    let Some(stack) = crate::storage::stack_for_key(host, &key, amount) else { return true };
    let uuid = player.uuid();
    let mut rest = 0;
    let update = host.transaction(|host, tx| {
        if !network.pay(host, tx, amount) { return Err(()); }
        let changed = storage.write(host, tx)?;
        rest = amount - crate::terminal::insert_inventory(host, tx, uuid, &ItemResource::of(&stack), amount);
        Ok(changed)
    });
    // `player.getInventory().add` else `player.drop`.
    if update.is_ok() && rest > 0 && let Some(rest) = crate::storage::stack_for_key(host, &key, rest)
        && player.give_stack(host, rest.clone()).is_err() {
        let _ = level.pop_resource(host, pos, rest);
    }
    crate::terminal::mark_changed(host, update);
    true
}

/// Draw a monitor's item and amount on its face (`MonitorRenderer`), in the
/// part's own frame (the part on the north face, its front towards -z).
pub(crate) fn draw_monitor(host: &dyn ClientHost, draw: &mut dyn BlockEntityDrawContext, data: &Compound, face: Direction) {
    let monitor = read_monitor(data, face);
    let Some(key) = monitor.key else { return };
    let stack = if key.key_type() == KeyType::Fluids { crate::storage::fluid_icon(host, &key, 1000) } else { crate::storage::stack_for_key(host, &key, 1) };
    let Some(stack) = stack else { return };
    let light = draw.light();
    draw.set_light(0x00F0_00F0);
    draw.push();
    draw.translate([0.5, 0.5, -0.005]);
    draw.rotate_about([0.0, 1.0, 0.0], 180.0, [0.0; 3]);
    draw.push();
    draw.scale([0.375, 0.375, 0.0001]);
    draw.item(&stack, ItemDisplayContext::Gui, None, 0);
    draw.pop();
    if monitor.amount >= 0 {
        let text = Text::literal(key.format_amount(monitor.amount, AmountFormat::Slot));
        let width = draw.text_width(&text).unwrap_or(0.0);
        draw.translate([0.0, -0.1875 - 0.25 / 16.0, 0.02]);
        draw.scale([0.5 / 62.0, -0.5 / 62.0, 0.5 / 62.0]);
        draw.translate([-0.5 * width, -4.5, 0.5]);
        let _ = draw.text(&text, [0.0, 0.0], 0xffffffff, true, None);
    }
    draw.pop();
    draw.set_light(light);
}

pub(crate) fn register(r: &mut dyn Registrar) {
    for id in [crate::cables::MOUNTED, crate::cables::MOUNTED_SMART] {
        let key = r.block_key(id);
        r.block_part(key, CableSignals);
    }
}

/// Light and redstone from the parts on a mounted cable.
struct CableSignals;

#[mod_api::horizon_part]
impl BlockPart for CableSignals {
    fn is_signal_source(&self, _: &dyn LevelHost, e: &mut IsSignalSourceEvent) { e.source = true; }
    fn block_signal(&self, _: &dyn LevelHost, e: &mut BlockSignalEvent) {
        e.signal = e.signal.max(crate::p2p::signal([e.pos.x, e.pos.y, e.pos.z], e.face));
    }
    fn light_emission(&self, host: &dyn Host, e: &mut LightEmissionEvent) -> Option<u8> { light(host, [e.pos.x, e.pos.y, e.pos.z]) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panels_light_only_when_online() {
        let mut data = Compound::new();
        crate::cables::set_installed(&mut data, Direction::Up, Kind::DarkMonitor);
        assert_eq!(light_of(&data), 0);
        data.insert(crate::smart_cables::ONLINE_FACES.into(), Tag::Byte(1 << Direction::Up as u8));
        assert_eq!(light_of(&data), 15);
    }

    #[test]
    fn break_cost_follows_hardness_and_drops() {
        assert_eq!(break_cost(1.5, 1), 3_500);
        assert_eq!(break_cost(0.0, 0), 1_000);
        assert_eq!(break_cost(-1.0, 2), 3_000);
    }

    #[test]
    fn capture_box_is_the_slice_next_to_the_plane() {
        let (min, max) = capture_box([0, 64, 0], Direction::Up);
        assert_eq!((min[1], max[1]), (64.9, 65.5));
        assert_eq!((min[0], max[0]), (0.0, 1.0));
        let (min, max) = capture_box([0, 64, 0], Direction::North);
        assert_eq!((min[2], max[2]), (-0.5, 0.1));
    }

    #[test]
    fn monitors_survive_saving() {
        let mut data = Compound::new();
        let monitor = Monitor { key: Some(AeKey::item("minecraft:stone", "", 0, 0)), amount: 1234, locked: true };
        for (key, value) in monitor_patch(Direction::West, &monitor).iter() { data.insert(key.clone(), value.clone()); }
        assert_eq!(read_monitor(&data, Direction::West), monitor);
        clear(&mut data, Direction::West);
        assert_eq!(read_monitor(&data, Direction::West), Monitor::default());
    }

    #[test]
    fn formation_plane_takes_one_block_or_a_stack_or_a_bucket() {
        let config = crate::buses::StorageBusConfig {
            filter: crate::core::PartitionList::build(&[], None), inverted: false, priority: 0, insert: true, extract: true,
            filter_extract: true, show_inaccessible: false, void_overflow: false,
        };
        let stone = AeKey::item("minecraft:stone", "", 0, 0);
        let water = AeKey::fluid("minecraft:water", "");
        let mut plane = FormationStorage { config, front: [0, 0, 0], face: Direction::Up, free: true, prepared: Some((stone.clone(), Placement::Block)), pending: Vec::new(), level: None };
        assert_eq!(plane.insert(&stone, 10, Actionable::Simulate), 1);
        plane.prepared = Some((stone.clone(), Placement::Item));
        assert_eq!(plane.insert(&stone, 100, Actionable::Simulate), 64);
        assert_eq!(plane.insert(&water, 5000, Actionable::Simulate), 0, "not prepared");
        plane.prepared = Some((water.clone(), Placement::Fluid));
        assert_eq!(plane.insert(&water, 999, Actionable::Simulate), 0);
        assert_eq!(plane.insert(&water, 5000, Actionable::Modulate), 1000);
        assert_eq!(plane.insert(&stone, 1, Actionable::Simulate), 0, "one placement per write");
        assert_eq!(plane.extract(&stone, 1, Actionable::Simulate), 0);
    }
}
