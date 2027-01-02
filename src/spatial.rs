//! Spatial storage (`appeng.spatial`): the `ae2_horizon:spatial_storage` level, its
//! plots (`SpatialStoragePlot`, `SpatialStoragePlotManager`) and the spatial
//! storage cells that name a plot (`SpatialStorageCellItem`).
//!
//! The plot registry is a saved level attachment on the storage dimension.

use mod_api::*;
mod journal;
pub(crate) mod panel;
use std::sync::Mutex;

/// `SpatialStorageDimensionIds.WORLD_ID`.
pub(crate) const LEVEL: &str = "ae2_horizon:spatial_storage";
pub(crate) const MATRIX_FRAME: &str = "ae2:matrix_frame";
pub(crate) const PYLON: &str = "ae2:spatial_pylon";
pub(crate) const PORT: &str = "ae2:spatial_io_port";
pub(crate) const ANCHOR: &str = "ae2:spatial_anchor";
/// `SpatialStoragePlot.REGION_SIZE`: each plot owns a 512-block square.
const REGION_SIZE: i32 = 512;
/// `SpatialStoragePlot.MAX_SIZE`.
pub(crate) const MAX_SIZE: i32 = 128;
/// `SpatialStorageCellItem.maxRegion` by tier: the 2³, 16³ and 128³ cells.
pub(crate) const CELLS: [(&str, i32); 3] = [
    ("ae2:spatial_storage_cell_2", 2),
    ("ae2:spatial_storage_cell_16", 16),
    ("ae2:spatial_storage_cell_128", 128),
];

pub(crate) fn max_region(id: &str) -> Option<i32> {
    CELLS.iter().find(|(cell, _)| *cell == id).map(|(_, size)| *size)
}

/// `SpatialStoragePlot.getOrigin`: the plot's lowest corner. The two low bits
/// pick the quadrant; the rest spread plots outwards in 512-block regions.
pub(crate) fn plot_origin(id: i32) -> [i32; 3] {
    let sign_bits = id & 0b11;
    let mut offset_bits = id >> 2;
    let mut offset_scale = 1;
    let mut x = REGION_SIZE / 2;
    let mut z = REGION_SIZE / 2;
    while offset_bits != 0 {
        x += REGION_SIZE * offset_scale * (offset_bits & 0b01);
        z += REGION_SIZE * offset_scale * (offset_bits >> 1 & 0b01);
        offset_bits >>= 2;
        offset_scale <<= 1;
    }
    if sign_bits & 0b01 != 0 { z = -z; }
    if sign_bits & 0b10 != 0 { x = -x; }
    [x - 64, 64, z - 64]
}

/// A plot size is valid between 1 and `MAX_SIZE` on every axis (`SpatialStoragePlot`'s constructor).
pub(crate) fn valid_size(size: [i32; 3]) -> bool {
    size.iter().all(|&s| (1..=MAX_SIZE).contains(&s))
}

/// The settings of the storage level (`SpatialStorageChunkGenerator`, the
/// `ae2:spatial_storage` dimension type): an empty, dark level.
pub(crate) fn dimension_settings() -> DimensionSettings {
    DimensionSettings {
        min_y: 0,
        height: 256,
        logical_height: 256,
        has_skylight: false,
        has_ceiling: false,
        generator: FLAT_GENERATOR.to_owned(),
        flat: FlatGenerator { layers: Vec::new(), ..FlatGenerator::default() },
        ..DimensionSettings::default()
    }
}

// --- plots and cells --------------------------------------------------------

/// `AEComponents.SPATIAL_PLOT_INFO`: the plot a cell holds and its size.
const PLOT: &str = "ae2:spatial_plot";

/// The plot id and size written on a cell, if it was used.
pub(crate) fn plot_info(stack: &ItemStack) -> Option<(i32, [i32; 3])> {
    let Some(Tag::Compound(plot)) = crate::wireless::data(stack).get(&PLOT.into()).cloned() else { return None };
    let int = |k: &str| match plot.get(&k.into()) { Some(Tag::Int(n)) => Some(*n), _ => None };
    Some((int("id")?, [int("x")?, int("y")?, int("z")?]))
}

fn with_plot(mut stack: ItemStack, id: i32, size: [i32; 3]) -> Option<ItemStack> {
    let mut data = crate::wireless::data(&stack);
    let plot: Compound = [("id".into(), Tag::Int(id)), ("x".into(), Tag::Int(size[0])), ("y".into(), Tag::Int(size[1])), ("z".into(), Tag::Int(size[2]))].into();
    data.insert(PLOT.into(), Tag::Compound(plot));
    crate::wireless::save(&mut stack, data).then_some(stack)
}

/// `SpatialStorageWorldData`: the plots handed out, kept on the storage level.
static PLOTS: AttachmentType<Compound> = AttachmentType {
    namespace: "ae2",
    name: "spatial_storage_plots",
    default: Compound::new,
    codec: Some(AttachmentCodec { encode: |data| Ok(data.clone()), decode: |data| Ok(data.clone()) }),
    copy_on_death: false,
    sync: false,
};

/// The sizes of the plots handed out, by id; only read in the storage level's own tick.
fn plots(host: &mut dyn ServerHost) -> Option<Compound> { PLOTS.get(host, Holder::Level).ok() }

fn plot_size(plots: &Compound, id: i32) -> Option<[i32; 3]> {
    match plots.get(&id.to_string().as_str().into()) { Some(Tag::IntArray(s)) if s.len() == 3 => Some([s[0], s[1], s[2]]), _ => None }
}

/// `SpatialStorageWorldData.allocatePlot`: the next id never handed out.
#[cfg(test)]
pub(crate) fn next_plot_id(plots: &Compound) -> i32 {
    match plots.get(&"next".into()) { Some(Tag::Int(n)) => *n, _ => 0 }
}

struct Cell(i32);

#[mod_api::horizon_part]
impl ItemPart for Cell {
    /// `SpatialStorageCellItem.appendHoverText`.
    fn tooltip(&self, host: &dyn ClientHost, e: &mut TooltipEvent<'_>) {
        let line = |key: &str, args: &[String]| {
            let mut text = host.translate(key).unwrap_or_else(|| key.to_owned());
            for a in args { text = text.replacen("%d", a, 1).replacen("%s", a, 1); }
            text
        };
        match plot_info(e.stack) {
            None => {
                e.lines.push((Text::literal(line("gui.ae2.Unformatted", &[])), 0xffaaaaaa));
                let n = self.0.to_string();
                e.lines.push((Text::literal(line("gui.ae2.SpatialCapacity", &[n.clone(), n.clone(), n])), 0xffaaaaaa));
            }
            Some((id, size)) => {
                e.lines.push((Text::literal(line("gui.ae2.SerialNumber", &[format!("SP-{id:04}")])), 0xffaaaaaa));
                e.lines.push((Text::literal(line("gui.ae2.StoredSize", &size.map(|s| s.to_string()))), 0xffaaaaaa));
            }
        }
    }
}

// --- registration -----------------------------------------------------------

pub(crate) fn register(r: &mut dyn Registrar) {
    r.register_dimension("spatial_storage", dimension_settings());
    let _ = TICKETS.set(r.register_ticket_controller("spatial",false));
    for (id, size) in CELLS {
        let key = r.item_key(id);
        r.item_part(key, Cell(size));
    }
    let cells: Vec<ItemKey> = CELLS.iter().map(|(id, _)| r.item_key(id)).collect();
    let port = r.block_key(PORT);
    let be = r.block_entity_type(PORT).blocks(&[PORT]).build();
    r.block_entity_part(&be, Port { cells: cells.clone() }).expect("register Spatial IO Port");
    r.menu_part(PORT, Port { cells });
    r.block_container(&port, ModContainer { slots: 2, faces: std::array::from_fn(|_| vec![0, 1]), inputs: vec![0], outputs: vec![1], menu: Some(PORT.into()) });
    panel::register(r);
    let _=ANCHOR_FX.set(r.particle_key(crate::quartz_glass::PARTICLE));
    let anchor = r.block_entity_type(ANCHOR).blocks(&[ANCHOR]).build();
    r.block_entity_part(&anchor, Anchor).expect("register Spatial Anchor");
    for id in [PORT, ANCHOR] {
        let key = r.block_key(id);
        r.block_part(key, Facing);
    }
}

