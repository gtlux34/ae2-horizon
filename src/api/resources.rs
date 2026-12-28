use super::*;
use crate::core::{CellType,StorageTier,BasicCellInventory};

/// Standard ME cell with a custom resource type and an optional admission rule.
/// The rule applies to inserts, including simulated and void-card inserts.
#[derive(Clone,Copy)]
pub struct ResourceCell {
    pub item: ItemKey,
    pub kind: &'static str,
    pub kib: u32,
    pub types: u8,
    pub accepts: fn(&AeKey)->bool,
}
impl ResourceCell {
    fn spec(&self)->Option<CellType>{
        let kind=resource_type(self.kind)?;
        let tier=StorageTier::ALL.into_iter().find(|t|t.bytes==i64::from(self.kib)*1024)?;
        if !(1..=63).contains(&self.types){return None;}
        let mut spec=CellType::fluid_cell(tier);
        spec.key_type=KeyType::Custom(kind.id);
        spec.total_types=i32::from(self.types);
        Some(spec)
    }
    fn inventory(&self,s:&ItemStack)->Option<BasicCellInventory>{
        if !self.is_cell(s) || s.count()!=1{return None;}
        let mut inv=storage::inventory_for_type(s,self.spec()?)?;
        if inv.used_bytes()>inv.total_bytes() || inv.stacks().iter().any(|(k,_)|!(self.accepts)(k)){return None;}
        inv.accepts=Some(Box::new(self.accepts));
        Some(inv)
    }
}
/// Register the resource type first. Use a unique namespaced handler id per cell.
pub fn register_resource_cell(name:&'static str,cell:ResourceCell)->bool{
    if !name.contains(':') || Identifier::parse(name).is_err() || cell.spec().is_none(){return false;}
    register_cell_handler(name,cell);
    true
}
impl CellHandler for ResourceCell {
    fn is_cell(&self,s:&ItemStack)->bool{s.item()==self.item}
    fn configurable(&self)->bool{true}
    fn idle_milli_ae(&self,_:&ItemStack)->u32{self.spec().map_or(0,|c|(c.idle_drain*1000.) as u32)}
    fn indicator(&self,s:&ItemStack)->CellState{self.inventory(s).map_or(CellState::Absent,|i|i.status())}
    fn resource_cell(&self)->Option<ResourceCell>{Some(*self)}
    fn open(&self,_:&dyn Host,s:&ItemStack)->Option<Box<dyn StorageCell>>{Some(Box::new(self.inventory(s)?))}
}
pub(crate) fn custom_cell(s:&ItemStack)->Option<CellType>{cell_handler(s)?.resource_cell()?.spec()}

pub(super) fn plain_key(kind:&str,id:&str)->Option<AeKey>{
    if id.len()>256 || kind.len()>256 || !id.contains(':'){return None;}
    AeKey::custom(kind,id,"")
}

