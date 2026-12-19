use crate::core::{Actionable, AeKey};
use crate::crafting_terminal::{self, BLOCK};

use crate::storage::{Storage, key_for_stack, stack_for_key};
use crate::terminal::{in_reach, mark_changed, stack_limit};
use mod_api::*;
use std::collections::HashMap;

struct Candidate {
    key: AeKey,
    stack: ItemStack,
    count: u32,
    limit: u32,
}

pub(crate) fn fill(host: &mut dyn ServerHost, event: &MenuTransferEvent<'_>,remote:Option<[i32;3]>) -> RecipeTransferResult {
    fill_recipe(host, event,remote).map_or_else(|e| e, |()| RecipeTransferResult::Moves)
}

fn fill_recipe(host: &mut dyn ServerHost, event: &MenuTransferEvent<'_>,remote:Option<[i32;3]>) -> Result<(), RecipeTransferResult> {
    use RecipeTransferResult::{Missing, NoRoom, NotIntoMenu};
    let level = host.player(event.player).and_then(|player| player.level(host)).ok_or(NotIntoMenu)?;
    let pos = remote.or_else(||event.pos.filter(|&pos| in_reach(host, event.player, level, pos, BLOCK))).ok_or(NotIntoMenu)?;
    let entity = host.block_entity(level, pos).ok_or(NotIntoMenu)?;
    let network = crate::cables::access(host, level, pos,BLOCK).ok_or(NotIntoMenu)?;
    let recipes = host.recipes_of_type("minecraft:crafting");
    let recipe = recipes.iter().find(|recipe| recipe.id == event.recipe).ok_or(NotIntoMenu)?;
    let slots = recipe_slots(recipe).ok_or(NotIntoMenu)?;

    let base=crafting_terminal::offset(host,level,pos);let grid = crafting_terminal::grid(host, entity,base,event.player);
    // Exclude the handheld terminal from both ingredient selection and
    // the destination list for ingredients returned by a recipe transfer.
    let held = if remote.is_some() {
        Some(host.player(event.player).and_then(|p|p.selected_slot(host)).ok_or(NotIntoMenu)? as i32)
    } else { None };
    let places: Vec<_> = (0..36).filter(|&slot| Some(slot) != held)
        .map(|slot| ItemPlace::PlayerSlot { player: event.player, slot }).collect();
    let inventory: Vec<_> = places.iter().map(|place| place.stack(host)).collect();
    let mut storage = Storage::from_network(host, level, &network);
    let mut keys = HashMap::new();
    let mut candidates = Vec::new();
    for stack in grid.iter().flatten() {
        if let Some(key) = key_for_stack(host, stack) {
            count_candidate(host, &mut keys, &mut candidates, key, stack.clone(), stack.count());
        }
    }
    for (key, count) in storage.entries() {
        if slots.iter().any(|&(_, ingredient)| recipe.ingredients[ingredient].items.contains(key.id()))
            && let Some(stack) = stack_for_key(host, &key, 1)
        {
            count_candidate(host, &mut keys, &mut candidates, key, stack, count.min(i64::from(u32::MAX)) as u32);
        }
    }
    for stack in inventory.iter().flatten() {
        if let Some(key) = key_for_stack(host, stack) {
            count_candidate(host, &mut keys, &mut candidates, key, stack.clone(), stack.count());
        }
    }
    let choices: Vec<Vec<usize>> = slots.iter().map(|&(_, ingredient)| {
        let ingredient = &recipe.ingredients[ingredient];
        candidates.iter().enumerate().filter_map(|(index, candidate)| {
            ingredient.test(host, &candidate.stack).then_some(index)
        }).collect()
    }).collect();
    let mut batches = 1;
    let mut allocation = assign(&choices, &candidates, batches).ok_or(Missing)?;
    if event.max {
        let mut high = 99;
        while batches < high {
            let probe = (batches + high).div_ceil(2);
            if let Some(result) = assign(&choices, &candidates, probe) {
                batches = probe;
                allocation = result;
            } else {
                high = probe - 1;
            }
        }
    }
    let mut next_grid = vec![None; grid.len()];
    let mut costs = vec![0_u32; candidates.len()];
    for (&(slot, _), index) in slots.iter().zip(allocation) {
        let mut stack = candidates[index].stack.clone();
        stack.set_count(batches).map_err(|_| NotIntoMenu)?;
        next_grid[slot] = Some(stack);
        costs[index] += batches;
    }
    let result = crafting_terminal::recipe(host, level, &next_grid).ok_or(NotIntoMenu)?;
    if result.recipe.to_string() != recipe.id { return Err(NotIntoMenu) }

    let mut grid_leftovers = grid.clone();
    for stack in &mut grid_leftovers {
        consume(host, stack, &keys, &mut costs);
    }
    let mut energy = network.item_limit(host, u32::MAX);
    let mut paid = 0;
    for (candidate, remaining) in candidates.iter().zip(&mut costs).filter(|(_, remaining)| **remaining > 0) {
        let count = storage.extract(&candidate.key, (*remaining).min(energy), Actionable::Modulate);
        *remaining -= count;
        energy -= count;
        paid += count;
    }
    let mut next_inventory = inventory.clone();
    for stack in &mut next_inventory {
        consume(host, stack, &keys, &mut costs);
    }
    if costs.iter().any(|&remaining| remaining > 0) { return Err(Missing) }

    for mut stack in grid_leftovers.into_iter().flatten() {
        let mut count = stack.count();
        if let Some(key) = key_for_stack(host, &stack) {
            let stored = storage.insert(host, &key, count.min(energy));
            energy -= stored;
            paid += stored;
            count -= stored;
        }
        if count > 0 {
            stack.set_count(count).map_err(|_| NoRoom)?;
            if !put_back(host, &mut next_inventory, stack) { return Err(NoRoom) }
        }
    }
    if event.dry_run { return Ok(()) }
    let changed = host.transaction(|host, tx| {
        if paid > 0 && !network.pay(host, tx, paid) { return Err(()) }
        for ((place, before), after) in places.iter().zip(&inventory).zip(&next_inventory) {
            write_inventory_slot(host, tx, place, before.as_ref(), after.as_ref())?;
        }
        for (slot, (before, after)) in grid.iter().zip(next_grid).enumerate() {
            if *before != after && crafting_terminal::write_grid(host,tx,entity,base,event.player,slot,after).is_err() {
                return Err(());
            }
        }
        storage.write(host, tx)
    });
    if changed.is_err() { return Err(NoRoom) }
    mark_changed(host, changed);
    let _ = entity.set_changed(host);
    Ok(())
}

