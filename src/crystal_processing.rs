//! Certus processing and the aqueous Fluix recipes from AE2 26.3.3-alpha.
use crate::{cables::NEIGHBORS, inscriber, machine_visuals, placement, power, storage};
use mod_api::*;
use std::collections::HashMap;
use std::sync::Mutex;

pub(crate) const CHARGER: &str = "ae2:charger";
pub(crate) const ACCELERATOR: &str = "ae2:growth_accelerator";
pub(crate) const CRANK: &str = "ae2:crank";
const CERTUS: &str = "ae2:certus_quartz_crystal";
const CHARGED: &str = "ae2:charged_certus_quartz_crystal";
const COMPASS: &str = "ae2:meteorite_compass";
const FLUIX: &str = "ae2:fluix_crystal";
const CHARGE: &str = "ae2:charger_charge";
pub(crate) const MANUAL: &str = "ae2:crank_charge";
const VISIBLE: &str = "ae2:charger_item";
const CRANK_TURN: u32 = 160_000;
const TURN_TICKS: i64 = 18;
const TURN_STARTED: &str = "ae2:crank_started";
pub(crate) const CRANK_HANDLE: &str = "ae2:block/crank_handle";
pub(crate) const CHARGE_CAP: u32 = 10 * CRANK_TURN;
const FE_CAP: i32 = 3_200;

pub(crate) fn register(registrar: &mut dyn Registrar) {
    let fixed = [
        (registrar.item_key("minecraft:book"), registrar.item_key("ae2:guide")),
        (registrar.item_key("ae2:color_applicator"), registrar.item_key("ae2:color_applicator")),
        (registrar.item_key("ae2:matter_cannon"), registrar.item_key("ae2:matter_cannon")),
        (registrar.item_key(CERTUS), registrar.item_key(CHARGED)),
        (registrar.item_key("minecraft:compass"), registrar.item_key(COMPASS)),
        (registrar.item_key(crate::wireless::BASIC),registrar.item_key(crate::wireless::BASIC)),(registrar.item_key(crate::wireless::CRAFT),registrar.item_key(crate::wireless::CRAFT)),
    ];
    // Powered items stay themselves in the Charger; only their battery fills.
    let portable: Vec<_> = crate::portable::ids().map(|id| { let key = registrar.item_key(&id); (key, key) }).collect();
    let rules = Recipes(std::array::from_fn(|i| if i < fixed.len() { fixed[i] } else { portable[i - fixed.len()] }));
    let key = registrar.block_key(CHARGER);
    let charger = Charger(rules);
    registrar.block_part(key, ChargerClick(rules));
    registrar.block_container(&key, ModContainer {
        slots: 1, faces: std::array::from_fn(|_| vec![0]), inputs: vec![0], outputs: vec![0], menu: None,
    });
    crate::capabilities::register(registrar, &ITEMS,true, BlockProviderOf::ResourceHandlerItemResource, &key, move |_, _, _, entity| {
        Some(Box::new(ChargerPort { entity: entity?, rules }))
    });
    let entity = registrar.block_entity_type(CHARGER).blocks(&[CHARGER]).build();
    registrar.block_entity_part(&entity, charger).expect("register Charger");

    let key = registrar.block_key(ACCELERATOR);
    registrar.block_part(key, AcceleratorPlacement);
    let entity = registrar.block_entity_type(ACCELERATOR).blocks(&[ACCELERATOR]).build();
    registrar.block_entity_part(&entity, Accelerator).expect("register Growth Accelerator");
    let crank = registrar.block_key(CRANK);
    registrar.block_part(crank, Crank);
    let entity = registrar.block_entity_type(CRANK).blocks(&[CRANK]).build();
    registrar.block_entity_part(&entity, CrankAnimation).expect("register Crank entity");
    for id in [CHARGER, ACCELERATOR] {
        let key = registrar.block_key(id);
        // The SDK rotates this north-facing mask with the placed machine.
        registrar.block_energy(&key, ModEnergyBuffer {
            capacity: FE_CAP, max_insert: FE_CAP, max_extract: 0,
            insert_faces: std::array::from_fn(|i|accepts_power("north",id==CHARGER,Direction::ALL[i])),
            extract_faces: [false;6],
        });
        registrar.block_energy_facing(&key, "facing");
    }
}

