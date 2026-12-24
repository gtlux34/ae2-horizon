use crate::{power::{self, Power, PoweredStorage}, terminal::Terminals, upgrades::{self, Card}};
use mod_api::*;
use std::sync::Arc;

pub const BASIC: &str = "ae2:wireless_terminal";
pub const CRAFT: &str = "ae2:wireless_crafting_terminal";
pub const BOOSTER: &str = "ae2:wireless_booster";
const BUFFER: i32 = 1_600_000;
const KEY: &str = "minecraft:custom_data";
const LINK: &str = "ae2_link";
const CHARGE: &str = "ae2_battery";
pub(crate) const CARDS: [&str; 2] = ["ae2_energy_card_0", "ae2_energy_card_1"];
pub const PANEL: usize = 2 + upgrades::TOOLBOX_SIZE;
type Pos = [i32; 3];

pub fn range(n: u32) -> f64 { 16. + f64::from(n.min(64)).powf(1.5) }
pub fn cost(n: u32) -> u32 {
    let n = f64::from(n.min(64));
    ((8. + n.powf(1. + n / 64.)) * 1000.) as u32
}
pub fn boosters(host: &dyn Host, level: LevelRef, pos: Pos) -> u32 {
    host.block_entity(level, pos).and_then(|be| be.item_slot(host, 0).ok().flatten())
        .filter(|s| s.item().id(host) == BOOSTER).map_or(0, |s| s.count().min(64))
}
pub(crate) fn data(s: &ItemStack) -> Compound {
    let patch = s.components().map(Compound::from).unwrap_or_default();
    match patch.get(&KEY.into()) { Some(Tag::Compound(d)) => d.clone(), _ => Compound::new() }
}
pub(crate) fn save(s: &mut ItemStack, d: Compound) -> bool {
    let mut patch = s.components().map(Compound::from).unwrap_or_default();
    patch.insert(KEY.into(), Tag::Compound(d));
    s.set_components(patch.into()).is_ok()
}
fn bound(s: &ItemStack, dimension: &str) -> Option<Pos> {
    let d = data(s);
    let Tag::String(dim) = d.get(&"ae2_dim".into())? else { return None };
    if dim.to_string().ok()? != dimension { return None; }
    let Tag::IntArray(pos) = d.get(&LINK.into())? else { return None };
    pos.clone().try_into().ok()
}
const MACHINES: &str = "ae2_wireless_machines";
const INSTANCE: &str = "ae2_wireless_instance";
const MAX_MACHINES: usize = 12;

// Store position and generation. Replacing a machine at the same coordinates
// must not give a previously paired terminal access to a different network.
fn machines(host: &mut dyn ServerHost, level: LevelRef, ap: Pos) -> Option<Tag> {
    let tick = level.game_time(host)?;
    let mut records = Vec::new();
    for pos in power::wireless_machines(host,level,ap) {
        let Some(be) = host.block_entity(level,pos) else {continue};
        let Some(nbt) = be.data(host) else {continue};
        let generation = match nbt.get(&INSTANCE.into()) {
            Some(Tag::Long(id)) => *id,
            _ => {
                let _ = be.merge_data(host, [(INSTANCE.into(),Tag::Long(tick))].into());
                if !matches!(be.data(host)?.get(&INSTANCE.into()),Some(Tag::Long(v)) if *v==tick) {continue;}
                let _ = be.set_changed(host);
                tick
            }
        };
        records.extend(pos.map(i64::from));
        records.push(generation);
    }
    (!records.is_empty()).then_some(Tag::LongArray(records))
}

fn resolve(records: &Tag, mut generation: impl FnMut(Pos) -> Option<i64>) -> Option<Pos> {
    let Tag::LongArray(values) = records else {return None};
    if values.len() > MAX_MACHINES * 4 || values.len() % 4 != 0 {return None;}
    values.chunks_exact(4).find_map(|v| {
        let pos = [v[0].try_into().ok()?,v[1].try_into().ok()?,v[2].try_into().ok()?];
        (generation(pos) == Some(v[3])).then_some(pos)
    })
}