pub(crate) fn reset() {
    journal::reset();
    QUEUE.lock().unwrap().clear();
    *ACTIVE.lock().unwrap() = None;
    STATUS.lock().unwrap().clear();
    STATS.lock().unwrap().clear();
    LAST.lock().unwrap().clear();
    ANCHORS.lock().unwrap().clear();
    ANCHOR_UPDATES.lock().unwrap().clear();
    HELD.lock().unwrap().clear();
}

struct Facing;

#[mod_api::horizon_part]
impl BlockPart for Facing {
    fn use_without_item(&self, h:&mut dyn ServerHost, e:&mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        anchor_status(h,e.click)
    }

    fn use_item_on(&self, h:&mut dyn ServerHost, e:&mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        anchor_status(h,e.click)
    }

    /// `SpatialAnchorBlock`/`SpatialIOPortBlock`: face the player.
    fn state_for_placement(&self, level: &dyn LevelHost, e: &mut StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let side = crate::placement::drive_orientation(crate::placement::angles(e.context.source).0, 0.).0;
        Some(level.state_with_property(e.state, "facing", crate::placement::face_name(side)))
    }
}

// --- Spatial IO Port --------------------------------------------------------

const HIGH: &str = "ae2_high";

/// A transition waiting for its chunks (`SpatialIOPortBlockEntity.transition`).
#[derive(Clone)]
struct Request { bootstrap: bool, operation:u128, age:u32, clear: Option<(Pos,Pos)>, dimension: String, pos: [i32; 3], ticks: u32, forced: Vec<(String, [i32; 2])> }

static STATUS: Mutex<std::collections::BTreeMap<(String, Pos), &'static str>> = Mutex::new(std::collections::BTreeMap::new());

fn status(request: &Request, stage: &'static str) {
    STATUS.lock().unwrap().insert((request.dimension.clone(),request.pos),stage);
    crate::api::spatial_stage(&request.dimension,request.pos,request.operation,stage);
}

static TICKETS: std::sync::OnceLock<TicketController> = std::sync::OnceLock::new();
static QUEUE: Mutex<Vec<Request>> = Mutex::new(Vec::new());
/// How long a transition waits for its chunks to load, in ticks.
const WAIT: u32 = 200;

struct Port { cells: Vec<ItemKey> }

#[mod_api::horizon_part]
impl BlockPart for Port {}

#[mod_api::horizon_part]
impl MenuPart for Port {
    fn menu_slot_rules(&self, _: &dyn Host, e: &mut MenuSlotRulesEvent<'_>) {
        if e.container != MenuContainer::Main { return; }
        e.max_stack = 1;
        e.may_place &= e.slot == 0 && self.cells.contains(&e.stack.item());
    }
}

/// Split an AE amount into two ints for the menu data.
fn split(v: i64) -> [i32; 2] { [(v >> 31) as i32, (v & 0x7fff_ffff) as i32] }
fn join(hi: i32, lo: i32) -> i64 { (i64::from(hi) << 31) | i64::from(lo) }

#[mod_api::horizon_part]
impl BlockEntityPart for Port {
    fn can_place_item(&self, e: &mut CanPlaceItemEvent<'_>) -> Option<bool> { Some(e.slot == 0 && self.cells.contains(&e.stack.item())) }
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) { e.ticks = true; }

    /// `updateRedstoneState`: a rising edge queues a transition.
    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let Some(level) = host.level(host.dimension()) else { return };
        let high = level.has_neighbor_signal(host, e.pos);
        if let Some(stage) = STATUS.lock().unwrap().remove(&(host.dimension().to_owned(), e.pos)) {
            e.entity.nbt.insert("ae2_spatial_status".into(),Tag::String(stage.into()));
            *e.reply = BlockEntityTickReply::Changed;
        }
        let was = matches!(e.entity.nbt.get(&HIGH.into()), Some(Tag::Int(1)));
        if high != was {
            e.entity.nbt.insert(HIGH.into(), Tag::Int(i32::from(high)));
            *e.reply = BlockEntityTickReply::Changed;
            let ready = e.entity.items.first().and_then(Option::as_ref).is_some()
                && e.entity.items.get(1).and_then(Option::as_ref).is_none();
            if high && ready && host.dimension()!=LEVEL {
                let dimension = host.dimension().to_owned();
                let mut queue = QUEUE.lock().unwrap();
                if !queue.iter().any(|r| r.dimension == dimension && r.pos == e.pos) {
                    let forced = Vec::new();
                    e.entity.nbt.insert("ae2_spatial_status".into(),Tag::String("queued".into()));
                    let operation = {
                        static SERIAL: Mutex<u128> = Mutex::new(0);
                        let mut id = SERIAL.lock().unwrap();
                        *id += 1;
                        *id
                    };
                    queue.push(Request { bootstrap:false, operation, age:0, clear: None, dimension, pos: e.pos, ticks: 0, forced });
                }
            }
        }
        // The screen's numbers, once a second (`SpatialIOPortMenu.broadcastChanges`).
        if level.game_time(host).is_some_and(|t| t % 20 == 0) {
            STATS.lock().unwrap().push((host.dimension().to_owned(), e.pos));
        }
        if let Some(data) = LAST.lock().unwrap().remove(&(host.dimension().to_owned(), e.pos)) && e.entity.data != data {
            e.entity.data = data;
            *e.reply = BlockEntityTickReply::Changed;
        }
    }

    fn screen(&self, _: &dyn Host, _: &mut ScreenEvent<'_>) -> Option<Screen> {
        let slots = vec![crate::screen_slot([52.0, 48.0]), crate::screen_slot([113.0, 48.0])];
        Some(Screen { width: 176.0, height: 199.0, slots, inventory_x: 8.0, inventory_y: 117.0, own_background: true, own_labels: true, ..Screen::default() })
    }

    /// `SpatialIOPortScreen.updateBeforeRender`.
    fn screen_draw(&self, host: &dyn ClientHost, e: &mut ScreenDrawEvent<'_>) {
        let [x, y] = e.origin;
        e.draw.sprite("ae2:gui/spatialio", [0.0, 0.0, 176.0, 199.0], [x, y, 176.0, 199.0], crate::terminal_ui::tint());
        crate::upgrades::label(host, e.draw, "gui.ae2.SpatialIOPort", [x + 8.0, y + 6.0]);
        crate::upgrades::label(host, e.draw, "container.inventory", [x + 8.0, y + 105.0]);
        let d = |i: usize| e.data.get(i).copied().unwrap_or(0);
        let fmt = |key: &str, args: &[String]| {
            let mut text = host.translate(key).unwrap_or_else(|| key.to_owned());
            for a in args { text = text.replacen("%s", a, 1); }
            text.replace("%%", "%")
        };
        let power = |v: i64| if v >= 1 << 60 { "∞ AE".into() } else { format!("{v} AE") };
        let lines = [
            (21.0, fmt("gui.ae2.StoredPower", &[power(join(d(0), d(1)))])),
            (31.0, fmt("gui.ae2.MaxPower", &[power(join(d(2), d(3)))])),
            (73.0, fmt("gui.ae2.RequiredPower", &[power(join(d(4), d(5)))])),
            (83.0, fmt("gui.ae2.Efficiency", &[format!("{:.2}", f64::from(d(6)) / 100.0)])),
            (93.0, if d(7) > 0 { fmt("gui.ae2.SCSSize", &[d(7).to_string(), d(8).to_string(), d(9).to_string()]) } else { fmt("gui.ae2.SCSInvalid", &[]) }),
        ];
        for (top, text) in lines { e.draw.text(&text, [x + 13.0, y + top], crate::terminal_ui::ink(), false); }
    }
}