pub(crate) fn nbt_amount(nbt: &Compound, key: &str, cap: u32) -> u32 {
    match nbt.get(&key.into()) {
        Some(Tag::Int(n)) => (*n).clamp(0, cap as i32) as u32,
        _ => 0,
    }
}

pub(crate) fn store(nbt: &mut Compound, key: &str, amount: u32) {
    nbt.insert(key.into(), Tag::Int(amount as i32));
}

fn offset(pos: [i32; 3], side: Direction) -> [i32; 3] {
    std::array::from_fn(|axis| pos[axis] + NEIGHBORS[side as usize][axis])
}

fn accepts_power(facing: &str, charger: bool, side: Direction) -> bool {
    if charger {
        return placement::face_name(side) != facing;
    }
    [side, side.opposite()].into_iter().any(|face| placement::face_name(face) == facing)
}

pub(crate) fn power_side(host: &dyn Host, state: BlockState, charger: bool, side: Direction) -> bool {
    let states = host.block_states();
    let facing = state.property(&states, "facing").ok().flatten().unwrap_or("up");
    accepts_power(facing, charger, side)
}

#[derive(Clone, Copy)]
struct Recipes([(ItemKey, ItemKey); 7 + crate::portable::COUNT]);

impl Recipes {
    fn result(self, item: ItemKey) -> Option<ItemKey> {
        self.0.into_iter().find_map(|(input, result)| (input == item).then_some(result))
    }

    fn is_output(self, item: ItemKey) -> bool {
        self.0.iter().any(|(_, output)| *output == item)
    }
}

struct ChargerClick(Recipes);

#[mod_api::horizon_part]
impl BlockPart for ChargerClick {
    fn state_for_placement(&self, level: &dyn LevelHost, event: &mut StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let (yaw,pitch,sneaking)=placement::angles(event.context.source);
        let pitch = if event.context.face == Direction::Up && !sneaking {
            0.0
        } else {
            pitch
        };
        let (facing, spin) = placement::drive_orientation(yaw, pitch);
        let state = level.state_with_property(event.state, "facing", placement::face_name(facing))?;
        Some(Some(level.state_with_property(state, "spin", spin)?))
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, event: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        self.interact(host, event.click)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        self.interact(host, event.click)
    }
}

impl ChargerClick {
    fn interact(&self, host: &mut dyn ServerHost, click: &BlockClick<'_>) -> Option<InteractionResult> {
        // The client can try the off hand before it gets the server's answer.
        // Only the main hand owns the Charger click, including empty-hand removal.
        if click.hand != Hand::Main { return None; }
        let player = host.player(click.player)?;
        let level = player.level(host)?;
        let entity = host.block_entity(level, click.pos)?;
        let hand = ItemPlace::PlayerHand { player: click.player, hand: click.hand };
        let held = hand.stack(host);
        // Let the player attach the crank or a cable without emptying the machine.
        if held.as_ref().is_some_and(|stack| self.0.result(stack.item()).is_none()) {
            return None;
        }
        let current = entity.item_slot(host, 0).ok()?;
        if current.is_some() && held.is_some() {
            return Some(InteractionResult::Consume);
        }
        let changed = host.transaction(|host, tx| {
            if let Some(stack) = current {
                if entity.set_item_slot(host, tx, 0, None) != Ok(true) {
                    return Err(());
                }
                player.give_stack(host, stack).map_err(|_| ())?;
            } else if let Some(stack) = held {
                let slot = player.selected_slot(host).ok_or(())? as u32;
                let split = stack.split(1);
                let one = split.taken;
                if entity.set_item_slot(host, tx, 0, one) != Ok(true) {
                    return Err(());
                }
                player.set_inventory_slot(host, slot, split.remainder).map_err(|_| ())?;
            } else {
                return Err(());
            }
            Ok(())
        }).is_ok();
        changed.then(|| crate::swing_and_consume(host, click.player, click.hand))
    }
}

struct Charger(Recipes);
#[mod_api::horizon_part]
impl BlockPart for Charger {}