fn linked_machine(host: &mut dyn ServerHost, level: LevelRef, uuid: u128, d: &Compound, ap: Pos) -> Option<Pos> {
    let legacy;
    let records = if let Some(records) = d.get(&MACHINES.into()) {
        records
    } else {
        // Upgrade old terminals only while their original AP still exists.
        legacy = machines(host,level,ap)?;
        let hand = ItemPlace::PlayerHand {player:uuid,hand:Hand::Main};
        host.transaction(|host,tx| {
            let mut saved = false;
            if hand.edit(host,tx,|s| {
                let mut nbt = data(s);
                nbt.insert(MACHINES.into(),legacy.clone());
                saved = save(s,nbt);
            }) && saved {Ok(())} else {Err(())}
        }).ok()?;
        &legacy
    };
    resolve(records, |pos| {
        let nbt = host.block_entity(level,pos)?.data(host)?;
        match nbt.get(&INSTANCE.into()) {Some(Tag::Long(id)) => Some(*id), _ => None}
    })
}

pub fn pair(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, be: BlockEntityRef) {
    let Ok(Some(mut stack)) = be.item_slot(host, 1) else { return };
    if !matches!(stack.item().id(host).as_str(), BASIC | CRAFT) || !matches!(be.item_slot(host, 2), Ok(None)) { return; }
    let mut d = data(&stack);
    let Some(records) = machines(host,level,pos) else {return};
    d.insert(MACHINES.into(), records);
    d.insert(LINK.into(), Tag::IntArray(pos.to_vec()));
    d.insert("ae2_dim".into(), Tag::String(host.dimension().into()));
    if !save(&mut stack, d) { return; }
    let result = host.transaction(|host, tx| {
        if be.set_item_slot(host, tx, 1, None) != Ok(true) || be.set_item_slot(host, tx, 2, Some(stack)) != Ok(true) {
            return Err(());
        }
        Ok(vec![be])
    });
    crate::terminal::mark_changed(host, result);
}

/// A powered item's battery (`AEBasePoweredItem`): its base capacity in AE and
/// how many times that base each installed energy card adds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Battery { pub base: i32, pub per_card: i32 }

/// `AEConfig.wirelessTerminalBattery`; an energy card adds one more base
/// (`WirelessTerminalItem.onUpgradesChanged`).
pub const WIRELESS: Battery = Battery { base: BUFFER, per_card: 1 };

/// The item's battery, for the items that keep their charge and energy cards
/// in this module's custom data: wireless terminals and portable cells.
pub fn battery(id: &str) -> Option<Battery> {
    if matches!(id, BASIC | CRAFT) { Some(WIRELESS) } else { crate::portable::cell_type(id).map(|_| crate::portable::BATTERY).or_else(|| crate::tools::battery(id)) }
}

fn cards(d: &Compound) -> i32 {
    if let Some(Tag::List(values))=d.get(&"ae2:cell_config".into()).and_then(|v|v.get("cards")){
        let count=values.iter().filter(|v|matches!(v,Tag::String(s) if s.to_string().ok().as_deref()==Some("ae2:energy_card"))).count();
        if count>0{return count.min(2) as i32;}
    }
    CARDS.iter().filter(|&&k| matches!(d.get(&k.into()), Some(Tag::Compound(_)))).count() as i32
}

pub(crate) fn capacity(b: Battery, d: &Compound) -> i32 { b.base * (1 + b.per_card * cards(d)) }

fn charge(b: Battery, d: &Compound) -> i32 { crate::devices::int(d, CHARGE).clamp(0, capacity(b, d)) }

/// The stored and maximum AE of a powered item stack.
pub fn energy(b: Battery, stack: &ItemStack) -> (i32, i32) {
    let d = data(stack);
    (charge(b, &d), capacity(b, &d))
}

