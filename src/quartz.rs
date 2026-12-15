//! Certus budding follows AE2's growth and wear probabilities.

use mod_api::*;

pub(crate) const QUARTZ: [&str; 5] = [
    "ae2:quartz_block",
    "ae2:damaged_budding_quartz",
    "ae2:chipped_budding_quartz",
    "ae2:flawed_budding_quartz",
    "ae2:flawless_budding_quartz",
];
pub(crate) const BUDS: [&str; 4] = [
    "ae2:small_quartz_bud",
    "ae2:medium_quartz_bud",
    "ae2:large_quartz_bud",
    "ae2:quartz_cluster",
];
const SIDES: [(Direction, [i32; 3]); 6] = [
    (Direction::Down, [0, -1, 0]),
    (Direction::Up, [0, 1, 0]),
    (Direction::North, [0, 0, -1]),
    (Direction::South, [0, 0, 1]),
    (Direction::West, [-1, 0, 0]),
    (Direction::East, [1, 0, 0]),
];

pub(crate) fn register(registrar: &mut dyn Registrar) {
    for (tier, id) in QUARTZ.iter().enumerate().skip(1) {
        let block = registrar.block_key(id);
        registrar.block_part(block, Budding(tier));
    }
}

struct Budding(usize);

#[mod_api::horizon_part]
impl BlockPart for Budding {
    fn random_tick(&self, level: &mut dyn LevelWriteHost, event: &mut RandomTickEvent) -> Flow {
        self.grow(level, [event.pos.x, event.pos.y, event.pos.z]);
        // Replace the budding-amethyst template's own growth.
        Flow::Cancel
    }
}

impl Budding {
    fn grow(&self, level: &mut dyn LevelWriteHost, pos: [i32; 3]) {
        let Some(Some(side)) = level.with_random(|rng| {
            if rng.next_int_bound(5).ok()? != 0 {
                return None;
            }
            rng.next_int_bound(6).ok()
        }) else { return };
        let (direction, offset) = SIDES[side as usize];
        let facing = crate::placement::face_name(direction);
        let target = std::array::from_fn(|axis| pos[axis] + offset[axis]);
        let Some(state) = level.block_state(target) else { return };
        let Some(name) = level.state_block(state) else { return };
        let water = name == "minecraft:water" && level.state_property(state, "level") == Some("0");
        let next = if matches!(name, "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air") || water {
            BUDS[0]
        } else {
            let Some(stage) = BUDS.iter().position(|&bud| bud == name) else { return };
            let Some(&next) = BUDS.get(stage + 1) else { return };
            if level.state_property(state, "facing") != Some(facing) {
                return;
            }
            next
        };
        let waterlogged = water || level.state_property(state, "waterlogged") == Some("true");
        let Some(bud) = level.block_state_id(&format!("{next}[facing={facing},waterlogged={waterlogged}]")) else { return };
        let flags = BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS;
        if level.set_block(target, bud, flags)
            && self.0 < QUARTZ.len() - 1
            && level.with_random(|rng| rng.next_int_bound(12).ok()) == Some(Some(0))
            && let Some(worn) = level.block_state_id(QUARTZ[self.0 - 1])
        {
            level.set_block(pos, worn, flags);
        }
    }
}