#[mod_api::horizon_part]
impl BlockEntityPart for Charger {
    fn block_entity_ticks(&self, _: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        *event.reply = BlockEntityTickReply::Unchanged;
        let Some(level) = host.level(host.dimension()) else { return };
        let Some(time) = level.game_time(host) else { return };
        if time % 16 == 0 && let Some(state) = level.block_state(host, event.pos) {
            crate::cables::sync_machine_links(host, level, event.pos, |host, side| power_side(host, state, true, side));
        }
        if time % 5 == 0 {
            let charge = nbt_amount(&event.entity.nbt, CHARGE, CHARGE_CAP);
            let manual = nbt_amount(&event.entity.nbt, MANUAL, CHARGE_CAP);
            let fe = nbt_amount(&event.entity.nbt, "energy", FE_CAP as u32);
            let room = CHARGE_CAP - charge;
            let local = room.min(manual);
            let external = fe.min((room - local) / power::MILLI_AE_PER_FE);
            let received = local + external * power::MILLI_AE_PER_FE;
            let from_grid = power::fill_machine(host, event.pos, (room - received).min(800_000));
            let mut next = charge + received + from_grid;
            let input = event.entity.items.first().and_then(Option::as_ref);
            let output = input.filter(|stack| stack.count() == 1)
                .and_then(|stack| self.0.result(stack.item()))
                .and_then(|item| ItemStack::new(item, 1));
            let battery=event.entity.items.first().and_then(Option::as_ref).and_then(|s|crate::wireless::battery(&s.item().id(host)));
            if let Some(b)=battery && let Some(s)=event.entity.items.first_mut().and_then(Option::as_mut){
                // PortableCellItem.getChargeRate: 80 AE/t per battery stage, five ticks per update.
                let budget = if crate::portable::is_cell(&s.item().id(host)) {
                    let cards = crate::wireless::energy(b, s).1.saturating_sub(b.base) / (8 * b.base);
                    next.min(400_000 * (1 + cards as u32))
                } else { next };
                let used=crate::wireless::recharge(b,s,budget);
                if used!=0{next-=used;*event.reply=BlockEntityTickReply::Changed;}
            }else if next >= CHARGE_CAP && let Some(stack) = output {
                event.entity.items[0] = Some(stack);
                next -= CHARGE_CAP;
                *event.reply = BlockEntityTickReply::Changed;
            }
            if next != charge || local != 0 || external != 0 {
                store(&mut event.entity.nbt, CHARGE, next);
                if local != 0 { store(&mut event.entity.nbt, MANUAL, manual - local); }
                if external != 0 { store(&mut event.entity.nbt, "energy", fe - external); }
                *event.reply = BlockEntityTickReply::Changed;
            }
        }
        let shown = event.entity.items.first().and_then(Option::as_ref)
            .map(|stack| stack.item().id(host).to_owned()).unwrap_or_default();
        let old = match event.entity.nbt.get(&VISIBLE.into()) {
            Some(Tag::String(id)) => id.to_string().unwrap_or_default(),
            _ => String::new(),
        };
        if old != shown {
            event.entity.nbt.insert(VISIBLE.into(), Tag::String(shown.as_str().into()));
            host.block_entity_sync(event.pos);
            *event.reply = BlockEntityTickReply::Changed;
        }
    }

    fn can_place_item(&self, event: &mut CanPlaceItemEvent<'_>) -> Option<bool> {
        Some(event.slot == 0 && self.0.result(event.stack.item()).is_some())
    }

    fn block_entity_update_tag(&self, event: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some(event.entity.nbt.get(&VISIBLE.into()).map(|tag| (VISIBLE.into(), tag.clone())).into_iter().collect())
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        let visible = event.entity.nbt.get(&VISIBLE.into()).cloned();
        let Some(Tag::String(id)) = visible else { return };
        let Some(stack) = id.to_string().ok().and_then(|id| storage::item_stack(host, &id, 1)) else { return };
        event.draw.push();
        let facing = machine_visuals::orient(host, event);
        let light = event.draw.light();
        let opening = machine_visuals::open_light(host, event, facing);
        event.draw.set_light(opening);
        event.draw.translate([0.5; 3]);
        event.draw.scale([0.42; 3]);
        event.draw.item(&stack, ItemDisplayContext::None, None, 0);
        event.draw.set_light(light);
        event.draw.pop();
    }
}

