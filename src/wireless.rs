use mod_api::*;
use std::sync::Arc;
use crate::{devices::AP,storage,power::Power,terminal::Terminals};
pub const BASIC:&str="ae2:wireless_terminal";
pub const CRAFT:&str="ae2:wireless_crafting_terminal";
pub const BOOSTER:&str="ae2:wireless_booster";
const BUFFER:i32=1_600_000;
const KEY:&str="minecraft:custom_data";
const LINK:&str="ae2_link";
const CHARGE:&str="ae2_battery";
type Pos=[i32;3];
pub fn range(n:u32)->f64{16.+f64::from(n.min(64)).powf(1.5)}
pub fn cost(n:u32)->u32{let n=f64::from(n.min(64));((8.+n.powf(1.+n/64.))*1000.) as u32}
pub fn boosters(host:&dyn Host,level:LevelRef,pos:Pos)->u32{
    host.block_entity(level,pos).and_then(|be|be.item_slot(host,0).ok().flatten()).filter(|s|s.item().id(host)==BOOSTER).map_or(0,|s|s.count().min(64))
}
fn data(s:&ItemStack)->Compound{
    let patch=s.components().map(Compound::from).unwrap_or_default();
    match patch.get(&KEY.into()){Some(Tag::Compound(d))=>d.clone(),_=>Compound::new()}
}
fn save(s:&mut ItemStack,d:Compound)->bool{
    let mut patch=s.components().map(Compound::from).unwrap_or_default();
    patch.insert(KEY.into(),Tag::Compound(d));
    s.set_components(patch.into()).is_ok()
}
fn bound(s:&ItemStack,dimension:&str)->Option<Pos>{
    let d=data(s);
    let Tag::String(dim)=d.get(&"ae2_dim".into())?else{return None};
    if dim.to_string().ok()?!=dimension{return None;}
    let Tag::IntArray(pos)=d.get(&LINK.into())?else{return None};
    pos.clone().try_into().ok()
}
pub fn pair(host:&mut dyn ServerHost,_level:LevelRef,pos:Pos,be:BlockEntityRef){
    let Ok(Some(mut stack))=be.item_slot(host,1)else{return};
    if !matches!(stack.item().id(host).as_str(),BASIC|CRAFT)||!matches!(be.item_slot(host,2),Ok(None)){return;}
    let mut d=data(&stack);
    d.insert(LINK.into(),Tag::IntArray(pos.to_vec()));d.insert("ae2_dim".into(),Tag::String(host.dimension().into()));
    if !save(&mut stack,d){return;}
    let result=host.transaction(|host,tx|{
        if be.set_item_slot(host,tx,1,None)!=Ok(true)||be.set_item_slot(host,tx,2,Some(stack))!=Ok(true){return Err(())}
        Ok(vec![be])
    });
    crate::terminal::mark_changed(host,result);
}
pub fn recharge(stack:&mut ItemStack,amount:u32)->u32{
    let mut d=data(stack);let stored=crate::devices::int(&d,CHARGE).clamp(0,BUFFER);
    let added=(amount/1000).min((BUFFER-stored)as u32);
    d.insert(CHARGE.into(),Tag::Int(stored+added as i32));
    if added!=0&&save(stack,d){added*1000}else{0}
}
pub fn valid(host:&dyn Host,uuid:u128,level:LevelRef,pos:Pos,crafting:bool)->Option<u32>{
    let p=host.player(uuid)?;
    let slot=p.selected_slot(host)?;
    let s=p.inventory_slots(host)?.into_iter().find(|(n,_)|*n==slot as u32)?.1;
    if s.item().id(host)!=if crafting{CRAFT}else{BASIC}||p.level(host)!=Some(level)||!storage::block_is(host,level,pos,AP)||bound(&s,host.dimension())?!=pos{return None;}
    let dist=p.entity().position(host)?.into_iter().zip(pos).map(|(a,b)|(a-f64::from(b)-0.5).powi(2)).sum::<f64>().sqrt();
    if dist>range(boosters(host,level,pos)){return None;}
    let cost=if p.is_creative(host)==Some(true){0}else{dist.ceil().max(1.)as u32};
    (crate::devices::int(&data(&s),CHARGE)>=cost as i32).then_some(cost)
}
pub fn pay(host:&mut dyn ServerHost,uuid:u128,amount:u32)->Option<()>{
    if amount==0{return Some(());}
    let p=host.player(uuid)?;let slot=p.selected_slot(host)?;
    let mut s=p.inventory_slots(host)?.into_iter().find(|(n,_)|*n==slot as u32)?.1;let mut d=data(&s);
    let remaining=crate::devices::int(&d,CHARGE)-amount as i32;
    if remaining<0{return None;}
    d.insert(CHARGE.into(),Tag::Int(remaining));
    save(&mut s,d).then_some(())?;
    p.set_inventory_slot(host,slot as u32,Some(s)).ok()
}
pub fn register(r:&mut dyn Registrar,t:Arc<Terminals>,power:Arc<Power>){
    for id in [BASIC,CRAFT]{let item=r.item_key(id);if id==CRAFT{r.item_container(&item,|_:&dyn Host|Some(9));}r.item_part(item,Remote(t.clone(),power.clone(),id==CRAFT));}
}
struct Remote(Arc<Terminals>,Arc<Power>,bool);
#[mod_api::horizon_part]
impl ItemPart for Remote{
    fn use_item(&self,side:HostSide<'_>,e:&mut UseItemEvent<'_>)->Option<InteractionResult>{
        if e.hand!=Hand::Main{return None;}
        if let HostSide::Server(host)=side{
            let level=host.player(e.player)?.level(host)?;
            let pos=bound(e.stack,host.dimension())?;
            let cost=valid(host,e.player,level,pos,self.2)?;
            if crate::power::access_network(host,level,pos).is_none(){return Some(InteractionResult::Fail);}
            pay(host,e.player,cost)?;
            return self.0.start(host,&self.1,e.player,e.hand,pos,self.2,true);
        }
        Some(InteractionResult::Consume)
    }
    fn tooltip(&self,_:&dyn ClientHost,e:&mut TooltipEvent<'_>){
        let d=data(e.stack);e.lines.push((Text::literal(format!("{} / {} AE",crate::devices::int(&d,CHARGE),BUFFER)),0xff55ffff));
        if let Some(Tag::IntArray(p))=d.get(&LINK.into()){e.lines.push((Text::literal(format!("ME  {p:?}")),0xff55ff55));}
        else{e.lines.push((Text::translate("gui.ae2.horizon.unlinked",vec![]),0xffffaa00));}
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn boosters_follow_ae2_curve(){assert_eq!(range(0),16.);assert_eq!(range(4),24.);assert_eq!(range(64),528.);assert_eq!(cost(0),8000);assert_eq!(cost(64),4104000);}
}