/// Take up to `ae` AE from the battery held in the player's main hand, as part
/// of `tx` (`AEBasePoweredItem.extractAEPower`). Returns what was taken.
pub fn drain(host: &mut dyn ServerHost, tx: &Transaction, player: u128, ae: u32) -> u32 {
    let hand = ItemPlace::PlayerHand { player, hand: Hand::Main };
    let Some(stack) = hand.stack(host) else { return 0 };
    let Some(b) = battery(&stack.item().id(host)) else { return 0 };
    let mut d = data(&stack);
    let stored = charge(b, &d);
    let used = stored.min(i32::try_from(ae).unwrap_or(i32::MAX));
    if used <= 0 { return 0; }
    d.insert(CHARGE.into(), Tag::Int(stored - used));
    let mut ok = false;
    if hand.edit(host, tx, |s| ok = save(s, d)) && ok { used as u32 } else { 0 }
}

/// The AE stored in the battery held in the player's main hand.
pub fn held_charge(host: &mut dyn ServerHost, player: u128) -> u32 {
    let Some(stack) = ItemPlace::PlayerHand { player, hand: Hand::Main }.stack(host) else { return 0 };
    battery(&stack.item().id(host)).map_or(0, |b| energy(b, &stack).0 as u32)
}

pub fn recharge(b: Battery, stack: &mut ItemStack, amount: u32) -> u32 {
    let mut d = data(stack);
    let stored = charge(b, &d);
    let added = (amount / 1000).min((capacity(b, &d) - stored) as u32);
    d.insert(CHARGE.into(), Tag::Int(stored + added as i32));
    if added != 0 && save(stack, d) { added * 1000 } else { 0 }
}

pub(crate) fn card(host: &dyn Host, d: &Compound, slot: usize) -> Option<ItemStack> {
    let Tag::Compound(raw) = d.get(&CARDS[slot].into())? else { return None };
    let stack = ItemStack::from_nbt(host, raw)?;
    (Card::of(host, &stack) == Some(Card::Energy) && stack.count() == 1).then_some(stack)
}

pub fn panel(host: &mut dyn ServerHost, player: u128) -> Vec<Option<ItemStack>> {
    let hand = ItemPlace::PlayerHand { player, hand: Hand::Main };
    let mut slots = vec![None; PANEL];
    if let Some(stack) = hand.stack(host) {
        let d = data(&stack);
        for i in 0..2 { slots[i] = card(host, &d, i); }
    }
    slots
}

// Cards are stored separately from the crafting grid. Move the original item
// and update capacity together, even if the cursor or inventory is full.
pub fn edit_card(host: &mut dyn ServerHost, player: u128, source: &ItemPlace, index: Option<usize>, shift: bool) -> bool {
    let hand = ItemPlace::PlayerHand { player, hand: Hand::Main };
    let Some(stack) = hand.stack(host) else { return false };
    let Some(b) = battery(&stack.item().id(host)) else { return false };
    let mut d = data(&stack);
    let Some(i) = index.or_else(|| (0..2).find(|&n| card(host, &d, n).is_none())) else { return false };
    if i >= CARDS.len() { return false; }
    let installed = card(host, &d, i);
    let remove = installed.is_some();
    let target = if remove && shift {
        let Some(dst) = upgrades::card_destination(host, player, Card::Energy) else { return false };
        dst
    } else { source.clone() };
    let moved = if let Some(item) = installed {
        if !shift && target.stack(host).is_some() { return false; }
        d.remove(&CARDS[i].into());
        let remaining = charge(b, &d);
        d.insert(CHARGE.into(), Tag::Int(remaining));
        item
    } else {
        if shift && index.is_some() { return false; }
        let Some(mut item) = source.stack(host) else { return false };
        if Card::of(host, &item) != Some(Card::Energy) || item.set_count(1).is_err() { return false; }
        let Some(raw) = item.to_nbt(host) else { return false };
        d.insert(CARDS[i].into(), Tag::Compound(raw));
        item
    };
    let resource = ItemResource::of(&moved);
    host.transaction(|host, tx| {
        let count = if remove { target.insert(host, tx, &resource, 1) } else { target.extract(host, tx, &resource, 1) };
        if count != 1 { return Err(()); }
        let mut written = false;
        if !hand.edit(host, tx, |s| written = save(s, d)) || !written { return Err(()); }
        Ok(())
    }).is_ok()
}

