//! Distribute AE within the loaded cable network and save charge with each cell.

use crate::{DRIVE, DrivePlacement, autocrafting, buses, cables, crafting_terminal, crystal_processing, grid, inscriber, network_status::{Device, Report}, pattern_terminal, placement, smart_cables, terminal};
use mod_api::*;
use crate::upgrades::{self, Card};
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
const CHAMBER_UPGRADES: usize = 3;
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
    Controller,
    Cable,
    Covered,
    Smart,
    DenseCovered,
    DenseSmart,
    MountedCable,
    MountedSmart,
    Drive, Chest, Io, Access, Emitter,
    Terminal,
    Inscriber,
    Charger,
    Accelerator,
    Bus,
    Interface,
    FlatInterface,
    Provider,
    Cpu,
    Assembler,
    /// A quantum ring or link chamber (`QuantumBridgeBlockEntity`).
    Quantum,
    /// `SpatialPylonBlockEntity`, `SpatialIOPortBlockEntity`, `SpatialAnchorBlockEntity`.
    Pylon, SpatialPort, Anchor,
    /// An add-on block registered with `api::register_grid_node`, by its index there.
    Addon(u16),
}

impl Kind {
    const MACHINES: [Self; 8] = [
        Self::Chamber, Self::Resonance, Self::Cell, Self::Dense, Self::Creative,
        Self::Acceptor, Self::FlatAcceptor, Self::Controller,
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
            Self::Controller => "ae2:controller",
            Self::Cable => cables::GLASS,
            Self::Covered => smart_cables::COVERED,
            Self::Smart => smart_cables::SMART,
            Self::DenseCovered => smart_cables::DENSE_COVERED,
            Self::DenseSmart => smart_cables::DENSE_SMART,
            Self::MountedCable => cables::MOUNTED,
            Self::MountedSmart => cables::MOUNTED_SMART,
            Self::Drive => DRIVE, Self::Chest=>crate::devices::CHEST, Self::Io=>crate::devices::IO, Self::Access=>crate::devices::AP,Self::Emitter=>crate::devices::EMITTER,
            Self::Terminal => terminal::BLOCK,
            Self::Inscriber => inscriber::BLOCK,
            Self::Charger => crystal_processing::CHARGER,
            Self::Accelerator => crystal_processing::ACCELERATOR,
            Self::Bus => buses::IMPORT,
            Self::Interface => crate::interface::BLOCK,
            Self::FlatInterface => crate::interface::FLAT,
            Self::Provider => autocrafting::PROVIDER,
            Self::Cpu => autocrafting::CPU_BLOCKS[0],
            Self::Assembler => autocrafting::ASSEMBLER,
            Self::Quantum => crate::quantum::LINK,
            Self::Pylon => crate::spatial::PYLON, Self::SpatialPort => crate::spatial::PORT, Self::Anchor => crate::spatial::ANCHOR,
            Self::Addon(index) => crate::api::grid_nodes().get(usize::from(index)).map_or("", |(id, _)| *id),
        }
    }

    fn capacity(self) -> u32 {
        match self {
            Self::Cell => 200_000 * MILLI_AE,
            Self::Dense => 1_600_000 * MILLI_AE,
            Self::Controller => 16_000,
            Self::Chamber | Self::Resonance => GENERATOR_RESERVE,
            Self::Acceptor | Self::FlatAcceptor => INPUT_CAPACITY_FE,
            _ => 0,
        }
    }

    fn external_input(self) -> bool {
        matches!(self, Self::Acceptor | Self::FlatAcceptor)
    }

    fn mounted(self) -> bool { matches!(self, Self::MountedCable | Self::MountedSmart) }

    fn smart(self) -> bool { matches!(self, Self::Smart | Self::DenseSmart | Self::MountedSmart) }

    fn channel_node(self) -> grid::NodeKind {
        match self {
            Self::Controller => grid::NodeKind::CONTROLLER,
            Self::DenseCovered | Self::DenseSmart | Self::Quantum => grid::NodeKind::DENSE_CABLE,
            Self::Drive | Self::Chest | Self::Io | Self::Access | Self::Terminal | Self::Bus | Self::Provider | Self::Interface | Self::FlatInterface
                | Self::Pylon | Self::SpatialPort | Self::Anchor => grid::NodeKind::device(0.0),
            Self::Cable | Self::Covered | Self::Smart | Self::MountedCable | Self::MountedSmart => grid::NodeKind::CABLE,
            // Idle power is billed through `idle`, as for the port's own devices.
            Self::Addon(index) if crate::api::grid_nodes().get(usize::from(index)).is_some_and(|(_, node)| node.requires_channel) => grid::NodeKind::device(0.0),
            _ => grid::NodeKind::passive(0.0),
        }
    }

    fn storage_unit(self) -> u32 { if self == Self::Controller { MILLI_AE_PER_FE } else { 1 } }

    fn demand(self,host:&dyn Host,level:LevelRef,pos:Pos)->u32{
        self.idle().saturating_add(match self{
            Self::Drive|Self::Chest=>crate::devices::drain(host,level,pos,if self==Self::Drive{10}else{1}),
            Self::Access=>crate::wireless::cost(crate::wireless::boosters(host,level,pos)),
            Self::Anchor=>crate::spatial::anchor_idle(host,level,pos),
            _=>0
        })
    }
    fn idle(self) -> u32 {
        match self {
            // GridNode defaults to 1 AE/t. The drive adds its cell drain
            // separately in demand(). Controller capacity alone is in FE.
            Self::Drive => 2 * MILLI_AE,
            Self::Chest | Self::Io | Self::Cpu | Self::Bus | Self::Emitter => MILLI_AE,
            Self::Terminal => MILLI_AE / 2,
            Self::Provider | Self::Interface | Self::FlatInterface => MILLI_AE,
            Self::Controller => 3 * MILLI_AE,
            Self::Quantum => crate::quantum::IDLE,
            Self::Pylon => MILLI_AE / 2,
            Self::SpatialPort => MILLI_AE,
            Self::Addon(index) => crate::api::grid_nodes().get(usize::from(index))
                .map_or(0, |(_, node)| (node.idle_power.max(0.0) * f64::from(MILLI_AE)) as u32),
            _ => 0,
        }
    }
}

fn mounted_idle(part: buses::Kind) -> u32 {
    match part {
        buses::Kind::Acceptor => 0,
        buses::Kind::Terminal | buses::Kind::Craft | buses::Kind::Pattern | buses::Kind::Access => Kind::Terminal.idle(),
        kind if kind.tunnel() => crate::p2p::idle(kind),
        kind if crate::parts::idle(kind).is_some() => crate::parts::idle(kind).unwrap_or(0),
        buses::Kind::Provider | buses::Kind::Interface => Kind::Provider.idle(),
        _ => Kind::Bus.idle(),
    }
}

