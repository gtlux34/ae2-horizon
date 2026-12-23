use crate::core::Actionable;
use crate::power::{Power, PoweredStorage};
use crate::storage::{Storage, key_for_stack};
use crate::terminal::{self, Terminals, free_space, insert_inventory, mark_changed, stack_limit};
use crate::terminal_view::COLUMNS;
use mod_api::*;
use std::sync::Arc;

pub(crate) const BLOCK: &str = "ae2:crafting_terminal";
pub(crate) const COMPACT: &str = "ae2:crafting_terminal_compact";
pub(crate) const TALL: &str = "ae2:crafting_terminal_tall";
pub(crate) const TITLE: &str = "block.ae2.crafting_terminal";
pub(crate) const ROWS: usize = 4;
const GRID: usize = 9;
pub(crate) const EXTRA_SLOTS: usize = GRID + 1;
pub(crate) const HEIGHT: f32 = 17.0 + ROWS as f32 * 18.0 + 180.0;

pub(crate) fn register(registrar: &mut dyn Registrar, terminals: Arc<Terminals>, power: Arc<Power>) {
    let block = registrar.block_key(BLOCK);
    registrar.block_part(block, terminal::TerminalBlock(terminals.clone(), power, true));
    let entity = registrar.block_entity_type(BLOCK).blocks(&[BLOCK]).build();
    registrar.block_entity_part(&entity, CraftingTerminal).expect("register crafting grid entity");
    registrar.block_container(&block, ModContainer {
        slots: GRID,
        inputs: (0..GRID).collect(),
        outputs: (0..GRID).collect(),
        ..Default::default()
    });
    registrar.menu_part(BLOCK, CraftingMenu(3,terminals.clone()));
    registrar.menu_part(COMPACT, CraftingMenu(2,terminals.clone()));
    registrar.menu_part(TALL, CraftingMenu(4,terminals.clone()));
}

pub(crate) fn menu_id(rows: u8) -> &'static str {
    match rows { 2 => COMPACT, 4 => TALL, _ => BLOCK }
}

struct CraftingTerminal;
struct CraftingMenu(usize,Arc<Terminals>);

#[mod_api::horizon_part]
impl BlockPart for CraftingTerminal {}

#[mod_api::horizon_part]
impl BlockEntityPart for CraftingTerminal {}

#[mod_api::horizon_part]
impl MenuPart for CraftingMenu {
    fn menu_transfer(&self, host: &mut dyn ServerHost, event: &mut MenuTransferEvent<'_>) -> Option<RecipeTransferResult> {
        let remote=self.1.remote_position(host,event.player); Some(crate::terminal_transfer::fill(host,event,remote))
    }

    fn menu_screen(&self, _: &dyn ClientHost, _: &mut MenuScreenEvent<'_>) -> Option<Screen> {
        Some(layout(self.0,true,false))
    }
}

pub(crate) fn layout(rows:usize,crafting:bool,wireless:bool)->Screen {
    let height=17.0+rows as f32*18.0+if crafting {180.0}else{99.0};
    let storage_rows=if crafting {ROWS}else{rows};
    let mut slots:Vec<_>=(0..storage_rows*COLUMNS).map(|slot| {
        // This Nightly requires finite coordinates even for hidden slots.
        crate::screen_slot(if slot >= rows * COLUMNS { [-10000.0,-10000.0] }
            else { [8.0+(slot%COLUMNS) as f32*18.0,18.0+(slot/COLUMNS) as f32*18.0] })
    }).collect();
    if crafting {
        slots.extend((0..GRID).map(|slot| crate::screen_slot([26.0+(slot%3) as f32*18.0,height-158.0+(slot/3) as f32*18.0])));
        slots.push(crate::screen_slot([134.0,height-140.0]));
    }
    if wireless {
        slots.extend((0..2).map(crate::upgrades::upgrade_slot)
            .chain((0..crate::upgrades::TOOLBOX_SIZE).map(|i|crate::upgrades::virtual_slot(height,i)))
            .map(|[x,y]|crate::screen_slot([x+19.,y])));
    }
    Screen {width:195.,height,slots,inventory_x:8.,inventory_y:height-84.,
        own_background:true,own_labels:true,..Screen::default()}
}

