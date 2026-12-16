//! Track existing Mysterious Cubes without forcing chunks to load or generating new meteorites.

use mod_api::*;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

const ITEM: &str = "ae2:meteorite_compass";
const CUBE: &str = "ae2:mysterious_cube";
const OVERWORLD: &str = "minecraft:overworld";
const TRACKER: &str = "minecraft:lodestone_tracker";
const RANGE_CHUNKS: i32 = 174;
const READ_BUDGET: usize = 4;
pub(crate) const NEEDLE_MODEL: &str = "ae2_horizon:meteorite_needle";
const NEEDLE_FRAMES: i64 = 64;
const NEAR_RADIUS_SQUARED: f64 = 36.0;
type Position = [i32; 3];
type Chunk = [i32; 2];

static SAVED_CUBES: AttachmentType<Compound> = AttachmentType {
    namespace: "ae2",
    name: "meteorite_compass_cubes",
    default: Compound::new,
    codec: Some(AttachmentCodec { encode: |data| Ok(data.clone()), decode: |data| Ok(data.clone()) }),
    copy_on_death: false,
    sync: false,
};

#[derive(Default)]
pub(crate) struct Compass(Mutex<Index>);

#[derive(Default)]
struct Index {
    initialized: bool,
    dirty: bool,
    cubes: HashSet<Position>,
    loaded: HashSet<Chunk>,
    changes: HashSet<Position>,
    checked: HashSet<Chunk>,
    reads: HashMap<Chunk, u64>,
}

impl Compass {
    pub(crate) fn reset(&self) {
        *self.0.lock().unwrap() = Index::default();
    }

    pub(crate) fn chunk_loaded(&self, event: &ChunkLoadEvent<'_>) {
        if event.dimension == OVERWORLD {
            self.0.lock().unwrap().loaded.insert(event.chunk);
        }
    }

    pub(crate) fn block_changed(&self, host: &dyn LevelHost, event: &BlockChangedEvent) {
        if event.dimension.key().id() == OVERWORLD
            && (host.state_block(event.old) == Some(CUBE) || host.state_block(event.new) == Some(CUBE))
        {
            self.0.lock().unwrap().changes.insert([event.pos.x, event.pos.y, event.pos.z]);
        }
    }

    pub(crate) fn update_index(&self, host: &mut dyn ServerHost, level: LevelRef) {
        if host.dimension() != OVERWORLD {
            return;
        }
        let mut index = self.0.lock().unwrap();
        if !index.initialized {
            let Ok(saved) = SAVED_CUBES.get(host, Holder::Level) else { return };
            if let Some(Tag::IntArray(values)) = saved.get(&"positions".into()) {
                index.cubes.extend(values.chunks_exact(3).map(|p| [p[0], p[1], p[2]]));
            }
            index.initialized = true;
        }
        let Some(cube_key) = host.block_key(CUBE) else { return };
        let loaded: Vec<_> = index.loaded.iter().take(12).copied().collect();
        for chunk in loaded {
            index.loaded.remove(&chunk);
            index.scan_live(host, level, chunk, cube_key);
        }
        let changes = std::mem::take(&mut index.changes);
        for pos in changes {
            if let Some(block) = level.block(host, pos) {
                let changed = if block == cube_key { index.cubes.insert(pos) } else { index.cubes.remove(&pos) };
                index.dirty |= changed;
            }
        }
        let completed: Vec<_> = index.reads.iter().filter_map(|(&chunk, &read)| {
            (level.saved_chunk_state(host, read) != Some(SavedChunkState::Pending)).then_some((chunk, read))
        }).collect();
        for (chunk, read) in completed {
            index.reads.remove(&chunk);
            let sections = level.saved_chunk_take(host, read);
            if host.chunk(level, chunk).is_some_and(|c| c.loaded(host)) {
                index.scan_live(host, level, chunk, cube_key);
            } else if let Some(sections) = sections {
                index.replace_chunk(chunk, cubes_in(chunk, sections));
            }
        }
        if index.dirty {
            let mut positions: Vec<_> = index.cubes.iter().copied().collect();
            positions.sort_unstable();
            let saved = [("positions".into(), Tag::IntArray(positions.into_iter().flatten().collect()))].into();
            index.dirty = SAVED_CUBES.set(host, Holder::Level, saved).is_err();
        }
    }