struct ChargerPort { entity: BlockEntityRef, rules: Recipes }
impl ResourceHandler<ItemResource> for ChargerPort {
    fn size(&self, _: &mut dyn ServerHost) -> usize { 1 }

    fn resource(&self, host: &mut dyn ServerHost, slot: usize) -> Option<ItemResource> {
        if slot != 0 { return None; }
        let stack = self.entity.item_slot(host, 0).ok()??;
        Some(ItemResource::of(&stack))
    }

    fn amount(&self, host: &mut dyn ServerHost, slot: usize) -> u32 {
        if slot != 0 { return 0; }
        self.entity.item_slot(host, 0).ok().flatten().map_or(0, |stack| stack.count())
    }

    fn capacity(&self, _: &mut dyn ServerHost, slot: usize, _: &ItemResource) -> u32 { u32::from(slot == 0) }

    fn is_valid(&self, _: &mut dyn ServerHost, slot: usize, resource: &ItemResource) -> bool {
        slot == 0 && self.rules.result(resource.as_stack().item()).is_some()
    }

    fn insert(&self, host: &mut dyn ServerHost, tx: &Transaction, slot: usize, resource: &ItemResource, count: u32) -> u32 {
        if count == 0 || !self.is_valid(host, slot, resource) || self.amount(host, slot) != 0 { return 0; }
        let Some(stack) = resource.to_stack(1) else { return 0 };
        u32::from(self.entity.set_item_slot(host, tx, 0, Some(stack)) == Ok(true))
    }

    fn extract(&self, host: &mut dyn ServerHost, tx: &Transaction, slot: usize, resource: &ItemResource, count: u32) -> u32 {
        if slot != 0 || count == 0 { return 0; }
        let Some(stack) = self.entity.item_slot(host, 0).ok().flatten()
            .filter(|stack| self.rules.is_output(stack.item()) && resource.matches(stack)) else { return 0 };
        let taken = count.min(stack.count());
        if self.entity.set_item_slot(host, tx, 0, stack.split(taken).remainder) == Ok(true) { taken } else { 0 }
    }
}

struct AcceleratorPlacement;
#[mod_api::horizon_part]
impl BlockPart for AcceleratorPlacement {
    fn state_for_placement(&self, level: &dyn LevelHost, event: &mut StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        Some(Some(level.state_with_property(event.state, "facing", placement::face_name(event.context.face))?))
    }
}

struct Accelerator;
#[mod_api::horizon_part]
impl BlockPart for Accelerator {}

#[mod_api::horizon_part]
impl BlockEntityPart for Accelerator {
    fn block_entity_ticks(&self, _: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) { event.ticks = true; }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        const INTERVAL: i64 = 10;
        const COST: u32 = 80_000;
        *event.reply = BlockEntityTickReply::Unchanged;
        let Some(level) = host.level(host.dimension()) else { return };
        if !level.game_time(host).is_some_and(|t| (t + i64::from(event.pos[0]) + i64::from(event.pos[2])).rem_euclid(INTERVAL) == 0) {
            return;
        }
        let manual = nbt_amount(&event.entity.nbt, MANUAL, CHARGE_CAP);
        let fe = nbt_amount(&event.entity.nbt, "energy", FE_CAP as u32);
        let used_manual = manual.min(COST);
        let used_fe = fe.min((COST - used_manual) / power::MILLI_AE_PER_FE);
        let needed = COST - used_manual - used_fe * power::MILLI_AE_PER_FE;
        let powered = needed == 0 || power::pay_machine(host, event.pos, needed);
        let value = if powered { "true" } else { "false" };
        let already_set = level.block_state(host, event.pos).is_some_and(|state| {
            state.property(&host.block_states(), "powered").ok().flatten() == Some(value)
        });
        if !already_set {
            host.set_block_property_with(event.pos, "powered", value, BlockUpdateFlags::CLIENTS.bits() as i32);
        }
        if !powered { return; }
        if used_manual != 0 || used_fe != 0 {
            if used_manual != 0 { store(&mut event.entity.nbt, MANUAL, manual - used_manual); }
            if used_fe != 0 { store(&mut event.entity.nbt, "energy", fe - used_fe); }
            *event.reply = BlockEntityTickReply::Changed;
        }
        let Some(eligible) = Identifier::parse("ae2:growth_acceleratable").ok()
            .and_then(|id| host.tags().key(&id)).and_then(|key| host.tags().blocks(key)) else { return };
        for side in Direction::ALL {
            let target = offset(event.pos, side);
            if level.block(host, target).is_some_and(|block| eligible.contains(&block)) {
                level.block_random_tick(host, target);
            }
        }
    }
}

