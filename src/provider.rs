//! Pattern provider settings. An outstanding result belongs to one provider,
//! never to the grid or to a memory card.
use mod_api::*;
use crate::{core::{AeKey,GenericStack},devices::int,storage::key_text};

const MODE:&str="ae2_lock_mode";
const HIDE:&str="ae2_provider_hidden";
const PULSE:&str="ae2_wait_pulse";
const RESULT:&str="ae2_wait_key";
const LEFT:&str="ae2_wait_count";

pub fn hidden(d:&Compound)->bool {int(d,HIDE)!=0}
pub fn mode(d:&Compound)->i32 {int(d,MODE).clamp(0,4)}
pub fn reset(d:&mut Compound){
    for k in [PULSE,RESULT,LEFT] {d.remove(&k.into());}
}
pub fn detached(d:&mut Compound){
    reset(d);
    for k in [MODE,HIDE,"ae2_blocking"] {d.remove(&k.into());}
}
pub fn setting(d:&mut Compound,button:i32){
    match button {
        3=>crate::devices::toggle(d),
        4|6=>{
            let next=(mode(d)+if button==4{1}else{4})%5;
            reset(d);
            d.insert(MODE.into(),Tag::Int(next));
        }
        5=>{d.insert(HIDE.into(),Tag::Int(i32::from(!hidden(d))));}
        _=>{}
    }
}
pub fn locked(d:&Compound,high:bool)->bool{
    match mode(d){
        1=>int(d,PULSE)!=0,
        2=>high,
        3=>!high,
        4=>d.contains_key(&RESULT.into()),
        _=>false,
    }
}
pub fn observe(d:&mut Compound,high:bool)->bool{
    if mode(d)!=1{return false;}
    match (int(d,PULSE),high){
        (1,false)=>{d.insert(PULSE.into(),Tag::Int(2));true}
        (2,true)=>{d.remove(&PULSE.into());true}
        _=>false,
    }
}
pub fn arm(d:&mut Compound,high:bool,result:&GenericStack)->bool{
    match mode(d){
        1=>{d.insert(PULSE.into(),Tag::Int(if high{1}else{2}));}
        4=>{
            d.insert(RESULT.into(),Tag::String(key_text(&result.what).as_str().into()));
            d.insert(LEFT.into(),Tag::Long(result.amount));
        }
        _=>return false,
    }
    true
}
pub fn returned(d:&mut Compound,key:&AeKey,count:u32)->bool{
    if count==0 || mode(d)!=4{return false;}
    let Some(Tag::String(wanted))=d.get(&RESULT.into()) else{return false;};
    if wanted.to_string().ok().as_deref()!=Some(key_text(key).as_str()){return false;}
    let Some(Tag::Long(before))=d.get(&LEFT.into()) else{return false;};
    let n=before.saturating_sub(count as i64);
    if n<=0{reset(d)}else{d.insert(LEFT.into(),Tag::Long(n));}
    true
}

#[test]
fn rising_edge_and_levels(){
    let mut d=Compound::new();
    setting(&mut d,4);
    d.insert(PULSE.into(),Tag::Int(1));
    assert!(!observe(&mut d,true));
    assert!(observe(&mut d,false));
    assert!(locked(&d,false));
    assert!(observe(&mut d,true));
    assert!(!locked(&d,true));
    setting(&mut d,4);
    assert!(locked(&d,true)&&!locked(&d,false));
    setting(&mut d,4);
    assert!(locked(&d,false)&&!locked(&d,true));
    setting(&mut d,5);
    assert!(hidden(&d));
    detached(&mut d);
    assert!(!hidden(&d)&&mode(&d)==0);
}

#[test]
fn only_matching_primary_output_releases_after_full_return(){
    let mut d=Compound::new();
    setting(&mut d,6);
    let key=AeKey::item("minecraft:iron_ingot","",0,0);
    assert!(arm(&mut d,false,&GenericStack{what:key.clone(),amount:4}));
    assert!(!returned(&mut d,&AeKey::item("minecraft:gold_ingot","",0,0),4));
    assert!(returned(&mut d,&key,3));
    let mut reopened=d.clone();
    assert!(locked(&reopened,false));
    assert!(returned(&mut reopened,&key,1));
    assert!(!locked(&reopened,false));
}
