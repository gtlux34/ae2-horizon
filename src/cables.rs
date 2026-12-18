use crate::buses::{self, Buses, Kind};
use crate::placement::face_name;
use crate::power;
use crate::smart_cables;
use mod_api::*;

pub(crate) const GLASS: &str = "ae2:fluix_glass_cable";
pub(crate) const MOUNTED: &str = "ae2:mounted_fluix_glass_cable";
pub(crate) const MOUNTED_SMART: &str = "ae2:mounted_fluix_smart_cable";
const WRENCHES: [&str; 3] = ["ae2:certus_quartz_wrench", "ae2:nether_quartz_wrench", crate::network_status::TOOL];
const CONNECTOR: &str = "ae2:block/hz_part/bus_cable_mount";
pub(crate) const NEIGHBORS: [[i32; 3]; 6] = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]];

pub(crate) fn register(registrar: &mut dyn Registrar) {
    for (id, smart) in [(MOUNTED, false), (MOUNTED_SMART, true)] {
        let entity = registrar.block_entity_type(id).blocks(&[id]).build();
        registrar.block_entity_part(&entity, MountedCable { smart }).expect("register mounted ME cable entity");
    }
}

pub(crate) fn mounted_id(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<&'static str> {
    match level.block(host, pos)?.id(host).as_str() {
        MOUNTED => Some(MOUNTED), MOUNTED_SMART => Some(MOUNTED_SMART), _ => None,
    }
}

fn accepts_bus(id: &str) -> bool { matches!(id, GLASS | MOUNTED | smart_cables::SMART | MOUNTED_SMART) }

pub(crate) fn models(models: &mut Vec<String>) {
    models.push(CONNECTOR.to_owned());
    for kind in [Kind::Import, Kind::Export] {
        for suffix in ["", "_unlit", "_lit"] {
            models.push(model_name(kind, suffix));
        }
    }
}

fn model_name(kind: Kind, suffix: &str) -> String {
    format!("ae2:block/hz_part/{}{suffix}", kind.id().trim_start_matches("ae2:"))
}

pub(crate) fn mount_mask(host: &dyn Host, state: BlockState) -> u8 {
    state.property(&host.block_states(), "mounts").ok().flatten()
        .and_then(|value| value.parse().ok()).unwrap_or(0)
}

fn bit(face: Direction) -> u8 { 1 << face as u8 }

pub(crate) fn mounted_on(host: &dyn Host, state: BlockState, face: Direction) -> bool {
    mount_mask(host, state) & bit(face) != 0
}

fn mount_key(face: Direction) -> &'static str {
    const KEYS: [&str; 6] = ["ae2_bus_down", "ae2_bus_up", "ae2_bus_north",
        "ae2_bus_south", "ae2_bus_west", "ae2_bus_east"];
    KEYS[face as usize]
}

pub(crate) fn installed(data: &Compound, face: Direction) -> Option<Kind> {
    match data.get(&mount_key(face).into()) {
        Some(Tag::Byte(1)) => Some(Kind::Import),
        Some(Tag::Byte(2)) => Some(Kind::Export),
        _ => None,
    }
}