pub(crate) fn recipe_slots(recipe: &Recipe) -> Option<Vec<(usize, usize)>> {
    let count = recipe.ingredients.len();
    if !(1..=9).contains(&count) { return None }
    if let Some(pattern) = recipe.json.get("pattern").and_then(|pattern| pattern.as_array()) {
        if pattern.len() > 3 { return None }
        let mut slots = Vec::new();
        for (row, line) in pattern.iter().enumerate() {
            let line = line.as_str()?;
            if line.chars().count() > 3 { return None }
            for (column, symbol) in line.chars().enumerate() {
                if symbol != ' ' { slots.push((row * 3 + column, slots.len())); }
            }
        }
        return (slots.len() == count).then_some(slots);
    }
    Some((0..count).map(|slot| (slot, slot)).collect())
}

fn count_candidate(host: &dyn Host, keys: &mut HashMap<AeKey, usize>, candidates: &mut Vec<Candidate>,
    key: AeKey, stack: ItemStack, count: u32,
) {
    let index = *keys.entry(key.clone()).or_insert(candidates.len());
    if let Some(candidate) = candidates.get_mut(index) {
        candidate.count = candidate.count.saturating_add(count);
    } else {
        let limit = stack_limit(host, &stack);
        candidates.push(Candidate { key, stack, count, limit });
    }
}

// Assign limited stacks to matching ingredient slots. Reassign an occupied candidate when
// a flexible tag used the only item that a more specific ingredient can accept.
fn assign(choices: &[Vec<usize>], candidates: &[Candidate], batches: u32) -> Option<Vec<usize>> {
    let limits: Vec<_> = candidates.iter().map(|candidate| {
        if batches > candidate.limit { 0 } else { (candidate.count / batches) as usize }
    }).collect();
    let mut owners = vec![Vec::new(); candidates.len()];
    for slot in 0..choices.len() {
        let mut seen = vec![false; candidates.len()];
        if !place_ingredient(slot, choices, &limits, &mut owners, &mut seen) { return None }
    }
    let mut assignment = vec![0; choices.len()];
    for (index, slots) in owners.iter().enumerate() {
        for &slot in slots { assignment[slot] = index; }
    }
    Some(assignment)
}

fn place_ingredient(slot: usize, choices: &[Vec<usize>], limits: &[usize], owners: &mut [Vec<usize>], seen: &mut [bool]) -> bool {
    for &index in &choices[slot] {
        if limits[index] == 0 || std::mem::replace(&mut seen[index], true) { continue }
        if owners[index].len() < limits[index] {
            owners[index].push(slot);
            return true;
        }
        for occupant in 0..owners[index].len() {
            if place_ingredient(owners[index][occupant], choices, limits, owners, seen) {
                owners[index][occupant] = slot;
                return true;
            }
        }
    }
    false
}

fn consume(host: &dyn Host, slot: &mut Option<ItemStack>, keys: &HashMap<AeKey, usize>, costs: &mut [u32]) {
    let Some(stack) = slot.as_ref() else { return };
    let Some(index) = key_for_stack(host, stack).and_then(|key| keys.get(&key)) else { return };
    let used = costs[*index].min(stack.count());
    costs[*index] -= used;
    *slot = slot.take().and_then(|stack| stack.shrink(used));
}

fn put_back(host: &dyn Host, inventory: &mut [Option<ItemStack>], stack: ItemStack) -> bool {
    let limit = stack_limit(host, &stack);
    let resource = ItemResource::of(&stack);
    let mut count = stack.count();
    for existing in inventory.iter_mut().flatten().filter(|existing| resource.matches(existing)) {
        let amount = count.min(limit.saturating_sub(existing.count()));
        if existing.grow(amount).is_err() { return false }
        count -= amount;
    }
    for slot in inventory.iter_mut().filter(|slot| slot.is_none()) {
        if count == 0 { break }
        let mut part = stack.clone();
        let amount = count.min(limit);
        if part.set_count(amount).is_err() { return false }
        *slot = Some(part);
        count -= amount;
    }
    count == 0
}

pub(crate) fn write_inventory_slot(host: &mut dyn ServerHost, tx: &Transaction, place: &ItemPlace,
    before: Option<&ItemStack>, after: Option<&ItemStack>,
) -> Result<(), ()> {
    let matches = before.zip(after).is_some_and(|(a, b)| ItemResource::of(a).matches(b));
    if let Some(stack) = before {
        let count = if matches { stack.count().saturating_sub(after.map_or(0, ItemStack::count)) } else { stack.count() };
        if count > 0 && place.extract(host, tx, &ItemResource::of(stack), count) != count { return Err(()) }
    }
    if let Some(stack) = after {
        let count = if matches { stack.count().saturating_sub(before.map_or(0, ItemStack::count)) } else { stack.count() };
        if count > 0 && place.insert(host, tx, &ItemResource::of(stack), count) != count { return Err(()) }
    }
    Ok(())
}
