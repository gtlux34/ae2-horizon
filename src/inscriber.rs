//! The NeoForge Inscriber recipes and the server-owned four-slot machine.

use crate::{cables, crystal_processing, machine_visuals, placement, power};
use crate::upgrades::{self, Card};
use machine_visuals::{INSCRIBER_ITEMS, PRESS_INPUTS, PRESS_RESULT, PRESS_STARTED};
use mod_api::*;
use std::sync::Arc;

pub(crate) const BLOCK: &str = "ae2:inscriber";
const TOP: usize = 0;
const BOTTOM: usize = 1;
const MIDDLE: usize = 2;
const OUTPUT: usize = 3;
const UPGRADE_START: usize = OUTPUT + 1;
const UPGRADES: usize = 4;
const WORK_TICKS: i32 = 100;
const PRESS_TICK: i32 = WORK_TICKS + 8;
const CYCLE_TICKS: i32 = WORK_TICKS + 16;
const FE_PER_TICK: u32 = 40;
const CAPACITY_FE: i32 = 3_200;
const TEXTURE: &str = "ae2:gui/inscriber";
const STATES: &str = "ae2:gui/ae2_states";
const SLOTS: [Option<[f32; 2]>; 4] = [
    Some([39.0, 23.0]), Some([39.0, 55.0]), Some([63.0, 39.0]), Some([113.0, 40.0]),
];

pub(crate) fn register(registrar: &mut dyn Registrar) {
    let block = registrar.block_key(BLOCK);
    let entity = registrar.block_entity_type(BLOCK).blocks(&[BLOCK]).build();
    let rules = Arc::new(RECIPES.map(|recipe| recipe.resolve(registrar)));
    let speed = registrar.item_key(Card::Speed.id());
    let name_press = registrar.item_key("ae2:name_press");
    registrar.block_part(block, Placement);
    registrar.block_entity_part(&entity, Machine(rules.clone(), speed, name_press)).expect("register Inscriber entity");
    registrar.menu_part(BLOCK, Machine(rules.clone(), speed, name_press));
    registrar.block_container(&block, ModContainer {
        slots: UPGRADE_START + UPGRADES,
        faces: std::array::from_fn(|_| vec![TOP, BOTTOM, MIDDLE, OUTPUT]),
        inputs: vec![TOP, BOTTOM, MIDDLE],
        outputs: vec![OUTPUT],
        menu: Some(BLOCK.to_owned()),
    });
    registrar.block_energy(&block, ModEnergyBuffer {
        capacity: CAPACITY_FE,
        max_insert: CAPACITY_FE,
        max_extract: 0,
        insert_faces: [true; 6],
        extract_faces: [false; 6],
    });
    crate::capabilities::register(registrar, &ITEMS,true, BlockProviderOf::ResourceHandlerItemResource, &block, move |_, side, _, entity| {
        Some(Box::new(Automation { machine: Machine(rules.clone(), speed, name_press), side, entity: entity? }))
    });
}

#[derive(Clone, Copy)]
struct Ingredient {
    item: &'static str,
    tag: Option<&'static str>,
}

const fn item(id: &'static str) -> Ingredient {
    Ingredient { item: id, tag: None }
}

const fn tagged(id: &'static str, tag: &'static str) -> Ingredient {
    Ingredient { item: id, tag: Some(tag) }
}

const GOLD: Ingredient = tagged("minecraft:gold_ingot", "c:ingots/gold");
const DIAMOND: Ingredient = tagged("minecraft:diamond", "c:gems/diamond");
const CERTUS: Ingredient = item("ae2:certus_quartz_crystal");
const SILICON: Ingredient = tagged("ae2:silicon", "c:silicon");
const LOGIC_PRESS: Ingredient = item("ae2:logic_processor_press");
const CALC_PRESS: Ingredient = item("ae2:calculation_processor_press");
const ENGINEERING_PRESS: Ingredient = item("ae2:engineering_processor_press");
const SILICON_PRESS: Ingredient = item("ae2:silicon_press");
const PRINTED_SILICON: Ingredient = item("ae2:printed_silicon");
const IRON_BLOCK: Ingredient = item("minecraft:iron_block");
const REDSTONE: Ingredient = item("minecraft:redstone");