pub(crate) fn interact(buses: &Buses, host: &mut dyn ServerHost, click: &BlockClick<'_>) -> Option<InteractionResult> {
    let player = host.player(click.player)?;
    let level = player.level(host)?;
    let state = level.block_state(host, click.pos)?;
    let block = state.block().id(host);
    let held = click.stack.map(|stack| stack.item().id(host));
    let face = Direction::ALL.into_iter().find(|side| side.normal() == click.hit.face)?;
    let part = held.as_deref().and_then(Kind::from_id);

    if accepts_bus(&block) {
        if let Some(kind) = part {
            if mounted_on(host, state, face) || power::network_link(host, level, click.pos, face) {
                return Some(InteractionResult::Fail);
            }
            let settings = click.stack.map(buses::item_settings).unwrap_or_default();
            return attach(host, click, level, state, face, kind, &settings);
        }
        if matches!(block.as_str(), MOUNTED | MOUNTED_SMART) {
            let entity = host.block_entity(level, click.pos)?;
            let data = entity.data(host)?;
            let mounted = hit_bus(click, &data, block == MOUNTED_SMART);
            if click.hand == Hand::Main && held.as_deref().is_some_and(|id| WRENCHES.contains(&id))
                && player.is_secondary_use_active(host) == Some(true)
            {
                let (side, kind) = mounted?;
                if player.may_build(host) != Some(true) { return Some(InteractionResult::Fail) }
                let result = detach(host, level, click.pos, state, entity, side, kind, player)?;
                if result == InteractionResult::Consume {
                    buses.close_removed(host, level, click.pos, side);
                    crate::swing_hand(host, click.player, click.hand, false);
                }
                return Some(result);
            }
            if let Some((side, kind)) = mounted && player.is_secondary_use_active(host) != Some(true) {
                return buses.open(host, click, kind, Some(side));
            }
        }
    } else if matches!(held.as_deref(), Some(GLASS | smart_cables::SMART)) && let Some(kind) = Kind::from_id(&block) {
        let side = buses::inventory_face(host, level, click.pos)?;
        let data = host.block_entity(level, click.pos)?.data(host)?;
        return attach(host, click, level, state, side, kind, &data);
    } else if let Some(kind) = part {
        let delta = face.normal();
        let pos = std::array::from_fn(|axis| click.pos[axis] + delta[axis]);
        let existing = level.block_state(host, pos)?;
        if accepts_bus(&existing.block().id(host)) {
            let side = face.opposite();
            if mounted_on(host, existing, side) || power::network_link(host, level, pos, side) {
                return Some(InteractionResult::Fail);
            }
            let mut on_cable = *click;
            on_cable.pos = pos;
            let settings = click.stack.map(buses::item_settings).unwrap_or_default();
            return attach(host, &on_cable, level, existing, side, kind, &settings);
        }
    }
    None
}

fn hit_bus(click: &BlockClick<'_>, data: &Compound, smart: bool) -> Option<(Direction, Kind)> {
    let local = std::array::from_fn::<_, 3, _>(|i| click.hit.point[i] - f64::from(click.pos[i]));
    Direction::ALL.into_iter().find_map(|side| {
        let kind = installed(data, side)?;
        let normal = side.normal();
        let depth = local.iter().zip(normal).map(|(&point, direction)| (0.5 - point) * f64::from(direction)).sum::<f64>() + 0.5;
        let radius = if depth < 0.127 { 0.252 } else { 0.1895 };
        let neck = if smart { 5.0 / 16.0 } else { 6.0 / 16.0 };
        if depth > neck + 0.002 || depth < -0.002 { return None; }
        local.iter().zip(normal).all(|(&point, direction)| direction != 0 || (point - 0.5).abs() <= radius)
            .then_some((side, kind))
    })
}

fn cable_state(host: &dyn Host, level: LevelRef, pos: [i32; 3], mask: u8, powered: bool, smart: bool) -> Option<BlockState> {
    let mut definition = match (mask == 0, smart) {
        (true, true) => format!("{}[", smart_cables::SMART),
        (true, false) => format!("{GLASS}[x_core=false,"),
        (false, true) => format!("{MOUNTED_SMART}[mounts={mask},powered={powered},"),
        (false, false) => format!("{MOUNTED}[mounts={mask},powered={powered},"),
    };
    for side in Direction::ALL {
        let connects = mask & bit(side) == 0 && power::network_link(host, level, pos, side);
        definition.push_str(&format!("{}={connects},", face_name(side)));
    }
    definition.pop();
    definition.push(']');
    host.block_state_id(&definition)
}

