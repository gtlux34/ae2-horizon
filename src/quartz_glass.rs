use crate::{cables::NEIGHBORS, placement::face_name};
use mod_api::*;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

const PLAIN: &str = "ae2:quartz_glass";
const VIBRANT: &str = "ae2:quartz_vibrant_glass";
pub(crate) const PARTICLE: &str = "ae2:vibrant_fx";

type Pos = [i32; 3];

#[derive(Default)]
struct Pending {
    chunks: HashSet<[i32; 2]>,
    blocks: HashSet<Pos>,
}

#[derive(Default)]
pub(crate) struct QuartzGlass {
    vibrant: OnceLock<BlockKey>,
    particle: OnceLock<ParticleKey>,
    pending: Mutex<HashMap<String, Pending>>,
}

impl QuartzGlass {
    pub(crate) fn register(&self, registrar: &mut dyn Registrar) {
        let _ = self.vibrant.set(registrar.block_key(VIBRANT));
        let _ = self.particle.set(registrar.particle_key(PARTICLE));
    }

    pub(crate) fn animate(&self, host: &mut dyn ClientHost, event: &mut BlockAnimateTickEvent<'_>) {
        if self.vibrant.get() != Some(&event.state.block()) { return; }
        let Some(&particle) = self.particle.get() else { return };
        let at = event.pos.map(|coord| f64::from(coord) + 0.5 + (f64::from(event.random.next_float()) - 0.5) * 0.96);
        let _ = host.add_particle(&ParticleOptions::simple(particle), at, [0.0; 3]);
    }

    pub(crate) fn chunk_loaded(&self, event: &ChunkLoadEvent<'_>) {
        self.pending.lock().unwrap().entry(event.dimension.to_owned()).or_default().chunks.insert(event.chunk);
    }

    pub(crate) fn block_changed(&self, level: &dyn LevelHost, event: &BlockChangedEvent) {
        let old = level.state_block(event.old);
        let new = level.state_block(event.new);
        if old == new || (!is_glass(old) && !is_glass(new)) { return; }
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        let mut pending = self.pending.lock().unwrap();
        let blocks = &mut pending.entry(event.dimension.key().id().to_owned()).or_default().blocks;
        blocks.insert(pos);
        blocks.extend(NEIGHBORS.map(|delta| offset(pos, delta)));
    }

    pub(crate) fn tick(&self, host: &mut dyn ServerHost, level: LevelRef) {
        let (chunks, mut blocks) = {
            let mut queue = self.pending.lock().unwrap();
            let Some(pending) = queue.get_mut(host.dimension()) else { return };
            let chunks: Vec<_> = pending.chunks.iter().take(8).copied().collect();
            for chunk in &chunks { pending.chunks.remove(chunk); }
            (chunks, std::mem::take(&mut pending.blocks))
        };
        let Some(plain) = host.block_key(PLAIN) else { return };
        let Some(vibrant) = host.block_key(VIBRANT) else { return };
        for coord in chunks {
            let Some(chunk) = host.chunk(level, coord) else { continue };
            if [plain, vibrant].into_iter().all(|key| chunk.sections_with_block(host, key).is_none_or(|rows| rows.is_empty())) {
                continue;
            }
            if let Some(sections) = chunk.sections(host) {
                collect_glass(coord, sections, &mut blocks);
            }
        }
        for pos in blocks {
            let Some(state) = level.block_state(host, pos) else { continue };
            let key = state.block();
            if key != plain && key != vibrant { continue; }
            let name = if key == plain { PLAIN } else { VIBRANT };
            let connections = NEIGHBORS.map(|delta| level.block(host, offset(pos, delta))
                .is_some_and(|key| key == plain || key == vibrant));
            let mut definition = format!("{name}[");
            for (index, (face, connected)) in Direction::ALL.into_iter().zip(connections).enumerate() {
                if index != 0 { definition.push(','); }
                definition.push_str(&format!("{}={connected}", face_name(face)));
            }
            definition.push(']');
            if let Some(updated) = host.block_state_id(&definition).filter(|&updated| updated != state) {
                let _ = level.set_block(host, pos, updated, BlockUpdateFlags::CLIENTS);
            }
        }
    }

    pub(crate) fn reset(&self) {
        self.pending.lock().unwrap().clear();
    }
}

fn is_glass(block: Option<&str>) -> bool { matches!(block, Some(PLAIN | VIBRANT)) }

fn offset(pos: Pos, delta: Pos) -> Pos {
    std::array::from_fn(|axis| pos[axis] + delta[axis])
}

fn collect_glass(chunk: [i32; 2], sections: Vec<SectionData>, blocks: &mut HashSet<Pos>) {
    for section in sections {
        if !section.block_palette.iter().any(|id| is_glass(Some(id))) { continue; }
        for (i, state) in section.blocks.into_iter().enumerate() {
            if !is_glass(section.block_palette.get(usize::from(state)).map(String::as_str)) { continue; }
            let pos = [chunk[0] * 16 + (i & 15) as i32, section.y * 16 + (i >> 8) as i32,
                chunk[1] * 16 + ((i >> 4) & 15) as i32];
            blocks.insert(pos);
            // An older save can have adjacent pieces loaded in a previous batch.
            for delta in NEIGHBORS {
                let adj = offset(pos, delta);
                if [adj[0] >> 4, adj[2] >> 4] != chunk { blocks.insert(adj); }
            }
        }
    }
}

pub(crate) struct Spark;

impl ParticleProvider for Spark {
    fn tick(&self, particle: &mut ModParticle) {
        if particle.age == 1 {
            let seed = particle.position.iter().fold(0_u64, |bits, coord| bits.rotate_left(19) ^ coord.to_bits());
            let random = (seed % 997) as f32 / 997.0;
            let tone = 0.8 + 0.1 * random;
            particle.rgba = [0.7 * tone, 0.89 * tone, 0.9 * tone, 1.0];
            particle.size *= 1.9 + 0.6 * random;
            particle.lifetime = (20.0 / (0.8 * random + 0.1)) as i32;
        }
        particle.size *= 0.95;
        if particle.size < 0.1 { particle.removed = true; }
    }
}
