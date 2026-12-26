//! P2P tunnels (`appeng.parts.p2p`): parts mounted on an ME cable that pair by
//! frequency on one grid (`P2PService`). One input and any number of outputs
//! of the same kind share a frequency; the Memory Card sets it
//! (`P2PTunnelPart.onUseItemOn`), and an attunement item changes a tunnel's kind
//! (`P2PTunnelAttunement`).
//!
//! - ME (`MEP2PTunnelPart`): what is in front of the input and of each output
//!   joins one grid through two dense outer nodes, so channels and power pass
//!   (`power::component`, `power::Channels::read`).
//! - Item and fluid (`ResourceHandlerP2PTunnelPart`): inserting into the input
//!   spreads over the outputs' targets; extracting from an output draws from the
//!   input's target.
//! - Energy (`FEP2PTunnelPart`): the same for FE.
//! - Redstone (`RedstoneP2PTunnelPart`) and light (`LightP2PTunnelPart`): the
//!   outputs give the signal or light level in front of the input.
//!
//! Pairs are found each power step on the grid that carries the tunnels' own
//! channels (`power::distribute`) and kept per dimension in `LINKS`, as AE2 keeps
//! them in the grid's `P2PService`.

use crate::buses::Kind;
use crate::placement::face_name;
use mod_api::*;
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{LazyLock, Mutex};

type Pos = [i32; 3];

pub(crate) const ME: &str = "ae2:me_p2p_tunnel";
pub(crate) const ITEM: &str = "ae2:item_p2p_tunnel";
pub(crate) const FLUID: &str = "ae2:fluid_p2p_tunnel";
pub(crate) const FE: &str = "ae2:fe_p2p_tunnel";
pub(crate) const REDSTONE: &str = "ae2:redstone_p2p_tunnel";
pub(crate) const LIGHT: &str = "ae2:light_p2p_tunnel";
pub(crate) const MEMORY_CARD: &str = "ae2:memory_card";

const CARD_FREQ: &str = "ae2_p2p_freq";
const CARD_TYPE: &str = "ae2_p2p_type";

/// `getPowerDrainPerTick`, in milli-AE: 2 AE/t for ME and the capability
/// tunnels, 0.5 for redstone and light.
pub(crate) fn idle(kind: Kind) -> u32 {
    match kind { Kind::RedstoneTunnel | Kind::LightTunnel => 500, _ => 2_000 }
}

/// `AEConfig.p2pTunnelTransportTax` (0.025 AE an operation: an item, 125 mB of
/// fluid) and `p2pTunnelEnergyTax` (0.025 of the FE moved, at 2 FE an AE), in
/// milli-AE.
pub(crate) fn transport_tax(kind: Kind, amount: u32) -> u64 {
    let amount = u64::from(amount);
    match kind {
        Kind::ItemTunnel => amount * 25,
        Kind::FluidTunnel => amount * 25 / 125,
        Kind::FeTunnel => amount * 25 / 2,
        _ => 0,
    }
}

/// One tunnel's saved state (`P2PTunnelPart.writeToNBT`: `freq`, `output`, and
/// the redstone `power` and light `lastValue`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Tunnel {
    pub freq: u16,
    pub output: bool,
    pub power: u8,
    pub light: u8,
}

fn key(face: Direction) -> String { format!("ae2_p2p_{}", face_name(face)) }

fn short(data: &Compound, name: &str) -> i32 {
    match data.get(&name.into()) { Some(Tag::Short(n)) => i32::from(*n), Some(Tag::Int(n)) => *n, Some(Tag::Byte(n)) => i32::from(*n), _ => 0 }
}

pub(crate) fn read(data: &Compound, face: Direction) -> Tunnel {
    let Some(Tag::Compound(t)) = data.get(&key(face).as_str().into()) else { return Tunnel::default() };
    Tunnel {
        freq: short(t, "freq") as u16,
        output: short(t, "output") != 0,
        power: short(t, "power").clamp(0, 15) as u8,
        light: short(t, "light").clamp(0, 15) as u8,
    }
}

pub(crate) fn write(data: &mut Compound, face: Direction, tunnel: Tunnel) {
    let mut t = Compound::new();
    t.insert("freq".into(), Tag::Short(tunnel.freq as i16));
    t.insert("output".into(), Tag::Byte(i8::from(tunnel.output)));
    t.insert("power".into(), Tag::Byte(tunnel.power as i8));
    t.insert("light".into(), Tag::Byte(tunnel.light as i8));
    data.insert(key(face).as_str().into(), Tag::Compound(t));
}

pub(crate) fn clear(data: &mut Compound, face: Direction) { data.remove(&key(face).as_str().into()); }

/// A tunnel's place: the cable it is mounted on and the face it covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct End { pub pos: Pos, pub face: u8 }

impl End {
    pub(crate) fn new(pos: Pos, face: Direction) -> Self { Self { pos, face: face as u8 } }
    pub(crate) fn face(self) -> Direction { Direction::ALL[usize::from(self.face)] }
    /// What the tunnel faces (`getBlockEntity().getBlockPos().relative(getSide())`).
    pub(crate) fn front(self) -> Pos {
        let d = self.face().normal();
        std::array::from_fn(|axis| self.pos[axis] + d[axis])
    }
}