/// Ports whose screen numbers are due, and the numbers computed for them.
static STATS: Mutex<Vec<(String, [i32; 3])>> = Mutex::new(Vec::new());
static LAST: Mutex<std::collections::BTreeMap<(String, [i32; 3]), Vec<i32>>> = Mutex::new(std::collections::BTreeMap::new());

/// The level tick: the screens' numbers for this level's ports, and, in the
/// storage level's own tick, the waiting transitions.
pub(crate) fn tick(host: &mut dyn ServerHost, level: LevelRef) {
    let dimension = host.dimension().to_owned();
    let due: Vec<_> = { let mut s = STATS.lock().unwrap(); let (mine, rest) = s.drain(..).partition(|(d, _)| *d == dimension); *s = rest; mine };
    for (_, pos) in due {
        let mut data = vec![0; 10];
        if let Some(grid) = crate::power::spatial_network(host, level, pos) {
            let [a, b] = split(grid.storage.energy(host).min(1 << 60));
            let [c, d] = split(grid.storage.capacity_ae(host).min(1 << 60));
            data[..4].copy_from_slice(&[a, b, c, d]);
            if let Some(region) = grid.region {
                let [e, f] = split(region.power);
                data[4] = e; data[5] = f;
                data[6] = (region.efficiency * 10_000.0) as i32;
                if region.valid { data[7..10].copy_from_slice(&region.inner_size()); }
            }
        }
        LAST.lock().unwrap().insert((dimension.clone(), pos), data);
    }
    if !journal::ready(host,level){
        for req in std::mem::take(&mut *QUEUE.lock().unwrap()){
            status(&req,"journal_locked");release(host,&req);
        }
        return;
    }
    advance(host,level);
    if dimension == LEVEL {
        run_queue(host, level);
    } else {
        // Entity queries on a parked dimension return None. Check the source
        // on its own tick and bind the check to the exact capture bounds.
        let requests = std::mem::take(&mut *QUEUE.lock().unwrap());
        let mut keep = Vec::new();
        for mut r in requests {
            if r.dimension == dimension && r.ticks <= WAIT {
                let region = crate::power::spatial_network(host, level, r.pos).and_then(|grid| {
                    let area = grid.region.filter(|a| a.valid && fits(a.inner_size(),MAX_SIZE))?;
                    if !outside(&grid.nodes,area) || grid.storage.energy(host)<area.power {
                        return None;
                    }
                    Some(area)
                });
                let clear = region.filter(|r| native(&dimension) || clear_box(host,level,r.min.map(|v|v+1),r.inner_size()));
                if let Some(area) = clear {
                    if r.clear.is_some_and(|bounds| bounds != (area.min,area.max)) {
                        release(host,&r);
                        status(&r,"bounds_changed");
                        continue;
                    }
                    if r.clear.is_none() && r.age == 0 {
                        let mut chunks = chunks_of(area.min,area.max);
                        chunks.push([r.pos[0].div_euclid(16),r.pos[2].div_euclid(16)]);
                        chunks.sort_unstable();
                        chunks.dedup();
                        for pos in chunks {
                            if let (Some(c),Some(&tickets)) = (level.chunk_ref(host,pos),TICKETS.get())
                                && c.set_transient_forced(host,tickets,r.operation,true,false) {
                                r.forced.push((dimension.clone(),pos));
                            }
                        }
                    }
                    // Opening an unvisited dimension synchronously can exceed
                    // the Wasm tick budget. Let the server resolve it next tick,
                    // then take the transient ticket once the level exists.
                    if r.clear.is_none() && host.level(LEVEL).is_none() {
                        if r.age == 0 {
                            schedule_open(host);
                        }
                        if r.age >= WAIT {
                            release(host, &r);
                            status(&r, "timeout");
                            continue;
                        }
                        r.age += 1;
                        keep.push(r);
                        continue;
                    }
                    if r.clear.is_none() {
                        r.age = 0;
                        let wake = host.level(LEVEL).and_then(|l| l.chunk_ref(host,[0,0]));
                        if let (Some(c),Some(&tickets)) = (wake,TICKETS.get()) {
                            if c.set_transient_forced(host,tickets,r.operation,true,false) {
                                r.forced.push((LEVEL.to_owned(),[0,0]));
                            }
                        }
                    }
                    // An unopened dimension may have no chunk handle. Run a
                    // fixed command only for AE2's own bootstrap chunk, and
                    // remember ownership only if it changed the forced set.
                    if r.age == 6 && r.ticks == 0 {
                        r.bootstrap = host.commands().run_command(
                            "execute in ae2_horizon:spatial_storage run forceload add 0 0");
                    }
                    r.age += 1;
                    if r.age>WAIT {
                        release(host,&r);
                        status(&r,"timeout");
                        continue;
                    }
                    r.clear = Some((area.min, area.max));
                } else {
                    release(host,&r);
                    status(&r, "source_busy");
                    continue;
                }
            }
            keep.push(r);
        }
        QUEUE.lock().unwrap().extend(keep);
    }
}

fn schedule_open(host: &mut dyn ServerHost) {
    host.commands().run_command("schedule function ae2:open_spatial_storage 1t replace");
}

fn chunks_of(min: [i32; 3], max: [i32; 3]) -> Vec<[i32; 2]> {
    let mut out = Vec::new();
    for cx in min[0].div_euclid(16)..=max[0].div_euclid(16) {
        for cz in min[2].div_euclid(16)..=max[2].div_euclid(16) { out.push([cx, cz]); }
    }
    out
}

fn release(host: &mut dyn ServerHost, request: &Request) {
    if request.bootstrap {
        host.commands().run_command("execute in ae2_horizon:spatial_storage run forceload remove 0 0");
    }
    let Some(&tickets)=TICKETS.get() else {return;};
    for (dimension, chunk) in &request.forced {
        if let Some(c) = host.level(dimension).and_then(|l| l.chunk_ref(host, *chunk)) { c.set_transient_forced(host,tickets,request.operation,false,false); }
    }
}

fn run_queue(host: &mut dyn ServerHost, storage: LevelRef) {
    if ACTIVE.lock().unwrap().is_some() { return; }
    let requests: Vec<Request> = std::mem::take(&mut *QUEUE.lock().unwrap());
    let mut keep = Vec::new();
    for mut request in requests {
        if ACTIVE.lock().unwrap().is_some() || request.clear.is_none() { keep.push(request); continue; }
        match step(host, storage, &mut request) {
            Step::Staged => {}
            Step::Wait if request.ticks < WAIT => { request.ticks += 1; keep.push(request); }
            _ => release(host, &request),
        }
    }
    QUEUE.lock().unwrap().extend(keep);
}

enum Step { Wait, Done, Staged }

// Stage the frame in its own level. Native exchanges run on the global
// server tick. The fallback commits on the source tick.
// Keep one transfer in flight to prevent a second cell seeing a partial plot.
static ACTIVE: Mutex<Option<Transition>> = Mutex::new(None);

struct Transition {
    request: Request,
    input: ItemStack,
    output: ItemStack,
    original_table: Option<Compound>,
    plot: Swap,
    source: Swap,
    phase: Phase,
}

