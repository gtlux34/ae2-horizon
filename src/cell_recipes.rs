//! StorageCellUpgradeRecipe and StorageCellDisassemblyRecipe. Do not express
//! these as ordinary shapeless JSONs: they must preserve stack components.
use crate::{core::StorageTier, storage, terminal, wireless};
use mod_api::*;

fn tier(name: &str) -> Option<StorageTier> {
    StorageTier::ALL.into_iter().find(|t| t.name_prefix == name)
}

fn change(cell: &str, component: &str) -> Option<(String, String)> {
    storage::cell_type(cell)?;
    let (base, size) = cell.rsplit_once('_')?;
    let old = tier(size)?;
    let new = tier(component.strip_prefix("ae2:cell_component_")?)?;
    if new.index <= old.index {
        return None;
    }
    Some((format!("{base}_{}", new.name_prefix), old.component_id()))
}

use crate::upgrades::Card;
use std::collections::HashMap;

#[derive(Default)]
struct UpgradeRecipe(HashMap<String, ItemKey>);
pub(crate) fn register(r: &mut dyn Registrar) {
    let mut ids = vec![
        wireless::BASIC.to_owned(),
        wireless::CRAFT.into(),
        crate::ammo::CANNON.into(),
        crate::ammo::PAINTER.into(),
        crate::view_cell::ID.into(),
    ];
    ids.extend(Card::ALL.map(|card| card.id().into()));
    ids.extend(crate::portable::ids());
    for tier in StorageTier::ALL {
        ids.push(tier.component_id());
        for family in ["item", "fluid"] {
            ids.push(format!("ae2:{family}_storage_cell_{}", tier.name_prefix));
        }
    }
    let map = ids
        .into_iter()
        .map(|id| {
            let k = r.item_key(&id);
            (id, k)
        })
        .collect();
    r.register_crafting_recipe_serializer("ae2:equipment_upgrade", UpgradeRecipe(map));
}

fn install(id: &str, settings: &mut storage::CellSettings, card: Card) -> Option<()> {
    let tool = crate::ammo::slots(id);
    let (slots, limit) = if tool > 0 {
        (tool, crate::ammo::limit(id, card))
    } else if id == crate::view_cell::ID {
        (2, usize::from(matches!(card, Card::Fuzzy | Card::Inverter)))
    } else {
        let kind = storage::cell_type(id)?;
        if kind.key_type == crate::core::KeyType::Fluids && card == Card::Fuzzy {
            return None;
        }
        (kind.upgrade_slots(), card.limit(crate::workbench::BLOCK))
    };
    if settings.cards.iter().filter(|&&c| c == Some(card)).count() >= limit {
        return None;
    }
    *settings.cards[..slots].iter_mut().find(|c| c.is_none())? = Some(card);
    Some(())
}