/// A tunnel online on a grid, for pairing.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Member { pub end: End, pub kind: Kind, pub tunnel: Tunnel }

/// One frequency's input and the outputs of its kind.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Pair { pub kind: Kind, pub input: End, pub outputs: Vec<End> }

/// `P2PService.getInput` / `getOutputs`: per frequency, the input and the
/// outputs of the input's kind (`getOutputs(freq, getClass())`). Frequency 0
/// links nothing; with two inputs on a frequency the first (by place) is kept.
pub(crate) fn pair(members: &[Member]) -> Vec<Pair> {
    let mut by_freq: BTreeMap<u16, Vec<&Member>> = BTreeMap::new();
    for m in members.iter().filter(|m| m.tunnel.freq != 0) { by_freq.entry(m.tunnel.freq).or_default().push(m); }
    by_freq.into_values().filter_map(|mut ms| {
        ms.sort_by_key(|m| m.end);
        let input = ms.iter().find(|m| !m.tunnel.output)?;
        let outputs: Vec<_> = ms.iter().filter(|m| m.tunnel.output && m.kind == input.kind).map(|m| m.end).collect();
        Some(Pair { kind: input.kind, input: input.end, outputs })
    }).collect()
}

/// What an ME tunnel pair joins: standing on `near` (the front of one end),
/// the grid goes on at `far` (the front of the other end).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Jump { pub near: End, pub far: End }

#[derive(Clone, Debug, Default)]
pub(crate) struct Links {
    pairs: Vec<Pair>,
    input_of: HashMap<End, usize>,
    output_of: HashMap<End, usize>,
    jumps: HashMap<Pos, Vec<Jump>>,
    freqs: HashSet<u16>,
}

impl Links {
    fn add(&mut self, pairs: Vec<Pair>, freqs: impl IntoIterator<Item = u16>) {
        self.freqs.extend(freqs);
        for pair in pairs {
            let index = self.pairs.len();
            self.input_of.insert(pair.input, index);
            for &out in &pair.outputs {
                self.output_of.insert(out, index);
                if pair.kind == Kind::MeTunnel {
                    self.jumps.entry(pair.input.front()).or_default().push(Jump { near: pair.input, far: out });
                    self.jumps.entry(out.front()).or_default().push(Jump { near: out, far: pair.input });
                }
            }
            self.pairs.push(pair);
        }
    }

    /// The outputs of the input at `end`.
    pub(crate) fn outputs(&self, end: End) -> &[End] {
        self.input_of.get(&end).map_or(&[], |&i| &self.pairs[i].outputs)
    }

    /// The input the output at `end` draws from.
    pub(crate) fn input(&self, end: End) -> Option<End> {
        self.output_of.get(&end).map(|&i| self.pairs[i].input)
    }

    pub(crate) fn linked(&self, end: End) -> bool {
        self.input_of.contains_key(&end) || self.output_of.contains_key(&end)
    }
}

static LINKS: LazyLock<Mutex<HashMap<&'static str, Links>>> = LazyLock::new(Default::default);
static BUILDING: LazyLock<Mutex<HashMap<&'static str, Links>>> = LazyLock::new(Default::default);
/// Pending milli-AE on the cable. Horizon journals block entity attachments
/// together with the inventories and energy buffers in the same transaction.
static TAX: AttachmentType<u32> = AttachmentType {
    namespace: "ae2",
    name: "p2p_transport_tax",
    default: || 0,
    codec: Some(AttachmentCodec {
        encode: |amount| Ok([("milli_ae".into(), Tag::Long(i64::from(*amount)))].into()),
        decode: |data| match data.get(&"milli_ae".into()) {
            Some(Tag::Long(amount)) => u32::try_from(*amount).map_err(|_| AttachmentError::Decode),
            _ => Err(AttachmentError::Decode),
        },
    }),
    copy_on_death: false,
    sync: false,
};
/// The redstone signal each redstone output gives, by its place: read by
/// `block_signal`, which has no block entity access.
static SIGNALS: LazyLock<Mutex<HashMap<End, u8>>> = LazyLock::new(Default::default);

pub(crate) fn links<T>(dimension: &str, read: impl FnOnce(&Links) -> T) -> T {
    let all = LINKS.lock().unwrap();
    read(all.get(dimension).unwrap_or(&Links::default()))
}

/// The ME tunnel jumps from a block standing in front of a linked ME tunnel.
pub(crate) fn jumps(dimension: &str, pos: Pos) -> Vec<Jump> {
    let all = LINKS.lock().unwrap();
    all.get(dimension).and_then(|links| links.jumps.get(&pos)).cloned().unwrap_or_default()
}