#[derive(Clone, Copy)]
struct Recipe {
    ingredients: [Option<Ingredient>; 3],
    result: &'static str,
    consume_plates: bool,
}

const fn inscribe(plate: Option<Ingredient>, middle: Ingredient, result: &'static str) -> Recipe {
    Recipe { ingredients: [plate, None, Some(middle)], result, consume_plates: false }
}

const fn processor(printed: &'static str, result: &'static str) -> Recipe {
    Recipe {
        ingredients: [Some(item(printed)), Some(PRINTED_SILICON), Some(REDSTONE)],
        result,
        consume_plates: true,
    }
}

// Order is stable because its index identifies an in-progress operation in the save.
const RECIPES: [Recipe; 15] = [
    inscribe(Some(LOGIC_PRESS), GOLD, "ae2:printed_logic_processor"),
    inscribe(Some(CALC_PRESS), CERTUS, "ae2:printed_calculation_processor"),
    inscribe(Some(ENGINEERING_PRESS), DIAMOND, "ae2:printed_engineering_processor"),
    inscribe(Some(SILICON_PRESS), SILICON, PRINTED_SILICON.item),
    processor("ae2:printed_logic_processor", "ae2:logic_processor"),
    processor("ae2:printed_calculation_processor", "ae2:calculation_processor"),
    processor("ae2:printed_engineering_processor", "ae2:engineering_processor"),
    inscribe(Some(LOGIC_PRESS), IRON_BLOCK, LOGIC_PRESS.item),
    inscribe(Some(CALC_PRESS), IRON_BLOCK, CALC_PRESS.item),
    inscribe(Some(ENGINEERING_PRESS), IRON_BLOCK, ENGINEERING_PRESS.item),
    inscribe(Some(SILICON_PRESS), IRON_BLOCK, SILICON_PRESS.item),
    inscribe(None, tagged(CERTUS.item, "c:gems/certus_quartz"), "ae2:certus_quartz_dust"),
    inscribe(None, tagged("ae2:fluix_crystal", "c:gems/fluix"), "ae2:fluix_dust"),
    inscribe(None, item("minecraft:ender_pearl"), "ae2:ender_dust"),
    inscribe(None, item("ae2:sky_stone_block"), "ae2:sky_dust"),
];

#[derive(Clone, Copy)]
struct ResolvedIngredient {
    item: ItemKey,
    tag: Option<&'static str>,
}

struct ResolvedRecipe {
    ingredients: [Option<ResolvedIngredient>; 3],
    result: ItemKey,
    consume_plates: bool,
}

impl Recipe {
    fn resolve(self, registrar: &mut dyn Registrar) -> ResolvedRecipe {
        ResolvedRecipe {
            ingredients: self.ingredients.map(|ingredient| ingredient.map(|ingredient| ResolvedIngredient {
                item: registrar.item_key(ingredient.item),
                tag: ingredient.tag,
            })),
            result: registrar.item_key(self.result),
            consume_plates: self.consume_plates,
        }
    }
}

impl ResolvedRecipe {
    fn matches(&self, host: Option<&dyn Host>, slots: [Option<ItemKey>; 3], partial: bool) -> bool {
        let matches = |actual: Option<ItemKey>, ingredient: Option<ResolvedIngredient>| match (actual, ingredient) {
            (None, _) if partial => true,
            (None, None) => true,
            (Some(actual), Some(ingredient)) => actual == ingredient.item || ingredient.tag
                .and_then(|tag| host?.tags().key(&Identifier::parse(tag).ok()?))
                .and_then(|tag| host?.tags().is_in_tag(actual, tag))
                .unwrap_or(false),
            _ => false,
        };
        let [top, bottom, middle] = self.ingredients;
        matches(slots[MIDDLE], middle)
            && ((matches(slots[TOP], top) && matches(slots[BOTTOM], bottom))
                || (matches(slots[TOP], bottom) && matches(slots[BOTTOM], top)))
    }
}

struct Placement;

#[mod_api::horizon_part]
impl BlockPart for Placement {
    fn state_for_placement(&self, level: &dyn LevelHost, event: &mut StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let (facing, _) = placement::drive_orientation(placement::angles(event.context.source).0, 0.0);
        Some(Some(level.state_with_property(event.state, "facing", placement::face_name(facing))?))
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, event: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let hand = ItemPlace::PlayerHand { player: event.click.player, hand: event.click.hand };
        let crank = hand.stack(host).is_some_and(|stack| stack.item().id(host) == crystal_processing::CRANK);
        crank.then_some(InteractionResult::Pass)
    }
}