fn clamp_energy(stack: &mut ItemStack, id: &str) -> Option<()> {
    if let Some(b) = wireless::battery(id) {
        let mut d = wireless::data(stack);
        if let Some(Tag::Int(n)) = d.get(&"ae2_battery".into()) {
            let charge = (*n).clamp(0, wireless::capacity(b, &d));
            d.insert("ae2_battery".into(), Tag::Int(charge));
            wireless::save(stack, d).then_some(())?;
        }
    }
    Some(())
}
impl UpgradeRecipe {
    fn stack(&self, id: &str) -> Option<ItemStack> {
        ItemStack::new(*self.0.get(id)?, 1)
    }
    fn id(&self, stack: &ItemStack) -> Option<&str> {
        self.0
            .iter()
            .find(|(_, k)| **k == stack.item())
            .map(|(id, _)| id.as_str())
    }
    fn attempt(&self, grid: &[Option<ItemStack>]) -> Option<RecipeMatch> {
        let inputs = grid
            .iter()
            .enumerate()
            .filter_map(|(i, s)| s.as_ref().map(|s| (i, s)));
        let (slot, base) = inputs.clone().find(|(_, s)| {
            self.id(s).is_some_and(|id| {
                storage::cell_type(id).is_some()
                    || matches!(id, wireless::BASIC | wireless::CRAFT | crate::view_cell::ID)
            })
        })?;
        if base.count() != 1 {
            return None;
        }
        let id = self.id(base)?;
        let extras: Vec<_> = inputs.filter(|(n, _)| *n != slot).map(|(_, s)| s).collect();
        let mut left = vec![None; grid.len()];
        let mut device = base.clone();
        if extras.len() == 1
            && let Some((result, old)) = change(id, self.id(extras[0])?)
        {
            let mut output = self.stack(&result)?;
            if let Some(data) = base.components() {
                output.set_components(Compound::from(data)).ok()?;
            }
            let inv = storage::inventory_for_type(&output, storage::cell_type(&result)?)?;
            let types = inv.total_item_types() as usize;
            if storage::cell_settings(&output)
                .filters
                .iter()
                .skip(types)
                .any(Option::is_some)
            {
                return None;
            }
            left[slot] = Some(self.stack(&old)?);
            let name = format!(
                "ae2:upgrade/{}_to_{}",
                id.strip_prefix("ae2:")?,
                result.rsplit_once('_')?.1
            );
            return Some(RecipeMatch::new(
                Identifier::parse(&name).ok()?,
                output,
                left,
                0.,
                0,
            ));
        }
        let mut settings = storage::cell_settings(base);
        let mut data = wireless::data(base);
        let mut removed = None;
        if extras.is_empty() {
            if let Some(card) = settings.cards.iter_mut().find(|s| s.is_some()) {
                removed = Some(self.stack(card.take()?.id())?);
                device = storage::write_cell_settings(device, &settings)?;
            } else if matches!(id, wireless::BASIC | wireless::CRAFT)
                || crate::portable::is_cell(id)
            {
                let key = wireless::CARDS
                    .into_iter()
                    .find(|k| data.contains_key(&(*k).into()))?;
                let Tag::Compound(tag) = data.remove(&key.into())? else {
                    return None;
                };
                if tag.get(&"id".into()) != Some(&Tag::String(Card::Energy.id().into())) {
                    return None;
                }
                let mut card = self.stack(Card::Energy.id())?;
                if let Some(Tag::Compound(patch)) = tag.get(&"components".into()) {
                    card.set_components(patch.clone()).ok()?;
                }
                removed = Some(card);
                wireless::save(&mut device, data).then_some(())?;
            } else {
                return None;
            }
        } else {
            for input in extras {
                let card = Card::from_id(self.id(input)?)?;
                if card == Card::Energy
                    && (matches!(id, wireless::BASIC | wireless::CRAFT)
                        || crate::portable::is_cell(id))
                {
                    let key = wireless::CARDS
                        .into_iter()
                        .find(|k| !data.contains_key(&(*k).into()))?;
                    let mut raw = Compound::new();
                    raw.insert("id".into(), Tag::String(card.id().into()));
                    raw.insert("count".into(), Tag::Int(1));
                    if let Some(p) = input.components() {
                        raw.insert("components".into(), Tag::Compound(Compound::from(p)));
                    }
                    data.insert(key.into(), Tag::Compound(raw));
                } else {
                    // The cell workbench stores card IDs only. Refuse decorated cards.
                    if input.components().is_some() {
                        return None;
                    }
                    install(id, &mut settings, card)?;
                }
            }
            wireless::save(&mut device, data).then_some(())?;
            device = storage::write_cell_settings(device, &settings)?;
        }
        clamp_energy(&mut device, id)?;
        let output = if let Some(card) = removed {
            left[slot] = Some(device);
            card
        } else {
            device
        };
        Some(RecipeMatch::new(
            Identifier::parse("ae2:equipment_upgrade").ok()?,
            output,
            left,
            0.,
            0,
        ))
    }
}

impl CraftingRecipeKind for UpgradeRecipe {
    type Value = u8;
    fn codec(&self) -> Option<CraftingRecipeCodec<u8>> {
        Some(CraftingRecipeCodec::wire())
    }
    fn decode(&self, _: &str) -> Result<u8, String> {
        Ok(1)
    }
    fn write(&self, _: &u8) -> Result<String, String> {
        Ok("{}".into())
    }
    fn matches(&self, _: &u8, g: CraftingGrid) -> bool {
        self.attempt(&g.cells).is_some()
    }
    fn assemble(&self, _: &u8, g: CraftingGrid) -> Option<ItemStack> {
        Some(self.attempt(&g.cells)?.output)
    }
    fn remaining_items(&self, _: &u8, g: CraftingGrid) -> Option<Vec<Option<ItemStack>>> {
        Some(self.attempt(&g.cells)?.remainders)
    }
}

// Keep the historic ME recipe IDs for patterns encoded before Preview 11.
pub(crate) fn upgrade(host: &dyn Host, grid: &[Option<ItemStack>]) -> Option<RecipeMatch> {
    let mut map = HashMap::new();
    for stack in grid.iter().flatten() {
        let id = stack.item().id(host);
        if !id.starts_with("ae2:") {
            return None;
        }
        map.insert(id, stack.item());
    }
    let ids: Vec<_> = map.keys().cloned().collect();
    if ids.len() == 2 {
        for (a, b) in [(&ids[0], &ids[1]), (&ids[1], &ids[0])] {
            if let Some((result, old)) = change(a, b) {
                for id in [result, old] {
                    map.insert(id.clone(), storage::item_stack(host, &id, 1)?.item());
                }
            }
        }
    }
    if grid.iter().flatten().count() == 1 {
        for card in Card::ALL {
            map.insert(
                card.id().to_owned(),
                storage::item_stack(host, card.id(), 1)?.item(),
            );
        }
    }
    UpgradeRecipe(map).attempt(grid)
}