impl Transition {
    fn undo_plot(&self, host: &mut dyn ServerHost) -> bool {
        self.plot.rollback(host) && self.original_table.as_ref().is_none_or(|table|
            PLOTS.set(host,Holder::Level,table.clone()).is_ok())
    }
}

enum Phase { Plot, Exchange, Source, UndoSource, UndoPlot, Recover(bool) }

// The global server callback acts in the overworld. Other dimensions
// need their home tick for charging and use the original block-only path.
fn native(dim: &str) -> bool { dim == "minecraft:overworld" }

pub(crate) fn exchange_pending(host: &mut dyn ServerHost) {
    let mut job = {
        let mut active = ACTIVE.lock().unwrap();
        if !matches!(active.as_ref().map(|j| &j.phase), Some(Phase::Exchange)) { return; }
        active.take().unwrap()
    };
    let r = &job.request;
    let mut rollback_failed = false;
    let outcome = (|| -> Result<(), RegionExchangeError> {
        use RegionExchangeError as E;
        let fail = E::Unsupported;
        if host.dimension() != r.dimension { return Err(fail); }
        let home = host.level(&r.dimension).ok_or(E::Stale)?;
        let plot = host.level(LEVEL).ok_or(E::Stale)?;
        let (id, size) = plot_info(&job.output).ok_or(fail)?;
        let dest = plot_origin(id);
        let grid = crate::power::spatial_network(host,home,r.pos).ok_or(fail)?;
        let area = grid.region.filter(|a|a.valid && Some((a.min,a.max))==r.clear).ok_or(fail)?;
        let src = area.min.map(|v| v+1);
        let port = host.block_entity(home,r.pos).ok_or(fail)?;
        if !outside(&grid.nodes,area) || grid.storage.energy(host)<area.power
            || port.item_slot(host,0).ok().flatten().as_ref()!=Some(&job.input)
            || port.item_slot(host,1).ok()!=Some(None)
            || !job.plot.changes[..job.plot.written].iter().all(|c|journal::matches(host,c,true))
        { return Err(fail); }
        // Re-scan even equal pairs: a protected block could have been
        // introduced after writing the recovery record.
        let frame = host.block_key(MATRIX_FRAME).and_then(|k|host.block_state_default(k)).ok_or(fail)?;
        let check = Swap::plan(host,home,src,plot,dest,size,frame,job.original_table.is_some()).ok_or(fail)?;
        let mut a = job.source.changes.iter();
        let mut b = job.plot.changes[job.plot.written..].iter();
        for change in check.changes {
            let expected = if change.level==home { a.next() } else { b.next() };
            if expected.is_none_or(|old|old.pos!=change.pos || old.before!=change.before || old.after!=change.after) {
                return Err(fail);
            }
        }
        if a.next().is_some() || b.next().is_some() {return Err(fail);}
        if job.original_table.is_some() && plot.region_occupied(host,dest,size)? { return Err(E::Occupied); }
        home.exchange_region(host,src,plot,dest,size)?;
        let paid: Result<(),()> = host.transaction(|h,tx| {
            if port.item_slot(h,0).ok().flatten().as_ref()!=Some(&job.input)
                || port.item_slot(h,1).ok()!=Some(None)
                || !grid.storage.pay_ae(h,tx,area.power)
                || port.set_item_slot(h,tx,0,None)!=Ok(true)
                || port.set_item_slot(h,tx,1,Some(job.output.clone()))!=Ok(true) { return Err(()); }
            Ok(())
        });
        if paid.is_err() {
            // Never replay individual blocks over entities or pending ticks.
            if home.exchange_region(host,src,plot,dest,size).is_err() {
                rollback_failed = true;
                return Err(E::IdentityConflict);
            }
            return Err(fail);
        }
        Ok(())
    })();
    match outcome {
        Ok(()) => {
            job.source.written=job.source.changes.len();
            job.source.notify(host);
            status(r,"complete"); journal::finish(host,r); release(host,r); return;
        }
        Err(_) if rollback_failed => {journal::conflict(host,r);return;}
        Err(RegionExchangeError::NotLoaded | RegionExchangeError::Busy) if r.age < WAIT => {
            job.request.age+=1;
        }
        Err(err) => { status(r,match err {RegionExchangeError::Occupied=>"occupied", RegionExchangeError::Unsupported=>"unsupported", _=>"exchange_refused"}); job.phase=Phase::UndoPlot; }
    }
    *ACTIVE.lock().unwrap()=Some(job);
}

fn advance(host: &mut dyn ServerHost, current: LevelRef) {
    let Some(mut job) = ACTIVE.lock().unwrap().take() else { return; };
    let r = &job.request;
    let mut keep = true;
    match job.phase {
        Phase::Recover(committed) if host.dimension()==LEVEL=>{
            if r.forced.iter().any(|(dim,p)|host.level(dim).and_then(|l|l.chunk_ref(host,*p)).is_none_or(|ch|!ch.loaded(host))){
                job.request.age+=1;
                if job.request.age>=WAIT{journal::conflict(host,&job.request);return;}
            }else{
                let valid=host.level(&r.dimension).and_then(|l|host.block_entity(l,r.pos)).is_some_and(|port|{
                    let expected=if committed{(None,Some(job.output.clone()))}else{(Some(job.input.clone()),None)};
                    (port.item_slot(host,0).ok(),port.item_slot(host,1).ok())==(Some(expected.0),Some(expected.1))
                });
                let restored=job.source.changes.iter().all(|c|journal::matches(host,c,committed));
                let safe=job.plot.changes.iter().all(|c|journal::matches(host,c,true)||(!committed&&journal::matches(host,c,false)));
                let Some((id,size))=plot_info(&job.output) else{journal::conflict(host,r);return;};
                let table_ok=plots(host).is_some_and(|t|journal::registry_matches(&t,job.original_table.as_ref(),id,size,committed));
                if !(valid&&restored&&safe&&table_ok&&clear_box(host,current,plot_origin(id),size)){
                    journal::conflict(host,r);return;
                }
                if committed {
                    status(r,"recovered_commit");journal::finish(host,r);release(host,r);keep=false;
                }else{
                    // Revalidate the input and source on each retry, on the same tick as the undo.
                    job.plot.written=job.plot.changes.len();
                    if job.undo_plot(host) {
                        status(r,"rolled_back");
                        journal::finish(host,r);
                        release(host,r);
                        keep=false;
                    }
                }
            }
        }
        Phase::Plot if host.dimension()==LEVEL=>{
            let staged=host.transaction(|host,_|{
                let (id,size)=plot_info(&job.output).ok_or(())?;
                let limit = if native(&r.dimension) {
                    // The shell is outside the exchange. The two interiors must
                    // remain untouched until the server takes both regions.
                    job.plot.changes.len().checked_sub(job.source.changes.len()).ok_or(())?
                } else {
                    if !clear_box(host,current,plot_origin(id),size){return Err(());}
                    job.plot.changes.len()
                };
                if !journal::batch(host,&mut job.plot,limit)?{return Ok(false);}
                if let Some(mut table)=job.original_table.clone(){
                    table.insert(id.to_string().as_str().into(),Tag::IntArray(size.to_vec()));
                    table.insert("next".into(),Tag::Int(id.checked_add(1).ok_or(())?));
                    PLOTS.set(host,Holder::Level,table).map_err(|_|())?;
                }
                Ok(true)
            });
            match staged{
                Ok(true)=>{status(r,"checking_source");job.phase=if native(&r.dimension) { Phase::Exchange } else { Phase::Source };}
                Ok(false)=>status(r,"writing_plot"),
                Err(())=>job.phase=Phase::UndoPlot,
            }
        }
        Phase::Source if host.dimension() == r.dimension => {
            let result = host.transaction(|host,tx| {
                let port = host.block_entity(current,r.pos).ok_or(())?;
                let cell = port.item_slot(host,0).map_err(|_| ())?.ok_or(())?;
                if cell.item() != job.input.item() || cell.count()!=1 || !cell.same_components(&job.input)
                    || port.item_slot(host,1).map_err(|_| ())?.is_some() { return Err(()); }
                let grid = crate::power::spatial_network(host,current,r.pos).ok_or(())?;
                let area = grid.region.filter(|area| area.valid && Some((area.min,area.max))==r.clear).ok_or(())?;
                if !outside(&grid.nodes,area) || grid.storage.energy(host)<area.power
                    || !clear_box(host,current,area.min.map(|x|x+1),area.inner_size()) {return Err(());}
                if !job.source.unchanged(host) || !job.plot.matches_after(host) { return Err(()); }
                status(r,"writing_source");
                job.source.apply(host)?;
                status(r,"paying");
                if !grid.storage.pay_ae(host,tx,area.power) {return Err(());}
                status(r,"moving_cell");
                if port.set_item_slot(host,tx,0,None)!=Ok(true)
                    || port.set_item_slot(host,tx,1,Some(job.output.clone()))!=Ok(true) {return Err(());}
                Ok(())
            });
            if result.is_ok() {
                status(r,"complete");
                journal::finish(host,r);
                job.source.notify(host);
                release(host,&r);
                keep=false;
            } else if job.source.rollback(host) {
                job.phase=Phase::UndoPlot;
            } else {
                job.phase=Phase::UndoSource;
            }
        }
        Phase::UndoSource if host.dimension() == r.dimension => {
            if job.source.rollback(host) { job.phase=Phase::UndoPlot; }
        }
        Phase::UndoPlot if host.dimension() == LEVEL => {
            let Some((id,size))=plot_info(&job.output) else{journal::conflict(host,r);return;};
            if !plots(host).is_some_and(|t|journal::registry_matches(&t,job.original_table.as_ref(),id,size,false))
                || !job.plot.changes[..job.plot.written].iter().all(|c|journal::matches(host,c,true)||journal::matches(host,c,false)){
                journal::conflict(host,r);return;
            }
            if job.undo_plot(host) {
                status(r,"rolled_back");
                journal::finish(host,r);
                release(host,&r);
                keep=false;
            }
        }
        _ => {}
    }
    if keep { *ACTIVE.lock().unwrap()=Some(job); }
}