struct Crank;

fn crank_support(level: &dyn LevelHost, state: BlockState, side: Direction) -> bool {
    crank_connects(
        level.state_block(state).unwrap_or(""),
        level.state_property(state, "facing").unwrap_or("up"),
        side,
    )
}

fn crank_connects(machine: &str, facing: &str, side: Direction) -> bool {
    match machine {
        CHARGER | inscriber::BLOCK => placement::face_name(side) != facing,
        ACCELERATOR => accepts_power(facing, false, side),
        _ => false,
    }
}

fn crank_side(facing: &str) -> Option<Direction> {
    Direction::ALL.into_iter().find(|&side| placement::face_name(side) == facing)
}

#[mod_api::horizon_part]
impl BlockPart for Crank {
    fn state_for_placement(&self, level: &dyn LevelHost, event: &mut StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let side = event.context.face;
        let pos = [event.context.pos.x, event.context.pos.y, event.context.pos.z];
        if !level.block_state(offset(pos, side.opposite())).is_some_and(|state| crank_support(level, state, side)) {
            return Some(None);
        }
        Some(Some(level.state_with_property(event.state, "facing", placement::face_name(side))?))
    }

    fn can_survive(&self, level: &dyn LevelHost, event: &mut CanSurviveEvent) -> Option<bool> {
        let side = crank_side(level.state_property(event.state, "facing")?)?;
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        Some(level.block_state(offset(pos, side.opposite())).is_some_and(|state| crank_support(level, state, side)))
    }

    fn update_shape(&self, level: &mut dyn LevelTicksHost, event: &mut UpdateShapeEvent) -> Option<BlockState> {
        let side = crank_side(level.state_property(event.state, "facing")?)?;
        if event.direction == side.opposite() && !crank_support(level, event.neighbour, side) {
            return level.block_state_id("minecraft:air");
        }
        None
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        self.turn(host, event.state, event.click)
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, event: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        self.turn(host, event.state, event.click)
    }
}

impl Crank {
    fn turn(&self, host: &mut dyn ServerHost, state: BlockState, click: &BlockClick<'_>) -> Option<InteractionResult> {
        if click.hand != Hand::Main { return None; }
        let states = host.block_states();
        let facing = state.property(&states, "facing").ok().flatten()?;
        let side = crank_side(facing)?;
        let level = host.level(host.dimension())?;
        let target = offset(click.pos, side.opposite());
        let Some(name) = crank_target(host, level, target, side) else {
            // Invalid cranks in worlds saved before placement was checked can be reclaimed.
            level.destroy_block(host, click.pos, true, None, false).ok()??;
            return Some(crate::swing_and_consume(host, click.player, click.hand));
        };
        let (_, _, available) = crank_buffer(host, level, target, &name)?;
        if available > 0 && state.property(&states, "turning").ok().flatten() != Some("true") {
            let started = level.game_time(host)?;
            let flags = BlockUpdateFlags::CLIENTS;
            if host.block_entity(level, click.pos).is_none() {
                // Cranks placed before the animation update have no block entity in their save.
                let air = host.block_state_id("minecraft:air")?;
                level.set_block(host, click.pos, air, flags).ok()?;
                level.set_block(host, click.pos, state, flags).ok()?;
            }
            let crank = host.block_entity(level, click.pos)?;
            crank.merge_data(host, [(TURN_STARTED.into(), Tag::Long(started))].into()).ok()?;
            host.set_block_property_with(click.pos, "turning", "true", flags.bits() as i32);
            host.block_entity_sync(click.pos);
        }
        Some(crate::swing_and_consume(host, click.player, click.hand))
    }
}