pub(crate) fn disassemble(
    host: &mut dyn ServerHost,
    e: &UseItemEvent<'_>,
) -> Option<InteractionResult> {
    if e.hand != Hand::Main || host.player(e.player)?.is_secondary_use_active(host) != Some(true) {
        return None;
    }
    let stack = e.stack;
    let id = stack.item().id(host);
    let inv = storage::read_inventory(host, stack)?;
    if stack.count() != 1 {
        return None;
    }
    if inv.stored_item_types() != 0 {
        let _ = host.player(e.player)?.action_bar(
            host,
            Text::translate("gui.ae2.horizon.empty_required", vec![]),
        );
        return Some(InteractionResult::Consume);
    }
    let mut parts = Vec::new();
    let housing = if id.contains("fluid") {
        "ae2:fluid_cell_housing"
    } else {
        "ae2:item_cell_housing"
    };
    parts.push(storage::item_stack(host, housing, 1)?);
    parts.push(storage::item_stack(
        host,
        &tier(id.rsplit_once('_')?.1)?.component_id(),
        1,
    )?);
    for card in storage::cell_settings(stack).cards.into_iter().flatten() {
        parts.push(storage::item_stack(host, card.id(), 1)?);
    }
    if crate::portable::is_cell(&id) {
        parts.push(storage::item_stack(host, "ae2:me_chest", 1)?);
        let mut energy = storage::item_stack(host, "ae2:energy_cell", 1)?;
        crate::power::return_portable_charge(
            &mut energy,
            wireless::energy(crate::portable::BATTERY, stack).0,
        )?;
        parts.push(energy);
        for i in 0..2 {
            if let Some(card) = wireless::card(host, &wireless::data(stack), i) {
                parts.push(card);
            }
        }
    }
    let hand = crate::selected_place(host, e.player)?;
    let done = host.transaction(|host, tx| {
        if hand.extract(host, tx, &ItemResource::of(stack), 1) != 1 {
            return Err(());
        }
        for part in parts {
            if terminal::insert_inventory(host, tx, e.player, &ItemResource::of(&part), 1) != 1 {
                return Err(());
            }
        }
        Ok(())
    });
    Some(if done.is_ok() {
        InteractionResult::Success
    } else {
        InteractionResult::Fail
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grid_remainders_and_card_limits() {
        let mut h = mod_api::testing::FakeHost::new();
        let ids = [
            "ae2:item_storage_cell_1k",
            "ae2:item_storage_cell_4k",
            "ae2:cell_component_1k",
            "ae2:cell_component_4k",
            wireless::BASIC,
            Card::Energy.id(),
            Card::Fuzzy.id(),
            Card::Void.id(),
        ];
        h.registries
            .resolve_items(ids.map(|id| Identifier::parse(id).unwrap()))
            .unwrap();
        let recipe = UpgradeRecipe(
            ids.into_iter()
                .map(|id| (id.into(), storage::item_stack(&h, id, 1).unwrap().item()))
                .collect(),
        );
        let item = |n: usize| recipe.stack(ids[n]);
        let mut cell = item(0).unwrap();
        wireless::save(&mut cell, [("test".into(), Tag::Int(17))].into());
        let result = recipe.attempt(&[item(6), Some(cell), item(7)]).unwrap();
        assert!(
            recipe
                .attempt(&[Some(result.output.clone()), item(6)])
                .is_none()
        );
        let up = recipe.attempt(&[item(3), Some(result.output)]).unwrap();
        assert_eq!(up.output.item(), item(1).unwrap().item());
        assert_eq!(up.remainders[1], item(2));
        let remove = recipe.attempt(&[None, Some(up.output)]).unwrap();
        assert_eq!(remove.output.item(), item(6).unwrap().item());
        let rest = remove.remainders[1].as_ref().unwrap();
        assert_eq!(
            wireless::data(rest).get(&"test".into()),
            Some(&Tag::Int(17))
        );
        assert!(
            storage::cell_settings(rest)
                .cards
                .contains(&Some(Card::Void))
        );
        let mut terminal = recipe.attempt(&[item(4), item(5), item(5)]).unwrap().output;
        assert!(recipe.attempt(&[Some(terminal.clone()), item(5)]).is_none());
        wireless::recharge(wireless::WIRELESS, &mut terminal, 4_000_000_000);
        assert_eq!(wireless::energy(wireless::WIRELESS,&terminal).0,4_000_000);
        let remove = recipe.attempt(&[Some(terminal)]).unwrap();
        let remaining = remove.remainders[0].as_ref().unwrap();
        assert_eq!(
            wireless::energy(wireless::WIRELESS, remaining),
            (3_200_000, 3_200_000)
        );
    }

    #[test]
    fn upgrade_paths_match_neoforge() {
        let mut paths = 0;
        for family in [
            "item_storage",
            "fluid_storage",
            "portable_item",
            "portable_fluid",
        ] {
            for a in StorageTier::ALL {
                let id = format!("ae2:{family}_cell_{}", a.name_prefix);
                for b in StorageTier::ALL {
                    let upgrade = change(&id, &b.component_id());
                    assert_eq!(upgrade.is_some(), b.index > a.index);
                    if let Some((next, old)) = upgrade {
                        paths += 1;
                        assert_eq!(next, format!("ae2:{family}_cell_{}", b.name_prefix));
                        assert_eq!(old, a.component_id());
                    }
                }
            }
        }
        assert_eq!(paths, 40);
        assert!(change("ae2:view_cell", "ae2:cell_component_4k").is_none());
    }
}