struct Machine(Arc<[ResolvedRecipe; RECIPES.len()]>, ItemKey, ItemKey);

fn pressed_name(top: &str, bottom: &str) -> String {
    [top.trim(),bottom.trim()].into_iter().filter(|s|!s.is_empty()).collect::<Vec<_>>().join(" ")
}

fn rename(items:&[Option<ItemStack>])->Option<ItemStack> {
    let name=|i:usize|->Option<String>{
        let components=Compound::from(items.get(i)?.as_ref()?.components()?);
        match components.get(&"minecraft:custom_name".into())? {
            Tag::String(s)=>s.to_string().ok(),
            Tag::Compound(c)=>match c.get(&"text".into())? {Tag::String(s)=>s.to_string().ok(),_=>None},
            _=>None
        }
    };
    let text=pressed_name(&name(TOP).unwrap_or_default(),&name(BOTTOM).unwrap_or_default());
    let mut result=items.get(MIDDLE)?.clone()?;
    result.set_count(1).ok()?;
    let mut data=result.components().map(Compound::from).unwrap_or_default();
    if text.is_empty(){data.remove(&"minecraft:custom_name".into());}
    else {data.insert("minecraft:custom_name".into(),Tag::String(text.as_str().into()));}
    result.set_components(data).ok()?;
    Some(result)
}

#[test]
fn combine_name_plates(){
    assert_eq!(pressed_name(" ME "," Drive "),"ME Drive");
    assert_eq!(pressed_name(""," Drive "),"Drive");
    assert_eq!(pressed_name("",""),"");
}


#[mod_api::horizon_part]
impl BlockPart for Machine {}

impl Machine {
    fn valid_input(&self, host: Option<&dyn Host>, slot: usize, stack: &ItemStack, contents: impl Fn(usize) -> Option<ItemKey>) -> bool {
        if slot >= OUTPUT {
            return false;
        }
        let incoming = std::array::from_fn(|index| if index == slot { Some(stack.item()) } else { contents(index) });
        if [incoming[TOP], incoming[BOTTOM]].contains(&Some(self.2)) {
            return [incoming[TOP], incoming[BOTTOM]].into_iter().flatten().all(|key|key==self.2);
        }
        self.0.iter().any(|recipe| recipe.matches(host, incoming, true))
    }

