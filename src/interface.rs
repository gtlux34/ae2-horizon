use crate::{autocrafting, core::{Actionable, PartitionList}, power, storage::{self, Storage}, terminal, upgrades::{self, Card}};
use mod_api::*;
use std::{collections::HashMap, sync::{Arc, Mutex}};

pub(crate) const BLOCK: &str = "ae2:interface";
pub(crate) const FLAT: &str = "ae2:cable_interface";
const SIZE: usize = 9;
const CARD_START: usize = 18;
const AMOUNT_START: usize = 20;
const PRIORITY: usize = 29;
const FUZZY: usize = 30;
const TOOLBOX_START: usize = 31;
const SLOTS: usize = TOOLBOX_START + upgrades::TOOLBOX_SIZE;
const HEIGHT: f32 = 207.0;
const CONFIG: &str = "ae2_interface_config";
const CAPACITY:u32=16000;
const MOUNT_SLOTS:usize=SIZE+2;
pub(crate) fn config_key(mount:Option<Direction>)->String {mount.map_or_else(||CONFIG.to_owned(),|face|format!("{CONFIG}_{}",crate::placement::face_name(face)))}
fn offset(mount:Option<Direction>)->usize{mount.map_or(0,|face|face as usize*MOUNT_SLOTS)}

#[derive(Clone)]
struct Config {
    filters: [Option<ItemStack>; SIZE],
    priority: i32,
    fuzzy: usize,
}

impl Config {
    fn read(host: &dyn Host, entity: BlockEntityRef,mount:Option<Direction>) -> Self {
        let mut config = Self { filters: std::array::from_fn(|_| None), priority: 0, fuzzy: 0 };
        let Some(data) = entity.data(host) else { return config };
        let Some(Tag::Compound(value)) = data.get(&config_key(mount).as_str().into()) else { return config };
        for (i, slot) in config.filters.iter_mut().enumerate() {
            if let Some(Tag::Compound(stack)) = value.get(&i.to_string().as_str().into()) { *slot = ItemStack::from_nbt(host, stack); }
        }
        if let Some(Tag::Int(value)) = value.get(&"priority".into()) { config.priority = *value; }
        if let Some(Tag::Byte(value)) = value.get(&"fuzzy".into()) { config.fuzzy = usize::try_from(*value).unwrap_or(0).min(4); }
        config
    }

    fn save(&self, host: &mut dyn ServerHost, entity: BlockEntityRef,mount:Option<Direction>) {
        let mut value = Compound::new();
        for (index, stack) in self.filters.iter().enumerate() {
            if let Some(nbt) = stack.as_ref().and_then(|stack| stack.to_nbt(host)) {
                value.insert(index.to_string().as_str().into(), Tag::Compound(nbt));
            }
        }
        value.insert("priority".into(), Tag::Int(self.priority));
        value.insert("fuzzy".into(), Tag::Byte(self.fuzzy as i8));
        if let Some(mut data)=entity.data(host) {
            data.insert(config_key(mount).as_str().into(),Tag::Compound(value));
            let _=entity.replace_data(host,data);
        }
    }
}

pub(crate) fn unconfigured(host:&dyn Host,level:LevelRef,pos:[i32;3],face:Direction)->bool {
    let Some(entity)=host.block_entity(level,pos) else{return false;};
    let mount=if crate::cables::mounted_id(host,level,pos).is_some() {
        if !entity.data(host).is_some_and(|data|crate::cables::installed(&data,face)==Some(crate::buses::Kind::Interface)){return false;}
        Some(face)
    }else if matches!(level.block(host,pos).map(|block|block.id(host)).as_deref(),Some(BLOCK|FLAT)){None}else{return false;};
    Config::read(host,entity,mount).filters.iter().all(Option::is_none)
}

fn copy_settings(data:&Compound,from:Option<Direction>,target:&mut Compound,to:Option<Direction>){
    for (source,dest) in [(config_key(from),config_key(to)),(fluid_key(from),fluid_key(to))]{
        if let Some(value)=data.get(&source.as_str().into()){target.insert(dest.as_str().into(),value.clone());}
    }
}
fn retain_config(stack:&mut ItemStack,data:&Compound,mount:Option<Direction>){
    let mut values=Compound::new();
    copy_settings(data,mount,&mut values,None);
    if !values.is_empty(){
        let mut patch=stack.components().map(Compound::from).unwrap_or_default();
        patch.insert("minecraft:custom_data".into(),Tag::Compound(values));
        let _=stack.set_components(patch);
    }
}
pub(crate) fn retain_mount_config(stack:&mut ItemStack,data:&Compound,face:Direction){retain_config(stack,data,Some(face));}
pub(crate) fn move_mount_config(settings:&Compound,data:&mut Compound,face:Direction){copy_settings(settings,None,data,Some(face));}
pub(crate) fn clear_mount_config(data:&mut Compound,face:Direction){
    data.remove(&config_key(Some(face)).as_str().into());
    data.remove(&fluid_key(Some(face)).as_str().into());
}
pub(crate) fn retain_drop(level:&dyn LevelHost,event:&mut BlockDropsEvent<'_>){
    if !matches!(level.state_block(event.state),Some(BLOCK|FLAT)){return;}
    let Some(data)=event.block_entity.and_then(|entity|level.block_entity_data(entity))else{return;};
    if let Some(drop)=event.drops.first_mut(){retain_config(&mut drop.stack,&data,None);}
}

