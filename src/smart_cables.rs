use crate::{cables, placement::face_name, power::Power};
use mod_api::*;
use std::sync::Arc;

pub(crate) const COVERED: &str = "ae2:fluix_covered_cable";
pub(crate) const SMART: &str = "ae2:fluix_smart_cable";
pub(crate) const DENSE_COVERED: &str = "ae2:fluix_covered_dense_cable";
pub(crate) const DENSE_SMART: &str = "ae2:fluix_smart_dense_cable";
pub(crate) const CHANNELS: &str = "ae2_channels";
pub(crate) const ONLINE_FACES: &str = "ae2_online_faces";
pub(crate) const COLORS: [&str; 16] = ["white","light_gray","gray","black","lime","yellow","orange","brown",
    "red","pink","magenta","purple","blue","light_blue","cyan","green"];
pub(crate) const FAMILIES: [&str;5] = ["glass_cable","covered_cable","smart_cable","covered_dense_cable","smart_dense_cable"];

pub(crate) fn variants() -> impl Iterator<Item=(String,usize)> {
    COLORS.into_iter().flat_map(|color|FAMILIES.iter().enumerate().map(move |(family,suffix)|(format!("ae2:{color}_{suffix}"),family)))
}

pub(crate) fn cable_color(id:&str)->Option<&str> {
    let name=id.strip_prefix("ae2:")?;
    for suffix in FAMILIES {
        if let Some(prefix)=name.strip_suffix(suffix).and_then(|prefix|prefix.strip_suffix('_')) {
            return COLORS.contains(&prefix).then_some(prefix);
        }
    }
    None
}

pub(crate) fn family(id:&str)->Option<usize> {
    let name=id.strip_prefix("ae2:")?;
    FAMILIES.iter().position(|suffix|name.strip_suffix(suffix).and_then(|prefix|prefix.strip_suffix('_'))
        .is_some_and(|color|color=="fluix" || COLORS.contains(&color)))
}

pub(crate) fn compatible(first:&str,second:&str)->bool {
    match (cable_color(first),cable_color(second)) {
        (Some(a),Some(b))=>a==b,
        _=>true,
    }
}

fn indicator_color(id:&str)->u32 {
    match cable_color(id) {
        Some("white")=>0xe0e0e0,Some("light_gray")=>0xa09fa0,Some("gray")=>0x6c6b6c,
        Some("black")=>0x3b3b3b,Some("lime")=>0x70e259,Some("yellow")=>0xffe359,Some("orange")=>0xeca23c,
        Some("brown")=>0x7e5c16,Some("red")=>0xd73e42,Some("pink")=>0xff99bb,Some("magenta")=>0xd5719c,
        Some("purple")=>0x915dcd,Some("blue")=>0x3894ff,Some("light_blue")=>0x70d2ff,Some("cyan")=>0x2fccb7,
        Some("green")=>0x17b86d,_=>0x915dcd,
    }
}

pub(crate) fn is_cable(id: &str) -> bool {
    matches!(id, cables::GLASS | cables::MOUNTED | cables::MOUNTED_SMART | COVERED | SMART | DENSE_COVERED | DENSE_SMART) || cable_color(id).is_some()
}

pub(crate) fn register(registrar: &mut dyn Registrar, power: Arc<Power>) {
    let variants:Vec<_>=variants().filter_map(|(id,family)|matches!(family,2|4).then_some((id,family==4))).collect();
    for (id, dense) in [(SMART.to_owned(), false), (DENSE_SMART.to_owned(), true)].into_iter().chain(variants) {
        let entity = registrar.block_entity_type(&id).blocks(&[&id]).build();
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
        let id=event.state.block().id(host);
        let original=cables::source_id(&event.entity.nbt,&id);
        for (bank, (lit, color)) in [(visible.min(4), indicator_color(&original)), ((visible - 4).max(0), 0xf9f9f9)].into_iter().enumerate() {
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