    fn process(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) -> Option<(i32, i32)> {
        let previous = integer(&event.entity.nbt, "process_ticks").clamp(0, CYCLE_TICKS);
        if previous >= PRESS_TICK {
            return (previous < CYCLE_TICKS).then_some((0, previous + 1));
        }
        let items = &event.entity.items;
        let slots = std::array::from_fn(|index| items.get(index).and_then(Option::as_ref).map(ItemStack::item));
        slots[MIDDLE]?;
        let plates = [slots[TOP], slots[BOTTOM]];
        let (recipe_id, mut product, consume_plates)=if plates.contains(&Some(self.2)) {
            if !plates.into_iter().flatten().all(|key|key==self.2){return None;}
            (RECIPES.len() as i32+1,rename(items)?,false)
        }else{
            let (index, recipe) = self.0.iter().enumerate().find(|(_, recipe)| recipe.matches(Some(host), slots, false))?;
            (index as i32+1,ItemStack::new(recipe.result,1)?,recipe.consume_plates)
        };
        let steps = if integer(&event.entity.nbt, "process_recipe") == recipe_id { previous } else { 0 };

        if let Some(Some(existing)) = items.get(OUTPUT) {
            if !existing.is_stackable_with(&product)
                || existing.count() >= host.max_stack_size(product.item()).unwrap_or(64) {
                return Some((recipe_id, steps));
            }
            product.set_count(existing.count() + 1).ok()?;
        }
        let next = if steps < WORK_TICKS {
            let cards = upgrades::count(host, items, UPGRADE_START, Card::Speed).min(4);
            let previous_fraction = if steps > 0 { integer(&event.entity.nbt, "ae2_speed_remainder").clamp(0, 1) } else { 0 };
            let speed = [2, 3, 5, 10, 50][cards];
            let units = speed + previous_fraction;
            let cost = FE_PER_TICK * speed as u32 / 2;
            let stored_fe = integer(&event.entity.nbt, "energy").clamp(0, CAPACITY_FE) as u32;
            let local_fe = stored_fe.min(cost);
            let after_fe = (cost - local_fe) * power::MILLI_AE_PER_FE;
            let manual = crystal_processing::nbt_amount(&event.entity.nbt, crystal_processing::MANUAL, crystal_processing::CHARGE_CAP);
            let local_manual = manual.min(after_fe);
            let needed = after_fe - local_manual;
            if needed > 0 && !power::pay_machine(host, event.pos, needed) {
                return Some((recipe_id, steps));
            }
            if local_fe > 0 {
                event.entity.nbt.insert("energy".into(), Tag::Int((stored_fe - local_fe) as i32));
            }
            if local_manual > 0 {
                crystal_processing::store(&mut event.entity.nbt, crystal_processing::MANUAL, manual - local_manual);
            }
            event.entity.nbt.insert("ae2_speed_remainder".into(), Tag::Int(units % 2));
            (steps + units / 2).min(WORK_TICKS)
        } else { steps + 1 };
        if next == PRESS_TICK {
            let mut updated = event.entity.items.clone();
            for slot in [TOP, BOTTOM, MIDDLE] {
                if slot == MIDDLE || consume_plates {
                    let stack = updated.get_mut(slot)?;
                    if stack.as_ref()?.count() == 1 {
                        *stack = None;
                    } else {
                        let stack = stack.as_mut()?;
                        stack.set_count(stack.count() - 1).ok()?;
                    }
                }
            }
            let result = product.item().id(host);
            event.entity.nbt.insert(PRESS_RESULT.into(), Tag::String(result.as_str().into()));
            *updated.get_mut(OUTPUT)? = Some(product);
            event.entity.items = updated;
        }
        Some((recipe_id, next))
    }
}

struct Automation {
    machine: Machine,
    side: BlockSide,
    entity: BlockEntityRef,
}

impl Automation {
    fn ports(&self, host: &dyn Host) -> (&'static [usize], bool) {
        let separated = self.entity.data(host).is_some_and(|nbt| integer(&nbt, "separate_sides") != 0);
        let slots: &[usize] = match (separated, self.side.side) {
            (true, Some(Direction::Up)) => &[TOP],
            (true, Some(Direction::Down)) => &[BOTTOM],
            (true, Some(_)) => &[MIDDLE, OUTPUT],
            _ => &[TOP, BOTTOM, MIDDLE, OUTPUT],
        };
        (slots, separated)
    }

    fn stack(&self, host: &dyn Host, slot: usize) -> Option<ItemStack> {
        self.entity.item_slot(host, slot as u32).ok().flatten()
    }

    fn writable(&self, host: &dyn Host) -> bool {
        self.entity.data(host).is_some_and(|nbt| integer(&nbt, "process_ticks") <= WORK_TICKS)
    }
}

