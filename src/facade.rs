//! FacadeRecipe and CableBus facades. Keep the appearance separate from
//! the part mask: adding a cover must never disconnect an existing network.
use crate::{cables, placement::face_name, storage, wireless};
use mod_api::*;

pub const ID: &str="ae2:facade";
const MATERIAL: &str="ae2_facade_material";
pub fn key(side:Direction)->String {format!("ae2_facade_{}",face_name(side))}
pub fn any(data:&Compound)->bool {Direction::ALL.into_iter().any(|s|data.contains_key(&key(s).as_str().into()))}

fn read(data:&Compound,name:&str)->Option<String> {
    match data.get(&name.into())? {Tag::String(s)=>s.to_string().ok(), _=>None}
}

pub(crate) fn saved_material(stack:&ItemStack)->Option<String>{read(&wireless::data(stack),MATERIAL)}
fn material(host:&dyn Host,id:&str)->Option<BlockState> {
    let state=host.block_state_id(id)?;
    let states=host.block_states();
    if states.has_block_entity(state)==Some(true) {return None;}
    (states.is_solid_render(state)==Some(true) || id=="minecraft:glass" || id.ends_with("_stained_glass") || id=="ae2:quartz_glass").then_some(state)
}

fn make(item:ItemKey,id:&str,n:u32)->Option<ItemStack>{
    let mut stack=ItemStack::new(item,n)?;
    wireless::save(&mut stack,[(MATERIAL.into(),Tag::String(id.into()))].into()).then_some(stack)
}

pub fn craft(host:&dyn Host,grid:&[Option<ItemStack>])->Option<RecipeMatch>{
    if grid.len()!=9 || [0,2,6,8].iter().any(|&i|grid[i].is_some()) {return None;}
    for i in [1,3,5,7] {
        if grid[i].as_ref()?.item().id(host)!=crate::parts::ANCHOR {return None;}
    }
    let block=grid[4].as_ref()?;
    if block.components().is_some_and(|p|!p.as_nbt().is_empty()) {return None;}
    let id=block.item().id(host);
    material(host,&id)?;
    let out=make(storage::item_stack(host,ID,1)?.item(),&id,4)?;
    Some(RecipeMatch::new(Identifier::parse("ae2:special/facade").ok()?,out,vec![None;9],0.,0))
}

struct Facade;
pub fn register(r:&mut dyn Registrar) -> ItemKey {
    let k=r.item_key(ID);
    r.item_part(k,Facade);
    k
}

#[mod_api::horizon_part]
impl ItemPart for Facade {
    fn tooltip(&self, host:&dyn ClientHost, e:&mut TooltipEvent<'_>) {
        let id=read(&wireless::data(e.stack),MATERIAL).unwrap_or_else(||"minecraft:stone".into());
        let name=host.translate(&format!("block.{}",id.replace(':',"."))).unwrap_or(id);
        e.lines.push((Text::literal(name),0xff98ccff));
    }
}