impl Swap {
    fn unchanged(&self,host:&dyn Host)->bool {
        self.changes.iter().all(|c| Image::read(host,c.level,c.pos).as_ref()==Some(&c.before))
    }
    fn matches_after(&self,host:&dyn Host)->bool {
        self.changes.iter().all(|c|journal::matches(host,c,true))
    }
}

/// One try at a queued transition (`SpatialIOPortBlockEntity.transition`,
/// `SpatialStorageCellItem.doSpatialTransition`).
fn step(host: &mut dyn ServerHost, storage: LevelRef, request: &mut Request) -> Step {
    status(request,"port");
    let Some(level) = host.level(&request.dimension) else { return Step::Done };
    let Some(port) = host.block_entity(level, request.pos) else { return Step::Done };
    let (Ok(Some(cell)), Ok(None)) = (port.item_slot(host, 0), port.item_slot(host, 1)) else { return Step::Done };
    let Some(max) = max_region(&cell.item().id(host)) else { return Step::Done };
    // Capability lookups (including non-creative batteries) only work on
    // their home tick. Use checked bounds here, revalidate before charging.
    let Some((min,max_corner)) = request.clear else {return Step::Wait;};
    let size = std::array::from_fn(|i| max_corner[i]-min[i]-1);
    status(request,"cell_size");
    if !native(&request.dimension) && size.iter().product::<i32>() > 8192 { return Step::Done; }
    if !fits(size, max) || request.dimension == LEVEL || cell.count() != 1 { return Step::Done; }
    status(request,"plot_registry");
    let Some(table) = plots(host) else { return Step::Done };
    let known = plot_info(&cell);
    if known.is_none() && crate::wireless::data(&cell).contains_key(&PLOT.into()) { return Step::Done; }
    let Some(id) = select_plot(&table,known,size) else { return Step::Done };
    let origin = plot_origin(id);
    let src_min: [i32; 3] = min.map(|n|n+1);
    let src_max: [i32; 3] = std::array::from_fn(|i| src_min[i] + size[i] - 1);
    let dst_max: [i32; 3] = std::array::from_fn(|i| origin[i] + size[i] - 1);
    // Load both sides first (`loadEntityChunksSynchronously`); the frame is one block wider.
    let wanted: Vec<(String, [i32; 2])> = chunks_of(src_min, src_max).into_iter().map(|c| (request.dimension.clone(), c))
        .chain(chunks_of(origin.map(|v| v - 1), dst_max.map(|v| v + 1)).into_iter().map(|c| (LEVEL.to_owned(), c))).collect();
    status(request,"loading_chunks");
    let mut ready = true;
    for (dimension, chunk) in &wanted {
        let Some(l) = host.level(dimension) else { return Step::Done };
        let Some(c) = l.chunk_ref(host, *chunk) else { return Step::Done };
        if dimension == LEVEL && !request.forced.contains(&(dimension.clone(), *chunk)) {
            let Some(&tickets)=TICKETS.get() else {return Step::Done;};
            if !c.set_transient_forced(host,tickets,request.operation,true,false) {return Step::Done;}
            request.forced.push((dimension.clone(),*chunk));
        }
        if !c.loaded(host) { ready=false; }
    }
    if !ready { return Step::Wait; }
    if !native(&request.dimension) && !clear_box(host,storage,origin,size) { status(request,"plot_busy"); return Step::Done; }
    let Some(frame) = host.block_key(MATRIX_FRAME).and_then(|k| host.block_state_default(k)) else { return Step::Done };
    let Some(output) = with_plot(cell.clone(), id, size) else { return Step::Done };
    let Some(mut swap) = Swap::plan(host,level,src_min,storage,origin,size,frame,known.is_none())
        else { status(request,"invalid_blocks"); return Step::Done };
    let mut source = Swap::default();
    (source.changes,swap.changes) = swap.changes.into_iter().partition(|c| c.level==level);
    let original_table = known.is_none().then(||table.clone());
    let job=Transition{request:request.clone(),input:cell,output,original_table,plot:swap,source,phase:Phase::Plot};
    if journal::prepare(host,&job).is_none(){
        status(request,"journal_unavailable");
        return Step::Done;
    }
    status(request,"writing_plot");
    *ACTIVE.lock().unwrap()=Some(job);
    Step::Staged
}

/// Every block on the faces of the box from `min` to `max` (`transverseEdges`).
pub(crate) fn shell(min: [i32; 3], max: [i32; 3]) -> Vec<[i32; 3]> {
    let mut out = Vec::new();
    for x in min[0]..=max[0] { for y in min[1]..=max[1] { for z in min[2]..=max[2] {
        if x == min[0] || x == max[0] || y == min[1] || y == max[1] || z == min[2] || z == max[2] { out.push([x, y, z]); }
    } } }
    out
}

// The SDK journals energy, slots and block entity payloads, but not block states
// or level changes. Read both sides before the first write and keep an undo list.
type Pos = [i32; 3];
// Allow longer sparse regions without increasing the synchronous write budget.
const MAX_VOLUME: i32 = 32_768;
const MAX_SWAPS: usize = 4096; // journal budget, independent of the SDK box limit

fn outside(nodes: &[Pos], region: Region) -> bool {
    !nodes.iter().any(|p| (0..3).all(|i| region.min[i] < p[i] && p[i] < region.max[i]))
}

fn fits(size: Pos, tier: i32) -> bool {
    valid_size(size) && size.iter().all(|&s| s <= tier) && size.iter().product::<i32>() <= MAX_VOLUME
}

