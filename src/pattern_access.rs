use crate::{autocrafting, patterns, terminal};
use mod_api::*;
use mod_api::client::widgets::{Outcome, TextField, WidgetId, Widgets};
use std::{collections::HashMap, sync::{Arc, Mutex}};

pub(crate) const BLOCK: &str = "ae2:pattern_access_terminal";
const ROWS: usize = 3;
const COLUMNS: usize = 9;
const SLOTS: usize = ROWS * COLUMNS;
const HEIGHT: f32 = 222.0;
const QUERY: &str = "ae2:pattern_access_query";
const VIEW: &str = "ae2:pattern_access_view";
type Pos = [i32;3];

#[derive(Clone, Default, PayloadCodec)]
struct Query { mode:u8,window:i32, search:String, row:u16 }

#[derive(Clone, Default, PartialEq, Eq, PayloadCodec)]
struct View { mode:u8,window:i32, row:u16, last:u16, names:Vec<String> }

#[derive(Clone)]
struct Session { pinned:std::collections::BTreeSet<Pos>,cache:Arc<Mutex<HashMap<crate::core::AeKey,String>>>,window:i32, level:LevelRef, pos:Pos, query:Query, visible:Vec<ProviderRow>, view:View }

#[derive(Default)]
pub(crate) struct Access {
    sessions: Mutex<HashMap<u128, Session>>,
    pending: Mutex<HashMap<u128, Query>>,
    client: Mutex<Client>,
}

#[derive(Default)]
struct Client { view:Option<View>, field:Option<Field> }
struct Field { widgets:Widgets, id:WidgetId }

#[derive(Clone)]
struct ProviderRow { pos:Pos, slots:Vec<u32>, name:String }

fn pages(pos:Pos, name:&str, slots:&[u32])->Vec<ProviderRow>{
    slots.chunks(COLUMNS).enumerate().map(|(n,chunk)| ProviderRow {
        pos, slots:chunk.to_vec(), name:if slots.len()>COLUMNS {format!("{} · {name}",n+1)} else {name.into()}
    }).collect()
}

#[test]
fn sparse_slots_and_page_boundaries(){
    let rows=pages([0;3],"Test",&[2,5,12]);
    assert_eq!(rows[0].slots,[2,5,12]);
    assert!(rows[0].slots.get(3).is_none());
    let slots:Vec<_>=(0..29).step_by(2).collect();
    let rows=pages([1;3],"Test",&slots);
    assert_eq!(rows.len(),2);
    assert_eq!(rows[1].slots[0],18);
    assert_eq!(rows.into_iter().flat_map(|r|r.slots).collect::<Vec<_>>(),slots);
}

impl Access {
    pub(crate) fn register(self:&Arc<Self>,registrar:&mut dyn Registrar) {
        let key=registrar.block_key(BLOCK);
        registrar.block_part(key, AccessBlock(self.clone()));
        registrar.menu_part(BLOCK,AccessScreen);
        registrar.payload_handlers().registrar("1").optional()
            .play_to_server(PayloadId(QUERY.into()),Arc::new(QueryHandler(self.clone())))
            .play_to_client(PayloadId(VIEW.into()),Some(Arc::new(ViewHandler(self.clone()))));
    }

    pub(crate) fn open(&self,host:&mut dyn ServerHost,click:&BlockClick<'_>)->Option<InteractionResult> {
        if click.hand!=Hand::Main { return None; }
        let player=host.player(click.player)?;
        let level=player.level(host)?;
        let key=host.menu_keys().into_iter().find(|&key|key.id(host)==BLOCK)?;
        let window=player.open_mod_menu(host,key,Text::translate("block.ae2.pattern_access_terminal",Vec::new()),Vec::new(),Some(click.pos),MenuReplace::CloseFirst).ok()??;
        let session=Session { pinned:Default::default(),cache:Default::default(),window,level,pos:click.pos,query:Query { window,..Query::default() },visible:Vec::new(),view:View::default() };
        self.sync(host,click.player,session,true);
        Some(crate::swing_and_consume(host,click.player,click.hand))
    }

    pub(crate) fn close(&self,uuid:u128,window:i32) {
        self.sessions.lock().unwrap().retain(|&id,session|id!=uuid || session.window!=window);
        self.pending.lock().unwrap().remove(&uuid);
    }

    pub(crate) fn screen_closed(&self) { *self.client.lock().unwrap()=Client::default(); }