impl ResourceHandler<ItemResource> for Automation {
    fn size(&self, host: &mut dyn ServerHost) -> usize {
        self.ports(host).0.len()
    }

    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<ItemResource> {
        let &slot = self.ports(host).0.get(index)?;
        self.stack(host, slot).as_ref().map(ItemResource::of)
    }

    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        self.ports(host).0.get(index).and_then(|&slot| self.stack(host, slot)).map_or(0, |stack| stack.count())
    }

    fn capacity(&self, host: &mut dyn ServerHost, index: usize, resource: &ItemResource) -> u32 {
        let (slots, _) = self.ports(host);
        let Some(&slot) = slots.get(index) else { return 0 };
        let max = host.max_stack_size(resource.as_stack().item()).unwrap_or(64);
        if slot == OUTPUT { return max; }
        let limit = self.entity.data(host).map_or(64, |nbt| input_limit(&nbt));
        max.min(limit)
    }

    fn is_valid(&self, host: &mut dyn ServerHost, index: usize, resource: &ItemResource) -> bool {
        let Some(&slot) = self.ports(host).0.get(index) else { return false };
        self.writable(host) && self.machine.valid_input(Some(host), slot, resource.as_stack(), |index| {
            self.stack(host, index).map(|stack| stack.item())
        })
    }

    fn insert(&self, host: &mut dyn ServerHost, tx: &Transaction, index: usize, resource: &ItemResource, amount: u32) -> u32 {
        if amount == 0 || !self.is_valid(host, index, resource) {
            return 0;
        }
        let Some(&slot) = self.ports(host).0.get(index) else { return 0 };
        let previous = self.stack(host, slot);
        if previous.as_ref().is_some_and(|held| !resource.matches(held)) {
            return 0;
        }
        let held = previous.map_or(0, |held| held.count());
        let added = amount.min(self.capacity(host, index, resource).saturating_sub(held));
        if added == 0 {
            return 0;
        }
        let updated = resource.to_stack(held + added);
        if updated.is_some() && self.entity.set_item_slot(host, tx, slot as u32, updated) == Ok(true) { added } else { 0 }
    }

    fn extract(&self, host: &mut dyn ServerHost, tx: &Transaction, index: usize, resource: &ItemResource, amount: u32) -> u32 {
        let (slots, separated) = self.ports(host);
        let Some(&slot) = slots.get(index) else { return 0 };
        if slot != OUTPUT && !(separated && slot < MIDDLE && self.writable(host)) {
            return 0;
        }
        let Some(held) = self.stack(host, slot).filter(|held| resource.matches(held)) else { return 0 };
        let removed = amount.min(held.count());
        if removed == 0 {
            return 0;
        }
        let left = held.split(removed).remainder;
        if self.entity.set_item_slot(host, tx, slot as u32, left) == Ok(true) { removed } else { 0 }
    }
}

fn input_limit(nbt: &Compound) -> u32 {
    match integer(nbt, "input_capacity") {
        1 => 1,
        4 => 4,
        _ => 64,
    }
}

fn send_output(host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) -> bool {
    let Some(output) = event.entity.items.get(OUTPUT).and_then(Option::as_ref)
        .filter(|_| integer(&event.entity.nbt, "auto_export") != 0).cloned() else { return false };
    let Some(level) = host.level(host.dimension()) else { return false };
    if !level.game_time(host).is_some_and(|time| time % 4 == 0) {
        return false;
    }
    let separated = integer(&event.entity.nbt, "separate_sides") != 0;
    let resource = ItemResource::of(&output);
    for (face, offset) in Direction::ALL.into_iter().zip(cables::NEIGHBORS) {
        if separated && matches!(face, Direction::Up | Direction::Down) {
            continue;
        }
        let neighbor = std::array::from_fn(|axis| event.pos[axis] + offset[axis]);
        let Some(target) = level.capability(host, &ITEMS, neighbor, Some(face.opposite())) else { continue };
        let result = host.transaction(|host, tx| {
            let inserted = target.insert_any(host, tx, &resource, output.count());
            if inserted == 0 || inserted > output.count() { return Err(()); }
            Ok(output.clone().split(inserted).remainder)
        });
        if let Ok(remainder) = result {
            event.entity.items[OUTPUT] = remainder;
            return true;
        }
    }
    false
}

fn button_at([x, y]: [f32; 2]) -> Option<i32> {
    if !(-19.0..-1.0).contains(&x) { return None; }
    (0..3).find(|&button| (7.0 + button as f32 * 20.0..25.0 + button as f32 * 20.0).contains(&y))
}

fn data_slots(entity: &ModBlockEntityView<'_>, progress: i32) -> Vec<i32> {
    let occupied = entity.items.iter().take(4).enumerate().fold(0, |mask, (index, stack)| {
        if stack.is_some() { mask | (1 << index) } else { mask }
    });
    vec![progress, integer(&entity.nbt, "separate_sides"), integer(&entity.nbt, "auto_export"),
        input_limit(&entity.nbt) as i32, occupied]
}

fn integer(nbt: &Compound, key: &str) -> i32 {
    match nbt.get(&key.into()) {
        Some(Tag::Int(value)) => *value,
        _ => 0,
    }
}