pub fn offset(host:&dyn Host,level:LevelRef,pos:[i32;3])->u32{if crate::cables::mounted_id(host,level,pos).is_some(){66}else if crate::storage::block_is(host,level,pos,crate::devices::AP){REMOTE}else{0}}
pub const REMOTE:u32=u32::MAX;
fn nested(player:u128,slot:usize)->ItemPlace{
    ItemPlace::Strict(Box::new(ItemPlace::Nested{parent:Box::new(ItemPlace::PlayerHand{player,hand:Hand::Main}),slot}))
}
pub(crate) fn grid(host:&mut dyn ServerHost,entity:BlockEntityRef,base:u32,player:u128)->Vec<Option<ItemStack>>{
    (0..GRID).map(|slot|if base==REMOTE{nested(player,slot).stack(host)}else{entity.item_slot(host,base+slot as u32).ok().flatten()}).collect()
}
pub fn write_grid(host:&mut dyn ServerHost,tx:&Transaction,entity:BlockEntityRef,base:u32,player:u128,slot:usize,after:Option<ItemStack>)->Result<(),()>{
    if base==REMOTE{
        let place=nested(player,slot);let before=place.stack(host);
        crate::terminal_transfer::write_inventory_slot(host,tx,&place,before.as_ref(),after.as_ref())
    }else if entity.set_item_slot(host,tx,base+slot as u32,after)==Ok(true){Ok(())}else{Err(())}
}

pub(crate) fn recipe(host: &dyn Host, level: LevelRef, slots: &[Option<ItemStack>]) -> Option<RecipeMatch> {
    if let Some(recipe) = crate::facade::craft(host, slots) {return Some(recipe);}
    if let Some(recipe) = crate::cell_recipes::upgrade(host, slots) { return Some(recipe); }
    let kind = Identifier::parse("minecraft:crafting").ok()?;
    level.recipe_for(host, &kind, &RecipeInput::Crafting { width: 3, height: 3, slots: slots.to_vec() })
        .ok().flatten()
}

pub(crate) fn clear(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3],
    network: Option<&PoweredStorage>, player: u128, to_player: bool,
) {
    let Some(entity) = host.block_entity(level, pos) else { return };
    let base=offset(host,level,pos);let inputs = grid(host, entity,base,player);
    let mut cells = network.filter(|_| !to_player).map(|network| {
        (network, Storage::from_network(host, level, network))
    });
    let update = host.transaction(|host, tx| {
        for (slot, stack) in inputs.into_iter().enumerate() {
            let Some(stack) = stack else { continue };
            let moved = if to_player {
                insert_inventory(host, tx, player, &ItemResource::of(&stack), stack.count())
            } else if let Some((network, storage)) = &mut cells
                && let Some(key) = key_for_stack(host, &stack)
            {
                let limit = network.item_limit(host, stack.count());
                let count = storage.insert(host, &key, limit);
                if count > 0 && !network.pay(host, tx, count) { return Err(()) }
                count
            } else { 0 };
            if moved > 0 && write_grid(host,tx,entity,base,player,slot,stack.shrink(moved)).is_err() {
                return Err(());
            }
        }
        if let Some((_, storage)) = &mut cells { storage.write(host, tx) } else { Ok(Vec::new()) }
    });
    if update.is_ok() { let _ = entity.set_changed(host); }
    mark_changed(host, update);
}

pub(crate) fn grid_view(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], powered: bool,player:u128) -> Vec<Option<ItemStack>> {
    let base=offset(host,level,pos);let mut slots = host.block_entity(level, pos).map_or_else(|| vec![None; GRID], |entity| grid(host, entity,base,player));
    let output = if powered { recipe(host, level, &slots).map(|matched| matched.output) } else { None };
    slots.push(output);
    slots
}

