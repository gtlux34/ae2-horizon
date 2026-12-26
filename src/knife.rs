//! Inventory-backed quartz knife menu. Both machine slots are previews.
//! The ingot stays in the player's inventory until the output transaction.
use mod_api::*;
use std::{sync::{LazyLock,Mutex,Arc},collections::HashMap};
use crate::{storage,terminal,tools};
pub const MENU:&str="ae2:quartz_knife";
const EDIT:&str="ae2:knife_text";
#[derive(Clone)]
struct Session {window:i32,slot:i32,metal:Option<i32>,name:String,dirty:bool}
static SESSIONS:LazyLock<Mutex<HashMap<u128,Session>>>=LazyLock::new(Default::default);
static TEXT:Mutex<String>=Mutex::new(String::new());
#[derive(PayloadCodec)]
struct Edit {name:String}
struct Menu;
pub fn register(r:&mut dyn Registrar){
    r.menu_part(MENU,Menu);
    r.payload_handlers().registrar("1").optional().play_to_server(PayloadId(EDIT.into()),Arc::new(Menu));
}
pub fn open(side:HostSide<'_>,e:&mut UseItemEvent<'_>)->Option<InteractionResult>{
    if let HostSide::Server(h)=side{
        let player=h.player(e.player)?;
        let slot=player.selected_slot(h)? as i32;
        let key=h.menu_keys().into_iter().find(|&k|k.id(h)==MENU)?;
        let window=player.open_mod_menu(h,key,Text::translate("gui.ae2.horizon.knife",vec![]),vec![],None,MenuReplace::CloseFirst).ok()??;
        SESSIONS.lock().unwrap().insert(e.player,Session{window,slot,metal:None,name:String::new(),dirty:true});
    }
    Some(InteractionResult::Consume)
}
fn input(h:&mut dyn ServerHost,p:u128,s:&Session)->Option<(ItemPlace,ItemStack)>{
    let place=ItemPlace::PlayerSlot{player:p,slot:s.metal?};
    let stack=place.stack(h)?;
    let tag=Identifier::parse("ae2:metal_ingots").ok()?;
    let metal=h.tags().key(&tag).and_then(|tag|h.tags().is_in_tag(stack.item(),tag))==Some(true);
    (metal||matches!(stack.item().id(h).as_str(),"minecraft:copper_ingot"|"minecraft:iron_ingot"|"minecraft:gold_ingot")).then_some((place,stack))
}
fn plate(h:&dyn Host,name:&str)->Option<ItemStack>{
    if name.trim().is_empty(){return None;}
    let mut item=storage::item_stack(h,"ae2:name_press",1)?;
    item.set_components([("minecraft:custom_name".into(),Tag::String(name.into()))].into()).ok()?;
    Some(item)
}
pub fn click(h:&mut dyn ServerHost,e:&MenuClickedEvent){
    let p=e.uuid;
    let Some(mut s)=SESSIONS.lock().unwrap().get(&p).filter(|s|s.window==e.window).cloned() else{return};
    if !matches!(e.mode,0|1){return;}
    if e.slot==0{s.metal=None;}
    else if let Some(slot)=terminal::player_slot(e.slot as usize,2){
        s.metal=Some(slot);
        if input(h,p,&s).is_none(){s.metal=None;}
    }else if e.slot==1{
        let Some((source,metal))=input(h,p,&s) else{return;};
        let Some(output)=plate(h,&s.name) else{return;};
        let hand=ItemPlace::PlayerSlot{player:p,slot:s.slot};
        let Some(mut knife)=hand.stack(h) else{return;};
        if !matches!(knife.item().id(h).as_str(),tools::CERTUS_KNIFE|tools::NETHER_KNIFE){return;}
        let Some(menu)=h.menu(p,e.window) else{return;};
        let _=h.transaction(|h,tx|{
            if source.extract(h,tx,&ItemResource::of(&metal),1)!=1{return Err(());}
            if let Some(damage)=tools::worn(knife.damage()){
                knife.set_damage(damage);
                if hand.exchange(h,tx,&ItemResource::of(&knife),1)!=1{return Err(());}
            }else if hand.extract(h,tx,&ItemResource::of(&knife),1)!=1{return Err(());}
            let r=ItemResource::of(&output);
            let moved=if e.mode==1{terminal::insert_inventory(h,tx,p,&r,1)}else{ItemPlace::PlayerCursor{menu}.insert(h,tx,&r,1)};
            if moved!=1{return Err(());}
            Ok(())
        });
    }
    s.dirty=true;
    SESSIONS.lock().unwrap().insert(p,s);
}
pub fn tick(h:&mut dyn ServerHost){
    let pending:Vec<_>=SESSIONS.lock().unwrap().iter_mut().filter(|(_,s)|s.dirty).map(|(&p,s)|{s.dirty=false;(p,s.clone())}).collect();
    for (p,s) in pending{
        let metal=input(h,p,&s).map(|(_,m)|m);
        let output=metal.as_ref().and_then(|_|plate(h,&s.name));
        let _=h.menu_set_items(p,s.window,vec![metal,output]);
    }
}
pub fn close(p:u128,window:i32){SESSIONS.lock().unwrap().retain(|&k,s|k!=p||s.window!=window);}
pub fn clear(){TEXT.lock().unwrap().clear();}
impl IPayloadHandler for Menu{
    fn handle(&self,body:PayloadBytes,ctx:&mut dyn IPayloadContext)->Result<(),PayloadHandleError>{
        if let (Ok(edit),Ok(player))=(decode_payload::<Edit>(&body.0),ctx.player())
            && edit.name.len()<=256 && !edit.name.chars().any(char::is_control)
            && let Some(s)=SESSIONS.lock().unwrap().get_mut(&player.uuid()){
            s.name=edit.name;s.dirty=true;
        }
        Ok(())
    }
}
fn send(h:&dyn ClientHost,name:String){
    if let Ok(b)=encode_payload(&Edit{name},512){let _=h.queue_payload_to_server(&PayloadId(EDIT.into()),PayloadBytes(b));}
}
pub fn typed(h:&dyn ClientHost,c:char){
    let mut name=TEXT.lock().unwrap();
    if !c.is_control()&&name.len()+c.len_utf8()<=256{name.push(c);send(h,name.clone());}
}
pub fn key(h:&dyn ClientHost,key:&str)->Flow{
    if key=="key.keyboard.escape"{return Flow::Continue;}
    if key=="key.keyboard.backspace"{let mut name=TEXT.lock().unwrap();name.pop();send(h,name.clone());}
    Flow::Cancel
}
#[mod_api::horizon_part]
impl MenuPart for Menu{
    fn menu_screen(&self,_:&dyn ClientHost,_:&mut MenuScreenEvent<'_>)->Option<Screen>{
        Some(Screen{width:176.,height:186.,inventory_x:8.,inventory_y:104.,own_background:true,own_labels:true,
            slots:vec![crate::screen_slot([94.,44.]),crate::screen_slot([134.,44.])],..Screen::default()})
    }
}
pub fn draw(h:&dyn ClientHost,d:&mut dyn DrawContext,s:&ScreenView<'_>){
    if s.menu!=Some(MENU){return;}
    let [x,y,_,_]=s.rect;
    let dark=crate::terminal_ui::tint().is_some();
    let ink=crate::terminal_ui::ink();
    crate::terminal_ui::window(d,[x,y,176.,186.]);
    crate::terminal_ui::inventory(d,x+8.,y+104.);
    d.sprite(if dark{"ae2:gui/quartz_knife_darkmode"}else{"ae2:gui/quartz_knife"},[0.,0.,106.,40.],[x+19.,y+23.,106.,40.],None);
    crate::terminal_ui::socket(d,x+94.,y+44.,false);
    crate::terminal_ui::socket(d,x+134.,y+44.,true);
    d.text(&h.translate("gui.ae2.horizon.knife").unwrap_or_default(),[x+8.,y+6.],ink,false);
    d.text(&h.translate("container.inventory").unwrap_or_default(),[x+8.,y+93.],ink,false);
    d.text(&h.translate("gui.ae2.horizon.knife_help").unwrap_or_default(),[x+8.,y+71.],ink,false);
    let mut text=TEXT.lock().unwrap().clone();
    text.push('_');
    while !text.is_empty() && d.text_width(&text)>87. {text.remove(0);}
    d.text(&text,[x+21.,y+26.],ink,false);
}
