//! Distribute AE within the loaded cable network and save charge with each cell.

use crate::{DRIVE, DrivePlacement, cables, crystal_processing, inscriber, placement, terminal};
use mod_api::*;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};

type Pos = [i32; 3];
const STEP: u32 = 4;
const MILLI_AE: u32 = 1_000;
const MIN_BURN: u32 = 4 * MILLI_AE;
const MAX_BURN: u32 = 40 * MILLI_AE;
const RESONANCE_OUTPUT: u32 = 20 * MILLI_AE;
pub(crate) const MILLI_AE_PER_FE: u32 = MILLI_AE / 2;
const INPUT_CAPACITY_FE: u32 = 3_200_000;
// Store up to one distribution interval of a generator's output.
const GENERATOR_RESERVE: u32 = MAX_BURN * STEP;
const NETWORK_LIMIT: usize = 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Chamber,
    Resonance,
    Cell,
    Dense,
    Creative,
    Acceptor,
    FlatAcceptor,
    Cable,
    Drive,
    Terminal,
    Inscriber,
    Charger,
    Accelerator,
}

impl Kind {
    const MACHINES: [Self; 7] = [
        Self::Chamber, Self::Resonance, Self::Cell, Self::Dense, Self::Creative,
        Self::Acceptor, Self::FlatAcceptor,
    ];

    fn id(self) -> &'static str {
        match self {
            Self::Chamber => "ae2:vibration_chamber",
            Self::Resonance => "ae2:crystal_resonance_generator",
            Self::Cell => "ae2:energy_cell",
            Self::Dense => "ae2:dense_energy_cell",
            Self::Creative => "ae2:creative_energy_cell",
            Self::Acceptor => "ae2:energy_acceptor",
            Self::FlatAcceptor => "ae2:cable_energy_acceptor",
            Self::Cable => cables::GLASS,
            Self::Drive => DRIVE,
            Self::Terminal => terminal::BLOCK,
            Self::Inscriber => inscriber::BLOCK,
            Self::Charger => crystal_processing::CHARGER,
            Self::Accelerator => crystal_processing::ACCELERATOR,
        }
    }

    fn capacity(self) -> u32 {
        match self {
            Self::Cell => 200_000 * MILLI_AE,
            Self::Dense => 1_600_000 * MILLI_AE,
            Self::Chamber | Self::Resonance => GENERATOR_RESERVE,
            Self::Acceptor | Self::FlatAcceptor => INPUT_CAPACITY_FE,
            _ => 0,
        }
    }

    fn external_input(self) -> bool {
        matches!(self, Self::Acceptor | Self::FlatAcceptor)
    }
}

