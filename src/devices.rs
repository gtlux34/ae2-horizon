//! Storage machines and redstone devices. Work runs after BE callbacks so that
//! both the source cell and every destination participate in one transaction.
use crate::{autocrafting, buses, cables, core::{Actionable,CellState}, numeric_ui, power, storage, terminal, upgrades::{self,Card}, wireless, DRIVE};
use mod_api::*;
use std::{collections::HashMap,sync::{LazyLock,Mutex}};
type Pos=[i32;3];
pub const CHEST:&str="ae2:me_chest";
pub const IO:&str="ae2:io_port";
static SHOW_FE: std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);
pub const AP:&str="ae2:wireless_access_point";
pub const EMITTER:&str="ae2:level_emitter";
pub const ENERGY:&str="ae2:energy_level_emitter";
pub const FLAT:&str="ae2:cable_pattern_provider";
const PRIORITY:&str="ae2_priority";
const LIMIT:&str="ae2_level";
const FILTER:&str="ae2_watch";
const MODE:&str="ae2_mode";
const OUTPUT:&str="ae2_eject";
const REDSTONE:&str="ae2_redstone";
const BLOCKING:&str="ae2_blocking";
const TICK_RATE:i64=4;
static QUEUE:Mutex<Vec<(LevelRef,Pos,&'static str)>>=Mutex::new(Vec::new());
type Target=(i32,LevelRef,Pos,&'static str);
static EDITS:LazyLock<Mutex<HashMap<u128,Target>>>=LazyLock::new(Default::default);
static FLATS:LazyLock<Mutex<HashMap<u128,Target>>>=LazyLock::new(Default::default);
pub fn int(data:&Compound,key:&str)->i32{match data.get(&key.into()){Some(Tag::Int(n))=>*n,_=>0}}
pub fn priority(host:&dyn Host,be:BlockEntityRef)->i32 {be.data(host).map_or(0,|d|int(&d,PRIORITY))}
pub fn drain(host:&dyn Host,level:LevelRef,pos:Pos,slots:u32)->u32 {
    let Some(be)=host.block_entity(level,pos)else{return 0};
    (0..slots).filter_map(|i|be.item_slot(host,i).ok().flatten())
        .map(|s|storage::cell_type(&s.item().id(host)).map_or_else(||crate::api::cell_handler(&s).map_or(0,|h|h.idle_milli_ae(&s)),|c|(c.idle_drain*1000.) as u32)).fold(0,u32::saturating_add)
}
pub struct CellInfo;
#[mod_api::horizon_part]
impl ItemPart for CellInfo {
    fn use_item(&self, side: HostSide<'_>, e: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = side else { return None };
        crate::cell_recipes::disassemble(host, e)
    }
    fn tooltip(&self,host:&dyn ClientHost,e:&mut TooltipEvent<'_>){
        let Some(cell)=storage::read_inventory(host,e.stack)else{return};
        for (key,a,b) in [("bytes",cell.used_bytes(),cell.total_bytes()),("types",cell.stored_item_types(),cell.total_item_types())]{
            e.lines.push((Text::translate(&format!("gui.ae2.horizon.cell_{key}"),vec![Text::literal(a.to_string()),Text::literal(b.to_string())]),0xffaaaaaa));
        }
        e.lines.push((Text::literal(format!("{} AE/t",cell.idle_drain())),0xff55ffff));
    }
}
pub fn priority_button([x,y]:[f32;2])->Option<i32>{((152.0..172.0).contains(&x)&&(-5.0..15.0).contains(&y)).then_some(1)}
pub fn draw_priority(draw:&mut dyn DrawContext,x:f32,y:f32){crate::terminal_ui::modal_icon(draw,[x+152.,y-5.],[144.,64.]);}
static OPEN:Mutex<Vec<(u128,Pos,&'static str,i32)>>=Mutex::new(Vec::new());
pub fn open_number(_host:&mut dyn ServerHost,e:&MenuButtonEvent<'_>,id:&'static str){
    if e.context.id!=1{return;}
    let value=int(&e.entity.nbt,if matches!(id,EMITTER|ENERGY){LIMIT}else{PRIORITY});
    OPEN.lock().unwrap().push((e.context.player,e.context.pos,id,value));
}
fn send_dialog(host:&mut dyn ServerHost,uuid:u128,pos:Pos,id:&'static str,value:i32){
    let Some(p)=host.player(uuid)else{return};
    let Some(level)=p.level(host)else{return};
    let Some(menu)=p.container_menu(host)else{return};
    let Some(window)=menu.container_id(host)else{return};
    if !terminal::in_reach(host,uuid,level,pos,id){return;}
    EDITS.lock().unwrap().insert(uuid,(window,level,pos,id));
    let limit=matches!(id,EMITTER|ENERGY);
    numeric_ui::open(host,uuid,numeric_ui::Number{window,slot:0,value,min:if limit{0}else{i32::MIN},max:i32::MAX,kind:if limit{5}else{4},item:id.into(),fluid:false});
}
pub fn set_number(host:&mut dyn ServerHost,uuid:u128,window:i32,kind:u8,value:i32){
    let Some((w,level,pos,id))=EDITS.lock().unwrap().get(&uuid).copied()else{return};
    if w!=window||host.player(uuid).and_then(|p|p.container_menu(host)).and_then(|m|m.container_id(host))!=Some(w)||!terminal::in_reach(host,uuid,level,pos,id){return}
    let key=match (id,kind){(DRIVE|CHEST,4)=>PRIORITY,(EMITTER|ENERGY,5) if value>=0=>LIMIT,_=>return};
    if let Some(be)=host.block_entity(level,pos){let _=be.merge_data(host,[(key.into(),Tag::Int(value))].into());}
}
pub fn close(uuid:u128,window:i32){
    for map in [&EDITS,&FLATS]{map.lock().unwrap().retain(|&player,s|player!=uuid||s.0!=window);}
}
#[derive(Clone,Copy)]
struct Device{ id:&'static str,cells:[ItemKey;21],tools:[ItemKey;2],booster:ItemKey,remotes:[ItemKey;2] }
pub fn register(r:&mut dyn Registrar,cells:[ItemKey;21]){
    let booster=r.item_key(wireless::BOOSTER);
    let remotes=[r.item_key(wireless::BASIC),r.item_key(wireless::CRAFT)];
    for (id,slots,inputs,outputs) in [(CHEST,1,vec![0],vec![0]),(IO,15,(0..6).collect(),(6..12).collect()),(AP,3,vec![1],vec![2]),(EMITTER,1,vec![],vec![]),(ENERGY,1,vec![],vec![])]{
        let key=r.block_key(id);
        let d=Device{id,cells,booster,remotes,tools:[r.item_key(crate::ammo::PAINTER),r.item_key(crate::ammo::CANNON)]};
        r.block_part(key,DeviceBlock{id});
        let be=r.block_entity_type(id).blocks(&[id]).build();
        r.block_entity_part(&be,d).expect("register AE2 device");
        r.menu_part(id,d);
        let visible:Vec<_>=inputs.iter().chain(&outputs).copied().collect();
        r.block_container(&key,ModContainer{ slots,faces:std::array::from_fn(|_|visible.clone()),inputs,outputs,menu:Some(id.into())});
    }
    r.menu_part(FLAT,FlatScreen);
}
#[mod_api::horizon_part]
impl BlockPart for Device{}
struct DeviceBlock{id:&'static str}
#[mod_api::horizon_part]
impl BlockPart for DeviceBlock{
    fn state_for_placement(&self,level:&dyn LevelHost,e:&mut StateForPlacementEvent<'_>)->Option<Option<BlockState>>{
        let side=if matches!(self.id,EMITTER|ENERGY|AP){e.context.face}else{crate::placement::drive_orientation(crate::placement::angles(e.context.source).0,0.).0};
        Some(level.state_with_property(e.state,"facing",crate::placement::face_name(side)))
    }
    fn is_signal_source(&self,_:&dyn LevelHost,e:&mut IsSignalSourceEvent){if matches!(self.id,EMITTER|ENERGY){e.source=true;}}
    fn block_signal(&self,level:&dyn LevelHost,e:&mut BlockSignalEvent){
        if matches!(self.id,EMITTER|ENERGY)&&level.state_property(e.state,"lit")==Some("true")&&level.state_property(e.state,"facing")==Some(crate::placement::face_name(e.face)){e.signal=15;}
    }
}
#[mod_api::horizon_part]
impl MenuPart for Device{
    fn menu_slot_rules(&self,host:&dyn Host,e:&mut MenuSlotRulesEvent<'_>){
        if e.container!=MenuContainer::Main{return;}
        if self.id==IO&&e.slot>=12 {upgrades::slot_rule(host,e,12,15);return;}
        if self.id==EMITTER{upgrades::slot_rule(host,e,0,1);return;}
        if self.id==AP&&e.slot==0{e.may_place&=e.stack.item()==self.booster;return;}
        e.max_stack=1;
        e.may_place&=match self.id{CHEST=>e.slot==0&&(self.cells.contains(&e.stack.item())||crate::api::cell_handler(e.stack).is_some()),IO=>e.slot<6&&(self.cells[..20].contains(&e.stack.item())||self.tools.contains(&e.stack.item())||crate::api::cell_handler(e.stack).is_some()),AP=>e.slot==1&&self.remotes.contains(&e.stack.item()),_=>false};
    }
}
pub fn emitable(host:&dyn Host,level:LevelRef,pos:Pos)->Option<crate::core::AeKey>{
    let be=host.block_entity(level,pos)?;
    let d=be.data(host)?;
    if int(&d,MODE)!=1||Card::of(host,&be.item_slot(host,0).ok()??)!=Some(Card::Crafting){return None;}
    storage::display_key(host,&watch(host,&d)?)
}
fn watch(host:&dyn Host,data:&Compound)->Option<ItemStack>{
    if let Some(Tag::Compound(tag))=data.get(&FILTER.into()){ItemStack::from_nbt(host,tag)}else{None}
}
fn filter_icon(host:&dyn Host,id:i32)->Option<ItemKey>{
    static LAST:Mutex<Option<(i32,ItemKey)>>=Mutex::new(None);
    let mut last=LAST.lock().unwrap();
    if let Some((n,k))=*last&&n==id&&crate::terminal_view::item_registry_id(host,&k.id(host))==Some(id){return Some(k);}
    let k=host.item_keys().into_iter().find(|k|crate::terminal_view::item_registry_id(host,&k.id(host))==Some(id))?;
    *last=Some((id,k));Some(k)
}
fn hit([x,y]:[f32;2],left:f32,top:f32,w:f32,h:f32)->bool{x>=left&&x<left+w&&y>=top&&y<top+h}
fn button(draw:&mut dyn DrawContext,x:f32,y:f32,w:f32,label:&str){crate::terminal_ui::dialog_button(draw,[x,y,w,19.],label,[-1.,-1.]);}
fn label(host:&dyn ClientHost,key:&str)->String{host.translate(&format!("gui.ae2.horizon.{key}")).unwrap_or_else(||key.into())}
#[mod_api::horizon_part]
impl BlockEntityPart for Device{
    fn can_place_item(&self,e:&mut CanPlaceItemEvent<'_>)->Option<bool>{
        Some(match self.id{CHEST=>e.slot==0&&(self.cells.contains(&e.stack.item())||crate::api::cell_handler(e.stack).is_some()),IO=>e.slot<6&&(self.cells[..20].contains(&e.stack.item())||self.tools.contains(&e.stack.item())||crate::api::cell_handler(e.stack).is_some()),AP=>e.slot==1&&self.remotes.contains(&e.stack.item()),_=>false})
    }
    fn block_entity_ticks(&self,_:&dyn Host,e:&mut BlockEntityTicksEvent<'_>){e.ticks=true;}
    fn block_entity_tick(&self,host:&mut dyn ServerHost,e:&mut BlockEntityTickEvent<'_>){
        *e.reply=BlockEntityTickReply::Unchanged;
        let Some(level)=host.level(host.dimension())else{return};
        let time=level.game_time(host).unwrap_or_default();
        if self.id==CHEST{return;}
        let cards=upgrades::count(host,&e.entity.items,12,Card::Redstone);let tag=&mut e.entity.nbt;
        let mut data=vec![int(tag,MODE),int(tag,OUTPUT),int(tag,REDSTONE),int(tag,LIMIT)];
        if self.id==IO{
            let high=level.has_neighbor_signal(host,e.pos);
            let prev=int(tag,"ae2_high")!=0;
            if high!=prev{tag.insert("ae2_high".into(),Tag::Int(high as i32));*e.reply=BlockEntityTickReply::Changed;}
            if cards==0{data[2]=-1;}
            if matches!((data[2],high),(1,true)|(2,false))||data[2]==3&&(!high||prev){data.push(0);}else{data.push(1);}
        }
        if self.id==AP{
            data[0]=e.entity.items.first().and_then(Option::as_ref).map_or(0,|s|s.count() as i32);
            data[1]=level.block_state(host,e.pos).is_some_and(|s|s.property(&host.block_states(),"powered").ok().flatten()==Some("true")) as i32;
        }
        if self.id==EMITTER{
            let filter=watch(host,&e.entity.nbt);
            data.push(filter.as_ref().map_or(-1,|s|crate::terminal_view::item_registry_id(host,&s.item().id(host)).unwrap_or(-1)));
            data.push(filter.as_ref().and_then(storage::displayed_fluid).is_some() as i32);
            data.push(upgrades::count(host,&e.entity.items,0,Card::Crafting) as i32);
        }
        let run=if self.id==IO&&data[2]==3{data[4]==1}else{time.rem_euclid(TICK_RATE)==0&&(self.id!=IO||data[4]==1)};
        if e.entity.data!=data{e.entity.data=data;*e.reply=BlockEntityTickReply::Changed;}
        if run{QUEUE.lock().unwrap().push((level,e.pos,self.id));}
    }
    fn screen(&self,_:&dyn Host,_:&mut ScreenEvent<'_>)->Option<Screen>{
        let h=if matches!(self.id,EMITTER|ENERGY){186.}else{168.};
        let slots=match self.id{
            CHEST=>vec![crate::screen_slot([80.,37.])],
            IO=>(0..12).map(|s|crate::screen_slot([if s<6{19.}else{122.}+(s%2) as f32*18.,17.+(s%6/2) as f32*18.])).chain((0..3).map(|s|crate::screen_slot(upgrades::upgrade_slot(s)))).collect(),
            AP=>[crate::screen_slot([80.,47.]),crate::screen_slot([179.,6.]),crate::screen_slot([179.,64.])].into_iter().collect(),
            EMITTER=>vec![crate::screen_slot(upgrades::upgrade_slot(0))],_=>vec![None],
        };
        Some(Screen{width:176.,height:h,slots,inventory_x:8.,inventory_y:h-84.,own_background:true,own_labels:matches!(self.id,AP|IO),..Screen::default()})
    }
    fn screen_click(&self,host:&dyn ClientHost,e:&mut ScreenClickEvent<'_>)->Option<i32>{
        let p=e.at;
        match self.id{
            AP if hit(p,-18.,2.,18.,20.)=>{
                SHOW_FE.fetch_xor(true,std::sync::atomic::Ordering::Relaxed);
                Some(0)
            }
            CHEST=>priority_button(p),
            IO if hit(p,58.,16.,60.,20.)=>Some(2),
            IO if hit(p,57.,37.,62.,20.)=>Some(3),
            IO if hit(p,-20.,16.,20.,20.)=>Some(4),
            EMITTER if hit(p,136.,39.,18.,18.)=>Some(if e.right{6}else{5}),
            EMITTER|ENERGY=>{
                if hit(p,20.,40.,110.,16.){return Some(1);}
                if hit(p,-20.,16.,20.,20.){return Some(2);}
                for i in 0..8{if hit(p,20.+(i%4) as f32*35.,if i<4{17.}else{60.},34.,19.){return Some(10+i);}}
                upgrades::machine_button(host,e,186.)
            }
            IO=>upgrades::machine_button(host,e,168.),_=>None
        }
    }
    fn menu_button(&self,host:&mut dyn ServerHost,e:&mut MenuButtonEvent<'_>){
        let id=e.context.id;
        if id==1&&matches!(self.id,CHEST|EMITTER|ENERGY){open_number(host,e,self.id);return;}
        let data=&mut e.entity.nbt;
        match id{
            2..=4 if self.id==IO||id==2&&matches!(self.id,EMITTER|ENERGY)=>{
                let (key,n)=[(MODE,2),(OUTPUT,3),(REDSTONE,4)][(id-2)as usize];
                data.insert(key.into(),Tag::Int((int(data,key)+1).rem_euclid(n)));
            }
            5|6 if self.id==EMITTER=>{
                let Some(mut stack)=e.carried.clone()else{data.remove(&FILTER.into());return;};
                if id==6&&let Some(key)=bucket_fluid(host,&stack)&&let Some(icon)=storage::fluid_icon(host,&key,1000){stack=icon;}
                let _=stack.set_count(1);
                if let Some(tag)=stack.to_nbt(host){data.insert(FILTER.into(),Tag::Compound(tag));}
            }
            10..=17 if matches!(self.id,EMITTER|ENERGY)=>{
                let diff=[1,10,100,1000,-1,-10,-100,-1000][(id-10)as usize];
                data.insert(LIMIT.into(),Tag::Int(int(data,LIMIT).saturating_add(diff).max(0)));
            }
            _ if matches!(self.id,IO|EMITTER)=>{upgrades::machine_click(host,e);},_=>{}
        }
    }
    fn screen_draw(&self,host:&dyn ClientHost,e:&mut ScreenDrawEvent<'_>){
        let [x,y]=e.origin;
        let d=&mut *e.draw;
        let h=if matches!(self.id,EMITTER|ENERGY){186.}else{168.};
        let tex=format!("ae2:gui/{}",&self.id[4..]);
        d.sprite(&tex,[0.,0.,176.,h],[x,y,176.,h],crate::terminal_ui::tint());
        let field=|i:usize|e.data.get(i).copied().unwrap_or(0);
        match self.id{
            CHEST=>{draw_priority(d,x,y);upgrades::empty_slot_icon(host,d,0,[x+80.,y+37.],[240.,0.]);}
            IO=>{
                upgrades::label(host,d,"gui.ae2.horizon.io_title",[x+8.,y+6.]);
                upgrades::label(host,d,"container.inventory",[x+8.,y+h-95.]);
                upgrades::draw_slots(host,d,[x,y],12,3);
                button(d,x+58.,y+16.,60.,&label(host,if field(0)==0{"drain"}else{"fill"}));
                button(d,x+58.,y+38.,60.,&label(host,["done","empty","full"][field(1).clamp(0,2)as usize]));
                if field(2)>=0{button(d,x-20.,y+16.,20.,["R","L","H","P"][field(2).min(3)as usize]);}
            }
            AP=>{
                d.sprite(&tex,[203.,0.,31.,92.],[x+174.,y,31.,92.],None);
                let fe=SHOW_FE.load(std::sync::atomic::Ordering::Relaxed);
                upgrades::draw_setting_button(d,[x-17.,y+4.],[if fe{64.}else{0.},160.]);
                upgrades::empty_slot_icon(host,d,0,[x+80.,y+47.],[240.,96.]);
                upgrades::empty_slot_icon(host,d,1,[x+179.,y+6.],[240.,64.]);
                upgrades::label(host,d,"gui.ae2.Wireless",[x+8.,y+7.]);
                upgrades::label(host,d,"container.inventory",[x+8.,y+h-95.]);
                if field(1)!=0 {
                    let count=field(0) as u32;
                    let range=format!("{:.1}",wireless::range(count));
                    let usage=crate::network_status::energy(i64::from(wireless::cost(count)),fe,true);
                    for (key,value,dy) in [("gui.ae2.WirelessRange",range,20.),("gui.ae2.PowerUsageRate",usage,32.)]{
                        let line=host.translate(key).unwrap_or_else(||"%s".to_string()).replace("%s",&value);
                        let left=x+88.-d.text_width(&line)/2.;
                        d.text(&line,[left,y+dy],crate::terminal_ui::ink(),false);
                    }
                }
            }
            EMITTER|ENERGY=>{
                if self.id==EMITTER{
                    upgrades::draw_slots(host,d,[x,y],0,1);
                    if let Some(&item)=e.data.get(4).filter(|&&n|n>=0)&&let Some(key)=filter_icon(host,item){d.item(key,[x+137.,y+40.],16.);}
                }
                button(d,x-20.,y+16.,20.,if field(6)>0{if field(0)==1{"C+"}else{"C"}}else if field(0)==0{">="}else{"<"});
                for (i,n) in ["+1","+10","+100","+1k","-1","-10","-100","-1k"].into_iter().enumerate(){button(d,x+20.+(i%4)as f32*35.,y+if i<4{17.}else{60.},33.,n);}
                d.fill([x+22.,y+41.,104.,14.],0xff55596e);
                d.text(&format!("{} {}",field(3),if self.id==ENERGY{"AE"}else if field(5)>0{"mB"}else{""}),[x+26.,y+44.],0xffffffff,false);
            }
            _=>{}
        }
    }
}

pub fn bucket_fluid(host:&dyn Host,s:&ItemStack)->Option<crate::core::AeKey>{
    let fluid=host.bucket_fluid(s.item())?.id(host);
    Some(crate::core::AeKey::fluid(&fluid,""))
}
pub fn tick(host:&mut dyn ServerHost,level:LevelRef){
    let open=std::mem::take(&mut *OPEN.lock().unwrap());for (uuid,pos,id,value) in open{send_dialog(host,uuid,pos,id,value);}
    let jobs=std::mem::take(&mut *QUEUE.lock().unwrap());
    for (world,pos,id) in jobs{
        if world!=level{QUEUE.lock().unwrap().push((world,pos,id));continue;}
        if !storage::block_is(host,level,pos,id){continue;}
        let Some(be)=host.block_entity(level,pos)else{continue};
        let Some(data)=be.data(host)else{continue};
        let access=power::access_network(host,level,pos);
        match id{
            IO=>if let Some(net)=access{transfer(host,level,be,&data,&net);},
            AP=>if access.is_some(){wireless::pair(host,level,pos,be);},
            EMITTER|ENERGY=>{
                let lit=access.is_some_and(|net|{
                    let low=int(&data,MODE)!=0;
                    let amount=if id==ENERGY{net.energy(host)}else{
                        let filter=watch(host,&data).and_then(|s|storage::display_key(host,&s));
                        let card=be.item_slot(host,0).ok().flatten().and_then(|s|Card::of(host,&s));
                        if card==Some(Card::Crafting){return filter.is_some_and(|key|autocrafting::crafting_now(host,level,&net,&key));}
                        storage::Storage::from_network(host,level,&net).entries().into_iter()
                            .filter(|(key,_)|filter.as_ref().is_none_or(|wanted|wanted==key||card==Some(Card::Fuzzy)&&wanted.id()==key.id()&&wanted.key_type()==key.key_type()))
                            .map(|(_,count)|count).sum()
                    };
                    (amount>=i64::from(int(&data,LIMIT)))!=low
                });
                let value=if lit{"true"}else{"false"};
                if let Some(state)=level.block_state(host,pos)&&state.property(&host.block_states(),"lit").ok().flatten()!=Some(value){
                    host.set_block_property_with(pos,"lit",value,(BlockUpdateFlags::CLIENTS|BlockUpdateFlags::NEIGHBORS).bits() as i32);
                    if let Some(new)=level.block_state(host,pos){let _=level.update_neighbors(host,pos,new,NeighbourUpdate::Neighbours);}
                }
            }
            _=>{}
        }
    }
}
fn transfer(host:&mut dyn ServerHost,level:LevelRef,be:BlockEntityRef,data:&Compound,net:&power::PoweredStorage){
    let Some((slot,mut stack,mut cell))=(0..6).find_map(|slot|{
        let stack=be.item_slot(host,slot).ok()??;let cell:Box<dyn crate::api::StorageCell>=if let Some(cell)=storage::read_inventory(host,&stack){Box::new(cell)}
        else{crate::api::cell_handler(&stack)?.open(host,&stack)?};Some((slot,stack,cell))
    })else{return};
    let mut storage=storage::Storage::from_network(host,level,net);
    let fill=int(data,MODE)!=0;
    let speed=(12..15).filter_map(|n|be.item_slot(host,n).ok().flatten()).filter(|s|Card::of(host,s)==Some(Card::Speed)).count();
    let kind=cell.io_kind();
    let budget=net.item_limit(host,[256,512,1024,2048][speed]).saturating_mul(kind.amount_per_operation() as u32);
    if budget==0{return;}
    let mut remaining=budget;
    let entries=if fill{storage.entries()}else{cell.stacks()};
    for (key,count) in entries{
        if key.key_type()!=kind||count<=0|| (fill && !crate::ammo::accepts(&stack.item().id(host),key.id())){continue;}
        let amount=count.min(i64::from(remaining)) as u32;
        let moved=if fill{
            let possible=cell.insert(&key,i64::from(amount),Actionable::Simulate).clamp(0,i64::from(amount)) as u32;
            let taken=storage.extract(&key,possible,Actionable::Modulate);
            if taken>0&&cell.insert(&key,i64::from(taken),Actionable::Modulate)!=i64::from(taken){return;}
            taken
        }else{
            let sent=storage.insert(host,&key,amount);
            if sent>0&&cell.extract(&key,i64::from(sent),Actionable::Modulate)!=i64::from(sent){return;}
            sent
        };
        remaining-=moved;
        if remaining==0{break;}
    }
    let moved=budget-remaining;
    let eject=match int(data,OUTPUT){1=>cell.status()==CellState::Empty,2=>cell.status()==CellState::Full,_=>moved==0||cell.status()==if fill{CellState::Full}else{CellState::Empty}};
    let out=if eject{(6..12).find(|&slot|matches!(be.item_slot(host,slot),Ok(None)))}else{None};
    if moved==0&&out.is_none(){return;}
    if moved>0{
        if !cell.persist(host,&mut stack){return;}
    }
    let result=host.transaction(|host,tx|{
        if moved>0&&!net.pay(host,tx,moved.div_ceil(kind.amount_per_operation() as u32)){return Err(());}
        let mut changed=storage.write(host,tx)?;
        if out.is_some()&&be.set_item_slot(host,tx,slot,None)!=Ok(true){return Err(());}
        if be.set_item_slot(host,tx,out.unwrap_or(slot),Some(stack))!=Ok(true){return Err(());}
        changed.push(be);Ok(changed)
    });
    terminal::mark_changed(host,result);
}
pub fn provider_offset(host:&dyn Host,level:LevelRef,pos:Pos)->u32{if cables::mounted_id(host,level,pos).is_some(){77}else{0}}
pub fn provider_face(host:&dyn Host,level:LevelRef,pos:Pos)->Option<Direction>{
    let state=level.block_state(host,pos)?;
    if state.block().id(host)==autocrafting::PROVIDER{
        let states=host.block_states();let name=state.property(&states,"output").ok()??;
        Direction::ALL.into_iter().find(|&s|crate::placement::face_name(s)==name)
    }else{cables::part_face(host,level,pos,buses::Kind::Provider)}
}
pub fn blocked(data:&Compound)->bool{int(data,BLOCKING)!=0}
pub fn toggle(data:&mut Compound){data.insert(BLOCKING.into(),Tag::Int(i32::from(!blocked(data))));}
pub fn interact(m:&crate::Mod,host:&mut dyn ServerHost,c:&BlockClick<'_>)->Option<InteractionResult>{
    let p=host.player(c.player)?;let level=p.level(host)?;
    let id=level.block(host,c.pos)?.id(host);
    if id==CHEST&&c.hit.face==[0,1,0]&&p.is_secondary_use_active(host)!=Some(true){
        return m.terminals.open(host,&m.power,c,false);
    }
    if matches!(id.as_str(),autocrafting::PROVIDER|IO)&&c.stack.is_some_and(|s|matches!(s.item().id(host).as_str(),"ae2:certus_quartz_wrench"|"ae2:nether_quartz_wrench"))&&p.may_build(host)==Some(true){
        let side=Direction::ALL.into_iter().find(|s|s.normal()==c.hit.face)?;
        let (key,value)=if id==IO{("facing",crate::placement::face_name(side))}else{("output",if provider_face(host,level,c.pos)==Some(side){"all"}else{crate::placement::face_name(side)})};
        host.set_block_property_with(c.pos,key,value,(BlockUpdateFlags::CLIENTS|BlockUpdateFlags::NEIGHBORS).bits()as i32);
        return Some(crate::swing_and_consume(host,c.player,c.hand))
    }
    None
}
struct FlatScreen;
#[mod_api::horizon_part]
impl MenuPart for FlatScreen{
    fn menu_screen(&self,_:&dyn ClientHost,_:&mut MenuScreenEvent<'_>)->Option<Screen>{
        let mut slots:Vec<_>=(0..9).map(|i|crate::screen_slot([8.+i as f32*18.,45.])).collect();
        for x in [8.,65.,129.]{slots.push(crate::screen_slot([x,17.]));}
        Some(Screen{width:176.,height:215.,slots,inventory_x:8.,inventory_y:131.,own_background:true,own_labels:true,..Screen::default()})
    }
}
pub fn background(host:&dyn ClientHost,draw:&mut dyn DrawContext,screen:&ScreenView<'_>){
    if screen.menu!=Some(FLAT){return;}
    let [x,y,_,_]=screen.rect;
    draw.sprite("ae2:gui/pattern_provider",[0.,0.,176.,215.],[x,y,176.,215.],crate::terminal_ui::tint());
    upgrades::label(host,draw,"block.ae2.pattern_provider",[x+8.,y+6.]);
    upgrades::label(host,draw,"container.inventory",[x+8.,y+120.]);
    for (dx,key) in [(26.,"block_short"),(83.,"lock_short"),(147.,"show_short")]{
        draw.text(&label(host,key),[x+dx,y+21.],crate::terminal_ui::ink(),false);
    }
}
pub fn open_flat(host:&mut dyn ServerHost,c:&BlockClick<'_>)->Option<InteractionResult>{
    let p=host.player(c.player)?;let level=p.level(host)?;
    let key=host.menu_keys().into_iter().find(|k|k.id(host)==FLAT)?;
    let w=p.open_mod_menu(host,key,Text::translate("block.ae2.pattern_provider",vec![]),vec![],Some(c.pos),MenuReplace::CloseFirst).ok()??;
    FLATS.lock().unwrap().insert(c.player,(w,level,c.pos,FLAT));
    sync_flat(host,c.player,w,level,c.pos);
    Some(crate::swing_and_consume(host,c.player,c.hand))
}
fn sync_flat(host:&mut dyn ServerHost,uuid:u128,w:i32,level:LevelRef,pos:Pos){
    let Some(be)=host.block_entity(level,pos)else{return};
    let mut slots:Vec<_>=(77..86).map(|n|be.item_slot(host,n).ok().flatten()).collect();
    let d=be.data(host).unwrap_or_default();
    slots.push(storage::item_stack(host,if blocked(&d){"minecraft:redstone_torch"}else{"minecraft:torch"},1));
    let mode=crate::provider::mode(&d) as usize;
    let mut control=storage::item_stack(host,["minecraft:lever","minecraft:repeater","minecraft:redstone_block","minecraft:redstone","minecraft:chest"][mode],1);
    if let Some(item)=control.as_mut(){let key=format!("gui.ae2.horizon.lock_{mode}");
        let text=Tag::Compound([("translate".into(),Tag::String(key.as_str().into()))].into());
        let _=item.set_components([("minecraft:custom_name".into(),text)].into());}
    slots.push(control);
    slots.push(storage::item_stack(host,if crate::provider::hidden(&d){"minecraft:barrier"}else{"ae2:pattern_access_terminal"},1));
    let _=host.menu_set_items(uuid,w,slots);
}
pub fn click(host:&mut dyn ServerHost,e:&MenuClickedEvent){
    let Some((w,level,pos,id))=FLATS.lock().unwrap().get(&e.uuid).copied()else{return};
    if w!=e.window||!terminal::in_reach(host,e.uuid,level,pos,id)||!matches!(e.mode,0|1){return;}
    let Some(menu)=host.menu(e.uuid,w)else{return};
    let Some(be)=host.block_entity(level,pos)else{return};
    let cursor=ItemPlace::PlayerCursor{menu};
    match e.slot{
        0..=8=>{
            let slot=77+e.slot as u32;
            if e.mode==1{
                if let Ok(Some(s))=be.item_slot(host,slot){let r=host.transaction(|host,tx|{
                    if terminal::insert_inventory(host,tx,e.uuid,&ItemResource::of(&s),s.count())!=s.count()||be.set_item_slot(host,tx,slot,None)!=Ok(true){return Err(())}Ok(vec![be])
                });terminal::mark_changed(host,r);}
            }else if cursor.stack(host).is_none(){terminal::take_single_block_slot(host,&cursor,be,slot);}
            else if cursor.stack(host).is_some_and(|s|crate::patterns::layout(host,&s).is_some()){terminal::put_single_block_slot(host,&cursor,be,slot,true);}
        }
        9..=11=>if let Some(mut data)=be.data(host){crate::provider::setting(&mut data,if e.slot==10&&e.button==1{6}else{e.slot as i32-6});let _=be.replace_data(host,data);},
        _=>if let Some(slot)=terminal::player_slot(e.slot as usize,12){
            let src=ItemPlace::PlayerSlot{player:e.uuid,slot};
            if e.mode==1{if src.stack(host).is_some_and(|s|crate::patterns::layout(host,&s).is_some()){for n in 77..86{if terminal::put_single_block_slot(host,&src,be,n,false){break;}}}}
            else{terminal::inventory_click(host,&src,&cursor,e.button==1);}
        }
    }
    sync_flat(host,e.uuid,w,level,pos);
}