/// Start a power step's pairing for a dimension.
pub(crate) fn begin(dimension: &'static str) { BUILDING.lock().unwrap().insert(dimension, Links::default()); }

/// The tunnels online on one grid.
pub(crate) fn collect(dimension: &'static str, members: &[Member]) {
    if members.is_empty() { return; }
    let pairs = pair(members);
    BUILDING.lock().unwrap().entry(dimension).or_default().add(pairs, members.iter().map(|m| m.tunnel.freq));
}

/// End a power step: the pairs found replace the last step's.
pub(crate) fn commit(dimension: &'static str) {
    let links = BUILDING.lock().unwrap().remove(dimension).unwrap_or_default();
    LINKS.lock().unwrap().insert(dimension, links);
}

pub(crate) fn clear_all() {
    LINKS.lock().unwrap().clear();
    BUILDING.lock().unwrap().clear();
    SIGNALS.lock().unwrap().clear();
}

/// Abort the transfer if its fee cannot be recorded. A successful child
/// transaction still rolls back with its caller, including storage probes.
fn transfer(
    host: &mut dyn ServerHost,
    parent: &Transaction,
    end: End,
    kind: Kind,
    move_resources: impl FnOnce(&mut dyn ServerHost, &Transaction) -> u32,
) -> u32 {
    if host.transaction_current().as_ref() != Some(parent) { return 0; }
    nested(0, || host.transaction(|host, tx| {
        let moved = move_resources(host, tx);
        let fee = transport_tax(kind, moved);
        if fee > 0 {
            let cable = Holder::BlockEntity(end.pos);
            let pending = TAX.get_existing(host, cable)?.unwrap_or(0);
            let total = u64::from(pending) + fee;
            TAX.set(host, cable, total.min(u64::from(u32::MAX)) as u32)?;
        }
        Ok::<_, AttachmentError>(moved)
    }).unwrap_or(0))
}

/// The tax owed by the tunnels on the cable at `pos`, in milli-AE, now paid.
pub(crate) fn take_tax(host: &mut dyn ServerHost, pos: Pos) -> u32 {
    TAX.remove(host, Holder::BlockEntity(pos)).ok().flatten().unwrap_or(0)
}

/// `P2PService.newFrequency`: a free, non-zero frequency.
pub(crate) fn new_frequency(dimension: &str, seed: u64) -> u16 {
    let used = links(dimension, |l| l.freqs.clone());
    let mut x = seed | 1;
    loop {
        x ^= x << 13; x ^= x >> 7; x ^= x << 17;
        let freq = (x & 0xffff) as u16;
        if freq != 0 && !used.contains(&freq) { return freq; }
    }
}

thread_local! {
    /// How deep tunnel handlers are nested (an output facing another tunnel's
    /// input); AE2's `CapabilityGuard` stops the same loops.
    static DEPTH: Cell<u8> = const { Cell::new(0) };
}

fn nested<T>(empty: T, f: impl FnOnce() -> T) -> T {
    let depth = DEPTH.with(Cell::get);
    if depth >= 4 { return empty; }
    DEPTH.with(|d| d.set(depth + 1));
    let out = f();
    DEPTH.with(|d| d.set(depth));
    out
}

/// `ResourceHandlerP2PTunnelPart.InputStorage.insert`'s split: an equal share
/// each, with what one output refused offered to the next.
pub(crate) fn spread(amount: u32, outputs: usize, mut insert: impl FnMut(usize, u32) -> u32) -> u32 {
    if outputs == 0 || amount == 0 { return 0; }
    let share = amount / outputs as u32;
    let mut overflow = if share == 0 { amount } else { amount % share };
    let mut total = 0;
    for index in 0..outputs {
        let send = share + overflow;
        if send == 0 { overflow = 0; continue; }
        let received = insert(index, send).min(send);
        overflow = send - received;
        total += received;
    }
    total
}

type Lookup<R> = fn(&mut dyn ServerHost, LevelRef, Pos, Direction) -> Option<Capability<dyn ResourceHandler<R>>>;

fn items_at(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, side: Direction) -> Option<Capability<dyn ResourceHandler<ItemResource>>> {
    level.capability(host, &ITEMS, pos, Some(side))
}

fn fluids_at(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, side: Direction) -> Option<Capability<dyn ResourceHandler<FluidResource>>> {
    level.capability(host, &FLUIDS, pos, Some(side))
}

/// An item or fluid tunnel's face, as `ResourceHandlerP2PTunnelPart` exposes
/// it: insertion only on the input, extraction only on an output.
struct ResourceTunnel<R> { level: LevelRef, end: End, kind: Kind, lookup: Lookup<R> }

impl<R> ResourceTunnel<R> {
    fn input_target(&self, host: &mut dyn ServerHost) -> Option<Capability<dyn ResourceHandler<R>>> {
        let input = links(host.dimension(), |l| l.input(self.end))?;
        (self.lookup)(host, self.level, input.front(), input.face().opposite())
    }
    fn outputs(&self, host: &dyn ServerHost) -> Vec<End> { links(host.dimension(), |l| l.outputs(self.end).to_vec()) }
    fn is_input(&self, host: &dyn ServerHost) -> bool { links(host.dimension(), |l| l.input_of.contains_key(&self.end)) }
}

impl<R> ResourceHandler<R> for ResourceTunnel<R> {
    fn size(&self, host: &mut dyn ServerHost) -> usize {
        if self.is_input(host) { return 1; }
        nested(0, || self.input_target(host).map_or(0, |h| h.size(host)))
    }
    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<R> {
        nested(None, || self.input_target(host)?.resource(host, index))
    }
    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        nested(0, || self.input_target(host).map_or(0, |h| h.amount(host, index)))
    }
    fn capacity(&self, host: &mut dyn ServerHost, index: usize, resource: &R) -> u32 {
        if self.is_input(host) { return u32::MAX; }
        nested(0, || self.input_target(host).map_or(0, |h| h.capacity(host, index, resource)))
    }
    fn is_valid(&self, host: &mut dyn ServerHost, index: usize, resource: &R) -> bool {
        if self.is_input(host) { return true; }
        nested(false, || self.input_target(host).is_some_and(|h| h.is_valid(host, index, resource)))
    }
    fn insert(&self, host: &mut dyn ServerHost, tx: &Transaction, _index: usize, resource: &R, amount: u32) -> u32 {
        self.insert_any(host, tx, resource, amount)
    }
    fn insert_any(&self, host: &mut dyn ServerHost, tx: &Transaction, resource: &R, amount: u32) -> u32 {
        let outputs = self.outputs(host);
        transfer(host, tx, self.end, self.kind, |host, tx| spread(amount, outputs.len(), |i, send| {
            let out = outputs[i];
            (self.lookup)(host, self.level, out.front(), out.face().opposite()).map_or(0, |h| h.insert_any(host, tx, resource, send))
        }))
    }
    fn extract(&self, host: &mut dyn ServerHost, tx: &Transaction, index: usize, resource: &R, amount: u32) -> u32 {
        transfer(host, tx, self.end, self.kind, |host, tx| {
            self.input_target(host).map_or(0, |h| h.extract(host, tx, index, resource, amount))
        })
    }
    fn extract_any(&self, host: &mut dyn ServerHost, tx: &Transaction, resource: &R, amount: u32) -> u32 {
        transfer(host, tx, self.end, self.kind, |host, tx| {
            self.input_target(host).map_or(0, |h| h.extract_any(host, tx, resource, amount))
        })
    }
}

