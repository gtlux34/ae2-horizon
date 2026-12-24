//! Spatial storage (`appeng.spatial`): the `ae2:spatial_storage` level, its
//! plots (`SpatialStoragePlot`, `SpatialStoragePlotManager`) and the spatial
//! storage cells that name a plot (`SpatialStorageCellItem`).
//!
//! The plot list is AE2's `SpatialStorageWorldData`. Horizon's level
//! attachments belong to the level the calling code runs in, and a Spatial IO
//! Port can stand in any dimension, so the list is kept in the block entity of
//! a Matrix Frame at a fixed spot of the storage level, whose chunk stays
//! loaded.

use mod_api::*;
use std::sync::Mutex;

/// `SpatialStorageDimensionIds.WORLD_ID`.
pub(crate) const LEVEL: &str = "ae2:spatial_storage";
pub(crate) const MATRIX_FRAME: &str = "ae2:matrix_frame";
pub(crate) const PYLON: &str = "ae2:spatial_pylon";
pub(crate) const PORT: &str = "ae2:spatial_io_port";
pub(crate) const ANCHOR: &str = "ae2:spatial_anchor";
/// `SpatialStoragePlot.REGION_SIZE`: each plot owns a 512-block square.
const REGION_SIZE: i32 = 512;
/// `SpatialStoragePlot.MAX_SIZE`.
pub(crate) const MAX_SIZE: i32 = 128;
/// Where the plot list is kept: far from every plot origin (the nearest is at 192).
pub(crate) const REGISTRY_POS: [i32; 3] = [0, 0, 0];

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
fn plots(host: &mut dyn ServerHost) -> Compound { PLOTS.get(host, Holder::Level).unwrap_or_default() }

fn plot_size(plots: &Compound, id: i32) -> Option<[i32; 3]> {
    match plots.get(&id.to_string().as_str().into()) { Some(Tag::IntArray(s)) if s.len() == 3 => Some([s[0], s[1], s[2]]), _ => None }
}

/// `SpatialStorageWorldData.allocatePlot`: the next id never handed out.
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
    for (id, size) in CELLS {
        let key = r.item_key(id);
        r.item_part(key, Cell(size));
    }
    let cells: Vec<ItemKey> = CELLS.iter().map(|(id, _)| r.item_key(id)).collect();
    let port = r.block_key(PORT);
    let be = r.block_entity_type(PORT).blocks(&[PORT]).build();
    r.block_entity_part(&be, Port { cells: cells.clone() }).expect("register Spatial IO Port");
    r.menu_part(PORT, Port { cells });
    r.block_container(&port, ModContainer { facing: None, slots: 2, faces: std::array::from_fn(|_| vec![0, 1]), inputs: vec![0], outputs: vec![1], menu: Some(PORT.into()) });
    let anchor = r.block_entity_type(ANCHOR).blocks(&[ANCHOR]).build();
    r.block_entity_part(&anchor, Anchor).expect("register Spatial Anchor");
    for id in [PORT, ANCHOR] {
        let key = r.block_key(id);
        r.block_part(key, Facing);
    }
}

pub(crate) fn reset() {
    QUEUE.lock().unwrap().clear();
    STATS.lock().unwrap().clear();
    LAST.lock().unwrap().clear();
    ANCHORS.lock().unwrap().clear();
    ANCHOR_UPDATES.lock().unwrap().clear();
    HELD.lock().unwrap().clear();
}

struct Facing;

#[mod_api::horizon_part]
impl BlockPart for Facing {
    /// `SpatialAnchorBlock`/`SpatialIOPortBlock`: face the player.
    fn state_for_placement(&self, level: &dyn LevelHost, e: &mut StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let side = crate::placement::drive_orientation(crate::placement::angles(e.context.source).0, 0.).0;
        Some(level.state_with_property(e.state, "facing", crate::placement::face_name(side)))
    }
}

// --- Spatial IO Port --------------------------------------------------------

const HIGH: &str = "ae2_high";