#[derive(Clone, Copy, Debug)]
pub struct Signal { pub pos: Pos, pub distance: f64 }

pub fn nearest(player: [f64; 3], antennas: impl IntoIterator<Item=(Pos, u32)>) -> Option<Signal> {
    antennas.into_iter().filter_map(|(pos, count)| {
        let sq = player.into_iter().zip(pos).map(|(a,b)| (a - f64::from(b)).powi(2)).sum::<f64>();
        (sq < range(count).powi(2)).then(|| Signal { pos, distance: sq.sqrt() })
    }).min_by(|a,b| a.distance.total_cmp(&b.distance).then(a.pos.cmp(&b.pos)))
}

#[derive(Clone, Copy)]
pub struct Handheld {
    pub slot: usize,
    pub link: Option<Pos>,
    pub paid_until: i64,
}

impl Handheld {
    pub fn held(self, host: &dyn Host, uuid: u128, level: LevelRef, crafting: bool) -> Option<ItemStack> {
        let p = host.player(uuid)?;
        if p.level(host)? != level || p.selected_slot(host)? != self.slot { return None; }
        let s = p.inventory_slots(host)?.into_iter().find(|(n,_)| *n == self.slot as u32)?.1;
        let expected = if crafting { CRAFT } else { BASIC };
        (s.item().id(host) == expected && bound(&s, host.dimension()) == self.link).then_some(s)
    }

    pub fn access(self, host: &mut dyn ServerHost, uuid: u128, level: LevelRef, crafting: bool) -> Option<(PoweredStorage,Signal)> {
        let stack = self.held(host, uuid, level, crafting)?;
        let p = host.player(uuid)?;
        let loc = p.entity().position(host)?;
        let anchor = linked_machine(host,level,uuid,&data(&stack),self.link?)?;
        let result = power::wireless_access(host, level, anchor, loc)?;
        if result.1.distance > 0. && p.is_creative(host) != Some(true)
            && self.paid_until <= level.game_time(host)? && charge(WIRELESS, &data(&stack)) == 0 { return None; }
        Some(result)
    }

    pub fn consume(&mut self, host: &mut dyn ServerHost, player: u128, tick: i64, signal: Signal) -> bool {
        if tick < self.paid_until || signal.distance == 0. || host.player(player).and_then(|p| p.is_creative(host)) == Some(true) {
            return true;
        }
        let hand = ItemPlace::PlayerHand { player, hand: Hand::Main };
        let Some(s) = hand.stack(host) else { return false };
        let mut d = data(&s);
        let stored = charge(WIRELESS, &d);
        let used = stored.min((10. * signal.distance).ceil() as i32);
        if used <= 0 { return false; }
        d.insert(CHARGE.into(), Tag::Int(stored - used));
        let written = host.transaction(|host, tx| {
            let mut ok = false;
            if hand.edit(host, tx, |s| ok = save(s, d)) && ok { Ok(()) } else { Err(()) }
        });
        if written.is_err() { return false; }
        self.paid_until = tick + ((f64::from(used) / signal.distance).ceil() as i64).clamp(1,10);
        true
    }
}

pub const BASIC_SMALL: &str = "ae2:wireless_terminal_compact";
pub const CRAFT_SMALL: &str = "ae2:wireless_crafting_terminal_compact";
pub const CRAFT_TALL: &str = "ae2:wireless_crafting_terminal_tall";