    fn sync(&self,host:&mut dyn ServerHost,uuid:u128,mut session:Session,force:bool) {
        let mut providers=crate::cables::access(host,session.level,session.pos,BLOCK).map_or_else(Vec::new,|network|network.providers);
        let search=session.query.search.trim().to_lowercase();
        let mut rows=Vec::new();
        providers.sort_unstable();
        providers.dedup();
        session.pinned.retain(|p|providers.binary_search(p).is_ok());
        let mut cache=session.cache.lock().unwrap();
        if cache.len()>8192{cache.clear();}
        for pos in providers {
            let Some(entity)=host.block_entity(session.level,pos) else{continue;};
            if session.query.mode!=2 && entity.data(host).is_some_and(|d|crate::provider::hidden(&d)){
                session.pinned.remove(&pos);
                continue;
            }
            let name=provider_name(host,session.level,pos);
            let slots=autocrafting::provider_slots(host,session.level,pos);
            if session.query.mode==1 && !session.pinned.contains(&pos){
                if !slots.iter().any(|&slot| matches!(entity.item_slot(host,slot),Ok(None))){continue;}
                session.pinned.insert(pos);
            }
            for page in pages(pos,&name,&slots) {
                if search.is_empty() || name.to_lowercase().contains(&search)
                    || page.slots.iter().any(|&slot| {
                        let Some(stack)=entity.item_slot(host,slot).ok().flatten() else{return false};
                        let Some(key)=crate::storage::key_for_stack(host,&stack) else{return false};
                        matches_cached(&mut cache,key,&search,||{
                            let Some(layout)=patterns::layout(host,&stack) else{return String::new()};
                            let mut text=layout.recipe.to_lowercase();
                            for stack in layout.outputs.iter().chain(&layout.grid).flatten(){
                                let id=stack.item().id(host);
                                text.push(' ');
                                text.push_str(&id.replace('_'," "));
                                text.push(' ');
                                text.push_str(&crate::terminal_view::default_name(&id,|k|host.translate(k)).to_lowercase());
                            }
                            text
                        })
                    }) { rows.push((name.clone(),page)); }
            }
        }
        drop(cache);
        rows.sort_by(|a,b|a.0.cmp(&b.0).then(a.1.pos.cmp(&b.1.pos)));
        let last=rows.len().saturating_sub(ROWS).min(u16::MAX as usize) as u16;
        session.query.row=session.query.row.min(last);
        session.visible=rows.into_iter().map(|(_,page)|page).skip(usize::from(session.query.row)).take(ROWS).collect();
        let view=View { mode:session.query.mode,window:session.window,row:session.query.row,last,names:session.visible.iter().map(|page|page.name.clone()).collect() };
        let mut slots=vec![None;SLOTS];
        for (row,page) in session.visible.iter().enumerate() {
            if let Some(entity)=host.block_entity(session.level,page.pos) {
                for (column,&slot) in page.slots.iter().enumerate() { slots[row*COLUMNS+column]=entity.item_slot(host,slot).ok().flatten(); }
            }
        }
        let _=host.menu_set_items(uuid,session.window,slots);
        if force || view!=session.view {
            if let Some(player)=host.player(uuid) && let Ok(bytes)=encode_payload(&view,8192) {
                let _=player.send_payload(host,&PayloadId(VIEW.into()),PayloadBytes(bytes));
            }
        }
        session.view=view;
        self.sessions.lock().unwrap().insert(uuid,session);
    }

    pub(crate) fn refresh(&self,host:&mut dyn ServerHost,level:LevelRef) {
        let periodic=level.game_time(host).unwrap_or(0)%10==0;
        let sessions:Vec<_>=self.sessions.lock().unwrap().iter().filter(|(_,s)|s.level==level).map(|(&uuid,s)|(uuid,s.clone())).collect();
        for (uuid,mut session) in sessions {
            let query=self.pending.lock().unwrap().remove(&uuid).filter(|query|query.window==session.window);
            if !periodic && query.is_none() { continue; }
            if !terminal::in_reach(host,uuid,level,session.pos,BLOCK) { host.close_menu(uuid);self.close(uuid,session.window);continue; }
            if let Some(query)=query { if session.query.mode!=query.mode {session.pinned.clear();} session.query=query; }
            self.sync(host,uuid,session,false);
        }
    }