    pub(crate) fn update_item(&self, host: &mut dyn ServerHost, player: PlayerRef) {
        let Some(level) = player.level(host) else { return };
        if !level.game_time(host).is_some_and(|t| t % 10 == 0) {
            return;
        }
        let Some(key) = host.item_key(&Identifier::parse(ITEM).expect("valid compass id")) else { return };
        let slots: Vec<_> = player.inventory_slots(host).unwrap_or_default()
            .into_iter().filter(|(_, stack)| stack.item() == key).collect();
        if slots.is_empty() {
            return;
        }
        let target = if host.dimension() == OVERWORLD {
            let Some(position) = player.entity().position(host) else { return };
            let mut index = self.0.lock().unwrap();
            index.search_saved(host, level, position);
            nearest(&index.cubes, position)
        } else {
            None
        };
        for (slot, mut stack) in slots {
            let mut patch = stack.components().map(Compound::from).unwrap_or_default();
            let component = target.map(tracker);
            if patch.get(&TRACKER.into()) == component.as_ref() {
                continue;
            }
            match component {
                Some(value) => { patch.insert(TRACKER.into(), value); }
                None => { patch.remove(&TRACKER.into()); }
            }
            if stack.set_components(patch).is_ok() {
                let _ = player.set_inventory_slot(host, slot, Some(stack));
            }
        }
    }
}

impl Index {
    fn scan_live(&mut self, host: &dyn Host, level: LevelRef, pos: Chunk, cube: BlockKey) {
        let Some(chunk) = host.chunk(level, pos) else { return };
        let Some(sections) = chunk.sections_with_block(host, cube) else { return };
        let cubes = if sections.is_empty() {
            HashSet::new()
        } else {
            let Some(data) = chunk.sections(host) else { return };
            cubes_in(pos, data)
        };
        self.replace_chunk(pos, cubes);
        self.checked.insert(pos);
    }

    fn replace_chunk(&mut self, chunk: Chunk, cubes: HashSet<Position>) {
        let before = self.cubes.len();
        self.cubes.retain(|p| [p[0] >> 4, p[2] >> 4] != chunk || cubes.contains(p));
        self.dirty |= self.cubes.len() != before;
        for cube in cubes {
            self.dirty |= self.cubes.insert(cube);
        }
    }

    // Before this version there was no persistent compass index. Check old saved meteorite
    // start chunks in the search area, without loading terrain or predicting ungenerated cubes.
    fn search_saved(&mut self, host: &mut dyn ServerHost, level: LevelRef, pos: [f64; 3]) {
        if self.reads.len() >= READ_BUDGET {
            return;
        }
        let Some(seed) = level.seed(host) else { return };
        let start = [pos[0].floor() as i32 >> 4, pos[2].floor() as i32 >> 4];
        let regions = |axis: i32| ((axis - RANGE_CHUNKS) >> 5)..=((axis + RANGE_CHUNKS) >> 5);
        let mut candidates = Vec::new();
        for rx in regions(start[0]) {
            for rz in regions(start[1]) {
                let c = candidate(seed, rx, rz);
                if !self.checked.contains(&c) {
                    let distance = (start[0] - c[0]).pow(2) + (start[1] - c[1]).pow(2);
                    candidates.push((distance, c));
                }
            }
        }
        candidates.sort_unstable();
        for (_, pos) in candidates {
            if self.reads.len() >= READ_BUDGET {
                break;
            }
            if let Some(cube) = host.block_key(CUBE)
                && host.chunk(level, pos).is_some_and(|chunk| chunk.loaded(host))
            {
                self.scan_live(host, level, pos, cube);
            } else if level.saved_chunk_modified(host, pos).is_none() {
                self.checked.insert(pos);
            } else if let Some(read) = level.read_saved_chunk(host, pos) {
                self.checked.insert(pos);
                self.reads.insert(pos, read);
            }
        }
    }
}