/// `FEP2PTunnelPart`: the input takes FE for the outputs' targets, an output
/// gives what the input's target holds.
struct EnergyTunnel { level: LevelRef, end: End }

impl EnergyTunnel {
    fn input_target(&self, host: &mut dyn ServerHost) -> Option<Capability<dyn EnergyHandler>> {
        let input = links(host.dimension(), |l| l.input(self.end))?;
        self.level.capability(host, &ENERGY, input.front(), Some(input.face().opposite()))
    }
}

impl EnergyHandler for EnergyTunnel {
    fn amount(&self, host: &mut dyn ServerHost) -> u32 {
        nested(0, || self.input_target(host).map_or(0, |h| h.amount(host)))
    }
    fn capacity(&self, host: &mut dyn ServerHost) -> u32 {
        nested(0, || self.input_target(host).map_or(0, |h| h.capacity(host)))
    }
    fn insert(&self, host: &mut dyn ServerHost, tx: &Transaction, amount: u32) -> u32 {
        let outputs = links(host.dimension(), |l| l.outputs(self.end).to_vec());
        transfer(host, tx, self.end, Kind::FeTunnel, |host, tx| spread(amount, outputs.len(), |i, send| {
            let out = outputs[i];
            self.level.capability(host, &ENERGY, out.front(), Some(out.face().opposite())).map_or(0, |h| h.insert(host, tx, send))
        }))
    }
    fn extract(&self, host: &mut dyn ServerHost, tx: &Transaction, amount: u32) -> u32 {
        transfer(host, tx, self.end, Kind::FeTunnel, |host, tx| {
            self.input_target(host).map_or(0, |h| h.extract(host, tx, amount))
        })
    }
}

struct Closed;
impl<R> ResourceHandler<R> for Closed {
    fn size(&self, _: &mut dyn ServerHost) -> usize { 0 }
    fn resource(&self, _: &mut dyn ServerHost, _: usize) -> Option<R> { None }
    fn amount(&self, _: &mut dyn ServerHost, _: usize) -> u32 { 0 }
    fn capacity(&self, _: &mut dyn ServerHost, _: usize, _: &R) -> u32 { 0 }
    fn insert(&self, _: &mut dyn ServerHost, _: &Transaction, _: usize, _: &R, _: u32) -> u32 { 0 }
    fn extract(&self, _: &mut dyn ServerHost, _: &Transaction, _: usize, _: &R, _: u32) -> u32 { 0 }
}

fn tunnel_at(host: &dyn Host, at: BlockSide, entity: Option<BlockEntityRef>) -> Option<(End, Kind)> {
    let face = at.side?;
    let kind = crate::cables::installed(&entity?.data(host)?, face).filter(|k| k.tunnel())?;
    Some((End::new(at.pos, face), kind))
}