fn detach(
    host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], state: BlockState,
    entity: BlockEntityRef, face: Direction, kind: Kind, player: PlayerRef,
) -> Option<InteractionResult> {
    let mask = mount_mask(host, state) & !bit(face);
    let powered = state.property(&host.block_states(), "powered").ok().flatten() == Some("true");
    let replacement = cable_state(host, level, pos, mask, powered, state.block().id(host) == MOUNTED_SMART)?;
    let item = host.item_key(&Identifier::parse(kind.id()).ok()?)?;
    let mut stack = ItemStack::new(item, 1)?;
    let mut data = entity.data(host)?;
    buses::retain_settings(&mut stack, &data, Some(face));
    data.remove(&mount_key(face).into());
    buses::clear_settings(&mut data, Some(face));
    let flags = BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS;
    if level.set_block(host, pos, replacement, flags) != Ok(true) { return Some(InteractionResult::Fail) }
    if mask != 0 && entity.replace_data(host, data) != Ok(true) {
        let _ = level.set_block(host, pos, state, flags);
        return Some(InteractionResult::Fail);
    }
    if player.give_stack(host, stack.clone()).is_err() {
        let _ = level.pop_resource(host, pos, stack);
    }
    let _ = level.play_sound(host, "minecraft:entity.item_frame.remove_item",
        pos.map(|coord| f64::from(coord) + 0.5), SoundSource::Blocks, 0.7, 1.0);
    Some(InteractionResult::Consume)
}

fn attach(host: &mut dyn ServerHost, click: &BlockClick<'_>, level: LevelRef, state: BlockState,
    face: Direction, kind: Kind, settings: &Compound,
) -> Option<InteractionResult> {
    let player = host.player(click.player)?;
    if player.may_build(host) != Some(true) { return Some(InteractionResult::Fail) }
    let creative = player.is_creative(host) == Some(true);
    let held_stack = click.stack?;
    let held = ItemResource::of(held_stack);
    let mask = mount_mask(host, state) | bit(face);
    let powered = state.property(&host.block_states(), "powered").ok().flatten() == Some("true");
    let smart = matches!(state.block().id(host).as_str(), smart_cables::SMART | MOUNTED_SMART)
        || held_stack.item().id(host) == smart_cables::SMART;
    let mounted = cable_state(host, level, click.pos, mask, powered, smart)?;
    let mut data = Compound::new();
    data.insert(mount_key(face).into(), Tag::Byte(if kind == Kind::Import { 1 } else { 2 }));
    buses::move_settings(settings, None, &mut data, Some(face));
    let hand = ItemPlace::PlayerHand { player: click.player, hand: click.hand };
    let flags = BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS;
    let changed = host.transaction(|host, tx| {
        if !creative && hand.extract(host, tx, &held, 1) != 1 { return Err(()) }
        if level.set_block(host, click.pos, mounted, flags) != Ok(true) { return Err(()) }
        let entity = host.block_entity(level, click.pos).ok_or(())?;
        if entity.merge_data(host, data) != Ok(true) { return Err(()) }
        Ok(())
    }).is_ok();
    Some(if changed { crate::swing_and_consume(host, click.player, click.hand) } else { InteractionResult::Fail })
}

pub(crate) fn add_drops(level: &dyn LevelHost, event: &mut BlockDropsEvent<'_>, items: [ItemKey; 2]) {
    let block = level.state_block(event.state);
    if !matches!(block, Some(MOUNTED | MOUNTED_SMART | buses::IMPORT | buses::EXPORT)) { return }
    let Some(data) = event.block_entity.and_then(|entity| level.block_entity_data(entity)) else { return };
    if let Some(kind) = block.and_then(Kind::from_id) {
        let item = items[usize::from(kind == Kind::Export)];
        for drop in event.drops.iter_mut().filter(|drop| drop.stack.item() == item) {
            buses::retain_settings(&mut drop.stack, &data, None);
        }
        return;
    }
    let Some(example) = event.drops.first().cloned() else { return };
    for face in Direction::ALL {
        if let Some(kind) = installed(&data, face)
            && let Some(mut stack) = ItemStack::new(items[usize::from(kind == Kind::Export)], 1)
        {
            buses::retain_settings(&mut stack, &data, Some(face));
            let mut drop = example.clone();
            drop.stack = stack;
            event.drops.push(drop);
        }
    }
}