fn select_plot(table: &Compound, existing: Option<(i32, Pos)>, size: Pos) -> Option<i32> {
    let id = match existing {
        Some((id, saved)) if saved == size && plot_size(table, id) == Some(size) => id,
        Some(_) => return None,
        None => {
            let next = match table.get(&"next".into()) {
                None if table.is_empty() => 0,
                Some(Tag::Int(n)) => *n,
                _ => return None,
            };
            if table.contains_key(&next.to_string().as_str().into()) { return None; }
            next
        }
    };
    (0..i32::MAX).contains(&id).then_some(id)
}

#[derive(Clone, PartialEq)]
struct Image { state: BlockState, data: Option<Compound> }

impl Image {
    fn read(host: &dyn Host, level: LevelRef, pos: Pos) -> Option<Self> {
        let state = level.block_state(host, pos)?;
        let data = if host.block_states().has_block_entity(state)? {
            Some(host.block_entity(level, pos)?.data(host)?)
        } else { None };
        Some(Self { state, data })
    }

    fn put(&self, host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Result<(), ()> {
        let flags = BlockUpdateFlags::CLIENTS | BlockUpdateFlags::SKIP_BLOCK_ENTITY_SIDE_EFFECTS
            | BlockUpdateFlags::SUPPRESS_DROPS | BlockUpdateFlags::KNOWN_SHAPE;
        if level.block_state(host, pos) != Some(self.state)
            && level.set_block(host, pos, self.state, flags) != Ok(true) { return Err(()); }
        if let Some(data) = &self.data {
            let be = host.block_entity(level, pos).ok_or(())?;
            let mut payload = data.clone();
            for (axis, n) in ["x", "y", "z"].into_iter().zip(pos) {
                if payload.contains_key(&axis.into()) { payload.insert(axis.into(), Tag::Int(n)); }
            }
            if !be.replace_data(host, payload.clone()).map_err(|_| ())?
                && be.data(host) != Some(payload) { return Err(()); }
        }
        if level.block_state(host, pos) != Some(self.state) { return Err(()); }
        Ok(())
    }
}

struct Change { level: LevelRef, pos: Pos, before: Image, after: Image }
// Legacy block-only transfers and recovery require an empty box.
fn clear_box(host: &dyn Host, level: LevelRef, min: Pos, size: Pos) -> bool {
    let max = std::array::from_fn(|i| f64::from(min[i]+size[i]));
    level.entities_in(host, min.map(f64::from), max).is_some_and(|list| list.is_empty())
}

#[derive(Default)]
struct Swap {
    changes: Vec<Change>,
    written: usize,
}

impl Swap {
    fn plan(host: &mut dyn ServerHost, a: LevelRef, lo: Pos,
            b: LevelRef, origin: Pos, size: Pos, frame: BlockState, fresh: bool) -> Option<Self> {
        let mut plan = Self::default();
        let mut swaps=0;
        for pos in shell(origin.map(|v| v-1), std::array::from_fn(|i| origin[i]+size[i])) {
            let before = Image::read(host, b, pos)?;
            if before.state == frame { continue; }
            if !host.block_states().is_air(before.state)? { return None; }
            plan.changes.push(Change { level: b, pos, before, after: Image { state: frame, data: None } });
        }
        for x in 0..size[0] { for y in 0..size[1] { for z in 0..size[2] {
            let delta = [x,y,z];
            let pa = std::array::from_fn(|i| lo[i]+delta[i]);
            let pb = std::array::from_fn(|i| origin[i]+delta[i]);
            let left = Image::read(host, a, pa)?;
            let right = Image::read(host, b, pb)?;
            if fresh && !host.block_states().is_air(right.state)? { return None; }
            if [left.state, right.state].into_iter().any(|s|
                s == frame || host.block_states().destroy_speed(s).is_none_or(|v| v < 0.)) { return None; }
            if left == right { continue; }
            swaps+=1;
            if swaps>MAX_SWAPS{return None;}
            plan.changes.push(Change { level: a, pos: pa, before: left.clone(), after: right.clone() });
            plan.changes.push(Change { level: b, pos: pb, before: right, after: left });
        }}}
        Some(plan)
    }

    fn apply(&mut self, host: &mut dyn ServerHost) -> Result<(), ()> {
        for c in &self.changes {
            self.written += 1;
            c.after.put(host, c.level, c.pos)?;
        }
        Ok(())
    }

    fn rollback(&self, host: &mut dyn ServerHost) -> bool {
        let mut ok = true;
        for c in self.changes[..self.written].iter().rev() {
            ok &= c.before.put(host, c.level, c.pos).is_ok();
        }
        ok
    }

    fn notify(&self, host: &mut dyn ServerHost) {
        for c in &self.changes[..self.written] {
            if let Some(state) = c.level.block_state(host,c.pos) {
                let _ = c.level.update_neighbors(host,c.pos,state,NeighbourUpdate::Neighbours);
            }
        }
    }
}


// --- Spatial Anchor ---------------------------------------------------------

struct Anchor;

#[mod_api::horizon_part]
impl BlockPart for Anchor {}

#[mod_api::horizon_part]
impl BlockEntityPart for Anchor {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) { e.ticks = true; }

    /// `SpatialAnchorBlockEntity.updateChunks`, every two seconds: hold the
    /// chunks with this grid's nodes while online, let go otherwise.
    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let Some(level) = host.level(host.dimension()) else { return };
        let offset: i64 = e.pos.iter().map(|&c| i64::from(c)).sum();
        if level.game_time(host).is_none_or(|t| (t + offset).rem_euclid(40) != 0) { return; }
        ANCHORS.lock().unwrap().push((host.dimension().to_owned(), e.pos));
        let held = held_chunks(&e.entity.nbt);
        if let Some(next) = ANCHOR_UPDATES.lock().unwrap().remove(&(host.dimension().to_owned(), e.pos)) && next != held {
            e.entity.nbt.insert(ANCHOR_CHUNKS.into(), Tag::IntArray(next.iter().flatten().copied().collect()));
            *e.reply = BlockEntityTickReply::Changed;
        }
    }
}

static ANCHOR_FX:std::sync::OnceLock<ParticleKey>=std::sync::OnceLock::new();
pub(crate) fn anchor_status(h:&mut dyn ServerHost,c:&BlockClick<'_>)->Option<InteractionResult>{
    if c.hand!=Hand::Main || c.stack.is_some(){return None;}
    let player=h.player(c.player)?;
    let l=player.level(h)?;
    if !crate::storage::block_is(h,l,c.pos,ANCHOR){return None;}
    let chunks=held_chunks(&h.block_entity(l,c.pos)?.data(h)?);
    if player.is_secondary_use_active(h)!=Some(true) {
        return panel::open(h,c,l,&chunks);
    }
    let count=chunks.len() as u32;
    let _=player.action_bar(h,Text::translate("gui.ae2.horizon.anchor",vec![
        Text::literal(count.to_string()),Text::literal(anchor_cost(count).to_string())]));
    if let Some(&particle)=ANCHOR_FX.get(){
        let opts=ParticleOptions::simple(particle);
        for [x,z] in chunks.into_iter().filter(|[x,z]|(*x-c.pos[0].div_euclid(16)).abs()<=2&&(*z-c.pos[2].div_euclid(16)).abs()<=2).take(25){
            for [dx,dz] in [[0,0],[16,0],[16,16],[0,16]]{
                let _=l.send_particles(h,&opts,None,[(x*16+dx) as f64,c.pos[1] as f64+1.,(z*16+dz) as f64],[0.1,0.6,0.1],0.,8);
            }
        }
    }
    Some(InteractionResult::Success)
}