fn sync_visuals(host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>, previous: i32, ticks: i32) -> bool {
    let Some(level) = host.level(host.dimension()) else { return false };
    let Some(now) = level.game_time(host) else { return false };
    if now % 16 == 0 {
        cables::repair_inscriber_links(host, level, event.pos);
    }
    let press_started = ticks == WORK_TICKS + 1 && previous == WORK_TICKS;
    let press_cancelled = (WORK_TICKS + 1..PRESS_TICK).contains(&previous) && ticks <= WORK_TICKS;
    if now % 4 != 0 && !press_started && !press_cancelled && ticks != PRESS_TICK {
        return false;
    }
    let items = Tag::List((0..4).map(|index| {
        let id = event.entity.items.get(index).and_then(Option::as_ref)
            .map_or_else(String::new, |stack| stack.item().id(host));
        Tag::String(id.as_str().into())
    }).collect());
    let changed = event.entity.nbt.get(&INSCRIBER_ITEMS.into()) != Some(&items);
    if changed {
        event.entity.nbt.insert(INSCRIBER_ITEMS.into(), items);
    }
    if press_started {
        let inputs = event.entity.nbt.get(&INSCRIBER_ITEMS.into()).cloned().unwrap_or(Tag::List(Vec::new()));
        event.entity.nbt.insert(PRESS_INPUTS.into(), inputs);
        event.entity.nbt.insert(PRESS_RESULT.into(), Tag::String("".into()));
        event.entity.nbt.insert(PRESS_STARTED.into(), Tag::Long(now.saturating_sub(1)));
    }
    if press_cancelled {
        event.entity.nbt.insert(PRESS_STARTED.into(), Tag::Long(-1));
    }
    if changed || press_started || press_cancelled || ticks == PRESS_TICK {
        host.block_entity_sync(event.pos);
    }
    changed || press_started || press_cancelled || ticks == PRESS_TICK
}

#[mod_api::horizon_part]
impl BlockEntityPart for Machine {
    fn block_entity_ticks(&self, _: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        let previous = integer(&event.entity.nbt, "process_ticks");
        let (recipe, ticks) = self.process(host, event).unwrap_or((0, 0));
        let exported = send_output(host, event);
        let visual_changed = sync_visuals(host, event, previous, ticks);
        let shown = if ticks >= PRESS_TICK { 0 } else { ticks.min(WORK_TICKS) };
        let data = data_slots(&event.entity, shown);
        if !visual_changed && !exported && recipe == integer(&event.entity.nbt, "process_recipe")
            && ticks == previous
            && event.entity.data == data {
            *event.reply = BlockEntityTickReply::Unchanged;
            return;
        }
        event.entity.nbt.insert("process_recipe".into(), Tag::Int(recipe));
        event.entity.nbt.insert("process_ticks".into(), Tag::Int(ticks));
        event.entity.data = data;
        *event.reply = BlockEntityTickReply::Changed;
    }

    fn can_place_item(&self, event: &mut CanPlaceItemEvent<'_>) -> Option<bool> {
        if (UPGRADE_START..UPGRADE_START + UPGRADES).contains(&(event.slot as usize)) {
            let installed=event.entity.items.iter().enumerate().skip(UPGRADE_START).take(UPGRADES)
                .filter(|(i,s)|*i!=event.slot as usize && s.as_ref().is_some_and(|s|s.item()==event.stack.item())).count();
            return Some(event.stack.item()==self.1 || crate::api::accepts_card(event.stack.item(),BLOCK,installed));
        }
        Some(self.valid_input(None, event.slot as usize, event.stack, |index| {
            event.entity.items.get(index).and_then(Option::as_ref).map(ItemStack::item)
        }))
    }

    fn block_entity_update_tag(&self, event: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some([INSCRIBER_ITEMS, PRESS_STARTED, PRESS_INPUTS, PRESS_RESULT].into_iter().filter_map(|key| {
            let key = key.into();
            let value = event.entity.nbt.get(&key)?.clone();
            Some((key, value))
        }).collect())
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        machine_visuals::inscriber(host, event);
    }

    fn menu_button(&self, host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>) {
        if upgrades::machine_click(host, event) { return; }
        let (key, value) = match event.context.id {
            0 => ("separate_sides", i32::from(integer(&event.entity.nbt, "separate_sides") == 0)),
            1 => ("auto_export", i32::from(integer(&event.entity.nbt, "auto_export") == 0)),
            2 => ("input_capacity", match input_limit(&event.entity.nbt) { 64 => 4, 4 => 1, _ => 64 }),
            _ => return,
        };
        event.entity.nbt.insert(key.into(), Tag::Int(value));
        event.entity.data = data_slots(&event.entity, event.entity.data.first().copied().unwrap_or(0));
    }