struct InterfaceItem;
#[mod_api::horizon_part]
impl ItemPart for InterfaceItem{
    fn on_block_placed_by(&self,host:&mut dyn ServerHost,event:&mut OnBlockPlacedByEvent<'_>){
        let Some(level)=host.level(host.dimension())else{return;};
        let Some(entity)=host.block_entity(level,event.pos)else{return;};
        let mut settings=Compound::new();
        copy_settings(&crate::buses::item_settings(event.stack),None,&mut settings,None);
        if !settings.is_empty(){let _=entity.merge_data(host,settings);}
    }
}

pub(crate) fn register_mount_storage(registrar:&mut dyn Registrar,id:&str){
    let key=registrar.block_key(id);
    let faces=std::array::from_fn(|face|(face*MOUNT_SLOTS..face*MOUNT_SLOTS+SIZE).collect::<Vec<_>>());
    let slots:Vec<_>=faces.iter().flatten().copied().collect();
    registrar.block_container(&key,ModContainer{ slots:86,faces,inputs:slots.clone(),outputs:slots,menu:None});
    register_fluid_storage(registrar,&key,true,false);
    register_face_guard(registrar,&key,true);
}

struct ClosedFace;
impl<R> ResourceHandler<R> for ClosedFace{
    fn size(&self,_:&mut dyn ServerHost)->usize{0}
    fn resource(&self,_:&mut dyn ServerHost,_:usize)->Option<R>{None}
    fn amount(&self,_:&mut dyn ServerHost,_:usize)->u32{0}
    fn capacity(&self,_:&mut dyn ServerHost,_:usize,_:&R)->u32{0}
    fn insert(&self,_:&mut dyn ServerHost,_:&Transaction,_:usize,_:&R,_:u32)->u32{0}
    fn extract(&self,_:&mut dyn ServerHost,_:&Transaction,_:usize,_:&R,_:u32)->u32{0}
}
fn closed_face(host:&dyn Host,at:BlockSide,entity:Option<BlockEntityRef>,mounted:bool)->bool{
    let Some(face)=at.side else{return false;};
    if mounted{
        !entity.and_then(|entity|entity.data(host)).is_some_and(|data|matches!(crate::cables::installed(&data,face),Some(crate::buses::Kind::Interface|crate::buses::Kind::Provider)))
    }else{
        crate::buses::inventory_face(host,at.level,at.pos)!=Some(face)
    }
}
fn register_face_guard(registrar:&mut dyn Registrar,key:&BlockKey,mounted:bool){
    crate::capabilities::register(registrar,&ITEMS,false,BlockProviderOf::ResourceHandlerItemResource,key,move |host,at,_,entity|{
        if mounted && let Some(tunnel)=crate::p2p::items(host,at,entity) {return Some(tunnel);}
        closed_face(host,at,entity,mounted).then(||Box::new(ClosedFace) as Box<dyn ResourceHandler<ItemResource>>)
    });
}


fn fluid_key(mount:Option<Direction>)->String{
    mount.map_or_else(||"ae2_interface_fluids".into(),|face|format!("ae2_interface_fluids_{}",crate::placement::face_name(face)))
}

struct InterfaceFluids {at:BlockSide,mount:Option<Direction>}