    pub(crate) fn click(&self,host:&mut dyn ServerHost,event:&MenuClickedEvent) {
        let Some(session)=self.sessions.lock().unwrap().get(&event.uuid).cloned().filter(|s|s.window==event.window) else { return; };
        if !terminal::in_reach(host,event.uuid,session.level,session.pos,BLOCK) { host.close_menu(event.uuid);return; }
        let Some(menu)=host.menu(event.uuid,event.window) else { return; };
        let Ok(index)=usize::try_from(event.slot) else { return; };
        let cursor=ItemPlace::PlayerCursor { menu };
        let Some(network)=crate::cables::access(host,session.level,session.pos,BLOCK) else { return; };
        if index<SLOTS {
            let Some(page)=session.visible.get(index/COLUMNS).filter(|p|network.providers.contains(&p.pos)) else { return; };
            let pos=page.pos;
            let Some(entity)=host.block_entity(session.level,pos) else { return; };
            let Some(&slot)=page.slots.get(index%COLUMNS) else{return;};
            if session.query.mode!=2 && entity.data(host).is_some_and(|d|crate::provider::hidden(&d)){return;}
            if !autocrafting::provider_slots(host,session.level,pos).contains(&slot){return;}
            if event.mode==1 {
                if let Ok(Some(stack))=entity.item_slot(host,slot) {
                    let change=host.transaction(|host,tx|{
                        if terminal::insert_inventory(host,tx,event.uuid,&ItemResource::of(&stack),stack.count())==stack.count()
                            && entity.set_item_slot(host,tx,slot,None)==Ok(true) { Ok(vec![entity]) } else { Err(()) }
                    });
                    terminal::mark_changed(host,change);
                }
            } else if event.mode==0 && matches!(event.button,0|1) {
                if cursor.stack(host).is_none() {
                    terminal::take_single_block_slot(host,&cursor,entity,slot);
                } else if cursor.stack(host).is_some_and(|stack|patterns::layout(host,&stack).is_some()) {
                    terminal::put_single_block_slot(host,&cursor,entity,slot,true);
                }
            }
        } else if let Some(slot)=terminal::player_slot(index,SLOTS) {
            let source=ItemPlace::PlayerSlot { player:event.uuid,slot };
            if event.mode==1 {
                if source.stack(host).is_some_and(|stack|patterns::layout(host,&stack).is_some()) {
                    'providers:for page in &session.visible {
                        let pos=page.pos;
                        if !network.providers.contains(&pos) { continue; }
                        let Some(entity)=host.block_entity(session.level,pos) else {continue;};
                        if session.query.mode!=2 && entity.data(host).is_some_and(|d|crate::provider::hidden(&d)){continue;}
                        let valid=autocrafting::provider_slots(host,session.level,pos);
                        for &slot in page.slots.iter().filter(|n|valid.contains(n)) {
                            if terminal::put_single_block_slot(host,&source,entity,slot,false) { break 'providers; }
                        }
                    }
                }
            } else if event.mode==0 && matches!(event.button,0|1) { terminal::inventory_click(host,&source,&cursor,event.button==1); }
        }
        self.sync(host,event.uuid,session,true);
    }

    pub(crate) fn background(&self,host:&dyn ClientHost,draw:&mut dyn DrawContext,screen:&ScreenView<'_>) {
        if screen.menu!=Some(BLOCK) { return; }
        let [x,y,_,_]=screen.rect;
        let mut client=self.client.lock().unwrap();
        let filter=client.view.as_ref().map_or(0,|v|v.mode);
        let names=client.view.as_ref().map_or_else(Vec::new,|view|view.names.clone());
        let mut field=client.field.take().unwrap_or_else(||{
            let mut widgets=Widgets::new();
            let mut input=TextField::new([x+105.0,y+5.0,64.0,12.0],80);
            input.bordered=false;
            input.text_color=0xffeeeeee;
            input.message="Search".into();
            let id=widgets.add_text_field(input);
            Field { widgets,id }
        });
        draw.sprite("ae2:gui/pattern_access",[0.0,0.0,195.0,222.0],[x,y,195.0,222.0],crate::terminal_ui::tint());
        let title=host.translate(&format!("gui.ae2.horizon.providers_{filter}")).unwrap_or_default();
        crate::terminal_ui::dialog_button(draw,[x+5.,y+2.,96.,16.],&title,screen.mouse);
        for row in 0..ROWS {
            if let Some(name)=names.get(row) {
                let label: String=name.chars().take(28).collect();
                draw.text(&label,[x+9.0,y+22.0+row as f32*36.0],crate::terminal_ui::ink(),false);
            }
        }
        draw.text(&host.translate("container.inventory").unwrap_or_else(||"Inventory".into()),[x+8.0,y+HEIGHT-95.0],crate::terminal_ui::ink(),false);
        draw.sprite("ae2:gui/ae2_text_field",[0.0,24.0,65.0,12.0],[x+104.0,y+4.0,65.0,12.0],None);

        let fraction=client.view.as_ref().map_or(0.0,|view|f32::from(view.row)/f32::from(view.last.max(1)));
        draw.fill([x+176.0,y+18.0+fraction*93.0,8.0,13.0],0xff71758f);

        if let Some(input)=field.widgets.text_field_mut(field.id) {
            input.rect=[x+107.0,y+6.0,61.0,10.0];
            input.suggestion=None;
        }
        let _=field.widgets.draw(draw,host,screen.mouse);
        client.field=Some(field);
    }

