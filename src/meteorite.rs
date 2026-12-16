//! MeteoriteStructure and MeteoritePlacer adapted from AE2 and the Sunrise Rust port.
//! Horizon's structure set handles candidate chunks and biomes. Pieces write only their own chunk.

use crate::quartz::{BUDS, QUARTZ};
use mod_api::*;
use std::sync::Arc;

const SKY_STONE: &str = "ae2:sky_stone_block";
const CUBE: &str = "ae2:mysterious_cube";
const MIN_RADIUS: f32 = 2.0;
const MAX_RADIUS: f32 = 8.0;

#[derive(Clone, Copy, Debug)]
struct Blocks {
    air: BlockKey,
    bedrock: BlockKey,
    sky_stone: BlockKey,
    cube: BlockKey,
    quartz: [BlockKey; 5],
    buds: [BlockKey; 4],
    surface_plants: [BlockKey; 5],
}

pub(crate) fn register(registrar: &mut dyn Registrar) {
    let blocks = Blocks {
        air: registrar.block_key("minecraft:air"),
        bedrock: registrar.block_key("minecraft:bedrock"),
        sky_stone: registrar.block_key(SKY_STONE),
        cube: registrar.block_key(CUBE),
        quartz: QUARTZ.map(|id| registrar.block_key(id)),
        buds: BUDS.map(|id| registrar.block_key(id)),
        surface_plants: [
            "minecraft:short_grass", "minecraft:tall_grass", "minecraft:fern",
            "minecraft:large_fern", "minecraft:leaf_litter",
        ].map(|id| registrar.block_key(id)),
    };
    registrar.register_structure_type("ae2:meteorite", Meteorites(blocks));
}

struct Meteorites(Blocks);

impl StructureType for Meteorites {
    fn find_generation_point(&self, context: &mut dyn GenerationContext) -> Option<FoundStructure> {
        let chunk = context.chunk();
        let random = context.random();
        if !random.next_boolean() {
            return None;
        }
        let x = chunk.x * 16 + random.next_int_bound(16);
        let z = chunk.z * 16 + random.next_int_bound(16);
        let radius = MIN_RADIUS + (MAX_RADIUS - MIN_RADIUS) * random.next_float();
        let core_seed = random.next_long();
        let ground = context.base_height(x, z, HeightmapType::OceanFloorWg) - 1;
        if !context.column_has_valid_biome(x, z, ground, ground) {
            return None;
        }
        let surface = context.base_height(x, z, HeightmapType::WorldSurfaceWg) - 1;
        let submerged = surface - ground >= 4 && ground < context.sea_level()
            && context.noise_column(x, z).get(surface) == NoiseBlock::Water;
        let kind = if submerged { HeightmapType::OceanFloorWg } else { HeightmapType::WorldSurfaceWg };
        let step = radius.ceil() as i32;
        let mut floor = i32::MAX;
        let mut total = 0;
        for dz in [-step, 0, step] {
            for dx in [-step, 0, step] {
                let y = context.base_height(x + dx, z + dz, kind) - 1;
                floor = floor.min(y);
                total += y;
            }
        }
        // Sink into hillsides, with enough room above the bedrock layer for the whole body.
        let mean = total / 9;
        let min_y = context.min_y() + step + 5;
        let max_y = context.max_y() - step;
        if min_y > max_y {
            return None;
        }
        let y = (mean - (mean - floor) * 3 / 4 - step).clamp(min_y, max_y);
        let piece = Meteorite { blocks: self.0, center: [x, y, z], radius, submerged, core_seed };
        Some(FoundStructure { position: [x, ground, z], pieces: vec![Arc::new(piece)] })
    }

    fn load_piece(&self, _: &dyn BlockMetadata, tag: &Compound) -> Result<Arc<dyn StructurePiece>, StructureError> {
        let malformed = || StructureError("invalid AE2 meteorite piece".into());
        let Some(Tag::IntArray(center)) = tag.get(&"Center".into()) else { return Err(malformed()) };
        let [x, y, z] = center.as_slice() else { return Err(malformed()) };
        let Some(Tag::Float(radius)) = tag.get(&"Radius".into()) else { return Err(malformed()) };
        let radius = f32::from_bits(*radius);
        let Some(Tag::Long(core_seed)) = tag.get(&"CoreSeed".into()) else { return Err(malformed()) };
        let Some(Tag::Byte(submerged @ (0 | 1))) = tag.get(&"Submerged".into()) else { return Err(malformed()) };
        if !(MIN_RADIUS..=MAX_RADIUS).contains(&radius)
            || !(-30_000_000..=30_000_000).contains(x)
            || !(-30_000_000..=30_000_000).contains(z)
            || !(-4096..=4096).contains(y)
        {
            return Err(malformed());
        }
        Ok(Arc::new(Meteorite {
            blocks: self.0, center: [*x, *y, *z], radius, submerged: *submerged == 1, core_seed: *core_seed,
        }))
    }
}

#[derive(Debug)]
struct Meteorite {
    blocks: Blocks,
    center: [i32; 3],
    radius: f32,
    submerged: bool,
    core_seed: i64,
}

impl StructurePiece for Meteorite {
    fn bounding_box(&self) -> BoundingBox {
        let [x, y, z] = self.center;
        let r = self.extent();
        BoundingBox::new([x - r, y - 10, z - r], [x + r, y + 32, z + r])
    }

    fn post_process(&self, context: &mut dyn PieceContext) -> Result<(), StructureError> {
        if !self.submerged {
            self.carve_crater(context);
        }
        self.place_body(context);
        Ok(())
    }

