use crate::{buses::Buses, interface::Interfaces, terminal_ui};
use mod_api::client::widgets::{TextField,WidgetId,Widgets};
use mod_api::*;
use std::sync::{Arc,Mutex};

const OPEN:&str="ae2:number_open";
const EDIT:&str="ae2:number_edit";

#[derive(Clone,PayloadCodec)]
pub(crate) struct Number {
    pub window:i32,
    pub slot:i32,
    pub value:i32,
    pub min:i32,
    pub max:i32,
    pub kind:u8,
    pub item:String,
    pub fluid:bool,
}
#[derive(Clone,Copy,PayloadCodec)]
struct Edit {window:i32,slot:i32,value:i32,kind:u8}

#[derive(Default)]
pub(crate) struct Numbers {
    pending:Mutex<Option<Number>>,
    dialog:Mutex<Option<Dialog>>,
    edits:Mutex<Vec<(u128,Edit)>>,
}

struct Dialog {number:Number,widgets:Widgets,field:WidgetId,invalid:bool}

impl Numbers {
    pub fn register(self:&Arc<Self>,r:&mut dyn Registrar){
        r.payload_handlers().registrar("1").optional()
            .play_to_server(PayloadId(EDIT.into()),Arc::new(EditHandler(self.clone())))
            .play_to_client(PayloadId(OPEN.into()),Some(Arc::new(OpenHandler(self.clone()))));
    }
    pub fn tick(&self,host:&mut dyn ServerHost,buses:&Buses,interfaces:&Interfaces,patterns:&crate::pattern_terminal::PatternTerminals){
        let edits=std::mem::take(&mut *self.edits.lock().unwrap());
        for (player,edit) in edits {
            match edit.kind {
                0=>buses.set_priority(host,player,edit.window,edit.value),
                1|2=>interfaces.set_number(host,player,edit.window,edit.slot,edit.value),
                4|5=>crate::devices::set_number(host,player,edit.window,edit.kind,edit.value),
                3=>patterns.set_number(host,player,edit.window,edit.slot,edit.value),
                _=>{}
            }
        }
    }
    pub fn close(&self){self.pending.lock().unwrap().take();self.dialog.lock().unwrap().take();}
    pub fn active(&self)->bool{self.dialog.lock().unwrap().is_some()}
    pub fn render(&self,host:&dyn ClientHost,event:&mut ScreenRenderPreEvent<'_>)->Flow{
        let mut dialog=self.dialog.lock().unwrap();
        if let Some(number)=self.pending.lock().unwrap().take(){
            if matches!(event.screen.menu,Some(crate::DRIVE|crate::devices::CHEST|crate::devices::EMITTER|crate::devices::ENERGY|crate::buses::STORAGE|crate::interface::BLOCK|crate::interface::FLAT|crate::pattern_terminal::BLOCK|crate::pattern_terminal::COMPACT|crate::pattern_terminal::TALL)){
                let mut widgets=Widgets::new();
                let mut input=TextField::new([0.0,0.0,66.0,12.0],24);
                input.bordered=false;
                input.text_color=0xffeeeeee;
                input.set_value(&number.value.to_string());
                input.edit.select_all();
                let field=widgets.add_text_field(input);
                widgets.set_focus(host,Some(field));
                *dialog=Some(Dialog{number,widgets,field,invalid:false});
            }
        }
        let Some(dialog)=dialog.as_mut() else{return Flow::Continue;};
        dialog.draw(host,event.draw,event.screen);
        Flow::Cancel
    }
    pub fn press(&self,host:&dyn ClientHost,event:&ScreenMouseButtonPressedPreEvent<'_>)->Flow{
        let mut dialog=self.dialog.lock().unwrap();
        let Some(d)=dialog.as_mut() else{return Flow::Continue;};
        if event.button!=0{return Flow::Cancel;}
        let [x,y]=d.origin(event.screen);
        let point=event.screen.mouse;
        if inside([x+152.0,y-5.0,20.0,20.0],point){
            if matches!(d.number.kind,2|3|5) || d.submit(host){*dialog=None;}
        }else if matches!(d.number.kind,2|3|5) && inside([x+120.0,y+51.0,38.0,20.0],point){
            if d.submit(host){*dialog=None;}
        }else if let Some((_,_,change))=d.buttons(event.screen).into_iter().find(|(rect,_,_)|inside(*rect,point)){
            let value=i64::from(d.value().unwrap_or(d.number.value))+change;
            let value=value.clamp(i64::from(d.number.min),i64::from(d.number.max));
            if let Some(field)=d.widgets.text_field_mut(d.field){field.set_value(&value.to_string());}
            d.invalid=false;
        }else{
            d.widgets.mouse_pressed(host,point,event.button,event.modifiers);
        }
        Flow::Cancel
    }
    pub fn key(&self,host:&dyn ClientHost,event:&ScreenKeyPressedPreEvent<'_>)->Flow{
        let mut dialog=self.dialog.lock().unwrap();
        let Some(d)=dialog.as_mut() else{return Flow::Continue;};
        match event.key{
            "key.keyboard.escape"=>*dialog=None,
            "key.keyboard.enter"|"key.keyboard.keypad.enter"=>if d.submit(host){*dialog=None;},
            _=>{d.widgets.key_pressed(host,event.key,event.modifiers);d.invalid=false;}
        }
        Flow::Cancel
    }
    pub fn typed(&self,host:&dyn ClientHost,event:&ScreenCharTypedPreEvent<'_>)->Flow{
        let mut dialog=self.dialog.lock().unwrap();
        let Some(d)=dialog.as_mut() else{return Flow::Continue;};
        d.widgets.char_typed(host,event.c);
        d.invalid=false;
        Flow::Cancel
    }
}

