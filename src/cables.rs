use crate::buses::{self, Kind};
use crate::placement::face_name;
use crate::power;
use crate::smart_cables;
use mod_api::*;

pub(crate) const GLASS: &str = "ae2:fluix_glass_cable";
pub(crate) const MOUNTED: &str = "ae2:mounted_fluix_glass_cable";
pub(crate) const MOUNTED_SMART: &str = "ae2:mounted_fluix_smart_cable";
pub(crate) const WRENCHES: [&str; 3] = ["ae2:certus_quartz_wrench", "ae2:nether_quartz_wrench", crate::network_status::TOOL];
const CONNECTOR: &str = "ae2:block/hz_part/bus_cable_mount";
pub(crate) const SOURCE: &str = "ae2_cable_type";
pub(crate) const NEIGHBORS: [[i32; 3]; 6] = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]];

type CableTick = (LevelRef, [i32;3], Compound);
thread_local! {
    static TICKING_CABLE: std::cell::RefCell<Option<CableTick>> = const { std::cell::RefCell::new(None) };
}

struct CableTickGuard(Option<CableTick>);
impl CableTickGuard {
    fn enter(level:LevelRef,pos:[i32;3],data:&Compound)->Self {
        Self(TICKING_CABLE.with(|current|current.replace(Some((level,pos,data.clone())))))
    }
}
impl Drop for CableTickGuard {
    fn drop(&mut self) { TICKING_CABLE.with(|current| {current.replace(self.0.take());}); }
}

pub(crate) fn data_at(host:&dyn Host,level:LevelRef,pos:[i32;3])->Option<Compound> {
    host.block_entity(level,pos).and_then(|entity|entity.data(host)).or_else(|| {
        TICKING_CABLE.with(|current|current.borrow().as_ref()
            .filter(|(current_level,current_pos,_)|*current_level==level&&*current_pos==pos).map(|(_,_,data)|data.clone()))
    })
}

pub(crate) fn register(registrar: &mut dyn Registrar, interfaces:std::sync::Arc<crate::interface::Interfaces>,power:std::sync::Arc<power::Power>) -> std::collections::HashMap<String,ItemKey> {
    for (id, smart) in [(MOUNTED, false), (MOUNTED_SMART, true)] {
        let entity = registrar.block_entity_type(id).blocks(&[id]).build();
        registrar.block_entity_part(&entity, MountedCable { smart, interfaces:interfaces.clone(),power:power.clone() }).expect("register mounted ME cable entity");
        crate::interface::register_mount_storage(registrar, id);
        let key=registrar.block_key(id);
        registrar.block_part(key, MountedPlacement);
        registrar.block_energy(&key,ModEnergyBuffer{ capacity:3_200_000,max_insert:3_200_000,max_extract:3_200_000,insert_faces:[true;6],extract_faces:[false;6]});
        crate::capabilities::register(registrar,&ENERGY,false,BlockProviderOf::EnergyHandler,&key,move|host,at,_,entity|{
            if let Some(tunnel)=crate::p2p::energy(host,at,entity) {return Some(tunnel);}
            // The grid drains the internal buffer without a side. External
            // machines can only insert through an installed acceptor.
            let allowed=entity.and_then(|be|be.data(host)).is_some_and(|data| match at.side {
                Some(side)=>installed(&data,side)==Some(Kind::Acceptor),
                None=>Direction::ALL.into_iter().any(|s|installed(&data,s)==Some(Kind::Acceptor)),
            });
            (!allowed).then(||Box::new(EmptyEnergyHandler)as Box<dyn EnergyHandler>)
        });
    }
    [GLASS.to_owned(),smart_cables::COVERED.to_owned(),smart_cables::SMART.to_owned()].into_iter()
        .chain(smart_cables::variants().filter_map(|(id,family)|(family<3).then_some(id)))
        .map(|id| {let key=registrar.item_key(&id);(id,key)}).collect()
}

pub(crate) fn mounted_id(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<&'static str> {
    match level.block(host, pos)?.id(host).as_str() {
        MOUNTED => Some(MOUNTED), MOUNTED_SMART => Some(MOUNTED_SMART), _ => None,
    }
}