fn held_chunks(nbt: &Compound) -> Vec<[i32; 2]> {
    match nbt.get(&ANCHOR_CHUNKS.into()) { Some(Tag::IntArray(c)) => c.chunks_exact(2).map(|p| [p[0], p[1]]).collect(), _ => Vec::new() }
}

static ANCHORS: Mutex<Vec<(String, [i32; 3])>> = Mutex::new(Vec::new());
static ANCHOR_UPDATES: Mutex<std::collections::BTreeMap<(String, [i32; 3]), Vec<[i32; 2]>>> = Mutex::new(std::collections::BTreeMap::new());

/// The anchors' work outside their own tick: force the chunks of the grid's
/// nodes, release the ones no longer wanted.
pub(crate) fn anchor_tick(host: &mut dyn ServerHost, level: LevelRef) {
    let dimension = host.dimension().to_owned();
    let due: Vec<_> = { let mut s = ANCHORS.lock().unwrap(); let (mine, rest) = s.drain(..).partition(|(d, _)| *d == dimension); *s = rest; mine };
    for (_, pos) in due {
        let held = host.block_entity(level, pos).and_then(|e| e.data(host)).map(|d| held_chunks(&d)).unwrap_or_default();
        let wanted: Vec<[i32; 2]> = crate::power::spatial_network(host, level, pos).map(|grid| {
            let mut chunks: Vec<[i32; 2]> = grid.nodes.iter().map(|p| [p[0].div_euclid(16), p[2].div_euclid(16)]).collect();
            chunks.sort_unstable(); chunks.dedup(); chunks
        }).unwrap_or_default();
        let Some(&tickets)=TICKETS.get() else {return;};
        let key = (dimension.clone(),pos);
        let owner = TicketOwner::Block(pos);
        let Some(existing) = level.mod_forced_chunks(host,tickets) else {continue;};
        let previous:Vec<_> = existing.into_iter().filter_map(|(id,c,_)| (id==owner).then_some(c)).collect();
        let mut owned=Vec::new();
        for chunk in wanted {
            if previous.contains(&chunk) || level.chunk_ref(host,chunk).is_some_and(|c|
                c.set_mod_forced(host,tickets,owner,true,false)) { owned.push(chunk); }
        }
        for &chunk in previous.iter().filter(|c| !owned.contains(c)) {
            if let Some(c)=level.chunk_ref(host,chunk) { c.set_mod_forced(host,tickets,owner,false,false); }
        }
        HELD.lock().unwrap().insert(key.clone(), owned.clone());
        if held != owned { ANCHOR_UPDATES.lock().unwrap().insert(key,owned); }
    }
    // A broken anchor lets its chunks go (`SpatialAnchorBlockEntity.setRemoved`).
    if level.game_time(host).is_some_and(|t| t % 40 == 0) {
        let mine: Vec<_> = HELD.lock().unwrap().iter().filter(|((d, _), _)| *d == dimension).map(|(k, v)| (k.clone(), v.clone())).collect();
        for ((_, pos), chunks) in mine {
            if crate::storage::block_is(host, level, pos, ANCHOR) { continue; }
            let key = (dimension.clone(), pos);
            HELD.lock().unwrap().remove(&key);
            ANCHOR_UPDATES.lock().unwrap().remove(&key);
            for chunk in chunks {
                if let (Some(&tickets), Some(c))=(TICKETS.get(),level.chunk_ref(host,chunk)) {
                    c.set_mod_forced(host,tickets,TicketOwner::Block(pos),false,false);
                }
            }
        }
    }
}

/// The chunks each anchor holds, to let them go once it is gone.
static HELD: Mutex<std::collections::BTreeMap<(String, [i32; 3]), Vec<[i32; 2]>>> = Mutex::new(std::collections::BTreeMap::new());

// --- pylons ----------------------------------------------------------------

/// `AEConfig.spatialPowerMultiplier` and `spatialPowerExponent`.
const POWER_MULTIPLIER: f64 = 1250.0;
const POWER_EXPONENT: f64 = 1.35;

/// `SpatialPylonCluster.Axis`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Axis { X, Y, Z, Unformed }

/// A straight line of pylons (`SpatialPylonCluster`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Cluster { pub min: [i32; 3], pub max: [i32; 3] }

impl Cluster {
    pub(crate) fn section(self,pos:[i32;3])->&'static str {
        let names = match self.axis() {
            Axis::X=>["west","horizontal","east"],
            Axis::Y=>["bottom","vertical","top"],
            Axis::Z=>["north","depth","south"],
            Axis::Unformed=>return "single",
        };
        names[if pos==self.min{0}else if pos==self.max{2}else{1}]
    }
    pub(crate) fn axis(self) -> Axis {
        match (0..3).find(|&i| self.min[i] != self.max[i]) { Some(0) => Axis::X, Some(1) => Axis::Y, Some(2) => Axis::Z, _ => Axis::Unformed }
    }
    pub(crate) fn size(self) -> i32 { (0..3).map(|i| self.max[i] - self.min[i] + 1).product() }
    pub(crate) fn members(self) -> impl Iterator<Item = [i32; 3]> {
        (self.min[0]..=self.max[0]).flat_map(move |x| (self.min[1]..=self.max[1])
            .flat_map(move |y| (self.min[2]..=self.max[2]).map(move |z| [x, y, z])))
    }
}

/// Whether the pylon at `pos` is part of a line (a pylon next to it).
pub(crate) fn in_line(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
    Direction::ALL.into_iter().any(|d| {
        let n = d.normal();
        crate::storage::block_is(host, level, std::array::from_fn(|i| pos[i] + n[i]), PYLON)
    })
}