impl Dialog{
    fn value(&self)->Option<i32>{self.widgets.text_field(self.field)?.value().trim().parse().ok()}
    fn submit(&mut self,host:&dyn ClientHost)->bool{
        let Some(value)=self.value().filter(|v|(*v>=self.number.min)&&(*v<=self.number.max)) else{self.invalid=true;return false;};
        let edit=Edit{window:self.number.window,slot:self.number.slot,value,kind:self.number.kind};
        encode_payload(&edit,64).ok().is_some_and(|body|host.queue_payload_to_server(&PayloadId(EDIT.into()),PayloadBytes(body)).is_ok())
    }
    fn origin(&self,screen:&ScreenView<'_>)->[f32;2]{
        let height=if matches!(self.number.kind,2|3|5){107.0}else{125.0};
        [screen.rect[0]+(screen.rect[2]-176.0)/2.0,screen.rect[1]+(screen.rect[3]-height)/2.0]
    }
    fn buttons(&self,screen:&ScreenView<'_>)->[([f32;4],&'static str,i64);8]{
        let [x,y]=self.origin(screen);
        std::array::from_fn(|i|{
            let (label,change)=[("+1",1),("+10",10),("+100",100),("+1000",1000),("-1",-1),("-10",-10),("-100",-100),("-1000",-1000)][i];
            let (left,w)=[(20.0,22.0),(48.0,28.0),(82.0,32.0),(120.0,38.0)][i%4];
            ([x+left,y+if i<4{30.0}else{74.0},w,20.0],label,change)
        })
    }
    fn draw(&mut self,host:&dyn ClientHost,draw:&mut dyn DrawContext,screen:&ScreenView<'_>){
        let [x,y]=self.origin(screen);
        let stock=matches!(self.number.kind,2|3|5);
        let height=if stock{107.0}else{125.0};
        let [w,h]=draw.size();
        draw.fill([0.0,0.0,w,h],0x90000000);
        draw.sprite(if stock{"ae2:gui/craft_amt"}else{"ae2:gui/priority"},[0.0,0.0,176.0,height],[x,y,176.0,height],None);
        let title=if stock{if self.number.fluid{host.translate("gui.ae2.horizon.fluid_amount").unwrap_or_else(||"Select Amount (mB)".into())}else{host.translate("gui.ae2.SelectAmount").unwrap_or_else(||"Select Amount".into())}}else{host.translate("gui.ae2.Priority").unwrap_or_else(||"Priority".into())};
        draw.text(&title,[x+8.0,y+6.0],0xff404040,false);
        terminal_ui::modal_icon(draw,[x-18.0,y+2.0],[176.0,0.0]);
        terminal_ui::modal_icon(draw,[x+152.0,y-5.0],[96.0,16.0]);
        for (rect,label,_) in self.buttons(screen){terminal_ui::dialog_button(draw,rect,label,screen.mouse);}
        if stock{
            if let Ok(id)=Identifier::parse(&self.number.item) && let Some(item)=host.item_key(&id){draw.item(item,[x+23.0,y+53.0],16.0);}
            terminal_ui::dialog_button(draw,[x+120.0,y+51.0,38.0,20.0],&host.translate("gui.ae2.Save").unwrap_or_else(||"Save".into()),screen.mouse);
        }else{
            for (key,top) in [("gui.ae2.PriorityInsertionHint",98.0),("gui.ae2.PriorityExtractionHint",110.0)]{
                if let Some(label)=host.translate(key){draw.text(&label,[x+8.0,y+top],0xff404040,false);}
            }
        }
        let (left,width)=if stock{(48.0,66.0)}else{(60.0,61.0)};
        draw.sprite("ae2:gui/ae2_text_field",[0.0,24.0,66.0,12.0],[x+left,y+55.0,width,12.0],None);
        if let Some(field)=self.widgets.text_field_mut(self.field){field.rect=[x+left+2.0,y+57.0,width-4.0,10.0];}
        let _=self.widgets.draw(draw,host,screen.mouse);
        if self.invalid{draw.text("Invalid amount",[x+20.0,y+18.0],0xffa11e26,false);}
    }
}
fn inside([x,y,w,h]:[f32;4],[px,py]:[f32;2])->bool{px>=x&&py>=y&&px<x+w&&py<y+h}

pub(crate) fn open(host:&mut dyn ServerHost,uuid:u128,number:Number){
    if let Some(player)=host.player(uuid) && let Ok(body)=encode_payload(&number,1024){let _=player.send_payload(host,&PayloadId(OPEN.into()),PayloadBytes(body));}
}
struct OpenHandler(Arc<Numbers>);
impl IPayloadHandler for OpenHandler{
    fn handle(&self,body:PayloadBytes,_:&mut dyn IPayloadContext)->Result<(),PayloadHandleError>{
        if let Ok(number)=decode_payload::<Number>(&body.0){*self.0.pending.lock().unwrap()=Some(number);}
        Ok(())
    }
}
struct EditHandler(Arc<Numbers>);
impl IPayloadHandler for EditHandler{
    fn handle(&self,body:PayloadBytes,context:&mut dyn IPayloadContext)->Result<(),PayloadHandleError>{
        if let (Ok(edit),Ok(player))=(decode_payload::<Edit>(&body.0),context.player()){
            let mut edits=self.0.edits.lock().unwrap();
            if edits.len()<512{edits.push((player.uuid(),edit));}
        }
        Ok(())
    }
}
