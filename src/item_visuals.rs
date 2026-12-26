//! Select declared layers from the item's stored components.
use mod_api::*;
pub const MODELS:[&str;3]=["ae2_horizon:applicator","ae2_horizon:card","ae2_horizon:cover"];
pub const TINTS:[&str;7]=["ae2_horizon:ink_0","ae2_horizon:ink_1","ae2_horizon:ink_2","ae2_horizon:chip_0","ae2_horizon:chip_1","ae2_horizon:chip_2","ae2_horizon:chip_3"];
// AEColor black, medium, white in the same order as smart_cables::COLORS.
const PALETTE:[[u32;3];16]=[
    [0xb4b4b4,0xe0e0e0,0xf9f9f9],
    [0x7e7e7e,0xa09fa0,0xc4c4c4],
    [0x4f4f4f,0x6c6b6c,0x949294],
    [0x131313,0x272727,0x3b3b3b],
    [0x4ec04e,0x70e259,0xb3f86d],
    [0xffcf40,0xffe359,0xf4ff80],
    [0xd9782f,0xeca23c,0xf2ba49],
    [0x6e4a12,0x7e5c16,0x8e6e1a],
    [0xaa212b,0xd73e42,0xf07665],
    [0xd86eaa,0xff99bb,0xfbcad5],
    [0xc15189,0xd5719c,0xe69ebf],
    [0x6e5cb8,0x915dcd,0xb06fdd],
    [0x337ff0,0x3894ff,0x40c1ff],
    [0x69b9ff,0x70d2ff,0x80f7ff],
    [0x22b0ae,0x2fccb7,0x65e8c9],
    [0x079b6b,0x17b86d,0x32d850],
];
fn ink(stack:&ItemStack)->Option<usize>{
    let selected=crate::ammo::selected(stack)?;
    let color=crate::ammo::paint(selected.id())?;
    crate::smart_cables::COLORS.iter().position(|&name|name==color)
}
pub fn model(e:&mut ItemModelUpdateEvent<'_>){
    match e.kind{
        "ae2_horizon:applicator"=>e.models.push(if ink(e.stack).is_some(){"ink"}else{"empty"}.into()),
        "ae2_horizon:card"=>if crate::p2p::card_colors(e.stack).is_some(){e.models.push("frequency".into());},
        "ae2_horizon:cover"=>{
            let name=crate::facade::saved_material(e.stack).unwrap_or_default().replace(':',"_");
            let valid=e.config.get("models").and_then(|m|m.get(&name)).is_some();
            e.models.push(if valid{name}else{"fallback".into()});
        }
        _=>{}
    }
}
pub fn tint(e:&mut ItemTintSourceEvent<'_>){
    let Some(i)=TINTS.iter().position(|&name|name==e.source) else{return;};
    let rgb=if i<3{ink(e.stack).map(|n|PALETTE[n][i])}else{crate::p2p::card_colors(e.stack).map(|c|c[i-3])};
    e.color=0xff000000|rgb.unwrap_or(0xffffff);
}