    fn add_additional_save_data(&self, tag: &mut Compound) {
        tag.insert("Center".into(), Tag::IntArray(self.center.to_vec()));
        tag.insert("Radius".into(), Tag::Float(self.radius.to_bits()));
        tag.insert("Submerged".into(), Tag::Byte(i8::from(self.submerged)));
        tag.insert("CoreSeed".into(), Tag::Long(self.core_seed));
    }
}

impl Meteorite {
    fn extent(&self) -> i32 {
        if self.submerged { 10 } else { (self.radius * 2.0 + 5.0).ceil() as i32 }
    }

    fn carve_crater(&self, context: &mut dyn PieceContext) {
        let [x, y, z] = self.center;
        let piece = self.bounding_box();
        let chunk = context.chunk_box();
        let air = context.state(self.blocks.air);
        let rim = self.extent() as f32;
        for bx in piece.min[0].max(chunk.min[0])..=piece.max[0].min(chunk.max[0]) {
            for bz in piece.min[2].max(chunk.min[2])..=piece.max[2].min(chunk.max[2]) {
                let distance_squared = (x - bx).pow(2) + (z - bz).pow(2);
                let distance = (distance_squared as f32).sqrt();
                if distance >= rim {
                    continue;
                }
                let Some(first_air) = context.height(HeightmapType::WorldSurfaceWg, bx, bz) else { continue };
                let surface = first_air - 1;
                let bowl_floor = (1.0 + y as f32 - self.radius + 0.02 * distance_squared as f32).floor();
                // Blend toward the height of each terrain column. A fixed bowl depth
                // all the way to the rim cuts a vertical wall into hillsides.
                let blend = ((rim - distance) / (rim * 0.55)).clamp(0.0, 1.0);
                let blend = blend * blend * (3.0 - 2.0 * blend);
                let depth = (surface as f32 - bowl_floor)
                    .min(self.radius * 2.0 + 3.0)
                    .min((piece.max[1].min(chunk.max[1]) - surface) as f32 + 1.0)
                    .max(0.0);
                let cut = (depth * blend).round() as i32;
                if cut == 0 {
                    continue;
                }
                for by in (surface - cut + 1).max(piece.min[1]).max(chunk.min[1])..=surface {
                    self.put(context, [bx, by, bz], air);
                }
                // The generation heightmap can predate vegetation placement. Remove
                // low plants that lost their footing, including both halves of tall grass.
                for by in first_air..=(first_air + 1).min(piece.max[1]).min(chunk.max[1]) {
                    let pos = [bx, by, bz];
                    if context.block(pos).is_some_and(|state| self.blocks.surface_plants.contains(&state.block())) {
                        context.set_block(pos, air);
                    }
                }
            }
        }
    }

    fn place_body(&self, context: &mut dyn PieceContext) {
        let [x, y, z] = self.center;
        let chunk = context.chunk_box();
        let air = context.state(self.blocks.air);
        let sky = context.state(self.blocks.sky_stone);
        let quartz = self.blocks.quartz.map(|key| context.state(key));
        let buds = self.blocks.buds.map(|key| context.state_with(key, &[("facing", "up"), ("waterlogged", "false")]));
        let cube = context.state(self.blocks.cube);
        let squared = self.radius * self.radius;
        for bx in (x - 10).max(chunk.min[0])..=(x + 10).min(chunk.max[0]) {
            for bz in (z - 10).max(chunk.min[2])..=(z + 10).min(chunk.max[2]) {
                let (dx, dz) = (bx - x, bz - z);
                let chamber = dx.abs() <= 1 && dz.abs() <= 1;
                let horizontal = 0.7 * (dx * dx + dz * dz) as f32;
                for dy in -9i32..=8 {
                    let vertical = if dy > 0 { 1.4 } else { 0.8 };
                    let shell = horizontal + vertical * ((dy * dy) as f32) < squared;
                    let state = match (chamber, dx, dy, dz) {
                        (true, 0, 0, 0) => cube,
                        (true, _, -1..=1, _) => air,
                        (true, _, -2 | 2, _) => sky,
                        _ if shell => sky,
                        _ => continue,
                    };
                    self.put(context, [bx, y + dy, bz], state);
                }
                if chamber {
                    let draw = self.draw(bx, bz);
                    let tier = if (dx, dz) == (1, 0) { 1 + (draw % 4) as usize } else { (draw % 5) as usize };
                    self.put(context, [bx, y - 1, bz], quartz[tier]);
                    if (dx, dz) == (1, 0) {
                        self.put(context, [bx, y, bz], buds[3]);
                    } else if (dx, dz) != (0, 0) && tier != 0 && draw / 5 % 10 < 7 {
                        self.put(context, [bx, y, bz], buds[(draw / 50 % 3) as usize]);
                    }
                }
            }
        }
    }

    // Draw a stable value for each core column even when four separate chunks place the core.
    fn draw(&self, x: i32, z: i32) -> u64 {
        let mut n = self.core_seed as u64 ^ (x as u64).rotate_left(32) ^ (z as u64);
        n = (n ^ (n >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        n = (n ^ (n >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        n ^ (n >> 31)
    }

    fn put(&self, context: &mut dyn PieceContext, pos: [i32; 3], state: BlockState) {
        if let Some(before) = context.block(pos)
            && before.block() != self.blocks.bedrock && before != state
        {
            context.set_block(pos, state);
        }
    }
}