fn crank_target(host: &dyn Host, level: LevelRef, target: [i32; 3], side: Direction) -> Option<String> {
    let state = level.block_state(host, target)?;
    let states = host.block_states();
    let facing = state.property(&states, "facing").ok().flatten().unwrap_or("up");
    let machine = state.block().id(host);
    crank_connects(&machine, facing, side).then_some(machine)
}

fn crank_buffer(host: &dyn Host, level: LevelRef, target: [i32; 3], machine: &str) -> Option<(BlockEntityRef, u32, u32)> {
    let entity = host.block_entity(level, target)?;
    let data = entity.data(host)?;
    let manual = nbt_amount(&data, MANUAL, CHARGE_CAP);
    let internal = if machine == CHARGER { nbt_amount(&data, CHARGE, CHARGE_CAP) } else { 0 };
    Some((entity, manual, CHARGE_CAP.saturating_sub(manual + internal)))
}

struct CrankAnimation;

#[mod_api::horizon_part]
impl BlockPart for CrankAnimation {}

#[mod_api::horizon_part]
impl BlockEntityPart for CrankAnimation {
    fn block_entity_ticks(&self, _: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        *event.reply = BlockEntityTickReply::Unchanged;
        let Some(Tag::Long(start)) = event.entity.nbt.get(&TURN_STARTED.into()) else { return };
        let Some(level) = host.level(host.dimension()) else { return };
        let Some(now) = level.game_time(host) else { return };
        if now.saturating_sub(*start) < TURN_TICKS { return; }

        if let Some(state) = level.block_state(host, event.pos)
            && let Ok(Some(facing)) = state.property(&host.block_states(), "facing")
            && let Some(side) = crank_side(facing)
        {
            let target = offset(event.pos, side.opposite());
            if let Some(name) = crank_target(host, level, target, side)
                && let Some((entity, manual, available)) = crank_buffer(host, level, target, &name)
                && available > 0
            {
                let deposit = manual + available.min(CRANK_TURN);
                let _ = entity.merge_data(host, [(MANUAL.into(), Tag::Int(deposit as i32))].into());
            }
        }
        event.entity.nbt.remove(&TURN_STARTED.into());
        host.set_block_property_with(event.pos, "turning", "false", BlockUpdateFlags::CLIENTS.bits() as i32);
        *event.reply = BlockEntityTickReply::Changed;
    }

    fn block_entity_update_tag(&self, event: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some(event.entity.nbt.get(&TURN_STARTED.into())
            .map(|tag| (TURN_STARTED.into(), tag.clone())).into_iter().collect())
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        let states = host.block_states();
        if event.state.property(&states, "turning").ok().flatten() != Some("true") { return; }
        let Ok(Some(facing)) = event.state.property(&states, "facing") else { return };
        let Ok(id) = Identifier::parse(CRANK_HANDLE) else { return };
        let Ok(model) = host.render_assets().model(&id) else { return };
        let elapsed = match event.entity.nbt.get(&TURN_STARTED.into()) {
            Some(Tag::Long(start)) => event.draw.game_time().saturating_sub(*start) as f32 + event.draw.partial(),
            _ => 0.0,
        };
        let (yaw, pitch) = match facing {
            "down" => (0.0, 180.0),
            "north" => (0.0, -90.0),
            "east" => (-90.0, -90.0),
            "south" => (180.0, -90.0),
            "west" => (90.0, -90.0),
            _ => (0.0, 0.0),
        };
        event.draw.push();
        event.draw.rotate_about([0.0, 1.0, 0.0], yaw, [0.5; 3]);
        event.draw.rotate_about([1.0, 0.0, 0.0], pitch, [0.5; 3]);
        let angle = -360.0 * (elapsed / TURN_TICKS as f32).clamp(0.0, 1.0);
        event.draw.rotate_about([0.0, 1.0, 0.0], angle, [0.5; 3]);
        let _ = event.draw.model(model, 0xffffff);
        event.draw.pop();
    }
}