impl InterfaceFluids {
    fn entity(&self,host:&dyn Host)->Option<BlockEntityRef>{
        host.block_entity(self.at.level,self.at.pos).filter(|entity|{
            self.mount.is_none_or(|face|entity.data(host).is_some_and(|data|matches!(crate::cables::installed(&data,face),Some(crate::buses::Kind::Interface|crate::buses::Kind::Provider))))
        })
    }
    fn read(&self,host:&dyn Host,slot:usize)->Option<(crate::core::AeKey,u32)>{
        let data=self.entity(host)?.data(host)?;
        let Tag::List(tanks)=data.get(&fluid_key(self.mount).as_str().into())?else{return None;};
        let tag=tanks.get(slot)?;
        let Tag::String(key)=tag.get("key")?else{return None;};
        let Tag::Long(amount)=tag.get("amount")?else{return None;};
        let key=storage::parse_key(&key.to_string().ok()?)?;
        let amount=u32::try_from(*amount).ok()?;
        (amount>0).then_some((key,amount))
    }
    fn write(&self,host:&mut dyn ServerHost,slot:usize,key:&crate::core::AeKey,amount:u32)->bool{
        let Some(entity)=self.entity(host)else{return false;};
        let Some(mut data)=entity.data(host)else{return false;};
        let name=fluid_key(self.mount);
        let mut tanks=match data.remove(&name.as_str().into()){
            Some(Tag::List(tanks))=>tanks,
            _=>Vec::new(),
        };
        tanks.resize_with(SIZE,||Tag::Compound(Compound::new()));
        if slot>=SIZE{return false;}
        tanks[slot]=if amount==0{Tag::Compound(Compound::new())}else{
            Tag::Compound([("key".into(),Tag::String(storage::key_text(key).as_str().into())),("amount".into(),Tag::Long(i64::from(amount)))].into())
        };
        if tanks.iter().any(|tank|tank.get("key").is_some()){
            data.insert(name.as_str().into(),Tag::List(tanks));
        }
        entity.replace_data(host,data)==Ok(true)
    }
}
impl ResourceHandler<FluidResource> for InterfaceFluids{
    fn size(&self,host:&mut dyn ServerHost)->usize{if self.entity(host).is_some(){SIZE}else{0}}
    fn resource(&self,host:&mut dyn ServerHost,slot:usize)->Option<FluidResource>{storage::fluid_for_key(host,&self.read(host,slot)?.0)}
    fn amount(&self,host:&mut dyn ServerHost,slot:usize)->u32{self.read(host,slot).map_or(0,|(_,amount)|amount)}
    fn capacity(&self,host:&mut dyn ServerHost,slot:usize,resource:&FluidResource)->u32{
        if slot>=SIZE{return 0;}
        let Some(entity)=self.entity(host)else{return 0;};
        if entity.item_slot(host,(offset(self.mount)+slot) as u32).ok().flatten().is_some(){return 0;}
        let filter=Config::read(host,entity,self.mount).filters[slot].clone();
        if filter.as_ref().is_some_and(|stack|storage::displayed_fluid(stack).is_none_or(|(key,_)|storage::key_for_fluid(host,resource).as_ref()!=Some(&key))){return 0;}
        CAPACITY
    }
    fn insert(&self,host:&mut dyn ServerHost,_:&Transaction,slot:usize,resource:&FluidResource,amount:u32)->u32{
        let capacity=self.capacity(host,slot,resource);
        let Some(key)=storage::key_for_fluid(host,resource)else{return 0;};
        let current=self.read(host,slot);
        if current.as_ref().is_some_and(|(held,_)|*held!=key){return 0;}
        let held=current.map_or(0,|(_,count)|count);
        let moved=amount.min(capacity.saturating_sub(held));
        if moved>0&&self.write(host,slot,&key,held+moved){moved}else{0}
    }
    fn extract(&self,host:&mut dyn ServerHost,_:&Transaction,slot:usize,resource:&FluidResource,amount:u32)->u32{
        let Some((key,held))=self.read(host,slot)else{return 0;};
        if storage::key_for_fluid(host,resource).as_ref()!=Some(&key){return 0;}
        let moved=held.min(amount);
        if moved>0&&self.write(host,slot,&key,held-moved){moved}else{0}
    }
}

fn register_fluid_storage(registrar:&mut dyn Registrar,key:&BlockKey,mounted:bool,flat:bool){
    // Horizon limits its built-in fluid table to 16 tanks. Six independently
    // mounted interfaces can have 54, and must preserve fluid components too.
    crate::capabilities::register(registrar,&FLUIDS,false,BlockProviderOf::ResourceHandlerFluidResource,key,move |host,at,_,entity|{
        entity?;
        if mounted && let Some(tunnel)=crate::p2p::fluids(host,at,entity) {return Some(tunnel);}
        if (mounted&&at.side.is_none())||((mounted||flat)&&closed_face(host,at,entity,mounted)){
            return Some(Box::new(ClosedFace));
        }
        Some(Box::new(InterfaceFluids{at,mount:if mounted{at.side}else{None}}))
    });
}

pub(crate) fn take_mount_storage(host:&mut dyn ServerHost,level:LevelRef,pos:[i32;3],entity:BlockEntityRef,face:Direction,player:PlayerRef)->bool{
    // The returned interface carries its fluid buffers and configuration.
    let first=offset(Some(face));
    let result=host.transaction(|host,tx|{
        let mut items=Vec::new();
        for slot in first..first+MOUNT_SLOTS {
            if let Ok(Some(stack))=entity.item_slot(host,slot as u32){
                if entity.set_item_slot(host,tx,slot as u32,None)!=Ok(true){return Err(());}
                items.push(stack);
            }
        }
        Ok(items)
    });
    let Ok(items)=result else{return false;};
    for item in items {if player.give_stack(host,item.clone()).is_err(){let _=level.pop_resource(host,pos,item);}}
    true
}

#[derive(Clone, Copy)]
struct Session { window: i32, level: LevelRef, pos: [i32;3], block: &'static str, mount:Option<Direction> }

impl Session {
    fn place(self, slot: usize) -> ItemPlace { ItemPlace::Strict(Box::new(ItemPlace::BlockEntity { level: self.level, pos: self.pos, side: None, slot:offset(self.mount)+slot })) }
}

#[derive(Default)]
pub(crate) struct Interfaces(
    Mutex<HashMap<u128, Session>>,
    Mutex<Vec<(LevelRef, [i32; 3],Option<Direction>)>>,
);

impl Interfaces {
    pub(crate) fn register(self: &Arc<Self>, registrar: &mut dyn Registrar) {
        for id in [BLOCK, FLAT] {
            let key = registrar.block_key(id);
            let item=registrar.item_key(id); registrar.item_part(item,InterfaceItem);
            registrar.block_part(key, InterfaceBlock { sessions: self.clone(), block: id });
            let entity = registrar.block_entity_type(id).blocks(&[id]).build();
            registrar.block_entity_part(&entity, InterfaceEntity(self.clone())).expect("register ME Interface");
            let slots: Vec<_> = (0..SIZE).collect();
            registrar.block_container(&key, ModContainer { slots: SIZE + 2, faces: std::array::from_fn(|_| slots.clone()),
                inputs: slots.clone(), outputs: slots, menu: None });
            register_fluid_storage(registrar,&key,false,id==FLAT);
            if id==FLAT{register_face_guard(registrar,&key,false);}
            registrar.menu_part(id, InterfaceScreen);
        }
    }