pub(crate) fn accepts_bus(id: &str) -> bool { matches!(id, MOUNTED | MOUNTED_SMART) || smart_cables::family(id).is_some_and(|family| family<3) }

pub(crate) fn source_id(data:&Compound, fallback:&str)->String {
    if let Some(Tag::String(id))=data.get(&SOURCE.into()) && let Ok(id)=id.to_string() && smart_cables::family(&id).is_some_and(|family|family<3) { id }
    else if fallback==MOUNTED { GLASS.into() }
    else if fallback==MOUNTED_SMART { smart_cables::SMART.into() }
    else { fallback.to_owned() }
}

pub(crate) fn color_id_at(host:&dyn Host,level:LevelRef,pos:[i32;3])->Option<String> {
    let id=level.block(host,pos)?.id(host);
    if !matches!(id.as_str(),MOUNTED|MOUNTED_SMART) { return Some(id); }
    Some(data_at(host,level,pos).map_or_else(||source_id(&Compound::new(),&id),|data|source_id(&data,&id)))
}

pub(crate) fn models(models: &mut Vec<String>) {
    models.push(CONNECTOR.to_owned());
    for kind in Kind::ALL {
        for suffix in ["", "_unlit", "_lit"] {
            models.push(model_name(kind, suffix));
        }
    }
    for color in std::iter::once("fluix").chain(smart_cables::COLORS) {
        let prefix=if color=="fluix" { String::new() } else { format!("{color}_") };
        for model in ["glass_fluix_core","glass_fluix_arm_down","glass_fluix_arm_up","glass_fluix_arm_north","glass_fluix_arm_south","glass_fluix_arm_west","glass_fluix_arm_east",
            "covered_core","covered_arm","smart_core","smart_arm"] {
            models.push(format!("ae2:block/hz_cable/{prefix}{model}"));
        }
    }
}

fn model_name(kind: Kind, suffix: &str) -> String {
    format!("ae2:block/hz_part/{}{}{suffix}",if matches!(kind,Kind::Terminal|Kind::Craft|Kind::Access|Kind::Pattern|Kind::Acceptor){"mounted_"}else{""}, kind.id().trim_start_matches("ae2:"))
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
    if let Some(Tag::Byte(n))=data.get(&mount_key(face).into()){Kind::ALL.get((*n as usize).wrapping_sub(1)).copied()}else{None}
}
/// Swap the part on a face for another kind (a P2P tunnel's attunement).
pub(crate) fn set_installed(data: &mut Compound, face: Direction, kind: Kind) {
    data.insert(mount_key(face).into(), Tag::Byte(kind.index() as i8 + 1));
}
pub fn part_face(host:&dyn Host,level:LevelRef,pos:[i32;3],kind:Kind)->Option<Direction>{
    let data=data_at(host,level,pos)?;
    Direction::ALL.into_iter().find(|&face|installed(&data,face)==Some(kind))
}
pub fn has(host:&dyn Host,level:LevelRef,pos:[i32;3],id:&str)->bool{
    mounted_id(host,level,pos).is_some()&&Kind::from_id(id).and_then(|k|part_face(host,level,pos,k)).is_some()
}
pub fn access(host:&mut dyn ServerHost,level:LevelRef,pos:[i32;3],id:&str)->Option<power::PoweredStorage>{
    if mounted_id(host,level,pos).is_none(){return power::access_network(host,level,pos);}
    let face=part_face(host,level,pos,Kind::from_id(id)?)?;
    let (net,mask)=power::access_mounted(host,level,pos)?;
    (mask&bit(face)!=0).then_some(net)
}