    fn screen(&self, _: &dyn Host, _: &mut ScreenEvent<'_>) -> Option<Screen> {
        Some(Screen {
            width: 176.0,
            height: 178.0,
            slots: SLOTS.into_iter().map(|slot| slot.and_then(crate::screen_slot)).chain((0..UPGRADES).map(|slot| crate::screen_slot(upgrades::upgrade_slot(slot)))).collect(),
            inventory_x: 8.0,
            inventory_y: 94.0,
            own_background: true,
            ..Screen::default()
        })
    }

    fn screen_draw(&self, host: &dyn ClientHost, event: &mut ScreenDrawEvent<'_>) {
        let [x, y] = event.origin;
        event.draw.sprite(TEXTURE, [0.0, 0.0, 176.0, 178.0], [x, y, 176.0, 178.0], crate::terminal_ui::tint());
        upgrades::draw_slots(host, event.draw, [x, y], UPGRADE_START, UPGRADES);
        let data = |index| event.data.get(index).copied().unwrap_or(0);
        let mask = data(4);
        for (slot, sprite_y) in [(TOP, 32.0), (BOTTOM, 32.0), (MIDDLE, 48.0)] {
            if mask & (1 << slot) == 0 {
                let [left, top] = SLOTS[slot].unwrap();
                event.draw.sprite(STATES, [224.0, sprite_y, 16.0, 16.0], [x + left, y + top, 16.0, 16.0], None);
            }
        }
        let sides = if data(1) == 0 { 96.0 } else { 80.0 };
        let export = if data(2) == 0 { 112.0 } else { 128.0 };
        let buffer = match data(3) { 1 => 176.0, 4 => 144.0, _ => 160.0 };
        for (index, icon) in [sides, export, buffer].into_iter().enumerate() {
            let top = y + 7.0 + index as f32 * 20.0;
            upgrades::draw_setting_button(event.draw, [x - 18.0, top + 1.0], [icon, 96.0]);
        }
        let progress = event.data.first().copied().unwrap_or(0);
        let height = (18 * progress.clamp(0, WORK_TICKS)).div_euclid(WORK_TICKS) as f32;
        if height > 0.0 {
            event.draw.sprite(TEXTURE, [176.0, 18.0 - height, 6.0, height],
                [x + 135.0, y + 57.0 - height, 6.0, height], None);
        }
    }

    fn screen_click(&self, host: &dyn ClientHost, event: &mut ScreenClickEvent<'_>) -> Option<i32> {
        button_at(event.at).or_else(|| upgrades::machine_button(host, event, 178.0))
    }

    fn screen_tooltip(&self, host: &dyn ClientHost, event: &mut ScreenTooltipEvent<'_>) {
        if let Some(index) = button_at(event.at) {
            let key = ["gui.ae2.horizon.inscriber_sides", "gui.ae2.horizon.inscriber_export",
                "gui.ae2.horizon.inscriber_capacity"][index as usize];
            event.lines.push(host.translate(key).unwrap_or_else(|| key.to_owned()));
        }
        if (135.0..141.0).contains(&event.at[0]) && (39.0..57.0).contains(&event.at[1]) {
            let progress = event.data.first().copied().unwrap_or(0).clamp(0, WORK_TICKS);
            event.lines.push(format!("{progress}%"));
        }
    }
}

#[mod_api::horizon_part]
impl MenuPart for Machine {
    fn menu_slot_rules(&self, host: &dyn Host, event: &mut MenuSlotRulesEvent<'_>) {
        if event.container == MenuContainer::Main {
            if event.slot >= UPGRADE_START {
                upgrades::slot_rule(host, event, UPGRADE_START, UPGRADE_START + UPGRADES);
                return;
            }
            event.may_place &= self.valid_input(Some(host), event.slot, event.stack, |index| {
                event.context.slot(MenuContainer::Main, index).map(ItemStack::item)
            });
            if event.slot < OUTPUT
                && let Some(pos) = event.context.pos
                && let Some(level) = host.level(host.dimension())
                && let Some(nbt) = host.block_entity(level, pos).and_then(|entity| entity.data(host)) {
                event.max_stack = event.max_stack.min(input_limit(&nbt));
            }
        }
    }
}