pub fn menu_id(crafting:bool, compact:bool, rows:u8) -> &'static str {
    if crafting {match rows {2=>CRAFT_SMALL,4=>CRAFT_TALL,_=>CRAFT}}
    else if compact {BASIC_SMALL} else {BASIC}
}
pub fn is_crafting(id:&str)->bool { matches!(id, CRAFT|CRAFT_SMALL|CRAFT_TALL) }
pub fn is_menu(id: &str) -> bool { matches!(id, BASIC | BASIC_SMALL) || is_crafting(id) }
/// Both handheld menu families share the energy card slots.
pub fn has_energy_panel(id: &str) -> bool { is_menu(id) || crate::portable::is_menu(id) }

pub fn register(r:&mut dyn Registrar,t:Arc<Terminals>,power:Arc<Power>){
    for id in [BASIC,CRAFT] {
        let item=r.item_key(id);
        if id==CRAFT {r.item_container(&item,|_:&dyn Host|Some(9));}
        r.item_part(item,Remote(t.clone(),power.clone(),id==CRAFT));
    }
    for (id,rows) in [(BASIC,6),(BASIC_SMALL,3),(CRAFT,3),(CRAFT_SMALL,2),(CRAFT_TALL,4)] {
        r.menu_part(id,WirelessMenu(rows,is_crafting(id),t.clone()));
    }
}
struct WirelessMenu(usize,bool,Arc<Terminals>);
#[mod_api::horizon_part]
impl MenuPart for WirelessMenu {
    fn menu_screen(&self,_:&dyn ClientHost,_:&mut MenuScreenEvent<'_>)->Option<Screen>{
        Some(crate::crafting_terminal::layout(self.0,self.1,true))
    }
    fn menu_transfer(&self,host:&mut dyn ServerHost,event:&mut MenuTransferEvent<'_>)->Option<RecipeTransferResult>{
        if !self.1 {return Some(RecipeTransferResult::NotIntoMenu);}
        let Some(pos)=self.2.remote_position(host,event.player) else {return Some(RecipeTransferResult::NotIntoMenu);};
        Some(crate::terminal_transfer::fill(host,event,Some(pos)))
    }
}

pub fn empty(stack:&ItemStack)->bool {charge(WIRELESS,&data(stack))==0}

struct Remote(Arc<Terminals>,Arc<Power>,bool);
#[mod_api::horizon_part]
impl ItemPart for Remote{
    fn use_item(&self,side:HostSide<'_>,e:&mut UseItemEvent<'_>)->Option<InteractionResult>{
        if e.hand!=Hand::Main{return None;}
        if let HostSide::Server(host)=side {
            let link=bound(e.stack,host.dimension());
            let held=Handheld {link,slot:host.player(e.player)?.selected_slot(host)?,paid_until:0};
            return self.0.start(host,&self.1,e.player,e.hand,link.unwrap_or_default(),self.2,Some(held));
        }
        Some(InteractionResult::Consume)
    }
    fn item_bar(&self,_:&dyn ClientHost,e:&mut ItemBarEvent<'_>){
        *e.bar=Some(charge_bar(WIRELESS,e.stack));
    }
    fn tooltip(&self,host:&dyn ClientHost,e:&mut TooltipEvent<'_>){
        let d=data(e.stack);
        battery_tooltip(host,WIRELESS,e.stack,e.lines);
        if let Some(Tag::IntArray(_))=d.get(&LINK.into()){e.lines.push((Text::translate("gui.ae2.Linked",vec![]),0xff55ff55));}
        else{e.lines.push((Text::translate("gui.ae2.horizon.unlinked",vec![]),0xffffaa00));}
    }
}
/// The green charge bar of a powered item (`AEBasePoweredItem.getBarWidth`).
pub fn charge_bar(b:Battery,stack:&ItemStack)->(i32,u32){
    let (stored,max)=energy(b,stack);
    ((stored*13+max/2)/max,0x00ff00)
}

