use mod_api::*;

const ID: &str = "ae2:sky_stone_tank";
const CAPACITY: u32 = 16000;

pub(crate) fn register(registrar: &mut dyn Registrar) {
    let block = registrar.block_key(ID);
    let entity = registrar.block_entity_type(ID).blocks(&[ID]).build();
    registrar.block_part(block, TankBlock);
    registrar.block_entity_part(&entity, TankEntity).expect("register sky stone tank");
    let mut tanks = ModFluidTanks::default();
    tanks.tanks = vec![CAPACITY as i32];
    tanks.faces = std::array::from_fn(|_| vec![0]);
    tanks.inputs = vec![0];
    tanks.outputs = vec![0];
    registrar.block_fluids(&block, tanks);
}

struct TankBlock;
struct TankEntity;

#[mod_api::horizon_part]
impl BlockPart for TankBlock {
    fn use_item_on(&self, host: &mut dyn ServerHost, event: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let player = host.player(event.click.player)?;
        let level = player.level(host)?;
        let side = Direction::ALL.into_iter().find(|side| side.normal() == event.click.hit.face);
        let hand=ItemPlace::PlayerHand {player:event.click.player,hand:event.click.hand};
        let pos=event.click.pos;
        if hand.stack(host).is_some_and(|s|s.item().id(host)=="minecraft:bucket") {
            let tank=level.capability(host,&FLUIDS,pos,side)?;
            let fluid=tank.resource(host,0)?;
            let key=crate::storage::key_for_fluid(host,&fluid)?;
            let amount=tank.amount(host,0);
            host.transaction(|host,tx|{
                let moved=crate::storage::fill_bucket(host,tx,&hand,&key,amount).ok_or(())?;
                if moved==0 || tank.extract(host,tx,0,&fluid,moved)!=moved {return Err(());}
                Ok(())
            }).ok()?;
            fluid_util::trigger_sound_and_game_event(host,&fluid,level,pos.map(|v|f64::from(v)+0.5),Some(player),true);
            return Some(crate::swing_and_consume(host,event.click.player,event.click.hand));
        }
        fluid_util::interact_with_fluid_handler(host,player,event.click.hand,level,pos,side)
            .then(|| crate::swing_and_consume(host,event.click.player,event.click.hand))
    }
}

#[mod_api::horizon_part]
impl BlockPart for TankEntity {}
#[mod_api::horizon_part]
impl BlockEntityPart for TankEntity {
    fn block_entity_ticks(&self,_:&dyn Host,event:&mut BlockEntityTicksEvent<'_>){event.ticks=true;}

    fn block_entity_tick(&self,_:&mut dyn ServerHost,event:&mut BlockEntityTickEvent<'_>){
        *event.reply=BlockEntityTickReply::Unchanged;
        let contents=event.entity.nbt.get(&"fluids".into()).cloned();
        if contents.as_ref()!=event.entity.nbt.get(&"ae2:visible_fluids".into()){
            if let Some(value)=contents{event.entity.nbt.insert("ae2:visible_fluids".into(),value);}else{event.entity.nbt.remove(&"ae2:visible_fluids".into());}
            *event.reply=BlockEntityTickReply::Changed;
        }
    }

    fn block_entity_update_tag(&self, event: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some(event.entity.nbt.get(&"fluids".into()).map(|tag| ("fluids".into(),tag.clone())).into_iter().collect())
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        let Some(Tag::List(tanks)) = event.entity.nbt.get(&"fluids".into()) else { return; };
        let Some(tank) = tanks.first() else { return; };
        let Some(Tag::String(id)) = tank.get("Fluid") else { return; };
        let Some(Tag::Int(amount)) = tank.get("Amount") else { return; };
        let Some(key) = id.to_string().ok().and_then(|id| host.fluid_key(&id)) else { return; };
        let amount = (*amount).clamp(0,CAPACITY as i32) as u32;
        if amount == 0 { return; }
        let height = 0.1 + 0.8 * amount as f32 / CAPACITY as f32;
        let _ = event.draw.fluid_box(&FluidStack::new(key,amount),
            [0.13,0.1,0.13,0.87,height,0.87], FluidBoxOptions::new(true,0.0));
        event.draw.keep();
    }
}