/// The item handler of a mounted cable's face that holds an item tunnel: the
/// tunnel's view, or nothing while it is unlinked.
pub(crate) fn items(host: &dyn Host, at: BlockSide, entity: Option<BlockEntityRef>) -> Option<Box<dyn ResourceHandler<ItemResource>>> {
    let (end, kind) = tunnel_at(host, at, entity)?;
    Some(if kind == Kind::ItemTunnel && links(host.dimension(), |l| l.linked(end)) {
        Box::new(ResourceTunnel { level: at.level, end, kind, lookup: items_at as Lookup<ItemResource> })
    } else { Box::new(Closed) })
}

pub(crate) fn fluids(host: &dyn Host, at: BlockSide, entity: Option<BlockEntityRef>) -> Option<Box<dyn ResourceHandler<FluidResource>>> {
    let (end, kind) = tunnel_at(host, at, entity)?;
    Some(if kind == Kind::FluidTunnel && links(host.dimension(), |l| l.linked(end)) {
        Box::new(ResourceTunnel { level: at.level, end, kind, lookup: fluids_at as Lookup<FluidResource> })
    } else { Box::new(Closed) })
}

pub(crate) fn energy(host: &dyn Host, at: BlockSide, entity: Option<BlockEntityRef>) -> Option<Box<dyn EnergyHandler>> {
    let (end, kind) = tunnel_at(host, at, entity)?;
    (kind == Kind::FeTunnel && links(host.dimension(), |l| l.linked(end)))
        .then(|| Box::new(EnergyTunnel { level: at.level, end }) as Box<dyn EnergyHandler>)
}

/// Each tick of a mounted cable: a redstone or light input reads what is in
/// front of it and its outputs take that value (`onRedstoneLevelMayHaveChanged`,
/// `LightP2PTunnelPart.doWork`); an output that lost its input goes dark.
pub(crate) fn tick(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, data: &Compound) {
    for face in Direction::ALL {
        let Some(kind) = crate::cables::installed(data, face).filter(|k| matches!(k, Kind::RedstoneTunnel | Kind::LightTunnel)) else { continue };
        let end = End::new(pos, face);
        let tunnel = read(data, face);
        let (input, outputs) = links(host.dimension(), |l| (l.input(end), l.outputs(end).to_vec()));
        if tunnel.output {
            if input.is_none() { set_output(host, level, end, kind, 0); }
            continue;
        }
        let value = if outputs.is_empty() { 0 } else if kind == Kind::RedstoneTunnel {
            level.signal(host, end.front(), face).unwrap_or(0).clamp(0, 15) as u8
        } else {
            // getMaxLocalRawBrightness, without the sky darkening the client applies.
            let front = end.front();
            level.brightness(host, LightLayer::Block, front).unwrap_or(0).max(level.brightness(host, LightLayer::Sky, front).unwrap_or(0)).clamp(0, 15) as u8
        };
        for out in outputs { set_output(host, level, out, kind, value); }
    }
}

fn set_output(host: &mut dyn ServerHost, level: LevelRef, end: End, kind: Kind, value: u8) {
    let Some(entity) = host.block_entity(level, end.pos) else { return };
    let Some(mut data) = entity.data(host) else { return };
    if crate::cables::installed(&data, end.face()) != Some(kind) { return; }
    let mut tunnel = read(&data, end.face());
    let old = if kind == Kind::RedstoneTunnel { tunnel.power } else { tunnel.light };
    let cached = if kind == Kind::RedstoneTunnel { SIGNALS.lock().unwrap().get(&end).copied() } else { Some(old) };
    if old == value && cached == Some(value) { return; }
    if kind == Kind::RedstoneTunnel { tunnel.power = value; SIGNALS.lock().unwrap().insert(end, value); }
    else { tunnel.light = value; }
    write(&mut data, end.face(), tunnel);
    let mut patch = Compound::new();
    if let Some(t) = data.get(&key(end.face()).as_str().into()) { patch.insert(key(end.face()).as_str().into(), t.clone()); }
    let _ = entity.merge_data(host, patch);
    if old == value { return; }
    if kind == Kind::LightTunnel {
        let _ = level.check_light(host, end.pos);
    } else if let Some(state) = level.block_state(host, end.pos) {
        // RedstoneP2PTunnelPart.notifyNeighbors: the cable and what it faces.
        let _ = level.update_neighbors(host, end.pos, state, NeighbourUpdate::Neighbours);
        let _ = level.update_neighbors(host, end.front(), state, NeighbourUpdate::Neighbours);
    }
}

/// `CableBusContainer.getLightValue`: the brightest light output on a cable,
/// from its saved data (synced to clients, which light the block themselves).
pub(crate) fn light_of(data: &Compound) -> u8 {
    Direction::ALL.into_iter().filter(|&f| crate::cables::installed(data, f) == Some(Kind::LightTunnel))
        .map(|f| { let t = read(data, f); if t.output { t.light } else { 0 } }).fold(0, u8::max)
}

/// `CableBusBlock.isSignalSource` / `getSignal`: a redstone output gives its
/// signal to what it faces (asked with the direction from that block to the cable).
pub(crate) fn signal(pos: Pos, toward: Direction) -> i32 {
    i32::from(SIGNALS.lock().unwrap().get(&End::new(pos, toward.opposite())).copied().unwrap_or(0))
}

