//! Memory Card settings. Never serialize an entire block entity: doing so
//! would include inventories, installed upgrades, stored energy and jobs.
use crate::{autocrafting, buses, cables, devices, interface, p2p, wireless, DRIVE};
use mod_api::*;

pub(crate) const MACHINE: &str = "ae2_memory_machine";
const CONFIG: &str = "ae2_memory_config";

fn canonical(id:&str) -> &str {
    match id {
        interface::FLAT => interface::BLOCK,
        devices::FLAT => autocrafting::PROVIDER,
        _=>id,
    }
}

fn fields(id:&str) -> Option<&'static [&'static str]> {
    match id {
        DRIVE | devices::CHEST => Some(&["ae2_priority"]),
        devices::IO => Some(&["ae2_mode","ae2_eject","ae2_redstone"]),
        devices::EMITTER | devices::ENERGY => Some(&["ae2_level","ae2_mode","ae2_watch","ae2_redstone"]),
        autocrafting::PROVIDER => Some(&["ae2_blocking","ae2_lock_mode","ae2_provider_hidden"]),
        _ => None
    }
}

fn copy(host:&dyn Host, id:&str, from:&Compound, src:Option<Direction>, to:&mut Compound, dst:Option<Direction>) -> bool {
    if matches!(id,buses::IMPORT|buses::EXPORT|buses::STORAGE|crate::parts::FORMATION) {
        return buses::copy_settings(host,from,src,to,dst);
    }
    if id==interface::BLOCK {
        let key=interface::config_key(dst);
        to.remove(&key.as_str().into());
        if let Some(Tag::Compound(v))=from.get(&interface::config_key(src).as_str().into()) {
            to.insert(key.as_str().into(),Tag::Compound(v.clone()));
        }
        return true;
    }
    if id==autocrafting::PROVIDER {crate::provider::reset(to);}
    let Some(keys)=fields(id) else {return false;};
    for &k in keys {
        to.remove(&k.into());
        if let Some(value)=from.get(&k.into()) {to.insert(k.into(),value.clone());}
    }
    true
}

pub(crate) fn store(host:&mut dyn ServerHost, player:u128, stack:&ItemStack, data:Compound,
                    update:Option<(BlockEntityRef,Compound)>) -> bool {
    let mut saved=stack.clone();
    if !wireless::save(&mut saved,data) {return false;}
    let Some(hand) = crate::selected_place(host, player) else {return false;};
    host.transaction(|host,tx| {
        if hand.exchange(host,tx,&ItemResource::of(&saved),1)!=1 {return Err(());}
        if let Some((be,data))=update && be.replace_data(host,data)!=Ok(true) {return Err(());}
        Ok(())
    }).is_ok()
}

fn supported(id: &str) -> bool {
    fields(id).is_some() || matches!(id,buses::IMPORT|buses::EXPORT|buses::STORAGE|crate::parts::FORMATION|interface::BLOCK)
}

// A client-side Pass queues a second use in air. While sneaking that packet
// clears the card immediately after the server saves the block's settings.
pub(crate) fn predict_interact(host: &dyn ClientHost, click: &BlockClick<'_>) -> bool {
    if click.hand != Hand::Main || !click.stack.is_some_and(|s| s.item().id(host) == p2p::MEMORY_CARD) {
        return false;
    }
    host.level(host.dimension()).and_then(|level| level.block(host, click.pos)).is_some_and(|block| {
        let id = block.id(host);
        matches!(id.as_str(), cables::MOUNTED | cables::MOUNTED_SMART) || supported(canonical(&id))
    })
}

pub(crate) fn interact(host:&mut dyn ServerHost, click:&BlockClick<'_>) -> Option<InteractionResult> {
    let stack=click.stack?;
    if click.hand!=Hand::Main || stack.item().id(host)!=p2p::MEMORY_CARD {return None;}
    let player=host.player(click.player)?;
    let level=player.level(host)?;
    let block=level.block(host,click.pos)?.id(host);
    let be=host.block_entity(level,click.pos)?;
    let mut data=be.data(host)?;
    let (id,mount)=if matches!(block.as_str(),cables::MOUNTED|cables::MOUNTED_SMART) {
        let (face,kind)=cables::hit_bus(click,&data,block==cables::MOUNTED_SMART)?;
        if kind.tunnel(){return None;}
        (canonical(kind.id()),Some(face))
    } else {(canonical(&block),None)};
    if !supported(id) {return None;}
    if player.may_build(host)!=Some(true) {return Some(InteractionResult::Fail);}
    let saving=player.is_secondary_use_active(host)==Some(true);
    let ok=if saving {
        let mut config=Compound::new();
        let mut card=Compound::new();
        if !copy(host,id,&data,mount,&mut config,None) {return Some(InteractionResult::Fail);}
        card.insert(MACHINE.into(),Tag::String(id.into()));
        card.insert(CONFIG.into(),Tag::Compound(config));
        store(host,click.player,stack,card,None)
    } else {
        let card=wireless::data(stack);
        matches!(card.get(&MACHINE.into()),Some(Tag::String(name)) if name.to_string().ok().as_deref()==Some(id))
        && matches!(card.get(&CONFIG.into()),Some(Tag::Compound(config)) if copy(host,id,config,None,&mut data,mount))
        && be.replace_data(host,data)==Ok(true)
    };
    if ok && !saving {host.block_entity_sync(click.pos);}
    let message=if !ok {"chat.ae2.InvalidMachine"} else if saving {"chat.ae2.SavedSettings"} else {"chat.ae2.LoadedSettings"};
    let _=player.action_bar(host,Text::translate(message,vec![]));
    Some(crate::swing_and_consume(host, click.player, click.hand))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copying_priority_never_copies_storage() {
        let host=mod_api::testing::FakeHost::new();
        let src=[("ae2_priority".into(),Tag::Int(99)),("Items".into(),Tag::Int(42))].into();
        let mut dst:Compound=[("Items".into(),Tag::Int(7))].into();
        assert!(copy(&host,DRIVE,&src,None,&mut dst,None));
        assert_eq!(dst.get(&"Items".into()),Some(&Tag::Int(7)));
        assert_eq!(dst.get(&"ae2_priority".into()),Some(&Tag::Int(99)));
    }
}