    fn send(host:&dyn ClientHost,view:&View,search:&str,row:u16) {
        let query=Query { mode:view.mode,window:view.window,search:search.to_owned(),row };
        if let Ok(bytes)=encode_payload(&query,1024) {
            let _=host.queue_payload_to_server(&PayloadId(QUERY.into()),PayloadBytes(bytes));
        }
    }

    pub(crate) fn press(&self,host:&dyn ClientHost,event:&ScreenMouseButtonPressedPreEvent<'_>)->Flow {
        if event.screen.menu!=Some(BLOCK) { return Flow::Continue; }
        let mut client=self.client.lock().unwrap();
        let Some(view)=client.view.clone() else { return Flow::Continue; };
        let Some(field)=client.field.as_mut() else { return Flow::Continue; };
        let [x,y,_,_]=event.screen.rect;
        let [mx,my]=event.screen.mouse;
        if (x+5.0..x+101.0).contains(&mx) && (y+2.0..y+18.0).contains(&my){
            let mut next=view;
            next.mode=(next.mode+if event.button==1{2}else{1})%3;
            Self::send(host,&next,field.widgets.text_field(field.id).map_or("",TextField::value),0);
            return Flow::Cancel;
        }
        if (x+175.0..x+187.0).contains(&mx) && (y+18.0..y+125.0).contains(&my) {
            let row=(((my-y-25.0)/93.0).clamp(0.0,1.0)*f32::from(view.last)).round() as u16;
            Self::send(host,&view,field.widgets.text_field(field.id).map_or("",TextField::value),row);
            return Flow::Cancel;
        }
        if (x+104.0..x+169.0).contains(&mx) && (y+4.0..y+16.0).contains(&my) {
            if event.button==1 {
                if let Some(input)=field.widgets.text_field_mut(field.id) {input.set_value("");}
                field.widgets.set_focus(host,Some(field.id));
                Self::send(host,&view,"",0);
                return Flow::Cancel;
            }
            let _=field.widgets.mouse_pressed(host,event.screen.mouse,event.button,event.modifiers);
            field.widgets.set_focus(host,Some(field.id));
            return Flow::Cancel;
        }
        field.widgets.set_focus(host,None);
        Flow::Continue
    }

    pub(crate) fn wheel(&self,host:&dyn ClientHost,event:&ScreenMouseScrolledPreEvent<'_>)->Flow {
        if event.screen.menu!=Some(BLOCK) { return Flow::Continue; }
        let client=self.client.lock().unwrap();
        let (Some(view),Some(field))=(&client.view,&client.field) else { return Flow::Continue; };
        let row=if event.scroll[1]>0.0 { view.row.saturating_sub(1) } else { view.row.saturating_add(1).min(view.last) };
        Self::send(host,view,field.widgets.text_field(field.id).map_or("",TextField::value),row);
        Flow::Cancel
    }
    pub(crate) fn key(&self,host:&dyn ClientHost,event:&ScreenKeyPressedPreEvent<'_>)->Flow {
        if event.screen.menu!=Some(BLOCK) { return Flow::Continue; }
        if event.key=="key.keyboard.escape" {
            let mut client=self.client.lock().unwrap();
            if let Some(field)=client.field.as_mut() && field.widgets.focused()==Some(field.id) {
                field.widgets.set_focus(host,None);
                return Flow::Cancel;
            }
        }
        let modifiers=event.modifiers|if host.modifiers().control(){2}else{0};
        self.edit(host,|widgets|widgets.key_pressed(host,event.key,modifiers))
    }
    pub(crate) fn typed(&self,host:&dyn ClientHost,event:&ScreenCharTypedPreEvent<'_>)->Flow {
        if event.screen.menu!=Some(BLOCK) { return Flow::Continue; }
        self.edit(host,|widgets|widgets.char_typed(host,event.c))
    }
    fn edit(&self,host:&dyn ClientHost,change:impl FnOnce(&mut Widgets)->Outcome)->Flow {
        let mut client=self.client.lock().unwrap();
        let Some(view)=client.view.clone() else { return Flow::Continue; };
        let Some(field)=client.field.as_mut() else { return Flow::Continue; };
        if field.widgets.focused()!=Some(field.id) { return Flow::Continue; }
        let before=field.widgets.text_field(field.id).map_or("",TextField::value).to_owned();
        match change(&mut field.widgets) {
            Outcome::Submitted(_)=>field.widgets.set_focus(host,None),
            _=>{},
        }
        let after=field.widgets.text_field(field.id).map_or("",TextField::value);
        if before!=after {Self::send(host,&view,after,0);}
        Flow::Cancel
    }
}