    fn open(&self, host: &mut dyn ServerHost, click: &BlockClick<'_>, block: &'static str,mount:Option<Direction>) -> Option<InteractionResult> {
        if click.hand != Hand::Main { return None; }
        let player = host.player(click.player)?;
        let level = player.level(host)?;
        let key = host.menu_keys().into_iter().find(|&key| key.id(host) == if mount.is_some(){FLAT}else{block})?;
        let window = player.open_mod_menu(host, key, Text::translate("block.ae2.interface", Vec::new()), Vec::new(), Some(click.pos), MenuReplace::CloseFirst).ok()??;
        let session = Session { window, level, pos: click.pos, block,mount };
        self.0.lock().unwrap().insert(click.player, session);
        sync(host, click.player, session);
        Some(crate::swing_and_consume(host, click.player, click.hand))
    }

    pub(crate) fn open_mounted(&self,host:&mut dyn ServerHost,click:&BlockClick<'_>,face:Direction)->Option<InteractionResult>{
        let level=host.player(click.player)?.level(host)?;
        let block=crate::cables::mounted_id(host,level,click.pos)?; self.open(host,click,block,Some(face))
    }

    pub(crate) fn queue_mount(&self,level:LevelRef,pos:[i32;3],face:Direction){self.1.lock().unwrap().push((level,pos,Some(face)));}

    pub(crate) fn close_removed(&self,host:&mut dyn ServerHost,level:LevelRef,pos:[i32;3],face:Direction){
        let players:Vec<_>=self.0.lock().unwrap().extract_if(|_,session|session.level==level && session.pos==pos && session.mount==Some(face)).map(|(player,_)|player).collect();
        for player in players{host.close_menu(player);}
    }

    pub(crate) fn close(&self, uuid: u128, window: i32) {
        self.0.lock().unwrap().retain(|&id, session| id != uuid || session.window != window);
    }

    pub(crate) fn refresh(&self, host: &mut dyn ServerHost, level: LevelRef) {
        if level.game_time(host).unwrap_or(0) % 5 != 0 { return; }
        let sessions: Vec<_> = self.0.lock().unwrap().iter().filter(|(_, session)| session.level == level).map(|(&uuid,&session)| (uuid,session)).collect();
        for (uuid, session) in sessions {
            if valid_session(host,uuid,session) {
                sync(host, uuid, session);
            } else {
                host.close_menu(uuid);
                self.close(uuid, session.window);
            }
        }
    }