pub fn interact(host:&mut dyn ServerHost, click:&BlockClick<'_>, level:LevelRef, state:BlockState,
                side:Direction, remove:bool)->Option<InteractionResult>{
    let pos=click.pos;
    let name=key(side);
    let mounted=cables::mounted_id(host,level,pos).is_some();
    let mut data=if mounted {host.block_entity(level,pos)?.data(host)?} else {Compound::new()};
    let existing=read(&data,&name);
    if remove && existing.is_none(){return None;}
    let player=host.player(click.player)?;
    if player.may_build(host)!=Some(true) {return Some(InteractionResult::Fail);}
    let original=cables::source_id(&data,&state.block().id(host));
    let creative=player.is_creative(host)==Some(true);
    let hand=ItemPlace::PlayerHand{player:click.player,hand:click.hand};
    let item=click.stack?;
    let returned=if remove {
        data.remove(&name.as_str().into());
        Some(make(storage::item_stack(host,ID,1)?.item(),&existing?,1)?)
    } else {
        if existing.is_some() || item.item().id(host)!=ID {return Some(InteractionResult::Fail);}
        let id=read(&wireless::data(item),MATERIAL).unwrap_or_else(||"minecraft:stone".into());
        if material(host,&id).is_none() {return Some(InteractionResult::Fail);}
        data.insert(name.as_str().into(),Tag::String(id.as_str().into()));
        data.insert(cables::SOURCE.into(),Tag::String(original.as_str().into()));
        None
    };
    let powered=state.property(&host.block_states(),"powered").ok().flatten()==Some("true");
    let mask=cables::mount_mask(host,state);
    let keep=mask!=0 || any(&data);
    let replace=if mounted!=keep {Some(cables::cable_state(host,level,pos,mask,powered,&original,keep)?)} else {None};
    let ok=host.transaction(|host,tx|{
        if !creative {
            if let Some(stack)=returned {
                if crate::terminal::insert_inventory(host,tx,click.player,&ItemResource::of(&stack),1)!=1 {return Err(());}
            } else if hand.extract(host,tx,&ItemResource::of(item),1)!=1 {return Err(());}
        }
        if let Some(next)=replace
            && level.set_block(host,pos,next,BlockUpdateFlags::NEIGHBORS|BlockUpdateFlags::CLIENTS)!=Ok(true) {return Err(());}
        if keep && host.block_entity(level,pos).ok_or(())?.replace_data(host,data)!=Ok(true) {return Err(());}
        Ok(())
    }).is_ok();
    if !ok {return Some(InteractionResult::Fail);}
    if keep {host.block_entity_sync(pos);}
    let _=level.send_block_updated(host,pos);
    Some(crate::swing_and_consume(host,click.player,click.hand))
}

pub fn drops(data:&Compound, item:ItemKey)->Vec<ItemStack>{
    Direction::ALL.into_iter().filter_map(|d|make(item,&read(data,&key(d))?,1)).collect()
}

// Keep each slab inside its block. A cable arm or a mounted part gets
// an opening cut into the cover, with the UV still in full block space.
fn tiles(side:Direction,hole:f32)->Vec<([f32;3],[f32;3])>{
    let n=side.normal();
    let axis=n.iter().position(|&d|d!=0).unwrap();
    let (u,v)=((axis+1)%3,(axis+2)%3);
    let (a,b)=(0.5-hole,0.5+hole);
    let rects=if hole==0. {vec![[0.,0.,1.,1.]]}else{vec![[0.,0.,a,1.],[b,0.,1.,1.],[a,0.,b,a],[a,b,b,1.]]};
    rects.into_iter().map(|[x,y,r,t]|{
        let mut lo=[0.;3];let mut hi=[1.;3];
        lo[u]=x;lo[v]=y;hi[u]=r;hi[v]=t;
        if n[axis]<0 {hi[axis]=0.125;}else{lo[axis]=0.875;}
        (lo,hi)
    }).collect()
}

pub fn draw(host:&dyn ClientHost,e:&mut BlockEntitySubmitEvent<'_>){
    for side in Direction::ALL {
        let Some(id)=read(&e.entity.nbt,&key(side)) else {continue};
        let Some(state)=host.block_state_id(&id) else {continue};
        let Some(sprites)=host.block_sprites(&[state]).into_iter().next().flatten() else {continue};
        let hole=if let Some(kind)=cables::installed(&e.entity.nbt,side) {
            cables::face_radius(kind).min(0.49) as f32
        } else if e.state.property(&host.block_states(),face_name(side)).ok().flatten()==Some("true") {0.19} else {0.};
        for (lo,hi) in tiles(side,hole) {
            for d in Direction::ALL {
                for face in &sprites.sides[d as usize] {
                    if let Some((corners,uv))=face.quad_on(d,lo,hi) {
                        let tint=if face.tint_index>=0 {host.block_tint_color(state,face.tint_index,e.pos).unwrap_or(0xffffff)} else {0xffffff};
                        e.draw.quad(&face.texture,corners,uv,tint);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn covers_leave_a_centered_opening_on_all_sides(){
        for d in Direction::ALL {
            for hole in [0.,0.25] {
                let volume:f32=tiles(d,hole).iter().map(|(lo,hi)| (0..3).map(|i|hi[i]-lo[i]).product::<f32>()).sum();
                assert_eq!(volume,0.125*(1.-4.*hole*hole));
            }
        }
    }
}