/// Connects another mod's own resource capability to AE2, without AE2 depending on that mod.
/// Wrap the foreign handler in a [`ResourcePort`]; buses, terminals and the cell workbench then use
/// it like any other port. Both methods may be asked several times a tick, so keep them cheap.
pub trait ResourceAdapter: Send + Sync {
    /// The block at `at.pos` as reached from `at.side`.
    fn block(&self, host: &mut dyn ServerHost, at: BlockSide) -> Option<Box<dyn ResourcePort>>;
    /// The container at `place` (a menu cursor, a slot).
    fn item(&self, _host: &mut dyn ServerHost, _place: &ItemPlace) -> Option<Box<dyn ResourcePort>> { None }
}
static ADAPTERS:Mutex<Vec<(&'static str,std::sync::Arc<dyn ResourceAdapter>)>>=Mutex::new(Vec::new());
/// Call it from `register`. `name` needs a namespace; the same name again replaces the adapter.
/// Adapters are asked in registration order, after a `RESOURCE_PORT` the block or item has itself.
pub fn register_resource_adapter(name:&'static str,adapter:impl ResourceAdapter+'static)->bool{
    if !name.contains(':') || Identifier::parse(name).is_err(){return false;}
    let adapter:std::sync::Arc<dyn ResourceAdapter>=std::sync::Arc::new(adapter);
    let mut all=ADAPTERS.lock().unwrap();
    match all.iter_mut().find(|(n,_)|*n==name){
        Some(entry)=>entry.1=adapter,
        None=>all.push((name,adapter)),
    }
    true
}
/// The first adapter's answer. The registry is not locked while adapters run.
fn adapted(mut ask:impl FnMut(&dyn ResourceAdapter)->Option<Box<dyn ResourcePort>>)->Option<Port>{
    let all:Vec<_>=ADAPTERS.lock().unwrap().iter().map(|(_,a)|a.clone()).collect();
    all.iter().find_map(|a|ask(a.as_ref())).map(Port::Adapted)
}
pub(crate) enum Port { Own(Capability<dyn ResourcePort>), Adapted(Box<dyn ResourcePort>) }
impl std::ops::Deref for Port {
    type Target=dyn ResourcePort;
    fn deref(&self)->&Self::Target{match self{Self::Own(p)=>&**p,Self::Adapted(p)=>p.as_ref()}}
}
pub(crate) fn block_port(h:&mut dyn ServerHost,level:LevelRef,pos:Pos,side:Direction)->Option<Port>{
    level.capability(h,&RESOURCE_PORT,pos,Some(side)).map(Port::Own)
        .or_else(||adapted(|a|a.block(h,BlockSide{level,pos,side:Some(side)})))
}
fn item_port(h:&mut dyn ServerHost,place:&ItemPlace)->Option<Port>{
    place.capability(h,&ITEM_RESOURCE_PORT).map(Port::Own).or_else(||adapted(|a|a.item(h,place)))
}
const MAX_PORT_SLOTS:u32=256;

pub(crate) fn port_keys(h:&mut dyn ServerHost,port:&Port)->Vec<(AeKey,i64)> {
    let kind=port.kind(h);
    if resource_type(&kind).is_none(){return Vec::new();}
    let mut keys=Vec::new();
    for slot in 0..port.slots(h).min(MAX_PORT_SLOTS){
        if let Some(key)=plain_key(&kind,&port.resource(h,slot)){
            let amount=port.amount(h,slot);
            if amount>0{keys.push((key,amount));}
        }
    }
    keys
}

/// Extracts up to `want`, asking again while the port gives: it may empty one tank per call.
fn drain(h:&mut dyn ServerHost,tx:&Transaction,port:&dyn ResourcePort,id:&str,want:u32)->u32{
    let mut got=0;
    for _ in 0..MAX_PORT_SLOTS{
        if got==want{break;}
        let n=port.extract(h,tx,id,want-got);
        if n==0 || n>want-got{break;}
        got+=n;
    }
    got
}
/// What automation can take of each key through this side. A port also lists what it can't give
/// (a machine's input tank), so try it in a transaction that always aborts.
pub(crate) fn extractable(h:&mut dyn ServerHost,port:&Port,stock:Vec<(AeKey,i64)>)->Vec<(AeKey,i64)>{
    let mut total=std::collections::BTreeMap::<AeKey,i64>::new();
    for (k,n) in stock{let t=total.entry(k).or_default();*t=t.saturating_add(n);}
    h.transaction(|h,tx|{
        let found=total.into_iter().filter_map(|(k,n)|{
            let got=drain(h,tx,&**port,k.id(),clamp(n));
            // A saturated probe proves nothing about the remaining (possibly
            // input-only) tanks. Commit also accepts at most u32::MAX per key.
            let got=i64::from(got);
            (got>0).then_some((k,got))
        }).collect::<Vec<_>>();
        Err::<(),_>(found)
    }).unwrap_err()
}
/// One transfer with a side-bound port. Discard the snapshot on any mismatch.
pub(crate) fn move_resource(h:&mut dyn ServerHost,net:&PoweredStorage,store:&mut Storage,
    port:&Port,key:&AeKey,requested:u32,into_grid:bool)->u32{
    let KeyType::Custom(kind)=key.key_type() else{return 0};
    if !key.components().is_empty() || port.kind(h)!=kind || requested==0{return 0;}
    let rate=key.key_type().amount_per_operation() as u32;
    let limit=net.item_limit(h,requested.div_ceil(rate)).saturating_mul(rate).min(requested);
    if limit==0{return 0;}
    let max=if into_grid{store.insert_mode(h,key,limit,Actionable::Simulate)}
        else{store.extract(key,limit,Actionable::Simulate)};
    if max==0 || max>limit{return 0;}
    h.transaction(|h,tx|{
        let amount=if into_grid{port.extract(h,tx,key.id(),max)}else{port.insert(h,tx,key.id(),max)};
        if amount==0 || amount>max{return Err(());}
        let actual=if into_grid{store.insert(h,key,amount)}else{store.extract(key,amount,Actionable::Modulate)};
        if actual!=amount || !net.pay(h,tx,amount.div_ceil(rate)){return Err(());}
        for be in store.write(h,tx)?{be.set_changed(h).map_err(|_|())?;}
        Ok(amount)
    }).unwrap_or(0)
}

pub(crate) fn container_filter(h:&mut dyn ServerHost,place:&ItemPlace)->Option<AeKey>{
    let port=item_port(h,place)?;
    port_keys(h,&port).into_iter().next().map(|v|v.0)
}

pub(crate) fn container_click(h:&mut dyn ServerHost,net:&PoweredStorage,store:&mut Storage,
    cursor:&ItemPlace,selected:Option<&AeKey>,deposit:bool)->bool{
    let selected=selected.filter(|k|matches!(k.key_type(),KeyType::Custom(_)));
    if !deposit && selected.is_none(){return false;}
    let Some(port)=item_port(h,cursor) else{return selected.is_some()};
    if deposit{
        let Some((key,n))=port_keys(h,&port).into_iter().next() else{return selected.is_some()};
        move_resource(h,net,store,&port,&key,clamp(n),true);
    }else if let Some(key)=selected{
        move_resource(h,net,store,&port,key,u32::MAX,false);
    }
    true
}

/// A storage bus takes a snapshot. Probe the provider inside a transaction
/// that always aborts, then recheck every delta in the final transaction.
pub(crate) struct PortStorage{
    port:Port, kind:&'static str, config:crate::buses::StorageBusConfig,
    stock:std::collections::BTreeMap<AeKey,i64>,
    /// The part of `stock` this side lets automation take.
    reach:std::collections::BTreeMap<AeKey,i64>,
    delta:std::collections::BTreeMap<AeKey,i64>,
    room:Option<(AeKey,i64)>,
}
impl PortStorage{
    pub(crate) fn new(h:&mut dyn ServerHost,port:Port,config:crate::buses::StorageBusConfig)->Option<Self>{
        let kind=resource_type(&port.kind(h))?.id;
        let mut stock=std::collections::BTreeMap::<AeKey,i64>::new();
        let keys=port_keys(h,&port);
        for (k,n) in &keys{
            let total=stock.entry(k.clone()).or_default();
            *total=total.checked_add(*n)?;
        }
        let reach=if config.extract{extractable(h,&port,keys).into_iter().collect()}else{Default::default()};
        Some(Self{port,kind,config,stock,reach,delta:Default::default(),room:None})
    }
    fn accepts(&self,k:&AeKey)->bool{
        k.key_type()==KeyType::Custom(self.kind) && k.components().is_empty()
            && (self.config.filter.is_empty() || self.config.filter.is_listed(k)!=self.config.inverted)
    }
    pub(crate) fn prepare(&mut self,h:&mut dyn ServerHost,k:&AeKey){
        self.room=None;
        if !self.config.insert || !self.accepts(k){return;}
        let n=h.transaction(|h,tx|Err::<(),u32>(self.port.insert(h,tx,k.id(),u32::MAX))).unwrap_err();
        self.room=Some((k.clone(),i64::from(n)));
    }
    pub(crate) fn commit(&mut self,h:&mut dyn ServerHost,tx:&Transaction)->Result<(),()>{
        for (key,delta) in &self.delta{
            if *delta==0{continue;}
            let n=u32::try_from(delta.unsigned_abs()).map_err(|_|())?;
            let moved=if *delta>0{self.port.insert(h,tx,key.id(),n)}else{drain(h,tx,&*self.port,key.id(),n)};
            if moved!=n{return Err(());}
        }
        self.delta.clear();
        Ok(())
    }
}
impl crate::grid::MeStorage for PortStorage{
    fn insert(&mut self,k:&AeKey,n:i64,mode:Actionable)->i64{
        let Some((_,room))=self.room.as_ref().filter(|(key,_)|key==k) else{return 0;};
        let change=self.delta.get(k).copied().unwrap_or(0);
        let have=self.stock.get(k).copied().unwrap_or(0);
        let n=n.min(room.saturating_sub(change)).min(i64::MAX-have).max(0);
        if n>0 && mode==Actionable::Modulate{
            // Taking back what is not written yet only shrinks the insert.
            for map in [&mut self.delta,&mut self.stock,&mut self.reach]{*map.entry(k.clone()).or_default()+=n;}
        }
        n
    }
    fn extract(&mut self,k:&AeKey,n:i64,mode:Actionable)->i64{
        if !self.config.extract || (self.config.filter_extract && !self.accepts(k)){return 0;}
        let n=n.min(self.reach.get(k).copied().unwrap_or(0)).max(0);
        if n>0 && mode==Actionable::Modulate{
            for map in [&mut self.delta,&mut self.stock,&mut self.reach]{*map.entry(k.clone()).or_default()-=n;}
        }
        n
    }
    fn available_stacks(&self,out:&mut crate::core::KeyCounter){
        if !self.config.extract && !self.config.show_inaccessible{return;}
        for (k,&n) in if self.config.show_inaccessible{&self.stock}else{&self.reach}{
            if n>0 && (!self.config.filter_extract || self.accepts(k)){out.add(k,n);}
        }
    }
    fn is_preferred_for(&self,k:&AeKey)->bool{
        self.accepts(k) && (!self.config.filter.is_empty() || self.stock.get(k).copied().unwrap_or(0)>0)
    }
    fn as_any(&mut self)->&mut dyn std::any::Any{self}
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::testing::FakeHost;
    const KIND: &str = "test_05:chemical";
    fn fixture() -> (FakeHost, ResourceCell, ItemStack, AeKey) {
        let mut h=FakeHost::new();
        h.registries.resolve_items([Identifier::parse("test_05:cell").unwrap()]).unwrap();
        let stack=storage::item_stack(&h,"test_05:cell",1).unwrap();
        assert!(register_resource_type(ResourceType{id:KIND,unit:"B",per_unit:1000,per_ae:125,per_byte:8000}));
        let def=ResourceCell{item:stack.item(),kind:KIND,kib:1,types:5,accepts:|k|k.id()!="mekanism:nuclear_waste"};
        (h,def,stack,plain_key(KIND,"mekanism:oxygen").unwrap())
    }

    #[test]
    fn chemistry_capacity_and_persistence() {
        let (h,def,mut stack,k)=fixture();
        let mut inv=def.open(&h,&stack).unwrap();
        assert_eq!(inv.capacity(),Some(8_128_000));
        assert_eq!(inv.insert(&k,i64::MAX,Actionable::Simulate),8_128_000);
        assert_eq!(inv.status(),CellState::Empty);
        assert_eq!(inv.insert(&k,1000,Actionable::Modulate),1000);
        assert_eq!(inv.extract(&k,250,Actionable::Modulate),250);
        assert!(inv.persist(&h,&mut stack));
        assert!(inv.persist(&h,&mut stack));
        let mut again=def.open(&h,&stack).unwrap();
        assert_eq!(again.stacks(),[(k.clone(),750)]);
        assert!(again.is_preferred_for(&k));
        assert_eq!(again.extract(&k,-1,Actionable::Modulate),0);
        assert_eq!(again.insert(&k,-2,Actionable::Modulate),0);
        assert_eq!(again.stacks(),[(k,750)]);
    }

    #[test]
    fn custom_types_and_policy_are_enforced() {
        let (h,def,stack,k)=fixture();
        let mut inv=def.open(&h,&stack).unwrap();
        let bad=plain_key(KIND,"mekanism:nuclear_waste").unwrap();
        for mode in [Actionable::Modulate,Actionable::Simulate] {
            assert_eq!(inv.insert(&bad,1,mode),0);
            assert_eq!(inv.insert(&AeKey::fluid(k.id(),""),1,mode),0);
        }
        for i in 0..6{
            let key=plain_key(KIND,&format!("test_05:gas_{i}")).unwrap();
            assert_eq!(inv.insert(&key,125,Actionable::Modulate),if i<5{125}else{0});
        }
        assert_eq!(inv.status(),CellState::TypesFull);
        assert_eq!(inv.stacks().len(),5);
    }

    static TANKS:AttachmentType<Vec<i32>>=AttachmentType{namespace:"ae2",name:"test_tanks",default:Vec::new,
        codec:None,copy_on_death:false,sync:false};
    /// Oxygen in every tank: `out` ones can be emptied, one per call; the first takes inserts.
    struct Tanks{holder:Holder,out:&'static [usize]}
    impl ResourcePort for Tanks{
        fn kind(&self,_:&mut dyn ServerHost)->String{KIND.into()}
        fn slots(&self,h:&mut dyn ServerHost)->u32{TANKS.get(h,self.holder).unwrap().len() as u32}
        fn resource(&self,_:&mut dyn ServerHost,_:u32)->String{"mekanism:oxygen".into()}
        fn amount(&self,h:&mut dyn ServerHost,slot:u32)->i64{i64::from(TANKS.get(h,self.holder).unwrap()[slot as usize])}
        fn insert(&self,h:&mut dyn ServerHost,_:&Transaction,_:&str,n:u32)->u32{
            let mut tanks=TANKS.get(h,self.holder).unwrap();
            let n=n.min(1000-tanks[0] as u32);
            tanks[0]+=n as i32;
            TANKS.set(h,self.holder,tanks).unwrap();
            n
        }
        fn extract(&self,h:&mut dyn ServerHost,_:&Transaction,_:&str,n:u32)->u32{
            let mut tanks=TANKS.get(h,self.holder).unwrap();
            let Some(&slot)=self.out.iter().find(|&&slot|tanks[slot]>0) else{return 0};
            let n=n.min(tanks[slot] as u32);
            tanks[slot]-=n as i32;
            TANKS.set(h,self.holder,tanks).unwrap();
            n
        }
    }
    fn tanks(amounts:&[i32],out:&'static [usize],show:bool)->(FakeHost,Holder,PortStorage,AeKey){
        let (mut h,_,_,k)=fixture();
        let holder=Holder::BlockEntity([1,64,1]);
        h.level.block_entity([1,64,1]);
        TANKS.set(&mut h as &mut dyn ServerHost,holder,amounts.to_vec()).unwrap();
        let config=crate::buses::StorageBusConfig{filter:crate::core::PartitionList::build(&[],None),inverted:false,
            priority:0,insert:true,extract:true,filter_extract:true,show_inaccessible:show,void_overflow:false};
        let bus=PortStorage::new(&mut h,Port::Adapted(Box::new(Tanks{holder,out})),config).unwrap();
        (h,holder,bus,k)
    }
    fn levels(h:&mut dyn ServerHost,holder:Holder)->Vec<i32>{TANKS.get(h,holder).unwrap()}
    fn seen(bus:&PortStorage,k:&AeKey)->i64{
        use crate::grid::MeStorage;
        let mut out=crate::core::KeyCounter::default();
        bus.available_stacks(&mut out);
        out.get(k)
    }

    #[test]
    fn input_tanks_are_not_extractable_stock() {
        use crate::grid::MeStorage;
        for show in [false,true]{
            let (mut h,holder,mut bus,k)=tanks(&[600],&[],show);
            assert_eq!(seen(&bus,&k),if show{600}else{0});
            assert_eq!(bus.extract(&k,1,Actionable::Simulate),0);
            bus.prepare(&mut h,&k);
            assert_eq!(bus.insert(&k,1000,Actionable::Modulate),400);
            assert_eq!(h.transaction(|h,tx|bus.commit(h,tx)),Ok(()));
            assert_eq!(levels(&mut h,holder),[1000]);
        }
        // Mixed: only the output tank's share.
        let (mut h,holder,mut bus,k)=tanks(&[600,250],&[1],false);
        assert_eq!(seen(&bus,&k),250);
        assert_eq!(bus.extract(&k,600,Actionable::Modulate),250);
        assert_eq!(h.transaction(|h,tx|bus.commit(h,tx)),Ok(()));
        assert_eq!(levels(&mut h,holder),[600,0]);
    }

    #[test]
    fn saturated_probe_does_not_expose_input_only_surplus() {
        use crate::grid::MeStorage;
        let amounts=[600,i32::MAX,i32::MAX,1];
        let (mut h,holder,mut bus,k)=tanks(&amounts,&[1,2,3],false);
        assert_eq!(levels(&mut h,holder),amounts);
        assert_eq!(seen(&bus,&k),i64::from(u32::MAX));
        assert_eq!(bus.extract(&k,i64::MAX,Actionable::Modulate),i64::from(u32::MAX));
        assert_eq!(h.transaction(|h,tx|bus.commit(h,tx)),Ok(()));
        assert_eq!(levels(&mut h,holder),[600,0,0,0]);
    }

    #[test]
    fn extraction_spans_tanks_and_an_abort_restores_them() {
        use crate::grid::MeStorage;
        let (mut h,holder,mut bus,k)=tanks(&[300,500],&[0,1],false);
        assert_eq!(levels(&mut h,holder),[300,500],"the probe left a change");
        assert_eq!(seen(&bus,&k),800);
        assert_eq!(bus.extract(&k,700,Actionable::Modulate),700);
        let aborted:Result<(),()>=h.transaction(|h,tx|{bus.commit(h,tx)?;assert_eq!(levels(h,holder),[0,100]);Err(())});
        assert_eq!(aborted,Err(()));
        assert_eq!(levels(&mut h,holder),[300,500]);
    }

    #[test]
    fn adapters_answer_by_side_and_are_replaced_by_name() {
        struct Adapter(&'static str,Direction);
        impl ResourceAdapter for Adapter{
            fn block(&self,_:&mut dyn ServerHost,at:BlockSide)->Option<Box<dyn ResourcePort>>{
                struct Named(&'static str);
                impl ResourcePort for Named{
                    fn kind(&self,_:&mut dyn ServerHost)->String{self.0.into()}
                    fn slots(&self,_:&mut dyn ServerHost)->u32{0}
                    fn resource(&self,_:&mut dyn ServerHost,_:u32)->String{String::new()}
                    fn amount(&self,_:&mut dyn ServerHost,_:u32)->i64{0}
                    fn insert(&self,_:&mut dyn ServerHost,_:&Transaction,_:&str,_:u32)->u32{0}
                    fn extract(&self,_:&mut dyn ServerHost,_:&Transaction,_:&str,_:u32)->u32{0}
                }
                (at.side==Some(self.1)).then(||Box::new(Named(self.0)) as Box<dyn ResourcePort>)
            }
        }
        let mut h=FakeHost::new();
        assert!(!register_resource_adapter("plain",Adapter("test:x",Direction::Up)));
        assert!(register_resource_adapter("test_adapter:a",Adapter("test:old",Direction::Up)));
        assert!(register_resource_adapter("test_adapter:a",Adapter("test:new",Direction::Up)));
        assert!(register_resource_adapter("test_adapter:b",Adapter("test:other",Direction::Down)));
        let level=h.level.level();
        let mut kind=|side|adapted(|a|a.block(&mut h,BlockSide{level,pos:[0;3],side:Some(side)}))
            .map(|port|port.kind(&mut FakeHost::new()));
        assert_eq!(kind(Direction::Up).as_deref(),Some("test:new"));
        assert_eq!(kind(Direction::Down).as_deref(),Some("test:other"));
        assert_eq!(kind(Direction::North),None);
    }

    #[test]
    fn invalid_custom_cell_configuration_fails_closed() {
        let (_,def,stack,_)=fixture();
        for bad in [ResourceCell{kib:3,..def},ResourceCell{types:0,..def},ResourceCell{types:64,..def},
                    ResourceCell{kind:"unknown:kind",..def}] {
            assert!(bad.inventory(&stack).is_none());
        }
        assert!(plain_key(KIND,"oxygen").is_none());
        assert!(plain_key(KIND,"minecraft:bad|id").is_none());
        assert!(plain_key("ae2:f","minecraft:water").is_none());
        for size in [1,4,16,64,256]{
            let c=ResourceCell{kib:size,..def};
            assert_eq!(c.inventory(&stack).unwrap().capacity(),Some(i64::from(size)*8_128_000));
        }
    }
}
