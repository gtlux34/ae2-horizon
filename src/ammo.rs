use mod_api::*;
use crate::{storage,wireless,smart_cables,upgrades::Card,core::{Actionable,CellType,KeyType,KeyCounter}};
pub const PAINTER:&str="ae2:color_applicator";
pub const CANNON:&str="ae2:matter_cannon";
const PICK:&str="ae2_ink";
const CHARGE:&str="ae2_battery";

pub fn register(r:&mut dyn Registrar){
    for id in ["ae2:matter_cannon","ae2:transform"]{
        r.register_recipe_type(id);
        r.register_raw_recipe_serializer(id,id);
    }
    for id in [PAINTER,CANNON] {
        let item=r.item_key(id);
        r.item_part(item,Tool(id));
    }
}
pub fn kind(id:&str)->Option<CellType>{
    let (total_bytes,bytes_per_type,total_types)=match id { PAINTER=>(2048,32,27),CANNON=>(512,8,1),_=>return None };
    Some(CellType{key_type:KeyType::Items,total_bytes,bytes_per_type,total_types,idle_drain:0.,storable_in_storage_cell:true})
}
pub fn slots(id:&str)->usize{match id{PAINTER=>2,CANNON=>4,crate::storage::CREATIVE=>0,_=>0}}
pub fn limit(id:&str,c:Card)->usize{
    match (id,c){
        (CANNON|PAINTER,Card::Energy)=>2,
        (CANNON|PAINTER,Card::Void)|(PAINTER,Card::Equal)|(CANNON,Card::Fuzzy|Card::Inverter)=>1,
        (CANNON,Card::Speed)=>4,_=>0
    }
}
pub fn battery(id:&str)->Option<wireless::Battery>{
    Some(wireless::Battery{base:match id{PAINTER=>20_000,CANNON=>200_000,_=>return None},per_card:8})
}
pub(crate) fn paint(id:&str)->Option<&str>{
    let name=id.strip_prefix("ae2:").and_then(|s|s.strip_suffix("_lumen_paint_ball").or_else(||s.strip_suffix("_paint_ball")))
        .or_else(||id.strip_prefix("minecraft:")?.strip_suffix("_dye"))?;
    smart_cables::COLORS.contains(&name).then_some(name)
}
const KIND:&str="ae2:matter_cannon";
static WEIGHTS:std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String,f32>>>=
    std::sync::LazyLock::new(Default::default);