#[derive(Default)]
pub(crate) struct WaterReactions(Mutex<HashMap<&'static str, Vec<u32>>>);

// Each row also consumes one charged Certus crystal, in the same transaction.
const WATER_RECIPES: &[(&[&str], &str, u32)] = &[
    (&["minecraft:redstone", "minecraft:quartz"], FLUIX, 2),
    (&["ae2:fluix_dust"], FLUIX, 1),
    (&["ae2:certus_quartz_dust"], "ae2:certus_quartz_crystal", 2),
    (&["ae2:quartz_block"], "ae2:damaged_budding_quartz", 1),
    (&["ae2:damaged_budding_quartz"], "ae2:chipped_budding_quartz", 1),
    (&["ae2:chipped_budding_quartz"], "ae2:flawed_budding_quartz", 1),
];
#[test]
fn water_stops_before_flawless() {
    let next = |s: &str| WATER_RECIPES.iter().find(|(parts,_,_)| *parts==[s]).map(|(_,id,n)| (*id,*n));
    assert_eq!(next("ae2:certus_quartz_dust"),Some(("ae2:certus_quartz_crystal",2)));
    let mut block="ae2:quartz_block";
    for _ in 0..3 { block=next(block).unwrap().0; }
    assert_eq!(block,"ae2:flawed_budding_quartz");
    assert!(next(block).is_none());
    assert_eq!(WATER_RECIPES.iter().filter(|(_,id,_)|*id==FLUIX).count(),2);
}

impl WaterReactions {
    pub(crate) fn observe(&self, host: &dyn ServerHost, entity: u32) {
        let dimension = host.dimension();
        let Some(level) = host.level(dimension) else { return };
        if level.game_time(host).is_some_and(|tick| tick % 5 == 0) {
            self.0.lock().unwrap().entry(dimension).or_default().push(entity);
        }
    }

    pub(crate) fn finish_tick(&self, host: &mut dyn ServerHost, level: LevelRef) {
        let ids = self.0.lock().unwrap().remove(host.dimension()).unwrap_or_default();
        if ids.is_empty() { return; }
        let Some(charged) = storage::item_stack(host, CHARGED, 1).map(|stack| stack.item()) else { return };
        for id in ids {
            let Some(entity) = host.entity(id) else { continue };
            let Some(stack) = host.item_entity(entity).and_then(|item| item.stack(host)) else { continue };
            if stack.item() != charged { continue; }
            let Some(pos) = entity.position(host) else { continue };
            if !in_water(host, level, pos) { continue; }
            let Some(nearby) = level.entities_in(host, pos.map(|p| p - 1.0), pos.map(|p| p + 1.0)) else { continue };
            for &(ingredients, product, output) in WATER_RECIPES {
                let Some(parts) = ingredients.iter().map(|key| {
                    let key = storage::item_stack(host, key, 1)?.item();
                    nearby.iter().find_map(|&other| {
                        let item = host.item_entity(other)?;
                        let stack = item.stack(host)?;
                        (stack.item() == key && in_water(host, level, other.position(host)?))
                            .then(|| (other.id(), ItemResource::of(&stack)))
                    })
                }).collect::<Option<Vec<_>>>() else { continue };
                let Some(result) = storage::item_stack(host, product, output) else { continue };
                let charge = ItemResource::of(&stack);
                let made = host.transaction(|host, tx| {
                    for (entity, ingredient) in std::iter::once((id, &charge))
                        .chain(parts.iter().map(|(id, resource)| (*id, resource)))
                    {
                        if (ItemPlace::ItemEntity { id: entity }).extract(host, tx, ingredient, 1) != 1 {
                            return Err(());
                        }
                    }
                    let spawn = pos.map(|p| p.floor() + 0.5);
                    level.spawn_item(host, spawn[0], spawn[1], spawn[2], result, 10)
                        .ok().flatten().ok_or(())?;
                    Ok(())
                }).is_ok();
                if made { break; }
            }
        }
    }

    pub(crate) fn reset(&self) {
        self.0.lock().unwrap().clear();
    }
}

fn in_water(host: &dyn Host, level: LevelRef, pos: [f64; 3]) -> bool {
    let block = pos.map(|p| p.floor() as i32);
    let Some(fluid) = level.fluid_state(host, block) else { return false };
    [host.fluid_key("minecraft:water"), host.fluid_key("minecraft:flowing_water")]
        .contains(&Some(fluid.fluid)) && !fluid.is_empty()
}

