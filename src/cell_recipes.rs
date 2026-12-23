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
    if new.index <= old.index { return None; }
    Some((format!("{base}_{}", new.name_prefix), old.component_id()))
}

pub(crate) fn upgrade(host: &dyn Host, grid: &[Option<ItemStack>]) -> Option<RecipeMatch> {
    let mut parts = grid.iter().enumerate().filter_map(|(n, s)| Some((n, s.as_ref()?)));
    let mut cell = parts.next()?;
    let mut component = parts.next()?;
    if parts.next().is_some() { return None; }
    if storage::cell_type(&cell.1.item().id(host)).is_none() {
        std::mem::swap(&mut cell, &mut component);
    }
    if cell.1.count() != 1 { return None; }
    let id = cell.1.item().id(host);
    let (result, old) = change(&id, &component.1.item().id(host))?;
    let mut output = storage::item_stack(host, &result, 1)?;
    if let Some(data) = cell.1.components() {
        output.set_components(Compound::from(data)).ok()?;
    }
    // Larger portable cells can have fewer types. Never strand data or filters.
    let inv = storage::read_inventory(host, &output)?;
    let types = inv.total_item_types() as usize;
    if storage::cell_settings(&output).filters.iter().skip(types).any(Option::is_some) { return None; }
    let mut remainders = vec![None; grid.len()];
    remainders[cell.0] = Some(storage::item_stack(host, &old, 1)?);
    let name = format!("ae2:upgrade/{}_to_{}",id.strip_prefix("ae2:")?,result.rsplit_once('_')?.1);
    Some(RecipeMatch::new(Identifier::parse(&name).ok()?,output,remainders,0.,0))
}

pub(crate) fn disassemble(host: &mut dyn ServerHost, e: &UseItemEvent<'_>) -> Option<InteractionResult> {
    if e.hand != Hand::Main || host.player(e.player)?.is_secondary_use_active(host) != Some(true) {
        return None;
    }
    let stack = e.stack;
    let id = stack.item().id(host);
    let inv = storage::read_inventory(host, stack)?;
    if stack.count()!=1 { return None; }
    if inv.stored_item_types()!=0 {
        let _ = host.player(e.player)?.action_bar(host, Text::translate("gui.ae2.horizon.empty_required", vec![]));
        return Some(InteractionResult::Consume);
    }
    let mut parts = Vec::new();
    let housing = if id.contains("fluid") {"ae2:fluid_cell_housing"} else {"ae2:item_cell_housing"};
    parts.push(storage::item_stack(host, housing, 1)?);
    parts.push(storage::item_stack(host, &tier(id.rsplit_once('_')?.1)?.component_id(), 1)?);
    for card in storage::cell_settings(stack).cards.into_iter().flatten() {
        parts.push(storage::item_stack(host, card.id(), 1)?);
    }
    if crate::portable::is_cell(&id) {
        parts.push(storage::item_stack(host, "ae2:me_chest", 1)?);
        let mut energy = storage::item_stack(host, "ae2:energy_cell", 1)?;
        crate::power::return_portable_charge(&mut energy, wireless::energy(crate::portable::BATTERY, stack).0)?;
        parts.push(energy);
        for i in 0..2 {
            if let Some(card) = wireless::card(host, &wireless::data(stack), i) { parts.push(card); }
        }
    }
    let hand = crate::selected_place(host, e.player)?;
    let done = host.transaction(|host,tx| {
        if hand.extract(host,tx,&ItemResource::of(stack),1)!=1 {return Err(());}
        for part in parts {
            if terminal::insert_inventory(host,tx,e.player,&ItemResource::of(&part),1)!=1 {return Err(());}
        }
        Ok(())
    });
    Some(if done.is_ok() { InteractionResult::Success } else { InteractionResult::Fail })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn upgrade_paths_match_neoforge() {
        let mut paths=0;
        for family in ["item_storage","fluid_storage","portable_item","portable_fluid"] {
            for a in StorageTier::ALL {
                let id=format!("ae2:{family}_cell_{}", a.name_prefix);
                for b in StorageTier::ALL {
                    let upgrade=change(&id,&b.component_id());
                    assert_eq!(upgrade.is_some(),b.index>a.index);
                    if let Some((next,old))=upgrade {
                        paths+=1;
                        assert_eq!(next, format!("ae2:{family}_cell_{}",b.name_prefix));
                        assert_eq!(old,a.component_id());
                    }
                }
            }
        }
        assert_eq!(paths,40);
        assert!(change("ae2:view_cell","ae2:cell_component_4k").is_none());
    }
}