/// The saved tunnel keys a client needs (the light it gives).
pub(crate) fn sync_keys() -> impl Iterator<Item = String> { Direction::ALL.into_iter().map(key) }

/// A tunnel taken off: what it gave stops.
pub(crate) fn removed(host: &mut dyn ServerHost, level: LevelRef, end: End, kind: Kind) {
    if kind == Kind::RedstoneTunnel && SIGNALS.lock().unwrap().remove(&end).is_some_and(|v| v > 0)
        && let Some(state) = level.block_state(host, end.pos) {
        let _ = level.update_neighbors(host, end.front(), state, NeighbourUpdate::Neighbours);
    }
    if kind == Kind::LightTunnel { let _ = level.check_light(host, end.pos); }
}

/// `P2PTunnelAttunement`: the tunnel kind an item turns a tunnel into.
fn attunement(host: &dyn Host, stack: &ItemStack) -> Option<Kind> {
    let tags = host.tags();
    [Kind::MeTunnel, Kind::ItemTunnel, Kind::FluidTunnel, Kind::FeTunnel, Kind::RedstoneTunnel, Kind::LightTunnel].into_iter().find(|kind| {
        let tag = format!("ae2:p2p_attunements/{}", kind.id().trim_start_matches("ae2:"));
        Identifier::parse(&tag).ok().and_then(|id| tags.key(&id)).and_then(|tag| tags.is_in_tag(stack.item(), tag)).unwrap_or(false)
    })
}

fn notify(host: &mut dyn ServerHost, player: u128, key: &str) {
    if let Some(p) = host.player(player) { let _ = p.action_bar(host, Text::translate(key, Vec::new())); }
}

/// A right-click on a mounted tunnel: attunement or the Memory Card
/// (`P2PTunnelPart.onUseItemOn`). None when the held item does nothing here.
pub(crate) fn interact(host: &mut dyn ServerHost, click: &BlockClick<'_>, level: LevelRef, entity: BlockEntityRef,
    face: Direction, kind: Kind,
) -> Option<InteractionResult> {
    let stack = click.stack?;
    let player = host.player(click.player)?;
    let id = stack.item().id(host);
    let mut data = entity.data(host)?;
    let end = End::new(click.pos, face);
    let mut tunnel = read(&data, face);
    if id != MEMORY_CARD {
        let new = attunement(host, stack).filter(|&k| k != kind)?;
        if player.may_build(host) != Some(true) { return Some(InteractionResult::Fail); }
        if !retype(host, level, entity, &mut data, end, kind, new, tunnel) {return Some(InteractionResult::Fail);}
        return Some(crate::swing_and_consume(host, click.player, click.hand));
    }
    if click.hand != Hand::Main { return None; }
    if player.may_build(host)!=Some(true) {return Some(InteractionResult::Fail);}
    let mut card = crate::wireless::data(stack);
    if player.is_secondary_use_active(host) == Some(true) {
        // Save: this tunnel becomes the input, with a new frequency if it had none or was an output.
        let reset = tunnel.output || tunnel.freq == 0;
        if reset {
            let seed = level.game_time(host).unwrap_or(0) as u64 ^ (end.pos[0] as u64).rotate_left(21) ^ (end.pos[2] as u64).rotate_left(42) ^ end.pos[1] as u64;
            tunnel.freq = new_frequency(host.dimension(), seed);
        }
        tunnel.output = false;
        write(&mut data, face, tunnel);
        card.clear();
        card.insert(CARD_FREQ.into(), Tag::Short(tunnel.freq as i16));
        card.insert(CARD_TYPE.into(), Tag::String(kind.id().into()));
        if !crate::memory::store(host,click.player,stack,card,Some((entity,data))) {return Some(InteractionResult::Fail);}
        host.block_entity_sync(click.pos);
        notify(host, click.player, if reset { "chat.ae2.ResetSettings" } else { "chat.ae2.SavedSettings" });
        return Some(crate::swing_and_consume(host, click.player, click.hand));
    }
    // Load: take the card's kind and become an output on its frequency.
    let Some(Tag::String(saved)) = card.get(&CARD_TYPE.into()) else {
        notify(host, click.player, "chat.ae2.InvalidMachine");
        return Some(InteractionResult::Consume);
    };
    let Some(new) = saved.to_string().ok().and_then(|id| Kind::from_id(&id)).filter(|k| k.tunnel()) else {
        notify(host, click.player, "chat.ae2.InvalidMachine");
        return Some(InteractionResult::Consume);
    };
    if player.may_build(host) != Some(true) { return Some(InteractionResult::Fail); }
    let freq = short(&card, CARD_FREQ) as u16;
    if freq != 0 && freq != tunnel.freq {
        tunnel.output = true;
        tunnel.freq = freq;
    }
    if !retype(host, level, entity, &mut data, end, kind, new, tunnel) {return Some(InteractionResult::Fail);}
    notify(host, click.player, "chat.ae2.LoadedSettings");
    Some(crate::swing_and_consume(host, click.player, click.hand))
}