fn provider_name(host:&dyn Host,level:LevelRef,pos:Pos)->String {
    if let Some(entity)=host.block_entity(level,pos) && let Some(data)=entity.data(host)
        && let Some(Tag::String(name))=data.get(&"CustomName".into()) && let Ok(name)=name.to_string() { return name; }
    Direction::ALL.into_iter().find_map(|side|{
        let block=level.block(host,autocrafting::neighbor(pos,side))?;
        let id=block.id(host);
        (id==autocrafting::ASSEMBLER).then(||"Molecular Assembler".into())
    }).unwrap_or_else(||format!("Pattern Provider ({}, {}, {})",pos[0],pos[1],pos[2]))
}

struct QueryHandler(Arc<Access>);
impl IPayloadHandler for QueryHandler {
    fn handle(&self,body:PayloadBytes,context:&mut dyn IPayloadContext)->Result<(),PayloadHandleError> {
        if let (Ok(query),Ok(player))=(decode_payload::<Query>(&body.0),context.player()) && query.mode<=2 && query.search.encode_utf16().count()<=80 {
            let uuid=player.uuid();
            if self.0.sessions.lock().unwrap().get(&uuid).is_some_and(|session|session.window==query.window) {
                self.0.pending.lock().unwrap().insert(uuid,query);
            }
        }
        Ok(())
    }
}
struct ViewHandler(Arc<Access>);
impl IPayloadHandler for ViewHandler {
    fn handle(&self,body:PayloadBytes,_:&mut dyn IPayloadContext)->Result<(),PayloadHandleError> {
        if let Ok(view)=decode_payload::<View>(&body.0) { self.0.client.lock().unwrap().view=Some(view); }
        Ok(())
    }
}

struct AccessBlock(Arc<Access>);
#[mod_api::horizon_part]
impl BlockPart for AccessBlock {
    fn state_for_placement(&self,level:&dyn LevelHost,event:&mut StateForPlacementEvent<'_>)->Option<Option<BlockState>> {
        Some(Some(level.state_with_property(event.state,"facing",crate::placement::face_name(event.context.face))?))
    }
    fn use_item_on(&self,host:&mut dyn ServerHost,event:&mut UseItemOnEvent<'_>)->Option<InteractionResult> { self.0.open(host,event.click) }
    fn use_without_item(&self,host:&mut dyn ServerHost,event:&mut UseWithoutItemEvent<'_>)->Option<InteractionResult> { self.0.open(host,event.click) }
}
struct AccessScreen;
#[mod_api::horizon_part]
impl MenuPart for AccessScreen {
    fn menu_screen(&self,_:&dyn ClientHost,_:&mut MenuScreenEvent<'_>)->Option<Screen> {
        Some(Screen { width:176.0,height:HEIGHT,slots:(0..SLOTS).map(|i|crate::screen_slot([8.0+(i%COLUMNS) as f32*18.0,36.0+(i/COLUMNS) as f32*36.0])).collect(),
            inventory_y:HEIGHT-84.0,inventory_x:8.0,own_background:true,own_labels:true,..Screen::default() })
    }
}

fn matches_cached(cache:&mut HashMap<crate::core::AeKey,String>,key:crate::core::AeKey,search:&str,decode:impl FnOnce()->String)->bool{
    cache.entry(key).or_insert_with(decode).contains(search)
}
#[test]
fn repeated_search_decodes_once_per_pattern_per_session(){
    for providers in [10,100,500]{
        let mut cache=HashMap::new();
        let mut decoded=0;
        for term in ["b","ba","barra","ferro"]{
            for i in 0..providers*9{
                let key=crate::core::AeKey::item("ae2:processing_pattern",&format!("pattern-{i}"),0,0);
                assert!(matches_cached(&mut cache,key,term,||{decoded+=1;"barra de ferro".into()}));
            }
        }
        assert_eq!(decoded,providers*9);
    }
}
