//! A single atomic hop between two standard item cells. Never use a
//! remote snapshot as a general writable storage or a crafting input.
use super::*;
use crate::power::PoweredStorage;

struct Bay {
    holder: BlockEntityRef,
    slot: u32,
    stack: ItemStack,
    inv: BasicCellInventory,
}

impl Bay {
    fn replacement(mut self) -> Option<BlockSlotChange> {
        let mut next = self.stack.clone();
        write_inventory(&mut next, &self.inv.persist()?).ok()?;
        Some(BlockSlotChange::new(self.holder, self.slot, Some(self.stack), Some(next)))
    }
}

fn select(host: &dyn Host, level: LevelRef, positions: &[ [i32;3] ], key: &AeKey, take: bool) -> Option<Bay> {
    let mut drives = Vec::new();
    for &pos in positions {
        let Some(state) = level.block_state(host,pos) else { continue };
        if state.property(&host.block_states(),"powered").ok().flatten()!=Some("true") { continue; }
        let slots = match state.block().id(host).as_str() {
            crate::DRIVE => DRIVE_SLOTS,
            crate::devices::CHEST => 1,
            _ => continue,
        };
        if let Some(holder)=host.block_entity(level,pos) {
            drives.push((crate::devices::priority(host,holder),pos,holder,slots));
        }
    }
    drives.sort_by(|a,b| (if take {a.0.cmp(&b.0)} else {b.0.cmp(&a.0)}).then(a.1.cmp(&b.1)));
    let mut spare = None;
    let mut last = None;
    for (priority,_,holder,slots) in drives {
        if spare.is_some() && last!=Some(priority) { break; }
        last = Some(priority);
        for slot in 0..slots as u32 {
            let Ok(Some(stack))=holder.item_slot(host,slot) else {continue};
            if stack.count()!=1 || !stack.item().id(host).starts_with("ae2:item_storage_cell_") {continue;}
            let Some(mut inv)=read_inventory(host,&stack) else {continue};
            if take {
                if inv.amount_of(key)>0 {return Some(Bay{holder,slot,stack,inv});}
            } else if inv.insert(key,1,Actionable::Simulate)==1 {
                let preferred=inv.is_preferred_for(key);
                let bay=Bay{holder,slot,stack,inv};
                if preferred {return Some(bay);}
                if spare.is_none(){spare=Some(bay);}
            }
        }
    }
    spare
}

fn move_exact(from:&mut BasicCellInventory, to:&mut BasicCellInventory, key:&AeKey, limit:u32)->Option<u32>{
    let before=from.amount_of(key);
    let old=to.amount_of(key);
    let offered=before.min(i64::from(limit));
    if offered<=0 {return None;}
    to.insert(key,offered,Actionable::Modulate);
    // A void card can report more than it actually stored.
    let n=to.amount_of(key).checked_sub(old)?;
    if n<=0 || n>offered || from.extract(key,n,Actionable::Modulate)!=n || from.amount_of(key)!=before-n {
        return None;
    }
    Some(n as u32)
}

pub(crate) fn exchange(host:&mut dyn ServerHost,home:LevelRef,network:&PoweredStorage,key:&AeKey,send:bool)->Option<u32>{
    if network.links.is_empty() || key.key_type()!=KeyType::Items || host.level(host.dimension())!=Some(home)
        || host.transaction_current().is_some() {return None;}
    let icon=stack_for_key(host,key,1)?;
    let limit=crate::terminal::stack_limit(host,&icon);
    let cap=network.item_limit(host,limit);
    if cap==0 {return None;}
    let mut local=select(host,home,&network.drives,key,send)?;
    for &link in &network.links {
        let Some((far,positions))=crate::quantum::remote(host,link) else {continue};
        let Some(mut other)=select(host,far,&positions,key,!send) else {continue};
        let n=if send {move_exact(&mut local.inv,&mut other.inv,key,cap)}
              else {move_exact(&mut other.inv,&mut local.inv,key,cap)}?;
        let drive=local.holder;
        transfer_block_items(host,local.replacement()?,other.replacement()?,|h,tx|network.pay(h,tx,n)).ok()?;
        let _=drive.set_changed(host);
        return Some(n);
    }
    None
}

#[test]
fn bridge_conserves_stock_and_respects_capacity() {
    let kind=cell_type("ae2:item_storage_cell_1k").unwrap();
    let empty=||BasicCellInventory::new(kind,&[],FuzzyMode::IgnoreAll,CellUpgrades::default(),&CellContents::default());
    let key=AeKey::item("minecraft:emerald","",0,0);
    let (mut a,mut b)=(empty(),empty());
    assert_eq!(a.insert(&key,73,Actionable::Modulate),73);
    assert_eq!(move_exact(&mut a,&mut b,&key,64),Some(64));
    assert_eq!(move_exact(&mut a,&mut b,&key,64),Some(9));
    assert_eq!(move_exact(&mut a,&mut b,&key,64),None);
    assert_eq!(move_exact(&mut b,&mut a,&key,0),None);
    assert_eq!(move_exact(&mut b,&mut a,&key,1),Some(1));
    assert_eq!((a.amount_of(&key),b.amount_of(&key)),(1,72));
    a.insert(&key,99999,Actionable::Modulate);
    assert_eq!(move_exact(&mut b,&mut a,&key,64),None);
    assert_eq!(b.amount_of(&key),72);
}