#[allow(clippy::too_many_arguments)]
fn retype(host: &mut dyn ServerHost, level: LevelRef, entity: BlockEntityRef, data: &mut Compound, end: End, old: Kind, new: Kind, tunnel: Tunnel) -> bool {
    if old != new {
        crate::cables::set_installed(data, end.face(), new);
    }
    let mut tunnel = tunnel;
    tunnel.power = 0;
    tunnel.light = 0;
    write(data, end.face(), tunnel);
    if entity.replace_data(host, data.clone())!=Ok(true) {return false;}
    if old!=new {removed(host,level,end,old);}
    host.block_entity_sync(end.pos);
    let _ = level.send_block_updated(host, end.pos);
    true
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let card = r.item_key(MEMORY_CARD);
    r.item_part(card, MemoryCard);
}

/// `MemoryCardItem`: sneak-use clears it; its tooltip names the saved tunnel.
struct MemoryCard;

#[mod_api::horizon_part]
impl ItemPart for MemoryCard {
    fn use_item(&self, side: HostSide<'_>, e: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = side else { return None };
        let player = host.player(e.player)?;
        if player.is_secondary_use_active(host) != Some(true) { return None; }
        if e.hand!=Hand::Main || !crate::memory::store(host,e.player,e.stack,Compound::new(),None) {return Some(InteractionResult::Fail);}
        notify(host, e.player, "chat.ae2.SettingCleared");
        Some(InteractionResult::Consume)
    }

    fn tooltip(&self, host: &dyn ClientHost, e: &mut TooltipEvent<'_>) {
        let card = crate::wireless::data(e.stack);
        if let Some(Tag::String(device)) = card.get(&crate::memory::MACHINE.into()) {
            let id=device.to_string().unwrap_or_default().replace(':',".");
            let name=host.translate(&format!("block.{id}")).or_else(||host.translate(&format!("item.{id}"))).unwrap_or(id);
            e.lines.push((Text::literal(name),0xff88daff));
        }
        let Some(Tag::String(kind)) = card.get(&CARD_TYPE.into()) else { return };
        let kind = kind.to_string().unwrap_or_default();
        let name = host.translate(&format!("item.{}", kind.replace(':', "."))).unwrap_or(kind);
        let label = host.translate("exported_setting.ae2.exported_p2p_type").unwrap_or_else(|| "P2P Type".into());
        e.lines.push((Text::literal(format!("{label}: {name}")), 0xffaaaaaa));
        let freq = short(&card, CARD_FREQ) as u16;
        if freq != 0 {
            let label = host.translate("exported_setting.ae2.exported_p2p_frequency").unwrap_or_else(|| "P2P Frequency".into());
            e.lines.push((Text::literal(format!("{label}: {}", format_frequency(freq))), 0xffaaaaaa));
            for (i,color) in colors(freq).into_iter().enumerate() {
                e.lines.push((Text::literal(format!("■ {:X}",(freq >> (12-4*i))&15)),0xff000000|color));
            }
        }
    }
}

// AEColor.mediumVariant, most significant nibble first (P2PHelper).
pub(crate) fn card_colors(stack:&ItemStack)->Option<[u32;4]>{
    let freq=short(&crate::wireless::data(stack),CARD_FREQ) as u16;
    (freq!=0).then(||colors(freq))
}
fn colors(freq:u16) -> [u32;4] {
    const COLORS:[u32;16]=[0xe0e0e0,0xa09fa0,0x6c6b6c,0x272727,0x70e259,0xffe359,0xeca23c,0x7e5c16,0xd73e42,0xff99bb,0xd5719c,0x915dcd,0x3894ff,0x70d2ff,0x2fccb7,0x17b86d];
    std::array::from_fn(|i|COLORS[usize::from((freq >> (12-i*4)) & 15)])
}
pub(crate) fn draw_frequency(draw:&mut dyn BlockEntityDrawContext, freq:u16) {
    if freq==0 {return;}
    for (i,rgb) in colors(freq).into_iter().enumerate() {
        let x=6.+(i%2) as f32*2.;
        let y=8.-(i/2) as f32*2.;
        // Use an atlas sprite bundled with the mod. The client can omit
        // vanilla material names from the mod's sprite lookup.
        let face=CubeFace::new("ae2:block/drive/led_white");
        draw.cube([x,y,-0.125],[x+1.9,y+1.9,0.0],[None,None,Some(face),None,None,None],rgb);
    }
}

/// `Platform.formatFrequency`-like: the frequency as four hex digits.
pub(crate) fn format_frequency(freq: u16) -> String { format!("{:04X}", freq) }


#[cfg(test)]
mod tests {
    use super::*;

    fn member(x: i32, kind: Kind, freq: u16, output: bool) -> Member {
        Member { end: End::new([x, 0, 0], Direction::North), kind, tunnel: Tunnel { freq, output, ..Tunnel::default() } }
    }