pub(crate) fn click(
    host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], network: Option<&PoweredStorage>,
    slot: usize, player: u128, cursor: &ItemPlace, quick_move: bool, right: bool,
) {
    let Some(entity) = host.block_entity(level, pos) else { return };
    if slot == GRID {
        if let Some(network) = network {
            let base=offset(host,level,pos);craft(host, level, entity, network, player, cursor, quick_move,base);
        }
        return;
    }
    let base = offset(host, level, pos);
    if base != REMOTE {
        terminal::click_private_slot(host, entity, base + slot as u32, cursor, right, quick_move.then_some(player));
        return;
    }
    let place = nested(player, slot);
    if quick_move {
        let Some(stack) = place.stack(host) else { return };
        let resource = ItemResource::of(&stack);
        let moved = host.transaction(|host, tx| {
            let moved = insert_inventory(host, tx, player, &resource, stack.count());
            if moved == 0 || place.extract(host, tx, &resource, moved) != moved { return Err(()) }
            Ok(())
        });
        if moved.is_ok() { let _ = entity.set_changed(host); }
    } else {
        match (cursor.stack(host), place.stack(host)) {
            (Some(held), Some(in_grid)) if !right && !ItemResource::of(&held).matches(&in_grid) => {
                let held_resource = ItemResource::of(&held);
                let grid_resource = ItemResource::of(&in_grid);
                let _ = host.transaction(|host, tx| {
                    if cursor.extract(host, tx, &held_resource, held.count()) != held.count()
                        || place.extract(host, tx, &grid_resource, in_grid.count()) != in_grid.count()
                        || cursor.insert(host, tx, &grid_resource, in_grid.count()) != in_grid.count()
                        || place.insert(host, tx, &held_resource, held.count()) != held.count()
                    { return Err(()) }
                    Ok(())
                });
            }
            _ => terminal::inventory_click(host, &place, cursor, right),
        }
        let _ = entity.set_changed(host);
    }
}

fn craft(host: &mut dyn ServerHost, level: LevelRef, entity: BlockEntityRef, network: &PoweredStorage,
    player: u128, cursor: &ItemPlace, quick_move: bool,base:u32,
) {
    let mut inputs = grid(host, entity,base,player);
    let Some(mut matched) = recipe(host, level, &inputs) else { return };
    let recipe_id = matched.recipe.clone();
    let output = ItemResource::of(&matched.output);
    let quantity = matched.output.count();
    let batches = if quick_move { (stack_limit(host, &matched.output) / quantity).max(1) } else { 1 };
    for batch in 0..batches {
        if batch > 0 {
            let Some(next) = recipe(host, level, &inputs) else { break };
            if next.recipe != recipe_id || next.output.count() != quantity || !output.matches(&next.output) { break }
            matched = next;
        }
        let mut storage = Storage::from_network(host, level, network);
        let mut next_grid = inputs.iter().map(|slot| slot.clone().and_then(|stack| stack.shrink(1))).collect::<Vec<_>>();
        let update = host.transaction(|host, tx| {
            let delivered = if quick_move {
                insert_inventory(host, tx, player, &output, quantity)
            } else if free_space(host, cursor, &output) >= quantity {
                cursor.insert(host, tx, &output, quantity)
            } else { 0 };
            if delivered != quantity { return Err(()) }

            // Return the real recipe residues before refilling. Inventories and the grid
            // give full cells a way to return containers without losing any input or output.
            for (slot, remainder) in matched.remainders.iter().take(GRID).enumerate() {
                let Some(mut remainder) = remainder.clone() else { continue };
                let resource = ItemResource::of(&remainder);
                let mut count = remainder.count();
                if let Some(key) = key_for_stack(host, &remainder) {
                    let limit = network.item_limit(host, count);
                    let moved = storage.insert(host, &key, limit);
                    if moved > 0 && !network.pay(host, tx, moved) { return Err(()) }
                    count -= moved;
                }
                count -= insert_inventory(host, tx, player, &resource, count);
                if count > 0 {
                    let Some(target) = next_grid.get_mut(slot).filter(|target| target.is_none()) else { return Err(()) };
                    remainder.set_count(count).map_err(|_| ())?;
                    *target = Some(remainder);
                }
            }
            for (before, after) in inputs.iter().zip(&mut next_grid) {
                if after.is_some() || network.item_limit(host, 1) == 0 { continue }
                let Some(mut ingredient) = before.clone() else { continue };
                let Some(key) = key_for_stack(host, &ingredient) else { continue };
                if storage.extract(&key, 1, Actionable::Modulate) == 1 {
                    if !network.pay(host, tx, 1) { return Err(()) }
                    ingredient.set_count(1).map_err(|_| ())?;
                    *after = Some(ingredient);
                }
            }
            for (slot, (before, after)) in inputs.iter().zip(&next_grid).enumerate() {
                if before != after && write_grid(host,tx,entity,base,player,slot,after.clone()).is_err() {
                    return Err(());
                }
            }
            storage.write(host, tx)
        });
        if update.is_err() { break }
        mark_changed(host, update);
        let _ = entity.set_changed(host);
        inputs = next_grid;
    }
}