    pub(crate) fn tick(&self, host: &mut dyn ServerHost, level: LevelRef) {
        // The engine temporarily removes the block entity while its own tick
        // runs. Perform the inventory transactions after it has been restored.
        let jobs: Vec<_> = self.1.lock().unwrap().extract_if(.., |(queued, _,_)| *queued == level).collect();
        let mut interfaces: Vec<_> = jobs.into_iter().filter_map(|(_, pos,mount)| {
            let entity = host.block_entity(level, pos)?;
            Some((Config::read(host, entity,mount).priority, pos,mount))
        }).collect();
        interfaces.sort_unstable_by(|a,b|b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        interfaces.dedup();
        for (_,pos,mount) in interfaces { stock_interface(host,level,pos,mount); }
    }

    pub(crate) fn set_number(&self,host:&mut dyn ServerHost,uuid:u128,window:i32,slot:i32,value:i32){
        let Some(session)=self.0.lock().unwrap().get(&uuid).copied().filter(|s|s.window==window) else{return;};
        if host.menu(uuid,window).is_none()||!valid_session(host,uuid,session){return;}
        let Some(entity)=host.block_entity(session.level,session.pos)else{return;};
        let mut config=Config::read(host,entity,session.mount);
        if slot==PRIORITY as i32{config.priority=value;}else if let Ok(index)=usize::try_from(slot) && (AMOUNT_START..PRIORITY).contains(&index) && let Some(stack)=&mut config.filters[index-AMOUNT_START]{
            if let Some((key,_))=storage::displayed_fluid(stack){if !(1..=CAPACITY as i32).contains(&value){return;} config.filters[index-AMOUNT_START]=storage::fluid_icon(host,&key,value as u32);}
            else{let cap=host.max_stack_size(stack.item()).unwrap_or(64);if value<1||value as u32>cap{return;}let _=stack.set_count(value as u32);}
        }else{return;}
        config.save(host,entity,session.mount);
        sync(host,uuid,session);
    }

    pub(crate) fn click(&self, host: &mut dyn ServerHost, event: &MenuClickedEvent) {
        let Some(session) = self.0.lock().unwrap().get(&event.uuid).copied().filter(|session| session.window == event.window) else { return; };
        if !valid_session(host,event.uuid,session) { host.close_menu(event.uuid); return; }
        let Some(menu) = host.menu(event.uuid,event.window) else { return; };
        let Some(entity) = host.block_entity(session.level,session.pos) else { return; };
        let Ok(index) = usize::try_from(event.slot) else { return; };
        let cursor = ItemPlace::PlayerCursor { menu };
        let mut config = Config::read(host,entity,session.mount);
        if (TOOLBOX_START..SLOTS).contains(&index) {
            upgrades::virtual_click(host,event,menu,index-TOOLBOX_START);
            return;
        }
        if event.mode == 1 {
            if (SIZE..CARD_START).contains(&index) {
                shift_out(host,event.uuid,&session.place(index-SIZE));
            } else if (CARD_START..AMOUNT_START).contains(&index) {
                let slot = (index-CARD_START+SIZE+offset(session.mount)) as u32;
                if let Some(card) = entity.item_slot(host,slot).ok().flatten().and_then(|stack| Card::of(host,&stack))
                    && let Some(target) = upgrades::card_destination(host,event.uuid,card) {
                    terminal::take_single_block_slot(host,&target,entity,slot);
                }
            } else if let Some(slot) = terminal::player_slot(index,SLOTS) {
                let source = ItemPlace::PlayerSlot { player:event.uuid,slot };
                if let Some(resource) = source.resource(host) {
                    if Card::of(host,resource.as_stack()).is_some() {
                        for i in SIZE..SIZE+2 {
                            if install_card(host,session,i,&source) { break; }
                        }
                    } else {
                        for i in 0..SIZE {
                            if config.filters[i].is_none() {
                                let amount=source.amount(host);
                                upgrades::move_between(host,&source,&session.place(i),&resource,amount);
                            }
                        }
                    }
                }
            } else if (AMOUNT_START..PRIORITY).contains(&index) || index == PRIORITY {
                open_number(host,event.uuid,session,&config,index);
            }
        } else if event.mode == 0 && matches!(event.button,0|1) {
            match index {
                0..SIZE => {
                    config.filters[index] = if event.button==1 {storage::fluid_filter(host,&cursor).or_else(||cursor.stack(host))}else{cursor.stack(host)};
                    config.save(host,entity,session.mount);
                }
                SIZE..CARD_START => {if !fluid_buffer_click(host,session,index-SIZE,&cursor,event.button==1,&config){terminal::inventory_click(host,&session.place(index-SIZE),&cursor,event.button==1);}},
                CARD_START..AMOUNT_START => {
                    let slot = index-CARD_START+SIZE;
                    if cursor.stack(host).is_none() {
                        terminal::take_single_block_slot(host,&cursor,entity,(slot+offset(session.mount)) as u32);
                    } else { install_card(host,session,slot,&cursor); }
                }
                AMOUNT_START..=PRIORITY => open_number(host,event.uuid,session,&config,index),
                FUZZY => {config.fuzzy=(config.fuzzy+1)%upgrades::FUZZY_MODES.len();config.save(host,entity,session.mount);},
                _ => if let Some(slot)=terminal::player_slot(index,SLOTS) {
                    terminal::inventory_click(host,&ItemPlace::PlayerSlot { player:event.uuid,slot },&cursor,event.button==1);
                },
            }
        }
        sync(host,event.uuid,session);
    }
}

fn open_number(host:&mut dyn ServerHost,uuid:u128,session:Session,config:&Config,index:usize){
    let number=if index==PRIORITY {
        crate::numeric_ui::Number{window:session.window,slot:index as i32,value:config.priority,min:i32::MIN,max:i32::MAX,kind:1,item:String::new(),fluid:false}
    }else{
        let Some(stack)=config.filters.get(index-AMOUNT_START).and_then(Option::as_ref) else{return;};
        let fluid=storage::displayed_fluid(stack);
        let (value,max)=fluid.as_ref().map_or_else(||(stack.count(),host.max_stack_size(stack.item()).unwrap_or(64)),|(_,amount)|(*amount,CAPACITY));
        crate::numeric_ui::Number{window:session.window,slot:index as i32,value:value as i32,min:1,max:max as i32,kind:2,item:stack.item().id(host),fluid:fluid.is_some()}
    };
    crate::numeric_ui::open(host,uuid,number);
}

fn install_card(host: &mut dyn ServerHost, session: Session, slot: usize, source: &ItemPlace) -> bool {
    let Some(resource) = source.resource(host) else { return false; };
    let Some(card) = Card::of(host,resource.as_stack()) else { return false; };
    let Some(entity)=host.block_entity(session.level,session.pos) else {return false;};
    if card.limit(BLOCK)==0 || (SIZE..SIZE+2).any(|i| entity.item_slot(host,(i+offset(session.mount)) as u32).ok().flatten().and_then(|stack| Card::of(host,&stack))==Some(card)) { return false; }
    terminal::put_single_block_slot(host,source,entity,(slot+offset(session.mount)) as u32,false)
}

fn valid_session(host:&dyn Host,uuid:u128,session:Session)->bool{
    terminal::in_reach(host,uuid,session.level,session.pos,session.block)
        && session.mount.is_none_or(|face|crate::cables::data_at(host,session.level,session.pos).is_some_and(|data|crate::cables::installed(&data,face)==Some(crate::buses::Kind::Interface)))
}

fn fluid_buffer_click(host:&mut dyn ServerHost,session:Session,index:usize,cursor:&ItemPlace,right:bool,config:&Config)->bool{
    let Some(buffer)=session.level.capability(host,&FLUIDS,session.pos,session.mount)else{return false;};
    let held=buffer.resource(host,index);
    let configured=config.filters[index].as_ref().and_then(storage::displayed_fluid);
    if held.is_none()&&configured.is_none()&&!right{return false;}
    let Some(container)=cursor.capability(host,&ITEM_FLUIDS)else{return held.is_some()||configured.is_some();};
    if right && session.place(index).stack(host).is_none() {
        if let Some((slot,resource))=(0..container.size(host)).find_map(|slot|container.resource(host,slot).map(|r|(slot,r))){
            if configured.as_ref().is_some_and(|(key,_)|storage::key_for_fluid(host,&resource).as_ref()!=Some(key)){return true;}
            let amount=container.amount(host,slot);
            let _=host.transaction(|host,tx|{
                let moved=buffer.insert(host,tx,index,&resource,amount);
                if moved==0||container.extract(host,tx,slot,&resource,moved)!=moved{return Err(());}
                Ok(())
            });
        }
    }else if let Some(resource)=held{
        let amount=buffer.amount(host,index);
        let _=host.transaction(|host,tx|{
            let moved=storage::key_for_fluid(host,&resource)
                .and_then(|key|storage::fill_bucket(host,tx,cursor,&key,amount))
                .unwrap_or_else(||container.insert_any(host,tx,&resource,amount));
            if moved==0||buffer.extract(host,tx,index,&resource,moved)!=moved{return Err(());}
            Ok(())
        });
    }
    true
}

fn fluid_buffer_icon(host:&mut dyn ServerHost,session:Session,index:usize)->Option<ItemStack>{
    let handler=session.level.capability(host,&FLUIDS,session.pos,session.mount)?;
    let resource=handler.resource(host,index)?; let amount=handler.amount(host,index); storage::fluid_icon(host,&storage::key_for_fluid(host,&resource)?,amount)
}

fn stock_fluid(host:&mut dyn ServerHost,level:LevelRef,pos:[i32;3],mount:Option<Direction>,slot:usize,network:&power::PoweredStorage,target:Option<&(crate::core::AeKey,u32)>,has_item:bool)->bool{
    let Some(handler)=level.capability(host,&FLUIDS,pos,mount) else{return false;};
    let held=handler.resource(host,slot);
    if target.is_none()&&held.is_none(){return false;}
    let current=handler.amount(host,slot);
    let existing=held.as_ref().and_then(|resource|storage::key_for_fluid(host,resource));
    let wanted=target.map_or(0,|(_,amount)|*amount);
    let equal=existing.as_ref().zip(target).is_some_and(|(held,(key,_))|held==key);
    let excess=if equal{current.saturating_sub(wanted)}else{current};
    if excess>0{
        let (Some(res),Some(key))=(held,existing)else{return true;};
        let mut stock=Storage::from_network(host,level,network);
        let offer=network.fluid_limit(host,excess);
        let result=host.transaction(|host,tx|{
            let credited=autocrafting::accept_processing(host,level,network,&key,offer)?;
            let accepted=credited+stock.insert(host,&key,offer-credited);
            if accepted==0||handler.extract(host,tx,slot,&res,accepted)!=accepted||!network.pay_fluid(host,tx,accepted){return Err(());}
            stock.write(host,tx)
        });
        terminal::mark_changed(host,result);
        return true;
    }
    if has_item{return false;}
    if let Some((key,_))=target{
        let mut stock=Storage::from_network(host,level,network);
        let amount=stock.extract(key,network.fluid_limit(host,wanted.saturating_sub(current)),Actionable::Simulate);
        if amount>0 && let Some(res)=storage::fluid_for_key(host,key){
            let result=host.transaction(|host,tx|{
                let moved=handler.insert(host,tx,slot,&res,amount);
                if moved==0||stock.extract(key,moved,Actionable::Modulate)!=moved||!network.pay_fluid(host,tx,moved){return Err(());}
                stock.write(host,tx)
            });
            terminal::mark_changed(host,result);
        }
        return true;
    }
    current>0
}

fn shift_out(host: &mut dyn ServerHost, player: u128, source: &ItemPlace) {
    if let Some(resource) = source.resource(host) {
        let amount = source.amount(host);
        let _ = host.transaction(|host,tx| {
            let moved = terminal::insert_inventory(host,tx,player,&resource,amount);
            (moved > 0 && source.extract(host,tx,&resource,moved)==moved).then_some(()).ok_or(())
        });
    }
}

fn sync(host: &mut dyn ServerHost, player: u128, session: Session) {
    let Some(entity)=host.block_entity(session.level,session.pos) else { return; };
    let config=Config::read(host,entity,session.mount);
    let mut slots=vec![None;SLOTS];
    for i in 0..SIZE {
        slots[i]=config.filters[i].clone();
        slots[SIZE+i]=entity.item_slot(host,(i+offset(session.mount)) as u32).ok().flatten().or_else(||fluid_buffer_icon(host,session,i));
        if let Some(stack)=&config.filters[i] {
            slots[AMOUNT_START+i]=button(host,"minecraft:iron_nugget",&format!("Stock amount: {}",storage::displayed_fluid(stack).map_or(stack.count(),|(_,amount)|amount)));
        }
    }
    for i in 0..2 { slots[CARD_START+i]=entity.item_slot(host,(SIZE+i+offset(session.mount)) as u32).ok().flatten(); }
    slots[PRIORITY]=button(host,"minecraft:comparator",&format!("Priority: {}",config.priority));
    if slots[CARD_START..AMOUNT_START].iter().flatten().any(|stack|Card::of(host,stack)==Some(Card::Fuzzy)) {
        slots[FUZZY]=button(host,"ae2:fuzzy_card",&format!("Fuzzy mode: {}",config.fuzzy));
    }
    let _=host.menu_set_items(player,session.window,slots);
}

fn button(host:&dyn Host,id:&str,label:&str)->Option<ItemStack> {
    let mut stack=storage::item_stack(host,id,1)?;
    let _=stack.set_display(host,Some(&Text::literal(label)),&[]);
    Some(stack)
}

fn position(index:usize)->[f32;2] {
    match index {
        0..SIZE => [8.0+index as f32*18.0,53.0],
        SIZE..CARD_START => [8.0+(index-SIZE) as f32*18.0,71.0],
        CARD_START..AMOUNT_START => upgrades::upgrade_slot(index-CARD_START),
        AMOUNT_START..PRIORITY => [8.0+(index-AMOUNT_START) as f32*18.0,35.0],
        PRIORITY => [153.0,-4.0],
        FUZZY => [-18.0,7.0],
        _ => upgrades::virtual_slot(HEIGHT,index-TOOLBOX_START),
    }
}

struct InterfaceScreen;
#[mod_api::horizon_part]
impl MenuPart for InterfaceScreen {
    fn menu_screen(&self,_:&dyn ClientHost,_:&mut MenuScreenEvent<'_>)->Option<Screen> {
        Some(Screen { width:176.0,height:HEIGHT,slots:(0..SLOTS).map(|i|crate::screen_slot(position(i))).collect(),
            inventory_y:HEIGHT-84.0,inventory_x:8.0,own_background:true,own_labels:true,..Screen::default() })
    }
}

pub(crate) fn background(host:&dyn ClientHost,draw:&mut dyn DrawContext,screen:&ScreenView<'_>) {
    if !matches!(screen.menu,Some(BLOCK|FLAT)) { return; }
    let [x,y,_,_]=screen.rect;
    draw.sprite("ae2:gui/interface",[0.0,0.0,176.0,HEIGHT],[x,y,176.0,HEIGHT],crate::terminal_ui::tint());
    for (label,pos) in [("block.ae2.interface",[8.0,6.0]),("gui.ae2.Config",[8.0,24.0]),("gui.ae2.StoredItems",[8.0,91.0]),("container.inventory",[8.0,HEIGHT-95.0])] {
        draw.text(&host.translate(label).unwrap_or_else(|| match label { "gui.ae2.Config"=>"Config".into(),"gui.ae2.StoredItems"=>"Stored Items".into(),_=>"ME Interface".into() }),[x+pos[0],y+pos[1]],crate::terminal_ui::ink(),false);
    }
    upgrades::draw_slots(host,draw,[x,y],CARD_START,2);
    if let Some(menu)=host.screen_menu() {
        for i in AMOUNT_START..=FUZZY {
            if menu.slot(host,i).flatten().is_some() {
                let [left,top]=position(i);
                draw.sprite("ae2:gui/ae2_states",[176.0,128.0,18.0,20.0],[x+left-1.0,y+top-2.0,18.0,20.0],None);
            }
        }
    }
}

pub(crate) fn foreground(host:&dyn ClientHost,draw:&mut dyn DrawContext,screen:&ScreenView<'_>) {
    if !matches!(screen.menu,Some(BLOCK|FLAT)) { return; }
    let Some(menu)=host.screen_menu() else {return;};
    let [x,y,_,_]=screen.rect;
    for slot in 0..CARD_START {
        if let Some(stack)=menu.slot(host,slot).flatten() && let Some((key,amount))=storage::displayed_fluid(&stack){let [left,top]=position(slot);draw.fill([x+left,y+top,16.0,16.0],0xffaaadbf);draw.fluid(key.id(),[x+left,y+top],16.0);crate::terminal_ui::stock_label(draw,&crate::core::KeyType::Fluids.format_amount(i64::from(amount),crate::core::AmountFormat::Slot),[x+left,y+top]);}
    }
    for slot in AMOUNT_START..=FUZZY {
        if menu.slot(host,slot).flatten().is_some() {
            let [left,top]=position(slot);
            let uv=match slot { PRIORITY=>[144.0,64.0],FUZZY=>[64.0,96.0],_=>[32.0,64.0] };
            upgrades::draw_setting_button(draw,[x+left,y+top],uv);
        }
    }
}

struct InterfaceBlock { sessions:Arc<Interfaces>, block:&'static str }
#[mod_api::horizon_part]
impl BlockPart for InterfaceBlock {
    fn state_for_placement(&self,level:&dyn LevelHost,event:&mut StateForPlacementEvent<'_>)->Option<Option<BlockState>> {
        if self.block==FLAT { Some(Some(level.state_with_property(event.state,"facing",crate::placement::face_name(event.context.face.opposite()))?)) } else { None }
    }
    fn use_item_on(&self,host:&mut dyn ServerHost,event:&mut UseItemOnEvent<'_>)->Option<InteractionResult> { self.sessions.open(host,event.click,self.block,None) }
    fn use_without_item(&self,host:&mut dyn ServerHost,event:&mut UseWithoutItemEvent<'_>)->Option<InteractionResult> { self.sessions.open(host,event.click,self.block,None) }
}

struct InterfaceEntity(Arc<Interfaces>);
#[mod_api::horizon_part]
impl BlockPart for InterfaceEntity {}
#[mod_api::horizon_part]
impl BlockEntityPart for InterfaceEntity {
    fn block_entity_ticks(&self,_:&dyn Host,event:&mut BlockEntityTicksEvent<'_>) { event.ticks=true; }
    fn block_entity_tick(&self,host:&mut dyn ServerHost,event:&mut BlockEntityTickEvent<'_>) {
        *event.reply=BlockEntityTickReply::Unchanged;
        let Some(level)=host.level(host.dimension()) else { return; };
        if level.game_time(host).unwrap_or(0).rem_euclid(4)==0 { self.0.1.lock().unwrap().push((level,event.pos,None)); }
    }
}

fn stock_interface(host:&mut dyn ServerHost,level:LevelRef,pos:[i32;3],mount:Option<Direction>) {
        if storage::block_is(host,level,pos,FLAT) && let Some(face)=crate::buses::inventory_face(host,level,pos) {
            let linked=power::network_link(host,level,pos,face.opposite());
            host.set_block_property_with(pos,"linked",if linked {"true"} else {"false"},BlockUpdateFlags::CLIENTS.bits() as i32);
            crate::cables::sync_machine_links(host,level,pos,|_,side|side==face.opposite());
        }
        let network=if let Some(face)=mount{power::access_mounted(host,level,pos).and_then(|(network,mask)|(mask&(1<<face as u8)!=0).then_some(network))}else{power::access_network(host,level,pos)};
        let Some(network)=network else{return;};
        let Some(entity)=host.block_entity(level,pos) else { return; };
        let config=Config::read(host,entity,mount);
        let cards:Vec<_>=(SIZE..SIZE+2).filter_map(|slot|entity.item_slot(host,(slot+offset(mount)) as u32).ok().flatten()).filter_map(|stack|Card::of(host,&stack)).collect();
        for (index,filter) in config.filters.iter().enumerate() {
            let current=entity.item_slot(host,(index+offset(mount)) as u32).ok().flatten();
            let fluid_target=filter.as_ref().and_then(storage::displayed_fluid);
            if stock_fluid(host,level,pos,mount,index,&network,fluid_target.as_ref(),current.is_some()) {continue;}
            let target=filter.as_ref().filter(|stack|storage::displayed_fluid(stack).is_none()).and_then(|stack|storage::key_for_stack(host,stack));
            let current_key=current.as_ref().and_then(|stack|storage::key_for_stack(host,stack));
            let wanted=filter.as_ref().map_or(0,ItemStack::count);
            let fuzzy=cards.contains(&Card::Fuzzy).then_some(upgrades::FUZZY_MODES[config.fuzzy]);
            let partition=PartitionList::build(target.iter(),fuzzy);
            let matches=current_key.as_ref().is_some_and(|key|partition.is_listed(key));
            if let Some(stack)=current.as_ref() {
                let give=if matches { stack.count().saturating_sub(wanted) } else { stack.count() };
                if give>0 {
                    let Some(key)=current_key.as_ref() else { continue; };
                    let mut stock=Storage::from_network(host,level,&network);
                    let offer=network.item_limit(host,give);
                    let changed=host.transaction(|host,tx|{
                        let accepted=autocrafting::accept_processing(host,level,&network,key,offer)?;
                        let moved=accepted+stock.insert(host,key,offer-accepted);
                        if moved==0 || !network.pay(host,tx,moved) { return Err(()); }
                        let left=if moved==stack.count(){None}else{
                            let mut left=stack.clone();
                            left.set_count(stack.count()-moved).map_err(|_|())?;
                            Some(left)
                        };
                        if entity.set_item_slot(host,tx,(index+offset(mount)) as u32,left)!=Ok(true) {return Err(());}
                        let mut changed=stock.write(host,tx)?;
                        changed.push(entity);
                        Ok(changed)
                    });
                    terminal::mark_changed(host,changed);
                    continue;
                }
            }
            let Some(key)=target else { continue; };
            let missing=wanted.saturating_sub(current.as_ref().map_or(0,ItemStack::count));
            if missing==0 { continue; }
            let mut stock=Storage::from_network(host,level,&network);
            let key=current_key.or_else(|| if fuzzy.is_some() { stock.entries().into_iter().find(|(k,_)| partition.is_listed(k)).map(|(k,_)|k) } else { None }).unwrap_or(key);
            let amount=stock.extract(&key,network.item_limit(host,missing),Actionable::Simulate);
            if amount>0 && let Some(stack)=storage::stack_for_key(host,&key,1) {
                let change=host.transaction(|host,tx|{
                    let mut next=current.clone().unwrap_or(stack);
                    let existing=current.as_ref().map_or(0,ItemStack::count);
                    next.set_count(existing+amount).map_err(|_|())?;
                    if stock.extract(&key,amount,Actionable::Modulate)!=amount || !network.pay(host,tx,amount)
                        || entity.set_item_slot(host,tx,(index+offset(mount)) as u32,Some(next))!=Ok(true) {return Err(());}
                    let mut changed=stock.write(host,tx)?;
                    changed.push(entity);
                    Ok(changed)
                });
                terminal::mark_changed(host,change);
            } else if cards.contains(&Card::Crafting) {
                let requester=autocrafting::Requester { pos,face:mount.unwrap_or(Direction::Down),mounted:mount.is_some() };
                autocrafting::request(host,level,&network,&key,missing,Some(requester));
            }
        }
}