/// The stored energy and installed energy cards of a powered item.
pub fn battery_tooltip(host:&dyn ClientHost,b:Battery,stack:&ItemStack,lines:&mut Vec<(Text,u32)>){
    let d=data(stack);
    lines.push((Text::literal(format!("{} / {} AE",charge(b,&d),capacity(b,&d))),0xff55ffff));
    let name=host.translate("item.ae2.energy_card").unwrap_or_else(||"Energy Card".to_owned());
    lines.push((Text::literal(format!("{name}  {}/2",cards(&d))),0xffaaaaaa));
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn machine_survives_antenna_loss_and_rejects_position_reuse() {
        let r=Tag::LongArray(vec![3,10,-1,55, 12,20,0,88]);
        assert_eq!(resolve(&r,|p|Some(if p[0]==3 {55}else{88})),Some([3,10,-1]));
        assert_eq!(resolve(&r,|p|Some(if p[0]==3 {77}else{88})),Some([12,20,0]));
        assert_eq!(resolve(&r,|_|Some(89)),None);
        assert_eq!(resolve(&r,|_|None),None);
    }
    #[test]
    fn malformed_machine_references_fail_closed() {
        for r in [vec![],vec![0;5],vec![0;52],vec![i64::MAX,0,0,0]] {
            assert_eq!(resolve(&Tag::LongArray(r),|_|Some(0)),None);
        }
    }
    #[test]fn boosters_follow_ae2_curve(){assert_eq!(range(0),16.);assert_eq!(range(4),24.);assert_eq!(range(64),528.);assert_eq!(cost(0),8000);assert_eq!(cost(64),4104000);}
    #[test]fn cards_stack_and_removal_clamps_energy(){
        let mut d=Compound::new();
        assert_eq!(capacity(WIRELESS,&d),1_600_000);
        for (index,key) in CARDS.iter().enumerate(){
            d.insert((*key).into(),Tag::Compound(Compound::new()));
            assert_eq!(capacity(WIRELESS,&d),BUFFER*(index as i32+2));
        }
        d.insert(CHARGE.into(),Tag::Int(4_800_000));
        d.remove(&CARDS[0].into());
        assert_eq!(charge(WIRELESS,&d),3_200_000);
    }
    #[test]fn portable_cell_cards_add_eight_base_batteries(){
        // AbstractPortableCell.onUpgradesChanged: 1 + 8 * energy cards.
        let mut d=Compound::new();
        let b=crate::portable::BATTERY;
        assert_eq!(capacity(b,&d),20_000);
        d.insert(CARDS[0].into(),Tag::Compound(Compound::new()));
        assert_eq!(capacity(b,&d),180_000);
        d.insert(CARDS[1].into(),Tag::Compound(Compound::new()));
        assert_eq!(capacity(b,&d),340_000);
        assert_eq!(battery("ae2:portable_fluid_cell_64k"),Some(b));
        assert_eq!(battery(BASIC),Some(WIRELESS));
        assert_eq!(battery("ae2:item_storage_cell_1k"),None);
    }
    #[test]fn closest_in_range_wins_even_with_fewer_boosters(){
        let aps=[([0,0,0],64),([30,0,0],0)];
        assert_eq!(nearest([25.,0.,0.],aps).unwrap().pos,[30,0,0]);
        assert_eq!(nearest([10.,0.,0.],aps).unwrap().pos,[0,0,0]);
    }
    #[test]fn coverage_uses_strict_three_dimensional_distance(){
        assert!(nearest([0.,16.,0.],[([0;3],0)]).is_none());
        assert!(nearest([0.,15.99,0.],[([0;3],0)]).is_some());
        assert!(nearest([0.,0.,0.],[]).is_none());
    }
}
