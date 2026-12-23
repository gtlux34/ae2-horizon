use mod_api::*;
use std::sync::atomic::{AtomicUsize, Ordering};
const GUIDE:&str="ae2:guide";
const CHESTS:[&str;2]=["ae2:sky_stone_chest","ae2:smooth_sky_stone_chest"];
static PAGE:AtomicUsize=AtomicUsize::new(0);
const CHAPTERS:[&str;10]=["energy_cell","drive","crafting_terminal","cell_workbench","pattern_provider","import_bus","color_applicator","matter_cannon","name_press","memory_card"];

pub fn register(r:&mut dyn Registrar){
    let key=r.item_key(GUIDE);
    r.item_part(key,Manual);
    r.menu_part(GUIDE,Manual);
    for id in CHESTS {
        let block=r.block_key(id);
        let entity=r.block_entity_type(id).blocks(&[id]).build();
        // block_entity_part attaches Chest's BlockPart side to the block too: a second
        // block_part would attach it twice, which c666da0 refuses at startup.
        r.block_entity_part(&entity,Chest).expect("sky stone chest");
        r.menu_part(id,Chest);
        r.block_container(&block,ModContainer{slots:36,inputs:(0..36).collect(),outputs:(0..36).collect(),
            faces:std::array::from_fn(|_|(0..36).collect()),menu:Some(id.into()),..Default::default()});
    }
}
struct Chest;
#[mod_api::horizon_part]
impl BlockPart for Chest {
    fn state_for_placement(&self, level:&dyn LevelHost,e:&mut StateForPlacementEvent<'_>)->Option<Option<BlockState>>{
        let (dir,_)=crate::placement::drive_orientation(crate::placement::angles(e.context.source).0,0.);
        let side=crate::placement::face_name(dir);
        Some(Some(level.state_with_property(e.state,"facing",side)?))
    }
}
#[mod_api::horizon_part]
impl MenuPart for Chest{}
#[mod_api::horizon_part]
impl BlockEntityPart for Chest{
    fn screen(&self,_:&dyn Host,_:&mut ScreenEvent<'_>)->Option<Screen>{
        Some(Screen{width:176.,height:186.,inventory_x:8.,inventory_y:104.,own_background:true,
            slots:(0..36).map(|n|crate::screen_slot([8.+18.*(n%9) as f32,18.+18.*(n/9) as f32])).collect(),..Screen::default()})
    }
    fn screen_draw(&self,_:&dyn ClientHost,e:&mut ScreenDrawEvent<'_>){
        let [x,y]=e.origin;
        e.draw.fill([x,y,176.,186.],0xff252131);
        e.draw.fill([x+1.,y+1.,174.,184.],0xffd4cfdf);
        for row in [18.,36.,54.,72.,104.,122.,140.,162.]{
            for n in 0..9{
                let a=x+7.+n as f32*18.;
                e.draw.fill([a,y+row-1.,18.,18.],0xfff4efff);
                e.draw.fill([a,y+row-1.,17.,17.],0xff524d62);
                e.draw.fill([a+1.,y+row,16.,16.],0xff928ba2);
            }
        }
    }
}
struct Manual;
#[mod_api::horizon_part]
impl ItemPart for Manual{
    fn use_item(&self,side:HostSide<'_>,e:&mut UseItemEvent<'_>)->Option<InteractionResult>{
        if let HostSide::Server(host)=side{
            let key=host.menu_keys().into_iter().find(|&k|k.id(host)==GUIDE)?;
            host.player(e.player)?.open_mod_menu(host,key,Text::literal("Applied Energistics 2"),Vec::new(),None,MenuReplace::CloseFirst).ok()??;
        }
        Some(InteractionResult::Consume)
    }
}
#[mod_api::horizon_part]
impl MenuPart for Manual{
    fn menu_screen(&self,_:&dyn ClientHost,_:&mut MenuScreenEvent<'_>)->Option<Screen>{
        Some(Screen{width:304.,height:210.,inventory_y:2048.,slots:vec![crate::screen_slot([0.,2048.])],own_labels:true,own_background:true,..Screen::default()})
    }
}
fn label(h:&dyn ClientHost,i:usize,suffix:&str)->String{
    h.translate(&format!("gui.ae2.horizon.book.{i}.{suffix}")).unwrap_or_default()
}
pub fn draw(h:&dyn ClientHost,d:&mut dyn DrawContext,s:&ScreenView<'_>){
    if s.menu!=Some(GUIDE){return;}
    let [x,y,_,_]=s.rect;
    let index=PAGE.load(Ordering::Relaxed);
    d.fill([x,y,304.,210.],0xff191929);
    d.fill([x+2.,y+2.,300.,206.],0xff332e48);
    d.fill([x+106.,y+24.,196.,184.],0xfff4f1e7);
    d.text("Applied Energistics 2",[x+8.,y+8.],0xffe2d5ff,true);
    d.text(&format!("{} / 10",index+1),[x+256.,y+8.],0xffb7eaff,false);
    for (i,id) in CHAPTERS.iter().enumerate(){
        let top=y+25.+i as f32*18.;
        if index==i{d.fill([x+3.,top,103.,18.],0xff64538f);}
        if let Some(item)=crate::storage::item_stack(h,&format!("ae2:{id}"),1){
            d.item(item.item(),[x+5.,top+1.],16.);
        }
        d.text(&label(h,i,"title"),[x+24.,top+5.],0xffffffff,false);
    }
    d.text(&label(h,index,"title"),[x+114.,y+34.],0xff533881,false);
    d.fill([x+114.,y+47.,178.,1.],0xffb9aaca);
    let mut top=y+55.;
    let mut line=String::new();
    for word in label(h,index,"body").split_whitespace(){
        if !line.is_empty() && d.text_width(&format!("{line} {word}"))>178. {
            d.text(&line,[x+114.,top],0xff292333,false);top+=11.;line.clear();
        }
        if !line.is_empty(){line.push(' ');}
        line.push_str(word);
    }
    d.text(&line,[x+114.,top],0xff292333,false);
}
pub fn press(e:&ScreenMouseButtonPressedPreEvent<'_>)->bool{
    if e.screen.menu!=Some(GUIDE) || e.button!=0 {return false;}
    let [x,y,_,_]=e.screen.rect;
    let [mx,my]=e.screen.mouse;
    if (3.0..106.).contains(&(mx-x)) && (25.0..205.).contains(&(my-y)){
        PAGE.store(((my-y-25.)/18.) as usize,Ordering::Relaxed);
    }
    true
}