struct MountedCable { smart: bool }

#[mod_api::horizon_part]
impl BlockPart for MountedCable {}

#[mod_api::horizon_part]
impl BlockEntityPart for MountedCable {
    fn block_entity_ticks(&self, _: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_update_tag(&self, event: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some(Direction::ALL.into_iter().map(mount_key)
            .chain([smart_cables::ONLINE_FACES, smart_cables::CHANNELS]).filter_map(|name| {
            let key = name.into();
            let value = event.entity.nbt.get(&key)?.clone();
            Some((key, value))
        }).collect())
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        *event.reply = BlockEntityTickReply::Unchanged;
        let Some(level) = host.level(host.dimension()) else { return };
        let Some(tick) = level.game_time(host) else { return };
        let offset: i64 = event.pos.iter().map(|&i| i64::from(i)).sum();
        if (tick + offset).rem_euclid(5) != 0 {
            buses::tick_mounts(host, level, event, tick, None);
            return;
        }
        let Some(state) = level.block_state(host, event.pos) else { return };
        for side in Direction::ALL {
            let value = if !mounted_on(host, state, side) && power::network_link(host, level, event.pos, side) { "true" } else { "false" };
            if state.property(&host.block_states(), face_name(side)).ok().flatten() != Some(value) {
                host.set_block_property_with(event.pos, face_name(side), value, BlockUpdateFlags::CLIENTS.bits() as i32);
            }
        }
        let access = power::access_mounted(host, level, event.pos);
        buses::tick_mounts(host, level, event, tick, access.as_ref().map(|(network, active)| (network, *active)));
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        let mask = match event.entity.nbt.get(&smart_cables::ONLINE_FACES.into()) { Some(Tag::Byte(bits)) => *bits as u8, _ => 0 };
        if self.smart { smart_cables::draw(host, event, false, false); }
        for side in Direction::ALL {
            let Some(kind) = installed(&event.entity.nbt, side) else { continue };
            let lit = mask & bit(side) != 0;
            let (axis, angle) = match side {
                Direction::North => ([0.0, 1.0, 0.0], 0.0),
                Direction::South => ([0.0, 1.0, 0.0], 180.0),
                Direction::West => ([0.0, 1.0, 0.0], 90.0),
                Direction::East => ([0.0, 1.0, 0.0], -90.0),
                Direction::Up => ([1.0, 0.0, 0.0], 90.0),
                Direction::Down => ([1.0, 0.0, 0.0], -90.0),
            };
            event.draw.push();
            if angle != 0.0 { event.draw.rotate_about(axis, angle, [0.5; 3]); }
            for name in [model_name(kind, ""), model_name(kind, if lit { "_lit" } else { "_unlit" }), CONNECTOR.to_owned()] {
                if let Ok(id) = Identifier::parse(&name) && let Ok(model) = host.render_assets().model(&id) {
                    let _ = event.draw.terrain_model(model, TerrainModelOptions::default());
                }
            }
            event.draw.pop();
        }
        event.draw.keep();
    }
}
/// Fix cable arms saved before the Inscriber was included in the connection tag.
pub(crate) fn repair_inscriber_links(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) {
    sync_machine_links(host, level, pos, |_, _| true);
}

pub(crate) fn sync_machine_links(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    accepts: impl Fn(&dyn Host, Direction) -> bool,
) {
    for (face, offset) in Direction::ALL.into_iter().zip(NEIGHBORS) {
        let neighbor = std::array::from_fn(|axis| pos[axis] + offset[axis]);
        let Some(state) = level.block_state(host, neighbor)
            .filter(|state| smart_cables::is_cable(&state.block().id(host))) else { continue };
        let property = face_name(face.opposite());
        let connects = if accepts(host, face) && !mounted_on(host, state, face.opposite()) { "true" } else { "false" };
        if state.property(&host.block_states(), property).ok().flatten() != Some(connects) {
            host.set_block_property_with(neighbor, property, connects, BlockUpdateFlags::CLIENTS.bits() as i32);
        }
    }
}