pub(crate) fn interact(m:&crate::Mod, host: &mut dyn ServerHost, click: &BlockClick<'_>) -> Option<InteractionResult> {
    let buses=&m.buses;let interfaces=&m.interfaces;
    let player = host.player(click.player)?;
    let level = player.level(host)?;
    let state = level.block_state(host, click.pos)?;
    let block = state.block().id(host);
    let held = click.stack.map(|stack| stack.item().id(host));
    let face = Direction::ALL.into_iter().find(|side| side.normal() == click.hit.face)?;
    let part = held.as_deref().and_then(|id|Kind::from_id(id).or_else(||crate::api::part(id).map(|_|Kind::Import)));

    if accepts_bus(&block) {
        let remove=held.as_deref().is_some_and(|id|WRENCHES.contains(&id)) && player.is_secondary_use_active(host)==Some(true);
        if (held.as_deref()==Some(crate::facade::ID) || remove)
            && let Some(result)=crate::facade::interact(host,click,level,state,face,remove) {
            return Some(result);
        }
        // P2PTunnelPart.onUseItemOn: attunement items and the Memory Card act on
        // a tunnel before anything else the held item could do.
        if matches!(block.as_str(), MOUNTED | MOUNTED_SMART)
            && !(held.as_deref().is_some_and(|id| WRENCHES.contains(&id)) && player.is_secondary_use_active(host) == Some(true))
            && let Some(entity) = host.block_entity(level, click.pos)
            && let Some(data) = entity.data(host)
            && let Some((side, kind)) = hit_bus(click, &data, block == MOUNTED_SMART).filter(|(_, kind)| kind.tunnel())
            && let Some(result) = crate::p2p::interact(host, click, level, entity, side, kind)
        {
            return Some(result);
        }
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
                    if kind.tunnel() { crate::p2p::removed(host, level, crate::p2p::End::new(click.pos, side), kind); }
                    buses.close_removed(host, level, click.pos, side);
                    interfaces.close_removed(host,level,click.pos,side);
                    crate::swing_hand(host, click.player, click.hand, false);
                }
                return Some(result);
            }
            if let Some((side,_))=mounted && let Some(id)=crate::api::part_id(&data,side) {
                return Some(crate::api::part(&id).map_or(InteractionResult::Fail,|part|(part.interact)(host,level,click.pos,side,click.player)));
            }
            if let Some((side, kind)) = mounted && kind.monitor()
                && let Some(result) = crate::parts::use_monitor(host, click, level, side, kind) {
                return Some(result);
            }
            if let Some((side, kind)) = mounted && player.is_secondary_use_active(host) != Some(true) {
                return match kind{
                    Kind::Interface=>interfaces.open_mounted(host,click,side),
                    Kind::Terminal|Kind::Craft=>m.terminals.open(host,&m.power,click,kind==Kind::Craft),
                    Kind::Pattern=>m.pattern_terminals.open(host,click),
                    Kind::Access=>m.pattern_access.open(host,click),
                    Kind::Provider=>crate::devices::open_flat(host,click),
                    Kind::Acceptor=>None,
                    Kind::Formation=>buses.open(host,click,kind,Some(side)),
                    _ if !matches!(kind,Kind::Import|Kind::Export|Kind::Storage)=>None,
                    _=>buses.open(host,click,kind,Some(side))
                };
            }
        }
    } else if held.as_deref().is_some_and(|id|smart_cables::family(id).is_some_and(|family|family<3)) && let Some(kind) = Kind::from_id(&block) {
        if kind.index()>=3 {return None;}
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

pub(crate) fn hit_bus(click: &BlockClick<'_>, data: &Compound, smart: bool) -> Option<(Direction, Kind)> {
    let local = std::array::from_fn::<_, 3, _>(|i| click.hit.point[i] - f64::from(click.pos[i]));
    Direction::ALL.into_iter().find_map(|side| {
        let kind = installed(data, side)?;
        let normal = side.normal();
        let depth = local.iter().zip(normal).map(|(&point, direction)| (0.5 - point) * f64::from(direction)).sum::<f64>() + 0.5;
        let radius = if depth < 0.127 { face_radius(kind) } else { 0.1895 };
        let neck = if smart { 5.0 / 16.0 } else { 6.0 / 16.0 };
        if depth > neck + 0.002 || depth < -0.002 { return None; }
        local.iter().zip(normal).all(|(&point, direction)| direction != 0 || (point - 0.5).abs() <= radius)
            .then_some((side, kind))
    })
}

/// Half the width of a part's face plate (`getBoxes`), for hit tests.
pub(crate) fn face_radius(kind: Kind) -> f64 {
    match kind {
        Kind::Annihilation | Kind::Formation => 0.5,
        Kind::Anchor | Kind::Toggle | Kind::InvertedToggle | Kind::Import | Kind::Export => 0.252,
        _ => 0.46,
    }
}

pub(crate) fn cable_state(host: &dyn Host, level: LevelRef, pos: [i32; 3], mask: u8, powered: bool, original:&str, covered:bool) -> Option<BlockState> {
    let glass=smart_cables::family(original)==Some(0);
    let mut definition = match (mask == 0 && !covered, glass) {
        (true, false) => format!("{original}["),
        (true, true) => format!("{original}[x_core=false,"),
        (false, false) => format!("{MOUNTED_SMART}[mounts={mask},powered={powered},"),
        (false, true) => format!("{MOUNTED}[mounts={mask},powered={powered},"),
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
    let mut data = entity.data(host)?;
    let range=match kind{Kind::Craft=>66..75,Kind::Pattern=>75..77,Kind::Provider=>77..86,_=>0..0};
    let held:Vec<_>=range.filter_map(|n|Some((n,entity.item_slot(host,n).ok()??))).collect();
    if !held.is_empty(){
        let returned=host.transaction(|host,tx|{
            for (n,s) in &held{
                if crate::terminal::insert_inventory(host,tx,player.uuid(),&ItemResource::of(s),s.count())!=s.count()||entity.set_item_slot(host,tx,*n,None)!=Ok(true){return Err(())}
            }Ok(())
        });
        if returned.is_err(){return Some(InteractionResult::Fail);}
    }
    let original=source_id(&data,&state.block().id(host));
    let covered=crate::facade::any(&data);
    let replacement = cable_state(host, level, pos, mask, powered, &original, covered)?;
    let item = if let Some(id)=crate::api::part_id(&data,face){
        data.remove(&crate::api::part_key(face).into());
        crate::api::part(&id)?.item
    }else{host.item_key(&Identifier::parse(kind.id()).ok()?)?};
    let mut stack = ItemStack::new(item, 1)?;
    if matches!(kind,Kind::Interface|Kind::Provider) { crate::interface::retain_mount_config(&mut stack,&data,face); } else {buses::retain_settings(&mut stack, &data, Some(face));}
            if kind==Kind::Annihilation {crate::parts::retain_enchants(&data,face,&mut stack);}
    data.remove(&mount_key(face).into());
    data.remove(&crate::parts::plane_key(face).as_str().into());
    buses::clear_settings(&mut data, Some(face));
    data.remove(&buses::placer_key(Some(face)).as_str().into());
    if matches!(kind,Kind::Interface|Kind::Provider) {
        if !crate::interface::take_mount_storage(host,level,pos,entity,face,player) {return Some(InteractionResult::Fail);}
        data=entity.data(host)?;
        if kind==Kind::Provider {crate::provider::detached(&mut data);}
        data.remove(&mount_key(face).into());
        crate::interface::clear_mount_config(&mut data,face);
    }
    let flags = BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS;
    if level.set_block(host, pos, replacement, flags) != Ok(true) { return Some(InteractionResult::Fail) }
    if (mask != 0 || covered) && entity.replace_data(host, data) != Ok(true) {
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
    if kind.single()&&has(host,level,click.pos,kind.id()){return Some(InteractionResult::Fail);}
    let mask = mount_mask(host, state) | bit(face);
    let powered = state.property(&host.block_states(), "powered").ok().flatten() == Some("true");
    let block=state.block().id(host);
    let original=if smart_cables::family(&block).is_some() { block }
        else if matches!(block.as_str(),MOUNTED|MOUNTED_SMART) { source_id(&host.block_entity(level,click.pos)?.data(host)?,&block) }
        else { held_stack.item().id(host) };
    let mounted = cable_state(host, level, click.pos, mask, powered, &original, false)?;
    let mut data = Compound::new();
    data.insert(mount_key(face).into(), Tag::Byte(kind.index() as i8 + 1));
    if kind==Kind::Storage {buses::remember_placer(&mut data,Some(face),click.player);}
    let held_id=held_stack.item().id(host);
    if kind==Kind::Annihilation && let Some(patch)=held_stack.components().map(Compound::from)
        && let Some(levels)=patch.get(&"minecraft:enchantments".into()){
        data.insert(crate::parts::plane_key(face).as_str().into(),levels.clone());
    }
    if kind==Kind::Import && crate::api::part(&held_id).is_some(){
        data.insert(crate::api::part_key(face).into(),Tag::String(held_id.as_str().into()));
    }
    data.insert(SOURCE.into(),Tag::String(original.as_str().into()));
    if matches!(kind,Kind::Interface|Kind::Provider) {crate::interface::move_mount_config(settings,&mut data,face);} else {buses::move_settings(settings, None, &mut data, Some(face));}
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

pub(crate) fn add_drops(level: &dyn LevelHost, event: &mut BlockDropsEvent<'_>, items: [ItemKey; Kind::COUNT], cable_items:&std::collections::HashMap<String,ItemKey>,facade:Option<ItemKey>) {
    let block = level.state_block(event.state);
    if !matches!(block, Some(MOUNTED | MOUNTED_SMART | buses::IMPORT | buses::EXPORT | buses::STORAGE)) { return }
    let Some(data) = event.block_entity.and_then(|entity| level.block_entity_data(entity)) else { return };
    if let Some(kind) = block.and_then(Kind::from_id) {
        let item = items[kind.index()];
        for drop in event.drops.iter_mut().filter(|drop| drop.stack.item() == item) {
            buses::retain_settings(&mut drop.stack, &data, None);
        }
        return;
    }
    let Some(example) = event.drops.first().cloned() else { return };
    if let Some(item)=facade {
        for stack in crate::facade::drops(&data,item) {
            let mut drop=example.clone();drop.stack=stack;event.drops.push(drop);
        }
    }
    if let Some(&item)=cable_items.get(&source_id(&data,block.unwrap_or(MOUNTED)))
        && let Some(first)=event.drops.first_mut() && let Some(stack)=ItemStack::new(item,1) {
        first.stack=stack;
    }
    for face in Direction::ALL {
        if let Some(kind) = installed(&data, face)
            && let Some(item)=match crate::api::part_id(&data,face) {
                Some(id)=>crate::api::part(&id).map(|p|p.item),None=>Some(items[kind.index()])
            }
            && let Some(mut stack) = ItemStack::new(item, 1)
        {
            if matches!(kind,Kind::Interface|Kind::Provider) { crate::interface::retain_mount_config(&mut stack,&data,face); } else {buses::retain_settings(&mut stack, &data, Some(face));}
            if kind==Kind::Annihilation {crate::parts::retain_enchants(&data,face,&mut stack);}
            let mut drop = example.clone();
            drop.stack = stack;
            event.drops.push(drop);
        }
    }
}

struct MountedCable { smart: bool,power:std::sync::Arc<power::Power>,interfaces:std::sync::Arc<crate::interface::Interfaces> }

#[mod_api::horizon_part]
impl BlockPart for MountedCable {}

struct MountedPlacement;
#[mod_api::horizon_part]
impl BlockPart for MountedPlacement {
    // Placing another part uses the face handler, never replacement of
    // the entire carrier (which can contain patterns and upgrades).
    fn can_be_replaced(&self, _: &dyn LevelHost, _: &mut CanBeReplacedEvent<'_>) -> Option<bool> {
        Some(false)
    }
}

#[derive(Default)]
struct Geometry {
    shapes: std::collections::HashMap<BlockEntityRef, u64>,
    dirty: std::collections::HashSet<[i32;3]>,
}
static GEOMETRY: std::sync::LazyLock<std::sync::Mutex<Geometry>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(Geometry::default()));

pub(crate) fn reset_geometry() { *GEOMETRY.lock().unwrap() = Geometry::default(); }

pub(crate) fn flush_geometry(h:&mut dyn ClientHost) {
    let sections = {
        let mut g = GEOMETRY.lock().unwrap();
        if g.dirty.is_empty() { return; }
        // Limit work per frame without discarding changes in larger networks.
        let sections: Vec<_> = g.dirty.iter().take(128).copied().collect();
        for section in &sections { g.dirty.remove(section); }
        sections
    };
    for section in sections { let _ = h.remesh_section(section,false); }
}

#[mod_api::horizon_part]
impl BlockEntityPart for MountedCable {
    fn block_entity_data_received(&self,h:&dyn ClientHost,e:&mut BlockEntityDataReceivedEvent<'_>) {
        // Only invalidate terrain for a changed cover, part or cable family.
        // Channel counts and monitor values use the block entity renderer.
        let Some(pos) = e.entity.position(h) else {return};
        let Some(data) = e.entity.data(h) else {return};
        use std::hash::{Hash,Hasher};
        let mut signature=std::collections::hash_map::DefaultHasher::new();
        for face in Direction::ALL {
            installed(&data,face).map(|k| k.index()).hash(&mut signature);
            for name in [crate::facade::key(face),crate::api::part_key(face).to_owned()] {
                if let Some(Tag::String(s))=data.get(&name.as_str().into()) {
                    name.hash(&mut signature);
                    s.to_string().ok().hash(&mut signature);
                }
            }
        }
        source_id(&data,MOUNTED).hash(&mut signature);
        let shape=signature.finish();
        let mut g=GEOMETRY.lock().unwrap();
        if g.shapes.get(&e.entity)==Some(&shape) {return;}
        if g.shapes.len()>=1024 {g.shapes.clear();}
        g.shapes.insert(e.entity,shape);
        if e.source==BlockEntityDataSource::UpdatePacket {
            g.dirty.insert(pos.map(|x|x>>4));
        }
    }

    fn can_place_item(&self,event:&mut CanPlaceItemEvent<'_>)->Option<bool>{
        let slot=event.slot as usize;
        Some((slot>=66&&slot<86)||slot<66 && Direction::ALL.get(slot/11).is_some_and(|&face|matches!(installed(&event.entity.nbt,face),Some(Kind::Interface|Kind::Provider))))
    }
    fn block_entity_ticks(&self, _: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_update_tag(&self, event: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some(Direction::ALL.into_iter().map(|face| mount_key(face).to_owned())
            .chain(Direction::ALL.into_iter().map(|f|crate::api::part_key(f).to_owned()))
            .chain([smart_cables::ONLINE_FACES, smart_cables::CHANNELS, SOURCE].map(str::to_owned)).chain(Direction::ALL.into_iter().map(crate::facade::key)).chain(crate::p2p::sync_keys()).chain(crate::parts::sync_keys()).filter_map(|name| {
            let key = name.as_str().into();
            let value = event.entity.nbt.get(&key)?.clone();
            Some((key, value))
        }).collect())
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        *event.reply = BlockEntityTickReply::Unchanged;
        let Some(level) = host.level(host.dimension()) else { return };
        if Direction::ALL.into_iter().any(|f|installed(&event.entity.nbt,f)==Some(Kind::Acceptor)){self.power.sample(host.dimension(),event.pos,0);}
        if crate::provider::mode(&event.entity.nbt)==1 && crate::provider::observe(&mut event.entity.nbt,level.has_neighbor_signal(host,event.pos)){
            *event.reply=BlockEntityTickReply::Changed;
        }
        crate::p2p::tick(host, level, event.pos, &event.entity.nbt);
        crate::parts::tick(host, level, event.pos, &event.entity.nbt);
        let Some(tick) = level.game_time(host) else { return };
        if tick.rem_euclid(4)==0 {for face in Direction::ALL {if installed(&event.entity.nbt,face)==Some(Kind::Interface) {self.interfaces.queue_mount(level,event.pos,face);}}}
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
            let neighbor=crate::autocrafting::neighbor(event.pos,side);
            if let Some(other)=level.block_state(host,neighbor).filter(|state|smart_cables::is_cable(&state.block().id(host))) {
                let opposite=face_name(side.opposite());
                let connects=if value=="true" && !mounted_on(host,other,side.opposite()) {"true"} else {"false"};
                if other.property(&host.block_states(),opposite).ok().flatten()!=Some(connects) {
                    host.set_block_property_with(neighbor,opposite,connects,BlockUpdateFlags::CLIENTS.bits() as i32);
                }
            }
        }
        if Direction::ALL.into_iter().any(|f|installed(&event.entity.nbt,f)==Some(Kind::Provider)){crate::autocrafting::queue_provider(level,event.pos);}
        let _source = CableTickGuard::enter(level,event.pos,&event.entity.nbt);
        let access = power::access_mounted(host, level, event.pos);
        if let Some((network, mask)) = access.as_ref() { crate::parts::tick_planes(host, level, event.pos, &event.entity.nbt, network, *mask); }
        buses::tick_mounts(host, level, event, tick, access.as_ref().map(|(network, active)| (network, *active)));
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        let mask = match event.entity.nbt.get(&smart_cables::ONLINE_FACES.into()) { Some(Tag::Byte(bits)) => *bits as u8, _ => 0 };
        let original=source_id(&event.entity.nbt,&event.state.block().id(host));
        let family=smart_cables::family(&original).unwrap_or(if self.smart {2} else {0});
        let prefix=smart_cables::cable_color(&original).map_or_else(String::new,|color|format!("{color}_"));
        let stem=match family {0=>"glass_fluix",1=>"covered",_=>"smart"};
        let mut render=|name:String,side:Option<Direction>| {
            if let Ok(id)=Identifier::parse(&name) && let Ok(model)=host.render_assets().model(&id) {
                event.draw.push();
                if let Some(side)=side { let (axis,angle)=smart_cables::north_to(side); if angle!=0.0 {event.draw.rotate_about(axis,angle,[0.5;3]);} }
                let _=event.draw.terrain_model(model,TerrainModelOptions::default());
                event.draw.pop();
            }
        };
        render(format!("ae2:block/hz_cable/{prefix}{stem}_core"),None);
        for side in Direction::ALL {
            if mounted_on(host,event.state,side) || event.state.property(&host.block_states(),face_name(side)).ok().flatten()!=Some("true") {continue;}
            if family==0 {render(format!("ae2:block/hz_cable/{prefix}{stem}_arm_{}",face_name(side)),None);}
            else {render(format!("ae2:block/hz_cable/{prefix}{stem}_arm"),Some(side));}
        }
        if family==2 { smart_cables::draw(host, event, false, false); }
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
            // The mounted terminal and acceptor models already include the 4..6
            // stem. Rendering bus_cable_mount at 5..6 too causes z-fighting.
            let connector = (!matches!(kind, Kind::Anchor | Kind::Terminal | Kind::Craft |
                Kind::Pattern | Kind::Access | Kind::Acceptor)).then(|| CONNECTOR.to_owned());
            if let Some(item)=crate::api::part_id(&event.entity.nbt,side)
                && let Some(name)=crate::api::part_model(&item,lit)
                && let Ok(id)=Identifier::parse(name) && let Ok(model)=host.render_assets().model(&id){
                let _=event.draw.terrain_model(model,TerrainModelOptions::default());
                event.draw.pop();
                continue;
            }
            for name in [model_name(kind, ""), model_name(kind, if lit { "_lit" } else { "_unlit" })].into_iter().chain(connector) {
                if let Ok(id) = Identifier::parse(&name) && let Ok(model) = host.render_assets().model(&id) {
                    let _ = event.draw.terrain_model(model, TerrainModelOptions::default());
                }
            }
            if kind.tunnel() {crate::p2p::draw_frequency(event.draw,crate::p2p::read(&event.entity.nbt,side).freq);}
            if kind.monitor() { crate::parts::draw_monitor(host, event.draw, &event.entity.nbt, side); }
            event.draw.pop();
        }
        crate::facade::draw(host,event);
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