    #[test]
    fn one_input_pairs_with_its_kind_of_outputs() {
        let pairs = pair(&[
            member(0, Kind::ItemTunnel, 7, false),
            member(1, Kind::ItemTunnel, 7, true),
            member(2, Kind::FluidTunnel, 7, true),
            member(3, Kind::ItemTunnel, 7, true),
            member(4, Kind::ItemTunnel, 0, true),
            member(5, Kind::FeTunnel, 9, true),
        ]);
        assert_eq!(pairs, vec![Pair { kind: Kind::ItemTunnel, input: End::new([0, 0, 0], Direction::North),
            outputs: vec![End::new([1, 0, 0], Direction::North), End::new([3, 0, 0], Direction::North)] }]);
    }

    #[test]
    fn me_pairs_join_both_fronts() {
        let mut links = Links::default();
        let input = End::new([0, 64, 0], Direction::East);
        let output = End::new([10, 64, 0], Direction::West);
        links.add(pair(&[Member { end: input, kind: Kind::MeTunnel, tunnel: Tunnel { freq: 3, ..Tunnel::default() } },
            Member { end: output, kind: Kind::MeTunnel, tunnel: Tunnel { freq: 3, output: true, ..Tunnel::default() } }]), [3]);
        assert_eq!(links.jumps[&[1, 64, 0]], vec![Jump { near: input, far: output }]);
        assert_eq!(links.jumps[&[9, 64, 0]], vec![Jump { near: output, far: input }]);
        assert_eq!(links.input(output), Some(input));
        assert_eq!(links.outputs(input), &[output]);
        assert!(!links.linked(End::new([5, 64, 0], Direction::Up)));
    }

    #[test]
    fn input_splits_evenly_and_passes_on_refusals() {
        // ResourceHandlerP2PTunnelPart: 10 over 3 outputs is 3 + 1 overflow, then what's refused moves on.
        let mut sent = Vec::new();
        let total = spread(10, 3, |i, send| { sent.push(send); if i == 0 { 1 } else { send } });
        assert_eq!(sent, vec![4, 6, 3]);
        assert_eq!(total, 10);
        assert_eq!(spread(2, 3, |_, send| send), 2);
        assert_eq!(spread(5, 0, |_, send| send), 0);
    }

    #[test]
    fn frequency_colors_follow_hex_order() {
        assert_eq!(colors(0x0a1f), [0xe0e0e0, 0xd5719c, 0xa09fa0, 0x17b86d]);
    }

    #[test]
    fn frequencies_are_new_and_never_zero() {
        let freq = new_frequency("test:none", 12345);
        assert_ne!(freq, 0);
        assert_eq!(format_frequency(0x0a1f), "0A1F");
    }

    #[test]
    fn only_committed_transfers_are_billed_once() {
        let mut host = mod_api::testing::FakeHost::new();
        let end = End::new([2, 64, 3], Direction::North);
        host.level.block_entity(end.pos);
        let server: &mut dyn ServerHost = &mut host;
        let probe = server.transaction(|host, tx| {
            let extracted = transfer(host, tx, end, Kind::ItemTunnel, |_, _| 64);
            Err::<(), _>(extracted)
        });
        assert_eq!(probe, Err(64));
        assert_eq!(take_tax(server, end.pos), 0);

        server.transaction(|host, tx| {
            assert_eq!(transfer(host, tx, end, Kind::ItemTunnel, |_, _| 2), 2);
            let aborted = host.transaction(|host, tx| {
                let moved = transfer(host, tx, end, Kind::FeTunnel, |_, _| 100);
                Err::<(), _>(moved)
            });
            assert_eq!(aborted, Err(100));
            assert_eq!(transfer(host, tx, end, Kind::FluidTunnel, |_, _| 125), 125);
            Ok::<_, ()>(())
        }).unwrap();
        assert_eq!(take_tax(server, end.pos), 75);
        assert_eq!(take_tax(server, end.pos), 0);
    }

    #[test]
    fn taxes_follow_ae2_rates() {
        assert_eq!(transport_tax(Kind::ItemTunnel, 64), 1_600);
        assert_eq!(transport_tax(Kind::FluidTunnel, 1_000), 200);
        assert_eq!(transport_tax(Kind::FeTunnel, 1_000), 12_500);
        assert_eq!(transport_tax(Kind::MeTunnel, 1_000), 0);
    }

    #[test]
    fn tunnel_state_survives_saving() {
        let mut data = Compound::new();
        let tunnel = Tunnel { freq: 0xbeef, output: true, power: 12, light: 3 };
        write(&mut data, Direction::Up, tunnel);
        assert_eq!(read(&data, Direction::Up), tunnel);
        assert_eq!(read(&data, Direction::Down), Tunnel::default());
        clear(&mut data, Direction::Up);
        assert_eq!(read(&data, Direction::Up), Tunnel::default());
    }

    #[test]
    fn a_cable_gives_its_brightest_light_output() {
        let mut data = Compound::new();
        for (face, output, light) in [(Direction::Up, true, 7), (Direction::Down, true, 12), (Direction::North, false, 15)] {
            crate::cables::set_installed(&mut data, face, Kind::LightTunnel);
            write(&mut data, face, Tunnel { freq: 1, output, power: 0, light });
        }
        assert_eq!(light_of(&data), 12);
        crate::cables::set_installed(&mut data, Direction::Down, Kind::RedstoneTunnel);
        assert_eq!(light_of(&data), 7);
    }
}