#[derive(Default)]
pub(crate) struct Power(Mutex<HashMap<&'static str, DimensionPower>>);

#[derive(Default)]
struct DimensionPower {
    samples: BTreeMap<Pos, Sample>,
    chambers_with_room: HashSet<Pos>,
    powered_terminals: HashSet<Pos>,
    powered_drives: HashSet<Pos>,
}

#[derive(Default)]
struct Sample {
    ticks: u32,
    generated: u32,
}

impl Power {
    pub(crate) fn register(self: &Arc<Self>, registrar: &mut dyn Registrar) {
        for kind in Kind::MACHINES {
            let id = kind.id();
            let key = registrar.block_key(id);
            let entity = registrar.block_entity_type(id).blocks(&[id]).build();
            registrar.block_entity_part(&entity, Machine { power: self.clone(), kind })
                .expect("register AE2 energy block entity");
            let capacity = kind.capacity() as i32;
            if capacity > 0 {
                registrar.block_energy(&key, ModEnergyBuffer {
                    capacity,
                    max_insert: capacity,
                    max_extract: capacity,
                    insert_faces: [kind.external_input(); 6],
                    extract_faces: [false; 6],
                });
            }
        }

        let key = registrar.block_key(Kind::Chamber.id());
        registrar.block_part(key, DrivePlacement);
        registrar.menu_part(Kind::Chamber.id(), FuelMenu);
        registrar.block_container(&key, ModContainer {
            slots: 1,
            faces: std::array::from_fn(|_| vec![0]),
            inputs: vec![0],
            outputs: vec![0],
            menu: Some(Kind::Chamber.id().to_owned()),
        });
        let resonance = registrar.block_key(Kind::Resonance.id());
        registrar.block_part(resonance, ResonancePlacement);
        let flat = registrar.block_key(Kind::FlatAcceptor.id());
        registrar.block_part(flat, ResonancePlacement);
    }

    pub(crate) fn reset(&self) {
        self.0.lock().unwrap().clear();
    }

    pub(crate) fn tick(&self, host: &mut dyn ServerHost, level: LevelRef) {
        if !level.game_time(host).is_some_and(|tick| tick % i64::from(STEP) == 0) {
            return;
        }
        let dimension = host.dimension();
        let Some(previous) = self.0.lock().unwrap().remove(dimension) else { return };
        let mut next = DimensionPower::default();
        let keys = network_keys(host);
        let mut visited = HashSet::new();
        for &seed in previous.samples.keys() {
            if visited.contains(&seed) {
                continue;
            }
            let nodes = component(host, level, &keys, seed, &mut visited);
            distribute(host, level, &nodes, &previous.samples, &mut next);
        }
        for pos in previous.powered_terminals.difference(&next.powered_terminals) {
            if level.block(host, *pos).and_then(|key| keys.get(&key)) == Some(&Kind::Terminal) {
                host.set_block_property_with(*pos, "powered", "false", BlockUpdateFlags::CLIENTS.bits() as i32);
            }
        }
        for pos in previous.powered_drives.difference(&next.powered_drives) {
            if level.block(host, *pos).and_then(|key| keys.get(&key)) == Some(&Kind::Drive) {
                host.set_block_property_with(*pos, "powered", "false", BlockUpdateFlags::CLIENTS.bits() as i32);
            }
        }
        if !previous.samples.is_empty() || !next.powered_terminals.is_empty() {
            self.0.lock().unwrap().insert(dimension, next);
        }
    }

    pub(crate) fn terminal_powered(&self, dimension: &str, pos: Pos) -> bool {
        self.0.lock().unwrap().get(dimension)
            .is_some_and(|state| state.powered_terminals.contains(&pos))
    }

    pub(crate) fn access(&self, host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Option<PoweredStorage> {
        if !self.terminal_powered(host.dimension(), pos) {
            return None;
        }
        let nodes = component(host, level, &network_keys(host), pos, &mut HashSet::new());
        let grid = GridPower::read(host, level, &nodes);
        (grid.creative || grid.available(host) > 0).then(|| PoweredStorage {
            grid,
            drives: nodes.into_iter().filter_map(|(pos, kind)| (kind == Kind::Drive).then_some(pos)).collect(),
        })
    }
}

fn network_keys(host: &dyn Host) -> HashMap<BlockKey, Kind> {
    Kind::MACHINES.into_iter()
        .chain([Kind::Cable, Kind::Drive, Kind::Terminal, Kind::Inscriber, Kind::Charger, Kind::Accelerator])
        .filter_map(|kind| Some((host.block_key(kind.id())?, kind)))
        .collect()
}

pub(crate) fn pay_machine(host: &mut dyn ServerHost, pos: Pos, amount: u32) -> bool {
    draw_machine_power(host, pos, amount, false) == amount
}

pub(crate) fn fill_machine(host: &mut dyn ServerHost, pos: Pos, limit: u32) -> u32 {
    draw_machine_power(host, pos, limit, true)
}

fn draw_machine_power(host: &mut dyn ServerHost, pos: Pos, limit: u32, partial: bool) -> u32 {
    let Some(level) = host.level(host.dimension()) else { return 0 };
    let nodes = component(host, level, &network_keys(host), pos, &mut HashSet::new());
    let grid = GridPower::read(host, level, &nodes);
    if grid.creative {
        return limit;
    }
    let amount = limit.min(grid.available(host));
    if amount == 0 || (!partial && amount != limit) {
        return 0;
    }
    host.transaction(|host, tx| {
        if grid.take(host, tx, amount) < amount {
            return Err(());
        }
        Ok(amount)
    }).unwrap_or(0)
}

fn component(
    host: &dyn Host,
    level: LevelRef,
    keys: &HashMap<BlockKey, Kind>,
    seed: Pos,
    visited: &mut HashSet<Pos>,
) -> BTreeMap<Pos, Kind> {
    let mut nodes = BTreeMap::new();
    let mut frontier = VecDeque::from([seed]);
    while let Some(pos) = frontier.pop_front() {
        if !visited.insert(pos) {
            continue;
        }
        let Some(kind) = level.block(host, pos).and_then(|key| keys.get(&key)) else { continue };
        nodes.insert(pos, *kind);
        if nodes.len() == NETWORK_LIMIT {
            break;
        }
        for (side, offset) in Direction::ALL.into_iter().zip(cables::NEIGHBORS) {
            let neighbor = std::array::from_fn(|axis| pos[axis] + offset[axis]);
            if visited.contains(&neighbor) {
                continue;
            }
            let Some(&other) = level.block(host, neighbor).and_then(|key| keys.get(&key)) else { continue };
            if connection(host, level, pos, *kind, side)
                && connection(host, level, neighbor, other, side.opposite())
            {
                frontier.push_back(neighbor);
            }
        }
    }
    nodes
}

fn connection(host: &dyn Host, level: LevelRef, pos: Pos, kind: Kind, side: Direction) -> bool {
    if !matches!(kind, Kind::Charger | Kind::Accelerator) {
        return true;
    }
    level.block_state(host, pos).is_some_and(|state| {
        crystal_processing::power_side(host, state, kind == Kind::Charger, side)
    })
}

fn distribute(
    host: &mut dyn ServerHost,
    level: LevelRef,
    nodes: &BTreeMap<Pos, Kind>,
    samples: &BTreeMap<Pos, Sample>,
    next: &mut DimensionPower,
) {
    let mut generated = 0;
    let mut demand = 0;
    let mut resonance = false;
    for (&pos, &kind) in nodes {
        match kind {
            Kind::Chamber => {
                let output = samples.get(&pos).map_or(0, |sample| sample.generated);
                generated += output;
                let active = if output > 0 { "true" } else { "false" };
                host.set_block_property_with(pos, "active", active, BlockUpdateFlags::CLIENTS.bits() as i32);
            }
            Kind::Resonance if !resonance => {
                if let Some(sample) = samples.get(&pos) {
                    resonance = true;
                    generated += sample.ticks * RESONANCE_OUTPUT;
                }
            }
            Kind::Drive => demand += STEP * MILLI_AE,
            Kind::Terminal => demand += STEP * MILLI_AE / 2,
            _ => {}
        }
    }

    let grid = GridPower::read(host, level, nodes);
    let powered = host.transaction(|host, tx| {
        let mut rest = generated.saturating_sub(demand);
        let deficit = demand.saturating_sub(generated);
        let taken = if grid.creative { deficit } else { grid.take(host, tx, deficit) };
        rest += taken.saturating_sub(deficit);
        let room = grid.room(host);
        let need_fe = room.saturating_sub(rest) / MILLI_AE_PER_FE;
        rest += grid.take_fe(host, tx, need_fe) * MILLI_AE_PER_FE;
        grid.store(host, tx, rest);
        Ok::<_, ()>(taken >= deficit)
    }).unwrap_or(false);

    grid.update_cells(host);
    let room = grid.room(host) > 0;
    for (&pos, &kind) in nodes {
        if kind == Kind::Chamber && (room || (!grid.creative && !powered)) {
            next.chambers_with_room.insert(pos);
        }
        if matches!(kind, Kind::Terminal | Kind::Drive) {
            let state = if powered { "true" } else { "false" };
            host.set_block_property_with(pos, "powered", state, BlockUpdateFlags::CLIENTS.bits() as i32);
            if powered {
                match kind {
                    Kind::Terminal => next.powered_terminals.insert(pos),
                    _ => next.powered_drives.insert(pos),
                };
            }
        }
    }
}

struct AeBuffer {
    pos: Pos,
    kind: Kind,
    handler: Capability<dyn EnergyHandler>,
}

#[derive(Default)]
struct GridPower {
    creative: bool,
    reserves: Vec<AeBuffer>,
    inputs: Vec<Capability<dyn EnergyHandler>>,
}

impl GridPower {
    fn read(host: &mut dyn ServerHost, level: LevelRef, nodes: &BTreeMap<Pos, Kind>) -> Self {
        let mut power = Self::default();
        for (&pos, &kind) in nodes {
            if kind == Kind::Creative {
                power.creative = true;
            }
            if kind.capacity() == 0 {
                continue;
            }
            if let Some(handler) = level.capability(host, &ENERGY, pos, None) {
                if kind.external_input() {
                    power.inputs.push(handler);
                } else {
                    power.reserves.push(AeBuffer { pos, kind, handler });
                }
            }
        }
        power
    }

    fn available(&self, host: &mut dyn ServerHost) -> u32 {
        let ae = self.reserves.iter().map(|cell| cell.handler.amount(host)).fold(0, u32::saturating_add);
        self.inputs.iter().map(|input| input.amount(host).saturating_mul(MILLI_AE_PER_FE))
            .fold(ae, u32::saturating_add)
    }

    fn room(&self, host: &mut dyn ServerHost) -> u32 {
        self.reserves.iter().map(|cell| cell.handler.capacity(host).saturating_sub(cell.handler.amount(host)))
            .fold(0, u32::saturating_add)
    }

    fn take(&self, host: &mut dyn ServerHost, tx: &Transaction, amount: u32) -> u32 {
        let mut left = amount;
        for cell in &self.reserves {
            if left == 0 { break }
            left -= cell.handler.extract(host, tx, left);
        }
        amount - left + self.take_fe(host, tx, left.div_ceil(MILLI_AE_PER_FE)) * MILLI_AE_PER_FE
    }

    fn take_fe(&self, host: &mut dyn ServerHost, tx: &Transaction, amount: u32) -> u32 {
        let mut left = amount;
        for input in &self.inputs {
            if left == 0 { break }
            left -= input.extract(host, tx, left);
        }
        amount - left
    }

    fn store(&self, host: &mut dyn ServerHost, tx: &Transaction, mut amount: u32) {
        for cell in &self.reserves {
            if amount == 0 { break }
            amount -= cell.handler.insert(host, tx, amount);
        }
    }

    fn update_cells(&self, host: &mut dyn ServerHost) {
        for cell in &self.reserves {
            if matches!(cell.kind, Kind::Cell | Kind::Dense) {
                let capacity = cell.handler.capacity(host);
                let stored = cell.handler.amount(host);
                host.set_block_property_with(cell.pos, "fullness", fullness(stored, capacity), BlockUpdateFlags::CLIENTS.bits() as i32);
            }
        }
    }
}

pub(crate) struct PoweredStorage {
    grid: GridPower,
    pub(crate) drives: Vec<Pos>,
}

impl PoweredStorage {
    pub(crate) fn item_limit(&self, host: &mut dyn ServerHost, requested: u32) -> u32 {
        if self.grid.creative { requested } else { requested.min(self.grid.available(host) / MILLI_AE) }
    }

    pub(crate) fn pay(&self, host: &mut dyn ServerHost, tx: &Transaction, items: u32) -> bool {
        let amount = items.saturating_mul(MILLI_AE);
        self.grid.creative || self.grid.take(host, tx, amount) >= amount
    }
}

fn fullness(stored: u32, capacity: u32) -> &'static str {
    let percent = u64::from(stored) * 100 / u64::from(capacity.max(1));
    match percent {
        0..=24 => "0",
        25..=49 => "1",
        50..=74 => "2",
        75..=98 => "3",
        _ => "4",
    }
}

struct Machine {
    power: Arc<Power>,
    kind: Kind,
}

#[mod_api::horizon_part]
impl BlockPart for Machine {}

#[mod_api::horizon_part]
impl BlockEntityPart for Machine {
    fn block_entity_ticks(&self, _: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        let dimension = host.dimension();
        let wants_power = self.power.0.lock().unwrap()
            .get(dimension).is_some_and(|state| state.chambers_with_room.contains(&event.pos));
        *event.reply = BlockEntityTickReply::Unchanged;
        let generated = if self.kind == Kind::Chamber { burn(host, event, wants_power) } else { 0 };
        if self.kind == Kind::Chamber {
            let rate = (generated / MILLI_AE) as i32;
            if event.entity.data.first() != Some(&rate) {
                event.entity.data = vec![rate];
                *event.reply = BlockEntityTickReply::Changed;
            }
        }
        let mut dimensions = self.power.0.lock().unwrap();
        let sample = dimensions.entry(dimension).or_default().samples.entry(event.pos).or_default();
        sample.ticks += 1;
        sample.generated += generated;
    }

    fn screen(&self, _: &dyn Host, _: &mut ScreenEvent<'_>) -> Option<Screen> {
        (self.kind == Kind::Chamber).then(|| Screen {
            width: 176.0,
            height: 168.0,
            slots: vec![Some([80.0, 37.0])],
            inventory_x: 8.0,
            inventory_y: 84.0,
            own_background: true,
            ..Screen::default()
        })
    }

    fn screen_draw(&self, _: &dyn ClientHost, event: &mut ScreenDrawEvent<'_>) {
        if self.kind != Kind::Chamber { return }
        let [x, y] = event.origin;
        let texture = "ae2:gui/vibchamber";
        event.draw.sprite(texture, [0.0, 0.0, 176.0, 168.0], [x, y, 176.0, 168.0], None);
        let rate = event.data.first().copied().unwrap_or(0).clamp(0, 40);
        if rate > 0 {
            let bar = (rate as f32 * 18.0 / 40.0).ceil();
            event.draw.sprite(texture, [176.0, 0.0, 14.0, 14.0], [x + 80.0, y + 21.0, 14.0, 14.0], None);
            event.draw.sprite(texture, [176.0, 32.0 - bar, 6.0, bar], [x + 99.0, y + 54.0 - bar, 6.0, bar], None);
        }
    }
}

fn burn(host: &dyn Host, event: &mut BlockEntityTickEvent<'_>, wants_power: bool) -> u32 {
    let mut remaining = int(&event.entity.nbt, "fuel_remaining").max(0) as u32;
    if remaining == 0 {
        let Some(slot) = event.entity.items.first() else { return 0 };
        let Some(stack) = slot else { return 0 };
        let Some(ticks) = host.item_burn_time(stack.item()).filter(|&ticks| ticks > 0) else { return 0 };
        let remainder = host.item_crafting_remainder(stack);
        let next = if stack.count() == 1 {
            remainder
        } else {
            if remainder.is_some() {
                return 0;
            }
            let mut stack = stack.clone();
            if stack.set_count(stack.count() - 1).is_err() { return 0 }
            Some(stack)
        };
        event.entity.items[0] = next;
        remaining = (ticks as u32).saturating_mul(5 * MILLI_AE).min(i32::MAX as u32);
    }
    let previous = (int(&event.entity.nbt, "burn_rate").max(0) as u32).clamp(MIN_BURN, MAX_BURN);
    let rate = if wants_power { previous + 360 } else { previous.saturating_sub(360) }.clamp(MIN_BURN, MAX_BURN);
    let generated = remaining.min(rate);
    event.entity.nbt.insert("fuel_remaining".into(), Tag::Int((remaining - generated) as i32));
    event.entity.nbt.insert("burn_rate".into(), Tag::Int(rate as i32));
    *event.reply = BlockEntityTickReply::Changed;
    generated
}

fn int(nbt: &Compound, key: &str) -> i32 {
    match nbt.get(&key.into()) {
        Some(Tag::Int(value)) => *value,
        _ => 0,
    }
}

pub(crate) fn retain_charge(level: &dyn LevelHost, event: &mut BlockDropsEvent<'_>) {
    let Some(block) = level.state_block(event.state) else { return };
    let Some(kind) = [Kind::Cell, Kind::Dense].into_iter().find(|kind| kind.id() == block) else { return };
    let Some(saved) = event.block_entity.and_then(|entity| level.block_entity_data(entity)) else { return };
    let energy = int(&saved, "energy");
    if energy <= 0 {
        return;
    }
    let data: Compound = [("id".into(), Tag::String(block.into())), ("energy".into(), Tag::Int(energy))].into();
    let ratio = energy as f32 / kind.capacity() as f32;
    let display: Compound = [("floats".into(), Tag::List(vec![Tag::Float(ratio.min(1.0).to_bits())]))].into();
    for drop in &mut *event.drops {
        let mut components = drop.stack.components().map(Compound::from).unwrap_or_default();
        components.insert("minecraft:block_entity_data".into(), Tag::Compound(data.clone()));
        components.insert("minecraft:custom_model_data".into(), Tag::Compound(display.clone()));
        let _ = drop.stack.set_components(components);
    }
}

struct ResonancePlacement;

#[mod_api::horizon_part]
impl BlockPart for ResonancePlacement {
    fn state_for_placement(&self, level: &dyn LevelHost, event: &mut StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        Some(Some(level.state_with_property(event.state, "facing", placement::face_name(event.context.face))?))
    }
}

struct FuelMenu;

#[mod_api::horizon_part]
impl MenuPart for FuelMenu {
    fn menu_slot_rules(&self, host: &dyn Host, event: &mut MenuSlotRulesEvent<'_>) {
        if event.container == MenuContainer::Main {
            event.may_place &= host.item_burn_time(event.stack.item()).is_some_and(|ticks| ticks > 0);
        }
    }
}