#[derive(Default)]
pub(crate) struct Power(Mutex<HashMap<&'static str, DimensionPower>>);

#[derive(Default)]
struct DimensionPower {
    samples: BTreeMap<Pos, Sample>,
    chambers_with_room: HashSet<Pos>,
    powered_terminals: HashSet<Pos>,
    energized_terminals: HashSet<Pos>,
    powered_drives: HashSet<Pos>,
    powered_buses: HashSet<Pos>,
    powered_smart: HashSet<Pos>,
    cable_faces: HashMap<Pos, u8>,
    meters: HashMap<Pos, Meter>,
}

#[derive(Clone, Copy, Default)]
struct Meter {
    powered: bool,
    stored: i64,
    input: i64,
    consumption: i64,
    channel_power: i64,
}

#[derive(Default)]
struct Sample {
    ticks: u32,
    generated: u32,
}

impl Power {
    pub(crate) fn sample(&self, dimension: &'static str, pos: Pos, generated: u32) {
        let mut dimensions = self.0.lock().unwrap();
        let sample = dimensions.entry(dimension).or_default().samples.entry(pos).or_default();
        sample.ticks += 1;
        sample.generated += generated;
    }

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
                    insert_faces: [kind.external_input() || kind == Kind::Controller; 6],
                    extract_faces: [false; 6],
                });
            }
        }

        let key = registrar.block_key(Kind::Chamber.id());
        registrar.block_part(key, DrivePlacement);
        registrar.menu_part(Kind::Chamber.id(), FuelMenu);
        registrar.block_container(&key, ModContainer {
            slots: 1 + CHAMBER_UPGRADES,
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
        crate::quantum::begin_power(dimension);
        crate::p2p::begin(dimension);
        let Some(previous) = self.0.lock().unwrap().remove(dimension) else { crate::p2p::commit(dimension); return };
        let mut next = DimensionPower::default();
        let keys = network_keys(host);
        let mut visited = HashSet::new();
        for &seed in previous.samples.keys() {
            if visited.contains(&seed) {
                continue;
            }
            let nodes = component(host, level, &keys, seed, &mut visited);
            distribute(host, level, &nodes, &keys, &previous, &mut next);
            if crate::api::has_effects() {
                for &p in nodes.keys(){crate::api::run_upgrade_effects(host,level,p);}
            }
        }
        crate::p2p::commit(dimension);
        for pos in previous.energized_terminals.difference(&next.energized_terminals) {
            if level.block(host, *pos).and_then(|key| keys.get(&key)) == Some(&Kind::Terminal) && !visited.contains(pos) {
                set_flag(host, *pos, "powered", false);
                set_flag(host, *pos, "with_channel", false);
            }
        }
        for pos in previous.powered_drives.difference(&next.powered_drives) {
            match level.block(host, *pos).and_then(|key| keys.get(&key)) {
                Some(Kind::Drive|Kind::Chest|Kind::Io|Kind::Access|Kind::Emitter|Kind::SpatialPort|Kind::Anchor) =>
                    { host.set_block_property_with(*pos, "powered", "false", BlockUpdateFlags::CLIENTS.bits() as i32); }
                Some(Kind::Pylon) => { host.set_block_property_with(*pos, "powered_on", "false", BlockUpdateFlags::CLIENTS.bits() as i32); }
                _ => {}
            }
        }
        for pos in previous.powered_buses.difference(&next.powered_buses) {
            if !visited.contains(pos) && let Some(kind) = level.block(host, *pos).and_then(|key| keys.get(&key)) {
                if matches!(*kind, Kind::Bus | Kind::Interface | Kind::FlatInterface) || kind.mounted() { set_flag(host, *pos, "powered", false); }
                if kind.mounted() { sync_cable_data(host, level, *pos, 0, None); }
            }
        }
        for pos in previous.powered_smart.difference(&next.powered_smart) {
            if level.block(host, *pos).and_then(|key| keys.get(&key)).is_some_and(|kind| kind.smart()) && !visited.contains(pos) {
                sync_cable_data(host, level, *pos, 0, Some([0; 6]));
            }
        }
        if !previous.samples.is_empty() || !next.energized_terminals.is_empty() {
            self.0.lock().unwrap().insert(dimension, next);
        }
    }

    pub(crate) fn terminal_powered(&self, dimension: &str, pos: Pos) -> bool {
        self.0.lock().unwrap().get(dimension)
            .is_some_and(|state| state.powered_terminals.contains(&pos))
    }

    pub(crate) fn access(&self, host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Option<PoweredStorage> {
        if !self.terminal_powered(host.dimension(), pos) && cables::mounted_id(host,level,pos).is_none() {
            return None;
        }
        access_network(host, level, pos)
    }

    pub(crate) fn report(&self, host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Option<Report> {
        let keys = network_keys(host);
        let nodes = component(host, level, &keys, pos, &mut HashSet::new());
        let channels = Channels::read(host, level, &nodes, &keys)?;
        let meter = self.0.lock().unwrap().get(host.dimension())
            .and_then(|dimension| dimension.meters.get(&pos)).copied().unwrap_or_default();
        let grid = GridPower::read(host, level, &nodes);
        let mut groups = BTreeMap::<(bool, String), Device>::new();
        let mut add = |item: String, missing: bool, idle: u32, generation: u32| {
            let device = groups.entry((!missing, item.clone())).or_insert_with(|| Device { item, missing, ..Device::default() });
            device.count += 1;
            device.idle += i64::from(idle);
            device.generation += i64::from(generation);
        };
        for (&pos, &kind) in &nodes {
            let item = match kind {
                Kind::MountedCable | Kind::MountedSmart => cables::color_id_at(host,level,pos)?,
                _ => level.block(host, pos)?.id(host),
            };
            let generation = match kind {
                Kind::Chamber => {
                    let cards = host.block_entity(level, pos).map_or(0, |entity| {
                        (1..=CHAMBER_UPGRADES as u32).filter_map(|slot| entity.item_slot(host, slot).ok().flatten())
                            .filter(|stack| Card::of(host, stack) == Some(Card::Speed)).count()
                    });
                    chamber_max(cards)
                }
                Kind::Resonance => RESONANCE_OUTPUT,
                _ => 0,
            };
            add(item, kind.channel_node().requires_channel && !channels.active(pos), kind.demand(host,level,pos), generation);
            if kind.mounted() && let Some(data) = host.block_entity(level, pos).and_then(|entity| entity.data(host)) {
                let active = channels.mounts(pos);
                for side in Direction::ALL {
                    if let Some(bus) = cables::installed(&data, side) {
                        add(bus.id().to_owned(), active & (1 << side as u8) == 0, mounted_idle(bus), 0);
                    }
                }
            }
        }
        Some(Report {
            channels: if meter.powered { channels.grid.channels_in_use as i32 } else { 0 },
            stored: grid.stored(host), capacity: grid.capacity(host), creative: grid.creative,
            input: meter.input, consumption: meter.consumption, channel_power: meter.channel_power,
            devices: groups.into_values().collect(), ..Report::default()
        })
    }
}

pub(crate) fn network_link(host: &dyn Host, level: LevelRef, pos: Pos, side: Direction) -> bool {
    let offset = side.normal();
    let neighbor = std::array::from_fn(|axis| pos[axis] + offset[axis]);
    level.block(host, neighbor).and_then(|key| network_keys(host).get(&key).copied())
        .filter(|_| colors_connect(host,level,pos,neighbor))
        .is_some_and(|kind| connection(host, level, neighbor, kind, side.opposite()))
}

pub(crate) fn access_network(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Option<PoweredStorage> {
    let state = level.block_state(host, pos)?;
    let id = state.block().id(host);
    let flag = if matches!(id.as_str(), terminal::BLOCK | crafting_terminal::BLOCK | pattern_terminal::BLOCK | crate::pattern_access::BLOCK) { "with_channel" } else { "powered" };
    if state.property(&host.block_states(), flag).ok().flatten() != Some("true") { return None; }
    autocrafting_network(host, level, pos)
}

/// `api::node_state`: whether the network of the grid node at `pos` has energy, and whether the
/// node is active on it (holding a channel if it needs one). None when no grid node is there.
pub(crate) fn node_state(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Option<(bool, bool)> {
    let keys = network_keys(host);
    level.block(host, pos).and_then(|key| keys.get(&key))?;
    let nodes = component(host, level, &keys, pos, &mut HashSet::new());
    let grid = GridPower::read(host, level, &nodes);
    let powered = grid.creative || grid.available(host) > 0;
    Some((powered, Channels::read(host, level, &nodes, &keys).is_some_and(|channels| channels.active(pos))))
}

pub(crate) fn autocrafting_network(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Option<PoweredStorage> {
    let keys = network_keys(host);
    let nodes = component(host, level, &keys, pos, &mut HashSet::new());
    let channels = Channels::read(host, level, &nodes, &keys)?;
    if !channels.active(pos) { return None; }
    powered_storage(host, level, &nodes, &channels)
}

pub(crate) fn access_mounted(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Option<(PoweredStorage, u8)> {
    if level.block_state(host, pos)?.property(&host.block_states(), "powered").ok().flatten() != Some("true") { return None; }
    let keys = network_keys(host);
    let nodes = component(host, level, &keys, pos, &mut HashSet::new());
    let channels = Channels::read(host, level, &nodes, &keys)?;
    let mask = channels.mounts(pos);
    if mask == 0 { return None; }
    powered_storage(host, level, &nodes, &channels).map(|storage| (storage, mask))
}


// Prefer the controller/storage side when a cable is severed. Antennas are
// interchangeable and can all be removed without invalidating a pairing.
pub(crate) fn wireless_machines(host: &dyn Host, level: LevelRef, ap: Pos) -> Vec<Pos> {
    if !crate::storage::block_is(host, level, ap, crate::devices::AP) { return Vec::new(); }
    let nodes = component(host, level, &network_keys(host), ap, &mut HashSet::new());
    let mut refs = Vec::new();
    for group in [
        &[Kind::Controller][..],
        &[Kind::Drive, Kind::Chest],
        &[Kind::Creative, Kind::Cell, Kind::Dense, Kind::Chamber, Kind::Resonance, Kind::Acceptor, Kind::FlatAcceptor],
        &[Kind::Interface, Kind::Provider, Kind::Cpu],
    ] {
        refs.extend(nodes.iter().filter(|(_,kind)| group.contains(kind)).map(|(&pos,_)|pos).take(3));
    }
    refs
}

pub(crate) fn wireless_access(host:&mut dyn ServerHost,level:LevelRef,link:Pos,location:[f64;3])
    ->Option<(PoweredStorage,crate::wireless::Signal)> {
    let keys = network_keys(host);
    let nodes=component(host,level,&keys,link,&mut HashSet::new());
    let channels=Channels::read(host,level,&nodes,&keys)?;
    let signal=crate::wireless::nearest(location,nodes.iter().filter_map(|(&pos,&kind)|{
        if kind!=Kind::Access || !channels.active(pos) ||
            level.block_state(host,pos)?.property(&host.block_states(),"powered").ok().flatten()!=Some("true"){return None;}
        Some((pos,crate::wireless::boosters(host,level,pos)))
    }))?;
    Some((powered_storage(host,level,&nodes,&channels)?,signal))
}

/// `SpatialPylonService`: the region of the grid's pylons that have a channel.
fn spatial_region(host: &dyn Host, level: LevelRef, nodes: &BTreeMap<Pos, Kind>, channels: &Channels) -> Option<crate::spatial::Region> {
    let _ = (host, level);
    let pylons: Vec<_> = nodes.iter().filter_map(|(&pos, &kind)| (kind == Kind::Pylon && channels.active(pos)).then_some(pos)).collect();
    crate::spatial::region(&crate::spatial::clusters(&pylons))
}

/// What a Spatial IO Port or Spatial Anchor sees of its grid.
pub(crate) struct SpatialGrid {
    pub(crate) storage: PoweredStorage,
    pub(crate) region: Option<crate::spatial::Region>,
    /// Every grid node of this level, for the anchor's chunks.
    pub(crate) nodes: Vec<Pos>,
}

/// The grid of the spatial block at `pos`, when it is online.
pub(crate) fn spatial_network(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Option<SpatialGrid> {
    let keys = network_keys(host);
    let nodes = component(host, level, &keys, pos, &mut HashSet::new());
    let channels = Channels::read(host, level, &nodes, &keys)?;
    if !channels.active(pos) { return None; }
    let region = spatial_region(host, level, &nodes, &channels);
    let storage = powered_storage(host, level, &nodes, &channels)?;
    Some(SpatialGrid { storage, region, nodes: nodes.keys().copied().collect() })
}

fn powered_storage(host: &mut dyn ServerHost, level: LevelRef, nodes: &BTreeMap<Pos, Kind>, channels: &Channels) -> Option<PoweredStorage> {
    let grid = GridPower::read(host, level, nodes);
    (grid.creative || grid.available(host) > 0).then(|| PoweredStorage {
        grid,
        anchor: nodes.keys().next().copied().unwrap_or_default(),
        channels:channels.grid.channels_in_use as u32,
        topology:{
            use std::hash::{Hash,Hasher};
            let mut state=std::collections::hash_map::DefaultHasher::new();
            for (pos,kind) in nodes {pos.hash(&mut state);kind.id().hash(&mut state);channels.active(*pos).hash(&mut state);}
            state.finish()
        },
        addons: nodes.iter().filter_map(|(&pos,&kind)| (matches!(kind,Kind::Addon(_)) && channels.active(pos)).then(||(pos,kind.id()))).collect(),
        links:nodes.iter().filter_map(|(&p,&k)|(k==Kind::Quantum&&channels.active(p)&&crate::storage::block_is(host,level,p,crate::quantum::LINK)).then_some(p)).collect(),
        drives: nodes.iter().filter_map(|(&pos, &kind)| (matches!(kind,Kind::Drive|Kind::Chest) && channels.active(pos)).then_some(pos)).collect(),
        emitters:nodes.iter().filter_map(|(&pos,&kind)|(kind==Kind::Emitter&&channels.active(pos)).then(||crate::devices::emitable(host,level,pos)).flatten()).collect(),
        providers: nodes.iter().filter_map(|(&pos, &kind)| (((kind == Kind::Provider || matches!(kind,Kind::Addon(_)) && crate::api::provider(kind.id()).is_some()) && channels.active(pos)) || (kind.mounted()&&cables::part_face(host,level,pos,buses::Kind::Provider).is_some_and(|side|channels.mounts(pos)&(1<<side as u8)!=0))).then_some(pos)).collect(),
        interfaces: nodes.iter().filter_map(|(&pos, &kind)| (matches!(kind, Kind::Interface | Kind::FlatInterface) && channels.active(pos)).then_some(pos)).collect(),
        cpus: channels.cpus.iter().filter(|cluster| cluster.members.iter().any(|&pos| channels.active(pos))).cloned().collect(),
        buses: nodes.iter().filter_map(|(&pos, &kind)| {
            let mask = if kind.mounted() { channels.mounts(pos) } else if kind == Kind::Bus && channels.active(pos) { 63 } else { 0 };
            (mask != 0).then_some((pos, mask))
        }).collect(),
        portable: None,
    })
}

pub(crate) fn network_target(host: &dyn Host, level: LevelRef, pos: Pos) -> bool {
    level.block(host, pos).is_some_and(|block| network_keys(host).contains_key(&block))
}

fn network_keys(host: &dyn Host) -> HashMap<BlockKey, Kind> {
    Kind::MACHINES.into_iter()
        .chain([Kind::Cable, Kind::Covered, Kind::Smart, Kind::DenseCovered, Kind::DenseSmart,
            Kind::MountedCable, Kind::MountedSmart, Kind::Drive, Kind::Chest,Kind::Io,Kind::Access,Kind::Emitter, Kind::Terminal, Kind::Inscriber, Kind::Charger, Kind::Accelerator, Kind::Provider, Kind::Assembler, Kind::Interface, Kind::FlatInterface])
        .filter_map(|kind| Some((host.block_key(kind.id())?, kind)))
        .chain(host.block_key(crate::devices::ENERGY).map(|key|(key,Kind::Emitter)))
        .chain(host.block_key(crafting_terminal::BLOCK).map(|key| (key, Kind::Terminal)))
        .chain(host.block_key(pattern_terminal::BLOCK).map(|key| (key, Kind::Terminal)))
        .chain(host.block_key(crate::pattern_access::BLOCK).map(|key| (key, Kind::Terminal)))
        .chain(autocrafting::CPU_BLOCKS.into_iter().filter_map(|id| Some((host.block_key(id)?, Kind::Cpu))))
        .chain([buses::IMPORT, buses::EXPORT, buses::STORAGE].into_iter().filter_map(|id| Some((host.block_key(id)?, Kind::Bus))))
        .chain([crate::quantum::RING, crate::quantum::LINK].into_iter().filter_map(|id| Some((host.block_key(id)?, Kind::Quantum))))
        .chain([Kind::Pylon, Kind::SpatialPort, Kind::Anchor].into_iter().filter_map(|kind| Some((host.block_key(kind.id())?, kind))))
        .chain(smart_cables::variants().filter_map(|(id,family)| Some((host.block_key(&id)?, [Kind::Cable,Kind::Covered,Kind::Smart,Kind::DenseCovered,Kind::DenseSmart][family]))))
        .chain(crate::api::grid_nodes().into_iter().enumerate().filter_map(|(index, (id, _))| Some((host.block_key(id)?, Kind::Addon(u16::try_from(index).ok()?)))))
        .collect()
}

fn colors_connect(host:&dyn Host,level:LevelRef,a:Pos,b:Pos)->bool {
    match (cables::color_id_at(host,level,a),cables::color_id_at(host,level,b)) {
        (Some(a),Some(b))=>smart_cables::compatible(&a,&b),
        _=>false,
    }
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
                && colors_connect(host,level,pos,neighbor)
            {
                frontier.push_back(neighbor);
            }
        }
        for far in tunnel_jumps(host, level, keys, pos, *kind) {
            if !visited.contains(&far.far.front()) { frontier.push_back(far.far.front()); }
        }
        if let Some(far) = quantum_jump(host, level, pos, *kind) && !visited.contains(&far) { frontier.push_back(far); }
    }
    nodes
}

/// MEP2PTunnelPart's outer nodes: a block in front of a linked ME tunnel is on
/// one grid with what is in front of the other end, when both face the tunnel.
fn tunnel_jumps(host: &dyn Host, level: LevelRef, keys: &HashMap<BlockKey, Kind>, pos: Pos, kind: Kind) -> Vec<crate::p2p::Jump> {
    let mut jumps = crate::p2p::jumps(host.dimension(), pos);
    jumps.retain(|jump| {
        let far = jump.far.front();
        connection(host, level, pos, kind, jump.near.face().opposite())
            && level.block(host, far).and_then(|key| keys.get(&key)).is_some_and(|&other| connection(host, level, far, other, jump.far.face().opposite()))
    });
    jumps
}

/// `QuantumCluster.updateStatus`: a formed bridge's link chamber is connected
/// to the chamber holding its singularity's twin.
fn quantum_jump(host: &dyn Host, level: LevelRef, pos: Pos, kind: Kind) -> Option<Pos> {
    if kind != Kind::Quantum { return None; }
    let far = crate::quantum::partner(host.dimension(), pos)?;
    level.block(host, far).is_some_and(|block| block.id(host) == crate::quantum::LINK).then_some(far)
}

fn connection(host: &dyn Host, level: LevelRef, pos: Pos, kind: Kind, side: Direction) -> bool {
    if matches!(kind,Kind::Addon(_)) {return crate::api::connects(kind.id(),host,level,pos,side);}
    if kind == Kind::Terminal {
        // CableBusContainer: a reporting part joins its cable, with no external
        // grid node. Legacy standalone blocks represent the face of the cable behind.
        let Some(state) = level.block_state(host, pos) else { return false };
        if state.property(&host.block_states(), "facing").ok().flatten() != Some(placement::face_name(side.opposite())) {
            return false;
        }
        let back = autocrafting::neighbor(pos, side);
        return level.block(host, back).is_some_and(|block| cables::accepts_bus(&block.id(host)));
    }
    if kind == Kind::Quantum { return crate::quantum::connects(host, level, pos, side); }
    // SpatialPylonBlockEntity.getGridConnectableSides: a pylon joins the grid only in a line.
    if kind == Kind::Pylon { return crate::spatial::in_line(host, level, pos); }
    if kind==Kind::Provider {return crate::devices::provider_face(host,level,pos)!=Some(side);}
    if kind==Kind::Emitter {return level.block_state(host,pos).is_some_and(|s|s.property(&host.block_states(),"facing").ok().flatten()==Some(placement::face_name(side.opposite())));}
    if matches!(kind, Kind::Bus | Kind::FlatInterface) {
        return buses::inventory_face(host, level, pos).is_some_and(|face| side == face.opposite());
    }
    if kind.mounted() {
        // ToggleBusPart: an enabled toggle bus joins its cable to what it faces.
        return level.block_state(host, pos).is_some_and(|state| !cables::mounted_on(host, state, side))
            || crate::parts::toggle_open(host, level, pos, side);
    }
    if !matches!(kind, Kind::Charger | Kind::Accelerator) {
        return true;
    }
    level.block_state(host, pos).is_some_and(|state| {
        crystal_processing::power_side(host, state, kind == Kind::Charger, side)
    })
}

struct Channels {
    network: grid::Network,
    grid: grid::Grid,
    ids: BTreeMap<Pos, grid::NodeId>,
    mounted: HashMap<Pos, [Option<grid::NodeId>; 6]>,
    faces: Vec<u8>,
    cpus: Vec<autocrafting::Cluster>,
}

impl Channels {
    fn read(host: &dyn Host, level: LevelRef, nodes: &BTreeMap<Pos, Kind>, keys: &HashMap<BlockKey, Kind>) -> Option<Self> {
        let mut network = grid::Network::new();
        let ids: BTreeMap<_, _> = nodes.keys().enumerate().map(|(i, &pos)| (pos, i as grid::NodeId)).collect();
        let cpus = autocrafting::clusters(host, level, nodes.iter().filter_map(|(&pos, &kind)| (kind == Kind::Cpu).then_some(pos)));
        let mut cpu_members: HashMap<_, _> = cpus.iter().enumerate().flat_map(|(index, cluster)| cluster.members.iter().map(move |&pos| (pos, index as u64))).collect();
        // GridFlags.MULTIBLOCK: a line of pylons shares one channel.
        let pylons: Vec<_> = nodes.iter().filter_map(|(&pos, &kind)| (kind == Kind::Pylon).then_some(pos)).collect();
        for (index, line) in crate::spatial::clusters(&pylons).into_iter().enumerate() {
            for pos in line.members() { cpu_members.insert(pos, (1 << 32) + index as u64); }
        }
        for (&pos, &kind) in nodes {
            let id = ids[&pos];
            if let Some(&group) = cpu_members.get(&pos) {
                network.add_node(id, grid::NodeKind::device(0.0), pos);
                network.set_multiblock(id, group);
            } else {
                network.add_node(id, kind.channel_node(), pos);
            }
        }
        let mut faces = vec![0u8; ids.len()];
        let mut mounted = HashMap::new();
        let mut next_id = ids.len() as grid::NodeId;
        for (&pos, &kind) in nodes {
            let id = ids[&pos];
            for (side, offset) in Direction::ALL.into_iter().zip(cables::NEIGHBORS) {
                let adj = std::array::from_fn(|axis| pos[axis] + offset[axis]);
                if let Some(&other) = nodes.get(&adj)
                    && id < ids[&adj] && connection(host, level, pos, kind, side)
                    && connection(host, level, adj, other, side.opposite())
                    && colors_connect(host,level,pos,adj)
                {
                    network.connect(id, ids[&adj]);
                    // Only physical neighbors contribute arms, never remote links.
                    faces[id as usize] |= 1 << side as u8;
                    faces[ids[&adj] as usize] |= 1 << side.opposite() as u8;
                }
            }
            if kind.mounted() && let Some(state) = level.block_state(host, pos) {
                let mask = cables::mount_mask(host, state);
                let parts = std::array::from_fn(|face| {
                    if mask & (1 << face) == 0 { return None; }
                    let part_kind=cables::data_at(host,level,pos).and_then(|data|cables::installed(&data,Direction::ALL[face]));
                    // CableAnchorPart has no grid node; panels, toggle buses and the acceptor need no channel.
                    if part_kind.is_some_and(buses::Kind::nodeless) { return None; }
                    let part = next_id;
                    next_id += 1;
                    let passive=part_kind.is_some_and(buses::Kind::passive);
                    network.add_node(part, if passive{grid::NodeKind::passive(0.)}else{grid::NodeKind::device(0.5)}, pos);
                    if part_kind == Some(buses::Kind::MeTunnel) {network.mark_me_port(part,false);}
                    network.connect(id, part);
                    Some(part)
                });
                mounted.insert(pos, parts);
            }
        }
        // The two dense outer nodes of each linked ME tunnel pair (MEP2PTunnelPart:
        // DENSE_CAPACITY), between the blocks in front of its ends.
        let mut outers: HashMap<crate::p2p::End, grid::NodeId> = HashMap::new();
        for (&pos, &kind) in nodes {
            for jump in tunnel_jumps(host, level, keys, pos, kind) {
                let Some(&far) = ids.get(&jump.far.front()) else { continue };
                let mut outer = |end: crate::p2p::End| *outers.entry(end).or_insert_with(|| {
                    let id = next_id;
                    next_id += 1;
                    network.add_node(id, grid::NodeKind::DENSE_CABLE, end.pos);
                    network.mark_me_port(id,true);
                    id
                });
                let (near_outer, far_outer) = (outer(jump.near), outer(jump.far));
                network.connect(ids[&pos], near_outer);
                network.connect(near_outer, far_outer);
                network.connect(far_outer, far);
            }
        }
        for (&pos, &kind) in nodes {
            if let Some(far) = quantum_jump(host, level, pos, kind) && let Some(&far) = ids.get(&far) && ids[&pos] < far {
                network.connect(ids[&pos], far);
            }
        }
        let grid = network.grid_of(0)?;
        Some(Self { network, grid, ids, mounted, faces, cpus })
    }

    fn active(&self, pos: Pos) -> bool {
        self.ids.get(&pos).is_some_and(|&id| self.grid.is_active(id, self.network.kinds()))
    }

    fn mounts(&self, pos: Pos) -> u8 {
        let Some(parts) = self.mounted.get(&pos) else { return 0 };
        parts.iter().enumerate().fold(0, |mask, (face, part)| {
            if part.is_some_and(|part| self.grid.is_active(part,self.network.kinds())) { mask | (1 << face) } else { mask }
        })
    }

    fn counts(&self, pos: Pos) -> [i32; 6] {
        let id = self.ids[&pos];
        std::array::from_fn(|face| {
            let adj = std::array::from_fn(|axis| pos[axis] + cables::NEIGHBORS[face][axis]);
            let part = self.mounted.get(&pos).and_then(|parts| parts[face]);
            part.or_else(|| self.ids.get(&adj).copied())
                .and_then(|other| self.grid.edge_channels.get(&grid::edge(id, other)))
                .copied().unwrap_or(0) as i32
        })
    }
}

fn set_property(host: &mut dyn ServerHost, pos: Pos, key: &str, value: &str) {
    host.set_block_property_with(pos, key, value, BlockUpdateFlags::CLIENTS.bits() as i32);
}

fn set_flag(host: &mut dyn ServerHost, pos: Pos, key: &str, value: bool) {
    set_property(host, pos, key, if value { "true" } else { "false" });
}

fn sync_cable_data(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, mounts: u8, counts: Option<[i32; 6]>) {
    let Some(entity) = host.block_entity(level, pos) else { return };
    let Some(data) = entity.data(host) else { return };
    let mut updates = Compound::new();
    let lights = Tag::Byte(mounts as i8);
    if data.get(&smart_cables::ONLINE_FACES.into()) != Some(&lights) {
        updates.insert(smart_cables::ONLINE_FACES.into(), lights);
    }
    if let Some(counts) = counts {
        let counts = Tag::IntArray(counts.to_vec());
        if data.get(&smart_cables::CHANNELS.into()) != Some(&counts) {
            updates.insert(smart_cables::CHANNELS.into(), counts);
        }
    }
    if !updates.is_empty() { let _ = entity.merge_data(host, updates); }
}

fn distribute(
    host: &mut dyn ServerHost,
    level: LevelRef,
    nodes: &BTreeMap<Pos, Kind>,
    keys: &HashMap<BlockKey, Kind>,
    previous: &DimensionPower,
    next: &mut DimensionPower,
) {
    let Some(channels) = Channels::read(host, level, nodes, keys) else { return };
    let mut generated = 0;
    let channel_energy = channels.grid.used_channels.values().copied().sum::<u32>() * STEP * MILLI_AE / 128;
    let mut demand = channel_energy;
    let mut resonance = false;
    for (&pos, &kind) in nodes {
        demand = demand.saturating_add(kind.demand(host,level,pos).saturating_mul(STEP));
        match kind {
            Kind::Chamber => {
                let output = previous.samples.get(&pos).map_or(0, |sample| sample.generated);
                generated += output;
                let active = if output > 0 { "true" } else { "false" };
                host.set_block_property_with(pos, "active", active, BlockUpdateFlags::CLIENTS.bits() as i32);
            }
            Kind::Resonance if !resonance => {
                if let Some(sample) = previous.samples.get(&pos) {
                    resonance = true;
                    generated += sample.ticks * RESONANCE_OUTPUT;
                }
            }
            Kind::MountedCable | Kind::MountedSmart => {
                if let Some(data) = cables::data_at(host, level, pos) {
                    let idle = Direction::ALL.into_iter()
                        .filter_map(|face| cables::installed(&data, face))
                        .map(mounted_idle).sum::<u32>();
                    demand = demand.saturating_add(STEP * idle);
                }
                // P2PTunnelPart.deductTransportCost: what the tunnels here moved since the last step.
                demand = demand.saturating_add(crate::p2p::take_tax(host, pos));
            }
            _ => {}
        }
    }

    let grid = GridPower::read(host, level, nodes);
    let seed = *nodes.first_key_value().unwrap().0;
    let stored_before = grid.stored(host);
    let change = previous.meters.get(&seed).map_or(0, |meter| stored_before - meter.stored);
    let (powered, taken, incoming) = host.transaction(|host, tx| {
        let mut rest = generated.saturating_sub(demand);
        let deficit = demand.saturating_sub(generated);
        let (taken, fed) = if grid.creative { (deficit, deficit) } else { grid.take_split(host, tx, deficit) };
        rest += taken.saturating_sub(deficit);
        let room = grid.room(host);
        let need_fe = room.saturating_sub(rest) / MILLI_AE_PER_FE;
        let filled = grid.take_fe(host, tx, need_fe) * MILLI_AE_PER_FE;
        rest += filled;
        grid.store(host, tx, rest);
        let powered = taken >= deficit && (demand > 0 || grid.creative || generated > 0 || grid.available(host) > 0);
        let accepted = demand.saturating_add(grid.stored(host).saturating_sub(stored_before).max(0).min(i64::from(u32::MAX)) as u32);
        Ok::<_, ()>((powered, demand.min(generated.saturating_add(taken)), (generated + fed + filled).min(accepted)))
    }).unwrap_or_default();
    let meter = Meter {
        powered, stored: grid.stored(host),
        input: (i64::from(incoming) + change.max(0)) / i64::from(STEP),
        consumption: (i64::from(taken) + (-change).max(0)) / i64::from(STEP),
        channel_power: if powered { i64::from(channel_energy / STEP) } else { 0 },
    };

    grid.update_cells(host);
    // Lazily share one drive list across every active link on this grid.
    let phase = level.game_time(host).unwrap_or_default() / i64::from(STEP);
    let mut quantum_drives: Option<std::sync::Arc<[Pos]>> = None;
    let room = grid.room(host) > 0;
    let mut tunnels = Vec::new();
    let mut spatial_valid: Option<bool> = None;
    let mut sections = HashMap::new();
    let pylons: Vec<_> = nodes.iter().filter_map(|(&p,&kind)| (kind==Kind::Pylon).then_some(p)).collect();
    for cluster in crate::spatial::clusters(&pylons) {
        for p in cluster.members() { sections.insert(p,cluster.section(p)); }
    }
    for (&pos, &kind) in nodes {
        next.meters.insert(pos, meter);
        if kind == Kind::Chamber && (room || (!grid.creative && !powered)) {
            next.chambers_with_room.insert(pos);
        }
        let online = powered && channels.active(pos);
        match kind {
            Kind::Quantum if online && crate::storage::block_is(host,level,pos,crate::quantum::LINK) => {
                let drives = quantum_drives.get_or_insert_with(|| nodes.iter().filter_map(|(&p,&k)|
                    (matches!(k,Kind::Drive|Kind::Chest) && channels.active(p)).then_some(p)).collect());
                crate::quantum::export(host.dimension(),pos,drives.clone());
            }
            Kind::Controller => {
                let state = if !powered { "offline" } else if channels.grid.controller_state == grid::ControllerState::ControllerConflict { "conflicted" } else { "online" };
                set_property(host, pos, "state", state);
                let pairs = [([1, 0, 0], "column_x"), ([0, 1, 0], "column_y"), ([0, 0, 1], "column_z")];
                let mut axes = pairs.iter().filter(|(offset, _)| [-1, 1].into_iter().all(|sign| {
                    let adj = std::array::from_fn(|axis| pos[axis] + offset[axis] * sign);
                    nodes.get(&adj) == Some(&Kind::Controller)
                }));
                let shape = match (axes.next(), axes.next()) {
                    (Some(_), Some(_)) => if (pos[0] ^ pos[1] ^ pos[2]) & 1 == 0 { "inside_a" } else { "inside_b" },
                    (Some((_, name)), None) => name,
                    _ => "block",
                };
                set_property(host, pos, "type", shape);
            }
            Kind::Terminal => {
                set_flag(host, pos, "powered", powered);
                set_flag(host, pos, "with_channel", online);
                if powered { next.energized_terminals.insert(pos); }
                if online { next.powered_terminals.insert(pos); }
            }
            Kind::Drive|Kind::Chest|Kind::Io|Kind::Access|Kind::Emitter|Kind::SpatialPort|Kind::Anchor => {
                set_flag(host, pos, "powered", online);
                if online { next.powered_drives.insert(pos); }
            }
            Kind::Pylon => {
                // SpatialPylonBlockEntity.recalculateDisplay: lit while its grid's region is valid.
                let valid = *spatial_valid.get_or_insert_with(|| spatial_region(host, level, nodes, &channels).is_some_and(|r| r.valid));
                let lit = online && valid;
                set_property(host,pos,"section",sections.get(&pos).copied().unwrap_or("single"));
                set_flag(host, pos, "powered_on", lit);
                if lit { next.powered_drives.insert(pos); }
            }
            Kind::Bus | Kind::Interface | Kind::FlatInterface => {
                set_flag(host, pos, "powered", online);
                if online { next.powered_buses.insert(pos); }
            }
            Kind::Cpu => set_flag(host, pos, "formed", channels.cpus.iter().any(|cluster| cluster.members.contains(&pos))),
            _ => {}
        }
        // Reuse the channel walk. The chorus template can miss an arm when
        // placed between existing blocks, or add one to the front of a panel.
        // Mounted cables already reconcile their own faces in their entity tick.
        if matches!(kind, Kind::Cable | Kind::Covered | Kind::Smart | Kind::DenseCovered | Kind::DenseSmart) {
            let id = channels.ids[&pos] as usize;
            let mask = channels.faces[id];
            next.cable_faces.insert(pos, mask);
            if (previous.cable_faces.get(&pos) != Some(&mask) || phase % 5 == (id % 5) as i64)
                && let Some(state) = level.block_state(host, pos)
            {
                for side in Direction::ALL {
                    let key = placement::face_name(side);
                    let flag = if mask & (1 << side as u8) != 0 { "true" } else { "false" };
                    if state.property(&host.block_states(), key).ok().flatten() != Some(flag) {
                        host.set_block_property_with(pos, key, flag, BlockUpdateFlags::CLIENTS.bits() as i32);
                    }
                }
            }
        }
        if kind.mounted() || kind.smart() {
            let mounts = if powered && kind.mounted() { channels.mounts(pos) } else { 0 };
            if mounts != 0 && let Some(data) = cables::data_at(host, level, pos) {
                tunnels.extend(Direction::ALL.into_iter().filter(|&face| mounts & (1 << face as u8) != 0).filter_map(|face| {
                    let kind = cables::installed(&data, face).filter(|kind| kind.tunnel())?;
                    Some(crate::p2p::Member { end: crate::p2p::End::new(pos, face), kind, tunnel: crate::p2p::read(&data, face) })
                }));
            }
            if kind.mounted() {
                set_flag(host, pos, "powered", mounts != 0);
                if mounts != 0 { next.powered_buses.insert(pos); }
            }
            let counts = kind.smart().then(|| if powered { channels.counts(pos) } else { [0; 6] });
            if kind.smart() && powered { next.powered_smart.insert(pos); }
            sync_cable_data(host, level, pos, mounts, counts);
        }
    }
    // P2PService: the tunnels online on this grid pair by frequency.
    crate::p2p::collect(host.dimension(), &tunnels);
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
    /// A portable cell's own battery, in the main hand of this player.
    held: Option<u128>,
}

impl GridPower {
    fn read(host: &mut dyn ServerHost, level: LevelRef, nodes: &BTreeMap<Pos, Kind>) -> Self {
        let mut power = Self::default();
        for (&pos, &kind) in nodes {
            if kind == Kind::Creative {
                power.creative = true;
            }
            if kind.mounted() && cables::part_face(host,level,pos,buses::Kind::Acceptor).is_some()
                && let Some(handler) = level.capability(host, &ENERGY, pos, None) {
                power.inputs.push(handler);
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
        let held = self.held.map_or(0, |player| crate::wireless::held_charge(host, player).saturating_mul(MILLI_AE));
        let ae = self.reserves.iter().map(|cell| cell.handler.amount(host).saturating_mul(cell.kind.storage_unit())).fold(held, u32::saturating_add);
        self.inputs.iter().map(|input| input.amount(host).saturating_mul(MILLI_AE_PER_FE))
            .fold(ae, u32::saturating_add)
    }

    fn room(&self, host: &mut dyn ServerHost) -> u32 {
        self.reserves.iter().map(|cell| cell.handler.capacity(host).saturating_sub(cell.handler.amount(host))
            .saturating_mul(cell.kind.storage_unit()))
            .fold(0, u32::saturating_add)
    }

    fn take(&self, host: &mut dyn ServerHost, tx: &Transaction, amount: u32) -> u32 {
        self.take_split(host, tx, amount).0
    }

    fn stored(&self, host: &mut dyn ServerHost) -> i64 {
        let held = self.held.map_or(0, |player| i64::from(crate::wireless::held_charge(host, player)) * i64::from(MILLI_AE));
        held + self.reserves.iter().map(|cell| i64::from(cell.handler.amount(host)) * i64::from(cell.kind.storage_unit())).sum::<i64>()
    }

    fn capacity(&self, host: &mut dyn ServerHost) -> i64 {
        self.reserves.iter().map(|cell| i64::from(cell.handler.capacity(host)) * i64::from(cell.kind.storage_unit())).sum()
    }

    fn take_split(&self, host: &mut dyn ServerHost, tx: &Transaction, amount: u32) -> (u32, u32) {
        let mut taken = 0_u32;
        for cell in &self.reserves {
            if taken >= amount { break }
            let unit = cell.kind.storage_unit();
            taken += cell.handler.extract(host, tx, (amount - taken).div_ceil(unit)) * unit;
        }
        if let Some(player) = self.held && taken < amount {
            taken += crate::wireless::drain(host, tx, player, (amount - taken).div_ceil(MILLI_AE)) * MILLI_AE;
        }
        let fe = self.take_fe(host, tx, amount.saturating_sub(taken).div_ceil(MILLI_AE_PER_FE)) * MILLI_AE_PER_FE;
        (taken + fe, fe)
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
            let unit = cell.kind.storage_unit();
            amount -= cell.handler.insert(host, tx, amount / unit) * unit;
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
    pub(crate) anchor: Pos,
    pub(crate) channels:u32,
    pub(crate) topology:u64,
    pub(crate) addons: Vec<(Pos,&'static str)>,
    pub(crate) drives: Vec<Pos>,
    pub(crate) links: Vec<Pos>,
    pub(crate) providers: Vec<Pos>, pub(crate) emitters:Vec<crate::core::AeKey>,
    pub(crate) interfaces: Vec<Pos>,
    pub(crate) cpus: Vec<autocrafting::Cluster>,
    pub(crate) buses: HashMap<Pos, u8>,
    /// The player holding the portable cell this storage is, if it is one.
    pub(crate) portable: Option<u128>,
}

impl PoweredStorage {
    /// `PortableCellMenuHost`: a storage made of the cell held in the player's
    /// main hand, powered by that item's own battery. `Storage::from_network`
    /// mounts the held cell instead of any drive.
    pub(crate) fn portable(player: u128) -> Self {
        Self { grid: GridPower { held: Some(player), ..GridPower::default() }, anchor: Pos::default(), channels:0, topology:0, addons:Vec::new(), drives: Vec::new(),links:Vec::new(),
            providers: Vec::new(), emitters: Vec::new(), interfaces: Vec::new(), cpus: Vec::new(), buses: HashMap::new(), portable: Some(player) }
    }
    pub(crate) fn capacity_ae(&self,host:&mut dyn ServerHost)->i64{if self.grid.creative{i64::MAX}else{self.grid.capacity(host)/1000}}
    pub(crate) fn energy(&self,host:&mut dyn ServerHost)->i64{if self.grid.creative{i64::MAX}else{self.grid.stored(host)/1000}}
    pub(crate) fn chest_only(&mut self,pos:Pos){self.addons.clear();self.links.clear();self.drives.retain(|&p|p==pos);self.buses.clear();self.providers.clear();self.emitters.clear();self.cpus.clear();}
    pub(crate) fn move_ae(&self,h:&mut dyn ServerHost,tx:&Transaction,wanted:u32,inject:bool)->Option<u32>{
        if self.grid.creative{return Some(if inject{0}else{wanted});}
        let room=if inject{self.grid.room(h)}else{self.grid.available(h)};
        let n=wanted.min(room/MILLI_AE).min((u32::MAX/2)/MILLI_AE);
        if n==0{return Some(0);}
        let before=self.grid.stored(h);
        if inject {self.grid.store(h,tx,n*MILLI_AE);
            if self.grid.stored(h)-before!=i64::from(n*MILLI_AE){return None;}
        }else if self.grid.take(h,tx,n*MILLI_AE)!=n*MILLI_AE{return None;}
        Some(n)
    }
    pub(crate) fn item_limit(&self, host: &mut dyn ServerHost, requested: u32) -> u32 {
        if self.grid.creative { requested } else { requested.min(self.grid.available(host) / MILLI_AE) }
    }

    /// Take `ae` whole AE, or nothing (the transaction aborts on a short draw).
    pub(crate) fn pay_ae(&self, host: &mut dyn ServerHost, tx: &Transaction, ae: i64) -> bool {
        if self.grid.creative { return true; }
        if self.grid.stored(host) / i64::from(MILLI_AE) < ae { return false; }
        let mut left = ae.max(0) * i64::from(MILLI_AE);
        while left > 0 {
            let chunk = left.min(i64::from(u32::MAX / 2)) as u32;
            let taken = self.grid.take(host, tx, chunk);
            if taken == 0 { return false; }
            left -= i64::from(taken);
        }
        true
    }

    pub(crate) fn pay(&self, host: &mut dyn ServerHost, tx: &Transaction, items: u32) -> bool {
        let amount = items.saturating_mul(MILLI_AE);
        self.grid.creative || self.grid.take(host, tx, amount) >= amount
    }

    pub(crate) fn fluid_limit(&self,host:&mut dyn ServerHost,wanted:u32)->u32 {
        self.item_limit(host,wanted.div_ceil(125)).saturating_mul(125).min(wanted)
    }

    pub(crate) fn pay_fluid(&self,host:&mut dyn ServerHost,tx:&Transaction,amount:u32)->bool {
        self.pay(host,tx,amount.div_ceil(125))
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
            let max = chamber_max(upgrades::count(host, &event.entity.items, 1, Card::Speed)) / MILLI_AE;
            if event.entity.data.as_slice() != [rate, max as i32] {
                event.entity.data = vec![rate, max as i32];
                *event.reply = BlockEntityTickReply::Changed;
            }
        }
        self.power.sample(dimension, event.pos, generated);
    }

    fn screen(&self, _: &dyn Host, _: &mut ScreenEvent<'_>) -> Option<Screen> {
        (self.kind == Kind::Chamber).then(|| Screen {
            width: 176.0,
            height: 168.0,
            slots: std::iter::once(crate::screen_slot([80.0, 37.0]))
                .chain((0..CHAMBER_UPGRADES).map(|slot| crate::screen_slot(upgrades::upgrade_slot(slot)))).collect(),
            inventory_x: 8.0,
            inventory_y: 84.0,
            own_background: true,
            ..Screen::default()
        })
    }

    fn screen_click(&self, host: &dyn ClientHost, event: &mut ScreenClickEvent<'_>) -> Option<i32> {
        if self.kind != Kind::Chamber { return None; }
        upgrades::machine_button(host, event, 168.0)
    }

    fn menu_button(&self, host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>) {
        if self.kind == Kind::Chamber { upgrades::machine_click(host, event); }
    }

    fn screen_draw(&self, host: &dyn ClientHost, event: &mut ScreenDrawEvent<'_>) {
        if self.kind != Kind::Chamber { return }
        let [x, y] = event.origin;
        let texture = "ae2:gui/vibchamber";
        event.draw.sprite(texture, [0.0, 0.0, 176.0, 168.0], [x, y, 176.0, 168.0], crate::terminal_ui::tint());
        upgrades::draw_slots(host, event.draw, [x, y], 1, CHAMBER_UPGRADES);
        upgrades::empty_slot_icon(host, event.draw, 0, [x + 80.0, y + 37.0], [240.0, 192.0]);
        let max = event.data.get(1).copied().unwrap_or(40).max(40);
        let rate = event.data.first().copied().unwrap_or(0).clamp(0, max);
        if rate > 0 {
            let bar = (rate as f32 * 18.0 / max as f32).ceil();
            event.draw.sprite(texture, [176.0, 0.0, 14.0, 14.0], [x + 80.0, y + 21.0, 14.0, 14.0], None);
            event.draw.sprite(texture, [176.0, 32.0 - bar, 6.0, bar], [x + 99.0, y + 54.0 - bar, 6.0, bar], None);
        }
    }
}

fn burn(host: &dyn Host, event: &mut BlockEntityTickEvent<'_>, wants_power: bool) -> u32 {
    let max_burn = chamber_max(upgrades::count(host, &event.entity.items, 1, Card::Speed));
    let efficiency = 2 + upgrades::count(host, &event.entity.items, 1, Card::Energy).min(3) as u32;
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
    let previous = (int(&event.entity.nbt, "burn_rate").max(0) as u32).clamp(MIN_BURN, max_burn);
    let rate = if wants_power { previous + 360 } else { previous.saturating_sub(360) }.clamp(MIN_BURN, max_burn);
    let spent = remaining.min((rate * 2).div_ceil(efficiency));
    let generated = (spent * efficiency / 2).min(rate);
    event.entity.nbt.insert("fuel_remaining".into(), Tag::Int((remaining - spent) as i32));
    event.entity.nbt.insert("burn_rate".into(), Tag::Int(rate as i32));
    *event.reply = BlockEntityTickReply::Changed;
    generated
}

fn chamber_max(cards: usize) -> u32 { MAX_BURN + MAX_BURN * cards.min(3) as u32 / 2 }

fn int(nbt: &Compound, key: &str) -> i32 {
    match nbt.get(&key.into()) {
        Some(Tag::Int(value)) => *value,
        _ => 0,
    }
}

pub(crate) fn retain_charge(level: &dyn LevelHost, event: &mut BlockDropsEvent<'_>) {
    let Some(block) = level.state_block(event.state) else { return };
    let Some(kind) = [Kind::Cell, Kind::Dense, Kind::Controller].into_iter().find(|kind| kind.id() == block) else { return };
    let Some(saved) = event.block_entity.and_then(|entity| level.block_entity_data(entity)) else { return };
    let energy = int(&saved, "energy");
    if energy <= 0 {
        return;
    }
    for drop in &mut *event.drops {
        let _ = write_cell_energy(&mut drop.stack, kind, energy);
    }
}

fn write_cell_energy(stack: &mut ItemStack, kind: Kind, energy: i32) -> Option<()> {
    let energy = energy.clamp(0, kind.capacity() as i32);
    if energy == 0 { return Some(()); }
    let data: Compound = [("id".into(), Tag::String(kind.id().into())), ("energy".into(), Tag::Int(energy))].into();
    let ratio = energy as f32 / kind.capacity() as f32;
    let display: Compound = [("floats".into(), Tag::List(vec![Tag::Float(ratio.to_bits())]))].into();
    let mut components = stack.components().map(Compound::from).unwrap_or_default();
    components.insert("minecraft:block_entity_data".into(), Tag::Compound(data));
    components.insert("minecraft:custom_model_data".into(), Tag::Compound(display));
    stack.set_components(components).ok()?;
    Some(())
}

/// NeoForge pours portable power back into the energy cell up to its capacity.
pub(crate) fn return_portable_charge(stack: &mut ItemStack, ae: i32) -> Option<()> {
    write_cell_energy(stack, Kind::Cell, ae.saturating_mul(MILLI_AE as i32))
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
            if event.slot == 0 { event.may_place &= host.item_burn_time(event.stack.item()).is_some_and(|ticks| ticks > 0); }
            else { upgrades::slot_rule(host, event, 1, 1 + CHAMBER_UPGRADES); }
        }
    }
}

#[test]
fn idle_power_matches_ae2_nodes_in_milli_ae() {
    assert_eq!(Kind::Controller.capacity() * Kind::Controller.storage_unit(), 8_000_000);
    assert_eq!(Kind::Controller.idle(), 3_000);
    assert_eq!(Kind::Drive.idle(), 2_000);
    assert_eq!(Kind::Chest.idle(), 1_000);
    assert_eq!(Kind::Cpu.idle(), 1_000);
    assert_eq!(Kind::Assembler.idle(), 0);
    for part in [buses::Kind::Terminal, buses::Kind::Access, buses::Kind::Craft, buses::Kind::Pattern] {
        assert_eq!(mounted_idle(part), 500);
    }
    for part in [buses::Kind::Storage, buses::Kind::Import, buses::Kind::Export] {
        assert_eq!(mounted_idle(part), 1_000);
    }
}