/// `SpatialAnchorBlockEntity.updatePowerConsumption`: 80 AE/t plus a triangle
/// number of the chunks it holds, in milli-AE.
pub(crate) fn anchor_idle(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> u32 {
    let chunks = host.block_entity(level, pos).and_then(|e| e.data(host))
        .and_then(|d| match d.get(&ANCHOR_CHUNKS.into()) { Some(Tag::IntArray(c)) => Some(c.len() / 2), _ => None }).unwrap_or(0);
    anchor_cost(chunks as u32) * 1000
}

pub(crate) fn anchor_cost(chunks: u32) -> u32 { 80 + chunks * (chunks + 1) / 2 }

pub(crate) const ANCHOR_CHUNKS: &str = "ae2:anchored_chunks";

/// `SpatialPylonCalculator.checkMultiblockScale`: a line along exactly one axis.
pub(crate) fn line_shape(min: [i32; 3], max: [i32; 3]) -> bool {
    (0..3).filter(|&i| min[i] != max[i]).count() == 1
}

/// Group pylon positions into clusters (`MBCalculator`): the largest box of
/// pylons around each one that is a full line along one axis.
pub(crate) fn clusters(pylons: &[[i32; 3]]) -> Vec<Cluster> {
    let set: std::collections::HashSet<[i32; 3]> = pylons.iter().copied().collect();
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    let mut sorted = pylons.to_vec();
    sorted.sort_unstable();
    for start in sorted {
        if seen.contains(&start) { continue; }
        // MBCalculator grows the box along each axis while the next face is all pylons.
        let (mut min, mut max) = (start, start);
        for axis in 0..3 {
            loop {
                let mut next = min; next[axis] -= 1;
                if set.contains(&next) && !seen.contains(&next) { min = next; } else { break; }
            }
            loop {
                let mut next = max; next[axis] += 1;
                if set.contains(&next) && !seen.contains(&next) { max = next; } else { break; }
            }
            if min != max { break; }
        }
        if !line_shape(min, max) { continue; }
        for x in min[0]..=max[0] { for y in min[1]..=max[1] { for z in min[2]..=max[2] { seen.insert([x, y, z]); } } }
        out.push(Cluster { min, max });
    }
    out
}

/// What a grid's pylons capture (`SpatialPylonService.reset`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Region { pub min: [i32; 3], pub max: [i32; 3], pub valid: bool, pub efficiency: f64, pub power: i64 }

impl Region {
    /// The size of the space inside the pylons, the plot it fills.
    pub(crate) fn inner_size(&self) -> [i32; 3] { std::array::from_fn(|i| self.max[i] - self.min[i] - 1) }
}

pub(crate) fn region(clusters: &[Cluster]) -> Option<Region> {
    let first = clusters.first()?;
    let (mut min, mut max) = (first.min, first.max);
    let mut blocks = 0;
    for c in clusters {
        for i in 0..3 { min[i] = min[i].min(c.min[i]); max[i] = max[i].max(c.max[i]); }
        blocks += c.size();
    }
    let mut valid = (0..3).all(|i| max[i] - min[i] > 1);
    for c in clusters {
        // Each line must lie on an edge of the box: two of the box's faces touch it.
        let others: &[usize] = match c.axis() { Axis::X => &[1, 2], Axis::Y => &[0, 2], Axis::Z => &[1, 0], Axis::Unformed => { valid = false; continue } };
        let near = |a: [i32; 3], b: [i32; 3]| others.iter().any(|&i| max[i] == a[i] || min[i] == b[i]);
        valid = valid && near(c.min, c.max) && near(c.max, c.min);
    }
    let [x, y, z]: [i32; 3] = std::array::from_fn(|i| max[i] - min[i]);
    if [x,y,z].iter().any(|&extent| extent > MAX_SIZE + 1) { return None; }
    let required = 6.max((x * z + x * y + y * z) * 3 / 8);
    let efficiency = (f64::from(blocks) / f64::from(required)).clamp(0.0, 1.0);
    let min_power = f64::from(x) * f64::from(y) * f64::from(z) * POWER_MULTIPLIER;
    let power = min_power.powf(1.0 + (POWER_EXPONENT - 1.0) * (1.0 - efficiency)) as i64;
    Some(Region { min, max, valid, efficiency, power })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(from: [i32; 3], to: [i32; 3]) -> Vec<[i32; 3]> {
        let mut out = Vec::new();
        for x in from[0]..=to[0] { for y in from[1]..=to[1] { for z in from[2]..=to[2] { out.push([x, y, z]); } } }
        out
    }

    #[test]
    fn pylon_lines_and_regions() {
        assert!(line_shape([0, 0, 0], [0, 0, 5]) && !line_shape([0, 0, 0], [0, 0, 0]) && !line_shape([0, 0, 0], [1, 0, 1]));
        // Three lines along the edges of a 4x4x4 box from one corner: a valid 3x3x3 capture.
        let mut pylons = line([0, 0, 0], [4, 0, 0]);
        pylons.extend(line([0, 1, 0], [0, 4, 0]));
        pylons.extend(line([0, 0, 1], [0, 0, 4]));
        let found = clusters(&pylons);
        assert_eq!(found.len(), 3);
        let r = region(&found).unwrap();
        assert!(r.valid);
        assert_eq!((r.min, r.max, r.inner_size()), ([0, 0, 0], [4, 4, 4], [3, 3, 3]));
        // 13 pylons of the 18 wanted: AE2's power curve.
        assert!((r.efficiency - 13.0 / 18.0).abs() < 1e-9);
        assert_eq!(r.power, (80_000f64).powf(1.0 + 0.35 * (5.0 / 18.0)) as i64);
        // A lone line spans no space.
        assert!(!region(&clusters(&line([0, 0, 0], [0, 0, 6]))).unwrap().valid);
        // A line floating inside the box touches none of its faces.
        let mut bad = pylons.clone();
        bad.extend(line([2, 2, 2], [2, 2, 3]));
        assert!(!region(&clusters(&bad)).unwrap().valid);
        // A single pylon is unformed.
        assert!(clusters(&[[9, 9, 9]]).is_empty());
    }

    #[test]
    fn untrusted_cells_cannot_claim_plots_or_replace_dimensions() {
        let mut table = Compound::new();
        let size = [2,2,2];
        assert_eq!(select_plot(&table, None, size), Some(0));
        assert_eq!(select_plot(&table, Some((0,size)), size), None);
        table.insert("0".into(), Tag::IntArray(size.to_vec()));
        table.insert("next".into(), Tag::Int(0));
        assert_eq!(select_plot(&table, None, size), None);
        assert_eq!(select_plot(&table, Some((0,size)), [1,2,2]), None);
        assert_eq!(select_plot(&table, Some((0,[1,2,2])), [1,2,2]), None);
        assert_eq!(select_plot(&table, Some((0,size)), size), Some(0));
        table.insert("next".into(), Tag::Int(-1));
        assert_eq!(select_plot(&table, None, size), None);
    }

    #[test]
    fn transition_bounds_are_checked_before_writes() {
        assert!(fits([16;3],16));
        assert!(fits([128,4,8],128));
        assert!(fits([128,8,8],128));
        assert!(fits([128,8,9],128));
        assert!(fits([128,16,16],128));
        assert!(!fits([128,16,17],128));
        assert!(!fits([128;3],128));
        assert!(!fits([2,2,3],2));
        assert!(!fits([0,2,2],16));
    }

    #[test]
    fn plot_origins_follow_ae2() {
        assert_eq!(plot_origin(0), [192, 64, 192]);
        assert_eq!(plot_origin(1), [192, 64, -320]);
        assert_eq!(plot_origin(2), [-320, 64, 192]);
        assert_eq!(plot_origin(3), [-320, 64, -320]);
        assert_eq!(plot_origin(4), [704, 64, 192]);
        assert_eq!(plot_origin(8), [192, 64, 704]);
        assert_eq!(plot_origin(16), [1216, 64, 192]);
        // Every plot keeps its own 512-block square.
        let origins: std::collections::HashSet<_> = (0..256).map(plot_origin).collect();
        assert_eq!(origins.len(), 256);
    }

    #[test]
    fn frames_chunks_and_numbers() {
        // A 2x2x2 plot's frame: the 4x4x4 shell around it.
        let frame = shell([-1, -1, -1], [2, 2, 2]);
        assert_eq!(frame.len(), 64 - 8);
        assert!(!frame.contains(&[0, 0, 0]) && frame.contains(&[-1, 0, 0]));
        assert_eq!(chunks_of([-1, 0, 15], [16, 5, 16]), vec![[-1, 0], [-1, 1], [0, 0], [0, 1], [1, 0], [1, 1]]);
        for v in [0, 1, 80_000, 4_300_000_000_i64, 1 << 60] { let [a, b] = split(v); assert_eq!(join(a, b), v); }
        assert_eq!((anchor_cost(0), anchor_cost(1), anchor_cost(4)), (80, 81, 90));
        let mut plots = Compound::new();
        assert_eq!(next_plot_id(&plots), 0);
        plots.insert("0".into(), Tag::IntArray(vec![3, 3, 3]));
        plots.insert("next".into(), Tag::Int(1));
        assert_eq!((next_plot_id(&plots), plot_size(&plots, 0), plot_size(&plots, 1)), (1, Some([3, 3, 3]), None));
    }

    #[test]
    fn cell_sizes_and_plot_limits() {
        assert_eq!(max_region("ae2:spatial_storage_cell_2"), Some(2));
        assert_eq!(max_region("ae2:spatial_storage_cell_128"), Some(128));
        assert_eq!(max_region("ae2:item_storage_cell_1k"), None);
        assert!(valid_size([1, 1, 1]) && valid_size([128, 64, 2]));
        assert!(!valid_size([0, 4, 4]) && !valid_size([129, 1, 1]));
    }
}