fn valid_weight(n:f64)->bool{n.is_finite()&&n>0.&&n<=1_000_000.}
pub(crate) fn load_weights(h:&dyn Host){
    let mut weights=std::collections::HashMap::new();
    let tags=h.tags();
    let recipes=h.recipes_of_type(KIND);
    for r in recipes.iter(){
        let Some(w)=r.json.get("weight").and_then(|x|x.as_f64()).filter(|&n|valid_weight(n)) else{continue;};
        let Some(ammo)=r.json.get("ammo").and_then(|v|v.as_str()) else{continue;};
        if let Some(tag)=ammo.strip_prefix('#'){
            if let Some(items)=Identifier::parse(tag).ok().and_then(|id|tags.key(&id)).and_then(|k|tags.items(k)){
                for item in items { weights.insert(item.id(h),w as f32); }
            }
            if let Some(metal @ ("iron"|"gold"|"copper"))=tag.strip_prefix("c:nuggets/"){
                weights.insert(format!("minecraft:{metal}_nugget"),w as f32);
            }
        }else if storage::item_stack(h,ammo,1).is_some(){weights.insert(ammo.to_owned(),w as f32);}
    }
    *WEIGHTS.lock().unwrap()=weights;
}
fn weight(id:&str)->f32{WEIGHTS.lock().unwrap().get(id).copied().unwrap_or_default()}
#[test]
fn invalid_weights_are_rejected(){
    assert!(valid_weight(55.845));
    for n in [0.,-1.,f64::INFINITY,f64::NAN]{assert!(!valid_weight(n));}
}
pub fn accepts(id:&str,ammo:&str)->bool{
    match id {PAINTER=>paint(ammo).is_some(),
        CANNON=>weight(ammo)>0. || (ammo.starts_with("ae2:")&&paint(ammo).is_some()),_=>true}
}
fn save(h:&mut dyn ServerHost,p:u128,tool:&ItemStack,ammo:Option<(&ItemPlace,&ItemStack,u32)>)->bool{
    let Some(hand)=crate::selected_place(h,p) else{return false;};
    h.transaction(|h,tx|{
        if let Some((source,s,n))=ammo && source.extract(h,tx,&ItemResource::of(s),n)!=n{return Err(());}
        if hand.exchange(h,tx,&ItemResource::of(tool),1)!=1{return Err(());}
        Ok(())
    }).is_ok()
}
fn hint(h:&mut dyn ServerHost,p:u128,key:&str){
    if let Some(player)=h.player(p){let _=player.action_bar(h,Text::translate(&format!("gui.ae2.horizon.{key}"),vec![]));}
}
// Insert one matching stack. Use the same cell payload for the I/O port and hand loading.
fn load(h:&mut dyn ServerHost,p:u128,id:&str,stack:&ItemStack)->bool{
    let Some(mut inv)=storage::read_inventory(h,stack) else{return false;};
    for slot in 0..36 {
        let source=ItemPlace::PlayerSlot{player:p,slot};
        let Some(s)=source.stack(h) else{continue;};
        if !accepts(id,&s.item().id(h)){continue;}
        let Some(key)=storage::key_for_stack(h,&s) else{continue;};
        let n=inv.insert(&key,i64::from(s.count()),Actionable::Modulate) as u32;
        if n==0{continue;}
        let mut changed=stack.clone();
        if let Some(contents)=inv.persist() && storage::write_inventory(&mut changed,&contents).is_err(){return false;}
        let mut d=wireless::data(&changed);
        d.insert(PICK.into(),Tag::String(key.id().into()));
        if !wireless::save(&mut changed,d){return false;}
        return save(h,p,&changed,Some((&source,&s,n)));
    }
    false
}
pub(crate) fn selected(stack:&ItemStack)->Option<crate::core::AeKey>{
    let keys=storage::cell_keys(stack);
    let d=wireless::data(stack);
    let current=match d.get(&PICK.into()){Some(Tag::String(s))=>s.to_string().ok(),_=>None};
    keys.iter().find(|k|Some(k.id())==current.as_deref()).or(keys.first()).cloned()
}
fn cycle(h:&mut dyn ServerHost,p:u128,stack:&ItemStack){
    let keys=storage::cell_keys(stack);
    let Some(now)=selected(stack) else{hint(h,p,"load_hint");return;};
    let next=&keys[(keys.iter().position(|k|k==&now).unwrap_or(0)+1)%keys.len()];
    let mut changed=stack.clone();
    let mut d=wireless::data(stack);
    d.insert(PICK.into(),Tag::String(next.id().into()));
    if wireless::save(&mut changed,d)&&save(h,p,&changed,None){
        if let Some(player)=h.player(p){let _=player.action_bar(h,Text::translate(&format!("item.{}",next.id().replace(':',".")),vec![]));}
    }
}
fn spend(h:&mut dyn ServerHost,p:u128,stack:&ItemStack,id:&str)->Option<(String,u32)>{
    let (tool,ammo,n)=prepare_shot(h,stack,id)?;
    save(h,p,&tool,None).then_some((ammo,n))
}
fn prepare_shot(h:&dyn Host,stack:&ItemStack,id:&str)->Option<(ItemStack,String,u32)>{
    let key=selected(stack)?;
    if !accepts(id,key.id()){return None;}
    let mut cell=storage::read_inventory(h,stack)?;
    let energy=wireless::energy(battery(id)?,stack).0;
    let cost=if id==CANNON{1600}else{100};
    let shots=1+storage::cell_settings(stack).cards.iter().filter(|&&c|c==Some(Card::Speed)).count() as i32;
    let n=cell.extract(&key,i64::from(shots.min(energy/cost)),Actionable::Simulate);
    if n<=0 || cell.extract(&key,1,Actionable::Modulate)!=1{return None;}
    let mut tool=stack.clone();
    storage::write_inventory(&mut tool,&cell.persist()?).ok()?;
    let mut d=wireless::data(&tool);
    d.insert(CHARGE.into(),Tag::Int(energy-cost*n as i32));
    if !wireless::save(&mut tool,d){return None;}
    Some((tool,key.id().to_string(),n as u32))
}
struct Tool(&'static str);
#[mod_api::horizon_part]
impl ItemPart for Tool{
    fn dispense_item(&self,h:&mut dyn ServerHost,e:&mut DispenseItemEvent<'_>)->Option<Dispensed>{
        if self.0!=CANNON{return None;}
        let l=h.level(e.dimension)?;
        let Some((tool,ammo,n))=prepare_shot(h,e.stack,CANNON) else{return Some((Some(e.stack.clone()),1001))};
        let d=e.facing.normal().map(f64::from);
        let from=std::array::from_fn(|i|e.pos[i] as f64+0.5+d[i]*0.7);
        trace(h,l,from,d,None,true,&ammo,n);
        Some((Some(tool),1000))
    }
    fn item_bar(&self,_:&dyn ClientHost,e:&mut ItemBarEvent<'_>){*e.bar=Some(wireless::charge_bar(battery(self.0).unwrap(),e.stack));}
    fn tooltip(&self,h:&dyn ClientHost,e:&mut TooltipEvent<'_>){
        wireless::battery_tooltip(h,battery(self.0).unwrap(),e.stack,e.lines);
        if let Some(k)=selected(e.stack) && let Some(inv)=storage::read_inventory(h,e.stack){
            let mut stock=KeyCounter::new();inv.available_stacks(&mut stock);
            let n=stock.iter().find(|(key,_)|*key==&k).map_or(0,|(_,n)|n);
            let key=format!("item.{}",k.id().replace(':',"."));
            e.lines.push((Text::literal(format!("{} × {n}",h.translate(&key).unwrap_or_else(||k.id().to_owned()))),0xff83ddff));
        }
        e.lines.push((Text::translate("gui.ae2.horizon.load_hint",vec![]),0xffaaaacc));
    }
    fn use_item(&self,side:HostSide<'_>,e:&mut UseItemEvent<'_>)->Option<InteractionResult>{
        if e.hand!=Hand::Main{return None;}
        if let HostSide::Server(h)=side{
            if h.player(e.player)?.is_secondary_use_active(h)==Some(true){
                let loaded=load(h,e.player,self.0,e.stack);
                hint(h,e.player,if loaded{"loaded"}else{"load_hint"});
            }else if self.0==PAINTER{cycle(h,e.player,e.stack);}
            else {fire(h,e.player,e.stack);}
        }
        Some(InteractionResult::Consume)
    }
}
pub fn interact(h:&mut dyn ServerHost,c:&BlockClick<'_>)->Option<InteractionResult>{
    let s=c.stack?;
    let id=s.item().id(h);
    if c.hand!=Hand::Main || !matches!(id.as_str(),PAINTER|CANNON){return None;}
    let p=h.player(c.player)?;
    if p.is_secondary_use_active(h)==Some(true){
        let loaded=load(h,c.player,&id,s);
        hint(h,c.player,if loaded{"loaded"}else{"load_hint"});
    }else if id==CANNON {fire(h,c.player,s);}
    else if p.may_build(h)==Some(true){
        let l=p.level(h)?;
        if let Some(k)=selected(s) && let Some(color)=paint(k.id()){
            if let Some(target)=target(h,l,c.pos,color).or_else(||splash(h,l,c.pos,Direction::ALL.into_iter().find(|d|d.normal()==c.hit.face)?,color,k.id().contains("_lumen_"))) {
                if spend(h,c.player,s,PAINTER).is_some(){apply(h,l,c.pos,target);}
                else {hint(h,c.player,"no_power");}
            }else {hint(h,c.player,"no_color");}
        }else{hint(h,c.player,"load_hint");}
    }
    Some(crate::swing_and_consume(h,c.player,c.hand))
}
enum Target{State(BlockState),Mounted(String),Splash([i32;3],BlockState)}
fn target(h:&dyn Host,l:LevelRef,pos:[i32;3],color:&str)->Option<Target>{
    let id=l.block(h,pos)?.id(h);
    let mounted=matches!(id.as_str(),crate::cables::MOUNTED|crate::cables::MOUNTED_SMART);
    let original=if mounted{crate::cables::source_id(&h.block_entity(l,pos)?.data(h)?,&id)}else{id};
    if let Some(family)=smart_cables::family(&original){
        let suffix=["glass_cable","covered_cable","smart_cable","covered_dense_cable","smart_dense_cable"][family];
        let new=format!("ae2:{color}_{suffix}");
        if new==original{return None;}
        if mounted{return Some(Target::Mounted(new));}
        let state=h.block_state_id(&new)?;
        return Some(Target::State(state));
    }
    let block=original.strip_prefix("minecraft:")?;
    for suffix in ["wool","concrete","concrete_powder","terracotta","stained_glass","carpet"] {
        if (block=="glass"&&suffix=="stained_glass") || (block=="terracotta"&&suffix=="terracotta") ||
            block.strip_suffix(&format!("_{suffix}")).is_some_and(|c|c!=color&&smart_cables::COLORS.contains(&c)){
            return Some(Target::State(h.block_state_id(&format!("minecraft:{color}_{suffix}"))?));
        }
    }
    None
}
fn apply(h:&mut dyn ServerHost,l:LevelRef,pos:[i32;3],target:Target)->bool{
    let flags=BlockUpdateFlags::NEIGHBORS|BlockUpdateFlags::CLIENTS;
    match target{
        Target::State(state)=>l.set_block(h,pos,state,flags)==Ok(true),
        Target::Mounted(id)=>{
            let Some(be)=h.block_entity(l,pos) else{return false;};
            let ok=be.merge_data(h,[(crate::cables::SOURCE.into(),Tag::String(id.as_str().into()))].into())==Ok(true);
            if ok{h.block_entity_sync(pos);let _=l.send_block_updated(h,pos);}
            ok
        },
        Target::Splash(p,s)=>l.set_block(h,p,s,flags)==Ok(true),
    }
}
fn splash(h:&dyn Host,l:LevelRef,pos:[i32;3],face:Direction,color:&str,lit:bool)->Option<Target>{
    let p=std::array::from_fn(|i|pos[i]+face.normal()[i]);
    if !crate::storage::block_is(h,l,p,"minecraft:air"){return None;}
    let index=smart_cables::COLORS.iter().position(|&c|c==color)?;
    let id=if lit{"ae2:lumen_paint"}else{"ae2:paint"};
    let s=h.block_state_id(&format!("{id}[facing={},pigment={index}]",crate::placement::face_name(face)))?;
    Some(Target::Splash(p,s))
}
fn fire(h:&mut dyn ServerHost,p:u128,s:&ItemStack){
    let Some(player)=h.player(p) else{return;};
    let Some(l)=player.level(h) else{return;};
    let shooter=player.entity();
    let Some(from)=shooter.eye_position(h) else{return;};
    let Some(dir)=shooter.view_vector(h) else{return;};
    let build=player.may_build(h)==Some(true);
    let Some((ammo,n))=spend(h,p,s,CANNON) else{hint(h,p,"no_power");return;};
    trace(h,l,from,dir,Some(shooter),build,&ammo,n);
}
fn penetration(power:f32,hardness:f32)->Option<f32>{
    (hardness>=0. && power>hardness*9.).then_some((power-hardness*9.)*0.6)
}
fn dye_sheep(h:&mut dyn ServerHost,entity:EntityRef,color:&str){
    if !entity.kind(h).is_some_and(|k|k.id(h)=="minecraft:sheep"){return;}
    const DYES:[&str;16]=["white","orange","magenta","light_blue","yellow","lime","pink","gray","light_gray","cyan","purple","blue","brown","green","red","black"];
    let Some(i)=DYES.iter().position(|&c|c==color) else{return;};
    // Preserve the native save format (legacy numeric Color or string color).
    let Some(data)=entity.nbt(h) else{return;};
    let key=if data.contains_key(&"color".into()){"color"}else{"Color"};
    let value=match data.get(&key.into()){
        Some(Tag::String(_))=>Tag::String(color.into()),
        Some(Tag::Int(_))=>Tag::Int(i as i32),
        _=>Tag::Byte(i as i8),
    };
    entity.merge_nbt(h,[(key.into(),value)].into());
}
fn trace(h:&mut dyn ServerHost,l:LevelRef,from:[f64;3],dir:[f64;3],shooter:Option<EntityRef>,build:bool,ammo:&str,n:u32){
    let _=l.play_sound(h,"minecraft:entity.firework_rocket.blast",from,SoundSource::Players,0.45,1.8);
    let end=std::array::from_fn(|i|from[i]+dir[i]*32.);
    let mut power=weight(ammo)*n as f32;
    let mut seen=Vec::new();
    for _ in 0..64 {
        let Some(hit)=l.clip(h,from,end,ClipBlock::Collider,ClipFluid::None) else{return;};
        if let Some(entity)=l.ray_trace_entities(h,from,hit.location,0.1,shooter).unwrap_or_default().into_iter()
            .filter(|a|!seen.contains(&a.entity.id())).min_by(|a,b|a.distance.total_cmp(&b.distance)){
            if let Some(color)=paint(ammo){dye_sheep(h,entity.entity,color);return;}
            let damage=(power/20.).ceil();
            if damage<=0. || entity.entity.hurt(h,"minecraft:arrow",damage,shooter,shooter)!=Some(true){return;}
            power-=damage;
            if power<=0. || entity.entity.is_alive(h)==Some(true){return;}
            seen.push(entity.entity.id());
            continue;
        }
        if hit.miss||!build{return;}
        if let Some(color)=paint(ammo){
        let face=match hit.face{BlockFace::Up=>Direction::Up,BlockFace::Down=>Direction::Down,BlockFace::West=>Direction::West,BlockFace::East=>Direction::East,BlockFace::North=>Direction::North,_=>Direction::South};
        if let Some(t)=splash(h,l,hit.block,face,color,ammo.contains("_lumen_")).or_else(||target(h,l,hit.block,color)){apply(h,l,hit.block,t);}
        return;
    }
        let Some(state)=l.block_state(h,hit.block) else{return;};
        let states=h.block_states();
        if states.has_block_entity(state)!=Some(false){return;}
        let Some(rest)=states.destroy_speed(state).and_then(|v|penetration(power,v)) else{return;};
        if l.destroy_block(h,hit.block,true,None,false).ok().flatten().is_none() || l.block_state(h,hit.block)==Some(state){return;}
        power=rest;
    }
}
#[test]
fn valid_ammo_and_upgrades(){
    for c in smart_cables::COLORS{
        for suffix in ["paint_ball","lumen_paint_ball"]{
            let ball=format!("ae2:{c}_{suffix}");
            assert_eq!(paint(&ball),Some(c));
            assert!(accepts(CANNON,&ball));
        }
    }
    assert!(!accepts(CANNON,"minecraft:stone"));
    assert_eq!(limit(CANNON,Card::Speed),4);
    assert_eq!(limit(PAINTER,Card::Speed),0);
}

#[test]
fn cannon_respects_hardness_and_protected_blocks(){
    assert_eq!(penetration(9.,1.),None);
    assert_eq!(penetration(100.,-1.),None);
    assert_eq!(penetration(19.,1.),Some(6.));
    assert_eq!(paint("ae2:red_lumen_paint_ball"),Some("red"));
}
