//! AE2 ViewCellItem and MergedPriorityList. The five active cells stay in
//! the player's inventory so dismantling a cable cannot orphan a filter.
use crate::{core::{AeKey, FuzzyMode}, storage, upgrades::Card, wireless};
use mod_api::*;

pub(crate) const ID: &str = "ae2:view_cell";
const ACTIVE: &str = "ae2:view_active";
const MAX: usize = 5;

pub(crate) fn register(r: &mut dyn Registrar) {
    let item = r.item_key(ID);
    r.item_part(item, ViewCell);
}

fn enabled(stack: &ItemStack) -> bool {
    matches!(wireless::data(stack).get(&ACTIVE.into()), Some(Tag::Byte(1)))
}

struct ViewCell;

#[mod_api::horizon_part]
impl ItemPart for ViewCell {
    fn use_item(&self, side: HostSide<'_>, e: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        if e.hand != Hand::Main { return None; }
        if let HostSide::Server(host) = side {
            let place = crate::selected_place(host, e.player)?;
            toggle(host, e.player, &place);
        }
        Some(InteractionResult::Consume)
    }

    fn tooltip(&self, _: &dyn ClientHost, e: &mut TooltipEvent<'_>) {
        let name = if enabled(e.stack) {"gui.ae2.horizon.view_on"} else {"gui.ae2.horizon.view_off"};
        e.lines.push((Text::translate(name,vec![]),0xff66ccff));
        e.lines.push((Text::translate("gui.ae2.horizon.view_hint",vec![]),0xffaaaaaa));
    }
}

fn active(host: &dyn ServerHost, player: u128) -> Vec<ItemStack> {
    let Some(p) = host.player(player) else { return Vec::new() };
    let mut stacks = p.inventory_slots(host).unwrap_or_default();
    stacks.sort_by_key(|(slot,_)| *slot);
    stacks.into_iter().filter(|(slot,s)| *slot < 36 && s.item().id(host)==ID && enabled(s))
        .take(MAX).map(|(_,s)|s).collect()
}

pub(crate) fn toggle(host: &mut dyn ServerHost, player: u128, place: &ItemPlace) {
    let Some(mut s) = place.stack(host).filter(|s| s.item().id(host)==ID) else { return };
    let on = !enabled(&s);
    let mut data = wireless::data(&s);
    let msg = if on && active(host,player).len()>=MAX {
        "gui.ae2.horizon.view_limit"
    } else {
        if on { data.insert(ACTIVE.into(),Tag::Byte(1)); } else { data.remove(&ACTIVE.into()); }
        if !wireless::save(&mut s,data) { return; }
        if host.transaction(|h,tx| if place.exchange(h,tx,&ItemResource::of(&s),1)==1 {Ok(())} else {Err(())}).is_err() {return;}
        if on {"gui.ae2.horizon.view_on"} else {"gui.ae2.horizon.view_off"}
    };
    if let Some(p)=host.player(player) { let _=p.action_bar(host,Text::translate(msg,vec![])); }
}

pub(crate) struct Filter {
    keys: Vec<AeKey>,
    exclude: bool,
    fuzzy: Option<FuzzyMode>
}

pub(crate) fn filters(host: &dyn ServerHost, player:u128) -> Vec<Filter> {
    active(host,player).iter().filter_map(|s| {
        let settings=storage::cell_settings(s);
        let fuzzy=settings.cards.contains(&Some(Card::Fuzzy)).then(||settings.fuzzy());
        let exclude=settings.cards.contains(&Some(Card::Inverter));
        let keys:Vec<_>=settings.filters.into_iter().flatten().collect();
        (!keys.is_empty()).then_some(Filter{keys,exclude,fuzzy})
    }).collect()
}

pub(crate) fn visible(filters:&[Filter], key:&AeKey) -> bool {
    let mut positive=false;
    let mut included=false;
    for f in filters {
        let found=f.keys.iter().any(|candidate| f.fuzzy.map_or(candidate==key,|mode|candidate.fuzzy_equals(key,mode)));
        if f.exclude {
            if found {return false;}
        } else {
            positive=true;
            included |= found;
        }
    }
    !positive || included
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn negatives_override_union_and_empty_filters_are_neutral() {
        let a=AeKey::item("minecraft:stone","",0,0);
        let b=AeKey::fluid("minecraft:water","");
        assert!(visible(&[],&a));
        let mut lists=vec![Filter{keys:vec![a.clone()],exclude:false,fuzzy:None}];
        assert!(!visible(&lists,&b));
        lists.push(Filter{keys:vec![b.clone()],exclude:false,fuzzy:None});
        assert!(visible(&lists,&b));
        lists.push(Filter{keys:vec![a.clone()],exclude:true,fuzzy:None});
        assert!(!visible(&lists,&a));
        assert!(visible(&lists[2..],&b));
    }
}
