use crate::{cables, placement::face_name, power::Power};
use mod_api::*;
use std::sync::Arc;

pub(crate) const COVERED: &str = "ae2:fluix_covered_cable";
pub(crate) const SMART: &str = "ae2:fluix_smart_cable";
pub(crate) const DENSE_COVERED: &str = "ae2:fluix_covered_dense_cable";
pub(crate) const DENSE_SMART: &str = "ae2:fluix_smart_dense_cable";
pub(crate) const CHANNELS: &str = "ae2_channels";
pub(crate) const ONLINE_FACES: &str = "ae2_online_faces";

pub(crate) fn is_cable(id: &str) -> bool {
    matches!(id, cables::GLASS | cables::MOUNTED | cables::MOUNTED_SMART | COVERED | SMART | DENSE_COVERED | DENSE_SMART)
}

pub(crate) fn register(registrar: &mut dyn Registrar, power: Arc<Power>) {
    for (id, dense) in [(SMART, false), (DENSE_SMART, true)] {
        let entity = registrar.block_entity_type(id).blocks(&[id]).build();
        registrar.block_entity_part(&entity, SmartCable { dense, power: power.clone() }).expect("register smart cable");
    }
}

pub(crate) fn models(models: &mut Vec<String>) {
    for dense in [false, true] {
        for straight in [false, true] {
            for bank in 0..=1 {
                for count in 0..=4 { models.push(model(dense, straight, bank, count)); }
            }
        }
    }
}

fn model(dense: bool, straight: bool, bank: usize, count: i32) -> String {
    let kind = if dense { "dense_smart" } else { "smart" };
    let geometry = if straight { "straight_" } else { "" };
    format!("ae2:block/hz_cable/{kind}_{geometry}channels_{bank}{count}")
}

pub(crate) fn north_to(side: Direction) -> ([f32; 3], f32) {
    match side {
        Direction::North => ([0.0, 1.0, 0.0], 0.0),
        Direction::South => ([0.0, 1.0, 0.0], 180.0),
        Direction::West => ([0.0, 1.0, 0.0], 90.0),
        Direction::East => ([0.0, 1.0, 0.0], -90.0),
        Direction::Up => ([1.0, 0.0, 0.0], 90.0),
        Direction::Down => ([1.0, 0.0, 0.0], -90.0),
    }
}

pub(crate) fn draw(host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>, dense: bool, allow_straight: bool) {
    let counts = event.entity.nbt.get(&CHANNELS.into()).and_then(|tag| match tag { Tag::IntArray(values) => Some(values.as_slice()), _ => None });
    let states = host.block_states();
    let mask = Direction::ALL.into_iter().fold(0u8, |mask, side| {
        if event.state.property(&states, face_name(side)).ok().flatten() == Some("true") { mask | (1 << side as u8) } else { mask }
    });
    let straight = allow_straight && matches!(mask, 3 | 12 | 48);
    for (index, side) in Direction::ALL.into_iter().enumerate() {
        if mask & (1 << index) == 0 { continue; }
        let count = counts.and_then(|values| values.get(index)).copied().unwrap_or(0).clamp(0, if dense { 32 } else { 8 });
        let visible = if dense { (count + 3) / 4 } else { count };
        let (axis, angle) = north_to(side);
        event.draw.push();
        if angle != 0.0 { event.draw.rotate_about(axis, angle, [0.5; 3]); }
        for (bank, (lit, color)) in [(visible.min(4), 0x5a479e), ((visible - 4).max(0), 0xe2a3e3)].into_iter().enumerate() {
            if let Some(model) = Identifier::parse(&model(dense, straight, bank, lit)).ok()
                .and_then(|id| host.render_assets().model(&id).ok())
            {
                let _ = event.draw.terrain_model(model, TerrainModelOptions::default().with_tint(color));
            }
        }
        event.draw.pop();
        if straight { break; }
    }
}

struct SmartCable { dense: bool, power: Arc<Power> }

#[mod_api::horizon_part]
impl BlockPart for SmartCable {}

#[mod_api::horizon_part]
impl BlockEntityPart for SmartCable {
    fn block_entity_ticks(&self, _: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        self.power.sample(host.dimension(), event.pos, 0);
    }

    fn block_entity_update_tag(&self, event: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let key = CHANNELS.into();
        let counts = event.entity.nbt.get(&key)?.clone();
        Some([(key, counts)].into())
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        draw(host, event, self.dense, true);
        event.draw.keep();
    }
}