fn candidate(seed: i64, rx: i32, rz: i32) -> Chunk {
    let seed = seed.wrapping_add(i64::from(rx).wrapping_mul(341_873_128_712))
        .wrapping_add(i64::from(rz).wrapping_mul(132_897_987_541)).wrapping_add(124_895_654);
    let mut random = LegacyRandom::new(seed);
    [32 * rx + random.next_int_bound(24).unwrap(), 32 * rz + random.next_int_bound(24).unwrap()]
}

fn cubes_in(chunk: Chunk, sections: Vec<SectionData>) -> HashSet<Position> {
    let mut cubes = HashSet::new();
    for section in sections {
        let Some(palette) = section.block_palette.iter().position(|name| name == CUBE) else { continue };
        for (i, state) in section.blocks.into_iter().enumerate() {
            if usize::from(state) == palette {
                cubes.insert([chunk[0] * 16 + (i & 15) as i32, section.y * 16 + (i >> 8) as i32, chunk[1] * 16 + ((i >> 4) & 15) as i32]);
            }
        }
    }
    cubes
}

fn nearest(cubes: &HashSet<Position>, position: [f64; 3]) -> Option<Position> {
    let distance = |cube: &Position| squared_distance(*cube, position);
    cubes.iter().copied().filter(|cube| distance(cube) <= f64::from(RANGE_CHUNKS * 16).powi(2))
        .min_by(|a, b| distance(a).total_cmp(&distance(b)).then_with(|| a.cmp(b)))
}

fn tracker(pos: Position) -> Tag {
    Tag::Compound([
        ("target".into(), Tag::Compound([
            ("dimension".into(), Tag::String(OVERWORLD.into())),
            ("pos".into(), Tag::IntArray(pos.to_vec())),
        ].into())),
        ("tracked".into(), Tag::Byte(0)),
    ].into())
}

pub(crate) fn draw_needle(event: &mut ItemModelUpdateEvent<'_>) {
    if event.kind != NEEDLE_MODEL {
        return;
    }
    let Some(level) = event.level else {
        event.models.push("0".into());
        return;
    };
    let distance = event.owner
        .filter(|_| level.dimension.namespace() == "minecraft" && level.dimension.path() == "overworld")
        .and_then(|owner| target_position(event.stack).map(|target| (owner, target)))
        .map(|(owner, target)| squared_distance(target, owner.position));
    let period = match distance {
        Some(distance) if distance > NEAR_RADIUS_SQUARED => {
            event.models.push("bearing".into());
            return;
        }
        Some(_) => 10,
        None => 60,
    };
    let frame = level.game_time.rem_euclid(period) * NEEDLE_FRAMES / period;
    event.models.push(frame.to_string());
}

fn target_position(stack: &ItemStack) -> Option<Position> {
    let patch = stack.components()?.as_nbt();
    let Tag::Compound(tracker) = patch.get(&TRACKER.into())? else { return None };
    let Tag::Compound(target) = tracker.get(&"target".into())? else { return None };
    let Tag::String(dimension) = target.get(&"dimension".into())? else { return None };
    if dimension.to_string().ok()?.as_str() != OVERWORLD {
        return None;
    }
    match target.get(&"pos".into())? {
        Tag::IntArray(pos) => pos.as_slice().try_into().ok(),
        Tag::List(pos) => match pos.as_slice() {
            [Tag::Int(x), Tag::Int(y), Tag::Int(z)] => Some([*x, *y, *z]),
            _ => None,
        },
        _ => None,
    }
}

fn squared_distance(cube: Position, position: [f64; 3]) -> f64 {
    (f64::from(cube[0]) + 0.5 - position[0]).powi(2)
        + (f64::from(cube[2]) + 0.5 - position[2]).powi(2)
}