/// A transition waiting for its chunks (`SpatialIOPortBlockEntity.transition`).
struct Request { dimension: String, pos: [i32; 3], ticks: u32, forced: Vec<(String, [i32; 2])> }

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
        let was = matches!(e.entity.nbt.get(&HIGH.into()), Some(Tag::Int(1)));
        if high != was {
            e.entity.nbt.insert(HIGH.into(), Tag::Int(i32::from(high)));
            *e.reply = BlockEntityTickReply::Changed;
            let ready = e.entity.items.first().and_then(Option::as_ref).is_some()
                && e.entity.items.get(1).and_then(Option::as_ref).is_none();
            if high && ready {
                let dimension = host.dimension().to_owned();
                let mut queue = QUEUE.lock().unwrap();
                if !queue.iter().any(|r| r.dimension == dimension && r.pos == e.pos) {
                    queue.push(Request { dimension, pos: e.pos, ticks: 0, forced: Vec::new() });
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
        e.draw.sprite("ae2:gui/spatialio", [0.0, 0.0, 176.0, 199.0], [x, y, 176.0, 199.0], None);
        crate::upgrades::label(host, e.draw, "gui.ae2.SpatialIOPort", [x + 8.0, y + 6.0]);
        crate::upgrades::label(host, e.draw, "container.inventory", [x + 8.0, y + 105.0]);
        let d = |i: usize| e.data.get(i).copied().unwrap_or(0);
        let fmt = |key: &str, args: &[String]| {
            let mut text = host.translate(key).unwrap_or_else(|| key.to_owned());
            for a in args { text = text.replacen("%s", a, 1); }
            text.replace("%%", "%")
        };
        let power = |v: i64| format!("{v} AE");
        let lines = [
            (21.0, fmt("gui.ae2.StoredPower", &[power(join(d(0), d(1)))])),
            (31.0, fmt("gui.ae2.MaxPower", &[power(join(d(2), d(3)))])),
            (73.0, fmt("gui.ae2.RequiredPower", &[power(join(d(4), d(5)))])),
            (83.0, fmt("gui.ae2.Efficiency", &[format!("{:.2}", f64::from(d(6)) / 100.0)])),
            (93.0, if d(7) > 0 { fmt("gui.ae2.SCSSize", &[d(7).to_string(), d(8).to_string(), d(9).to_string()]) } else { fmt("gui.ae2.SCSInvalid", &[]) }),
        ];
        for (top, text) in lines { e.draw.text(&text, [x + 13.0, y + top], 0xff404040, false); }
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
    if dimension == LEVEL { run_queue(host, level); }
}

fn chunks_of(min: [i32; 3], max: [i32; 3]) -> Vec<[i32; 2]> {
    let mut out = Vec::new();
    for cx in min[0].div_euclid(16)..=max[0].div_euclid(16) {
        for cz in min[2].div_euclid(16)..=max[2].div_euclid(16) { out.push([cx, cz]); }
    }
    out
}

fn release(host: &mut dyn ServerHost, forced: &[(String, [i32; 2])]) {
    for (dimension, chunk) in forced {
        if let Some(c) = host.level(dimension).and_then(|l| l.chunk_ref(host, *chunk)) { c.set_forced(host, false); }
    }
}

fn run_queue(host: &mut dyn ServerHost, storage: LevelRef) {
    let requests: Vec<Request> = std::mem::take(&mut *QUEUE.lock().unwrap());
    let mut keep = Vec::new();
    for mut request in requests {
        match step(host, storage, &mut request) {
            Step::Wait if request.ticks < WAIT => { request.ticks += 1; keep.push(request); }
            _ => release(host, &request.forced),
        }
    }
    QUEUE.lock().unwrap().extend(keep);
}

enum Step { Wait, Done }

/// One try at a queued transition (`SpatialIOPortBlockEntity.transition`,
/// `SpatialStorageCellItem.doSpatialTransition`).
fn step(host: &mut dyn ServerHost, storage: LevelRef, request: &mut Request) -> Step {
    let Some(level) = host.level(&request.dimension) else { return Step::Done };
    let Some(port) = host.block_entity(level, request.pos) else { return Step::Done };
    let (Ok(Some(cell)), Ok(None)) = (port.item_slot(host, 0), port.item_slot(host, 1)) else { return Step::Done };
    let Some(max) = max_region(&cell.item().id(host)) else { return Step::Done };
    let Some(grid) = crate::power::spatial_network(host, level, request.pos) else { return Step::Done };
    let Some(region) = grid.region.filter(|r| r.valid) else { return Step::Done };
    let size = region.inner_size();
    if size.iter().any(|&s| s > max) { return Step::Done; }
    if grid.storage.energy(host) < region.power { return Step::Done; }
    let mut table = plots(host);
    let known = plot_info(&cell).filter(|(id, _)| plot_size(&table, *id).is_some());
    if let Some((_, stored)) = known && stored != size { return Step::Done; }
    let id = known.map_or_else(|| next_plot_id(&table), |(id, _)| id);
    let origin = plot_origin(id);
    let src_min: [i32; 3] = std::array::from_fn(|i| region.min[i] + 1);
    let src_max: [i32; 3] = std::array::from_fn(|i| src_min[i] + size[i] - 1);
    let dst_max: [i32; 3] = std::array::from_fn(|i| origin[i] + size[i] - 1);
    // Load both sides first (`loadEntityChunksSynchronously`); the frame is one block wider.
    let wanted: Vec<(String, [i32; 2])> = chunks_of(src_min, src_max).into_iter().map(|c| (request.dimension.clone(), c))
        .chain(chunks_of(origin.map(|v| v - 1), dst_max.map(|v| v + 1)).into_iter().map(|c| (LEVEL.to_owned(), c))).collect();
    let mut ready = true;
    for (dimension, chunk) in &wanted {
        let Some(l) = host.level(dimension) else { return Step::Done };
        let Some(c) = l.chunk_ref(host, *chunk) else { return Step::Done };
        if !c.loaded(host) {
            ready = false;
            if !request.forced.contains(&(dimension.clone(), *chunk)) && c.forced(host) != Some(true) && c.set_forced(host, true) {
                request.forced.push((dimension.clone(), *chunk));
            }
        }
    }
    if !ready { return Step::Wait; }
    let Some(frame) = host.block_key(MATRIX_FRAME).and_then(|k| host.block_state_default(k)) else { return Step::Done };
    let paid = host.transaction(|host, tx| {
        if !grid.storage.pay_ae(host, tx, region.power) { return Err(()); }
        let Some(cell) = with_plot(cell.clone(), id, size) else { return Err(()) };
        if port.set_item_slot(host, tx, 0, None) != Ok(true) || port.set_item_slot(host, tx, 1, Some(cell)) != Ok(true) { return Err(()); }
        Ok(())
    }).is_ok();
    if !paid { return Step::Done; }
    if known.is_none() {
        table.insert(id.to_string().as_str().into(), Tag::IntArray(size.to_vec()));
        table.insert("next".into(), Tag::Int(id + 1));
        let _ = PLOTS.set(host, Holder::Level, table);
    }
    // The frame around the plot (`WrapInMatrixFrame`), then the swap.
    for pos in shell(origin.map(|v| v - 1), dst_max.map(|v| v + 1)) {
        if storage.block_state(host, pos).is_some_and(|s| host.block_states().is_air(s) == Some(true)) {
            let _ = storage.set_block(host, pos, frame, BlockUpdateFlags::CLIENTS);
        }
    }
    swap(host, (level, &request.dimension), src_min, (storage, LEVEL), origin, size);
    Step::Done
}

/// Every block on the faces of the box from `min` to `max` (`transverseEdges`).
pub(crate) fn shell(min: [i32; 3], max: [i32; 3]) -> Vec<[i32; 3]> {
    let mut out = Vec::new();
    for x in min[0]..=max[0] { for y in min[1]..=max[1] { for z in min[2]..=max[2] {
        if x == min[0] || x == max[0] || y == min[1] || y == max[1] || z == min[2] || z == max[2] { out.push([x, y, z]); }
    } } }
    out
}

/// `SpatialStorageHelper.swapRegions`: blocks, block entities and entities trade places.
fn swap(host: &mut dyn ServerHost, (a, a_dim): (LevelRef, &str), a_min: [i32; 3], (b, b_dim): (LevelRef, &str), b_min: [i32; 3], size: [i32; 3]) {
    let air = host.block_key("minecraft:air").and_then(|k| host.block_state_default(k));
    let read = |host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]| {
        let state = level.block_state(host, pos).or(air);
        let data = host.block_entity(level, pos).and_then(|e| e.data(host));
        (state, data)
    };
    let flags = BlockUpdateFlags::CLIENTS | BlockUpdateFlags::SKIP_BLOCK_ENTITY_SIDE_EFFECTS | BlockUpdateFlags::SUPPRESS_DROPS | BlockUpdateFlags::KNOWN_SHAPE;
    let mut placed = Vec::new();
    for x in 0..size[0] { for y in 0..size[1] { for z in 0..size[2] {
        let pa = [a_min[0] + x, a_min[1] + y, a_min[2] + z];
        let pb = [b_min[0] + x, b_min[1] + y, b_min[2] + z];
        let (sa, da) = read(host, a, pa);
        let (sb, db) = read(host, b, pb);
        if da.is_none() && db.is_none() && sa == sb { continue; }
        // Take the block entities out first so nothing drops (`CachedPlane`).
        if da.is_some() { a.remove_block_entity(host, pa); }
        if db.is_some() { b.remove_block_entity(host, pb); }
        if let Some(s) = sb { let _ = a.set_block(host, pa, s, flags); }
        if let Some(s) = sa { let _ = b.set_block(host, pb, s, flags); }
        placed.push((a, pa, db));
        placed.push((b, pb, da));
    } } }
    for (level, pos, data) in &placed {
        if let Some(data) = data && let Some(entity) = host.block_entity(*level, *pos) { let _ = entity.replace_data(host, data.clone()); }
    }
    // Entities, both ways at once (`TelDestination`).
    let box_of = |min: [i32; 3]| (min.map(f64::from), std::array::from_fn::<f64, 3, _>(|i| f64::from(min[i] + size[i])));
    let (a_lo, a_hi) = box_of(a_min);
    let (b_lo, b_hi) = box_of(b_min);
    let from_a = a.entities_in(host, a_lo, a_hi).unwrap_or_default();
    let from_b = b.entities_in(host, b_lo, b_hi).unwrap_or_default();
    for (list, offset, target) in [(from_a, std::array::from_fn::<i32, 3, _>(|i| b_min[i] - a_min[i]), b_dim), (from_b, std::array::from_fn(|i| a_min[i] - b_min[i]), a_dim)] {
        for entity in list {
            if entity.vehicle(host).is_some() { continue; }
            let Some(p) = entity.position(host) else { continue };
            let to = std::array::from_fn(|i| p[i] + f64::from(offset[i]));
            let _ = entity.teleport_to_level(host, target, to, None);
        }
    }
    // Neighbours learn of the change (`TriggerUpdates`).
    for (level, pos, _) in placed {
        if let Some(state) = level.block_state(host, pos) { let _ = level.update_neighbors(host, pos, state, NeighbourUpdate::Neighbours); }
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
        for chunk in held.iter().filter(|c| !wanted.contains(c)) {
            if let Some(c) = level.chunk_ref(host, *chunk) { c.set_forced(host, false); }
        }
        for chunk in wanted.iter().filter(|c| !held.contains(c)) {
            if let Some(c) = level.chunk_ref(host, *chunk) { c.set_forced(host, true); }
        }
        HELD.lock().unwrap().insert((dimension.clone(), pos), wanted.clone());
        ANCHOR_UPDATES.lock().unwrap().insert((dimension.clone(), pos), wanted);
    }
    // A broken anchor lets its chunks go (`SpatialAnchorBlockEntity.setRemoved`).
    if level.game_time(host).is_some_and(|t| t % 40 == 0) {
        let mine: Vec<_> = HELD.lock().unwrap().iter().filter(|((d, _), _)| *d == dimension).map(|(k, v)| (k.clone(), v.clone())).collect();
        for ((_, pos), chunks) in mine {
            if crate::storage::block_is(host, level, pos, ANCHOR) { continue; }
            for chunk in chunks {
                if let Some(c) = level.chunk_ref(host, chunk) { c.set_forced(host, false); }
            }
            HELD.lock().unwrap().remove(&(dimension.clone(), pos));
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
