//! Integrate primed TNT gravity in fixed point. Only commit movement across
//! empty loaded cells after the fuse update has been persisted.
use mod_api::*;
const ID: &str = "ae2:tiny_tnt";
const SPEED:&str="ae2_fall_v";
const FRACTION:&str="ae2_fall_y";
fn integrate(v:i32,y:i32)->(i32,i32){
    let v=(v.clamp(0,20000)+400).min(20000);
    (v*98/100,y.clamp(0,9999)+v)
}
const FUSE: &str = "ae2_fuse";
struct Charge;
struct Placement;
pub fn register(r: &mut dyn Registrar) {
    let k = r.block_key(ID);
    r.block_part(k, Placement);
    let be = r.block_entity_type(ID).blocks(&[ID]).build();
    r.block_entity_part(&be, Charge).expect("tiny tnt");
}
fn prime(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], ticks: i32) -> bool {
    let Some(be) = host.block_entity(level, pos) else {
        return false;
    };
    if be
        .data(host)
        .is_none_or(|d| crate::devices::int(&d, FUSE) > 0)
    {
        return false;
    }
    let ok = be.merge_data(host, [(FUSE.into(), Tag::Int(ticks))].into()) == Ok(true);
    if ok {
        let _ = level.play_sound(
            host,
            "minecraft:entity.tnt.primed",
            pos.map(|x| x as f64 + 0.5),
            SoundSource::Blocks,
            1.,
            1.4,
        );
    }
    ok
}
#[mod_api::horizon_part]
impl BlockPart for Placement {
    fn use_item_on(
        &self,
        h: &mut dyn ServerHost,
        e: &mut UseItemOnEvent<'_>,
    ) -> Option<InteractionResult> {
        let click = e.click;
        let s = click.stack?;
        let id = s.item().id(h);
        if !matches!(
            id.as_str(),
            "minecraft:flint_and_steel" | "minecraft:fire_charge"
        ) {
            return None;
        }
        let p = h.player(click.player)?;
        let l = p.level(h)?;
        if p.may_build(h) != Some(true) {
            return Some(InteractionResult::Fail);
        }
        let hand = ItemPlace::PlayerHand {
            player: click.player,
            hand: click.hand,
        };
        let creative = p.is_creative(h) == Some(true);
        let ok = h.transaction(|h, tx| {
            if !creative {
                let n = if id == "minecraft:flint_and_steel" && s.damage() < 63 {
                    let mut used = s.clone();
                    used.set_damage(s.damage() + 1);
                    hand.exchange(h, tx, &ItemResource::of(&used), 1)
                } else {
                    hand.extract(h, tx, &ItemResource::of(s), 1)
                };
                if n != 1 {
                    return Err(());
                }
            }
            prime(h, l, click.pos, 80).then_some(()).ok_or(())
        });
        Some(if ok.is_ok() {
            InteractionResult::Success
        } else {
            InteractionResult::Fail
        })
    }
}
static FALL: std::sync::Mutex<Vec<(LevelRef, [i32; 3], i32)>> = std::sync::Mutex::new(Vec::new());
pub(crate) fn reset() {
    FALL.lock().unwrap().clear();
}
// Move only after the block-entity tick has committed the fuse. A destination
// must be loaded, empty and able to persist the remaining fuse before release.
pub(crate) fn fall(h: &mut dyn ServerHost, l: LevelRef) {
    let due: Vec<_> = FALL
        .lock()
        .unwrap()
        .extract_if(.., |(level, _, _)| *level == l)
        .collect();
    for (_, pos, time) in due {
        let Some(mut data)=h.block_entity(l,pos).and_then(|e|e.data(h)) else{continue;};
        let y=crate::devices::int(&data,FRACTION);
        let mut below=pos;
        for _ in 0..(y/10000).clamp(0,2){
            let next=[below[0],below[1]-1,below[2]];
            if !crate::storage::block_is(h,l,next,"minecraft:air"){break;}
            below=next;
        }
        if below==pos{continue;}
        data.insert(FRACTION.into(),Tag::Int(y.rem_euclid(10000)));
        if !crate::storage::block_is(h, l, pos, ID)
            || !crate::storage::block_is(h, l, below, "minecraft:air")
        {
            continue;
        }

        if crate::devices::int(&data, FUSE) != time {
            continue;
        }
        let Some(state) = l.block_state(h, pos) else {
            continue;
        };
        let flags = BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS;
        if l.set_block(h, below, state, flags) != Ok(true) {
            continue;
        }
        if !h
            .block_entity(l, below)
            .is_some_and(|be| be.merge_data(h,data) == Ok(true))
            || !l.remove_block(h, pos, false)
        {
            l.remove_block(h, below, false);
        }
    }
}
fn breaks(d2: i32, resistance: f32) -> bool {
    2.3 - d2 as f32 - (resistance + 0.3) * 0.11 > 0.
}
#[mod_api::horizon_part]
impl BlockPart for Charge {}
#[mod_api::horizon_part]
impl BlockEntityPart for Charge {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }
    fn block_entity_tick(&self, h: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        let Some(l) = h.level(h.dimension()) else {
            return;
        };
        let pos = e.pos;
        let mut ticks = crate::devices::int(&e.entity.nbt, FUSE);
        if ticks <= 0 {
            if !l.has_neighbor_signal(h, pos) {
                return;
            }
            ticks = 80;
        }
        let at = pos.map(|n| n as f64 + 0.5);
        if ticks > 1 {
            if ticks % 20 == 0 {
                let _ = l.play_sound(
                    h,
                    "minecraft:block.note_block.hat",
                    at,
                    SoundSource::Blocks,
                    1.,
                    1.5,
                );
            }
            e.entity.nbt.insert(FUSE.into(), Tag::Int(ticks - 1));
            let (velocity,offset)=if crate::storage::block_is(h,l,[pos[0],pos[1]-1,pos[2]],"minecraft:air"){
                integrate(crate::devices::int(&e.entity.nbt,SPEED),crate::devices::int(&e.entity.nbt,FRACTION))
            }else{(0,0)};
            e.entity.nbt.insert(SPEED.into(),Tag::Int(velocity));
            e.entity.nbt.insert(FRACTION.into(),Tag::Int(offset));
            if offset>=10000 {FALL.lock().unwrap().push((l,pos,ticks-1));}
            *e.reply = BlockEntityTickReply::Changed;
            return;
        }
        if !l.remove_block(h, pos, false) {
            return;
        }
        let _ = l.play_sound(
            h,
            "minecraft:entity.generic.explode",
            at,
            SoundSource::Blocks,
            2.,
            1.8,
        );
        for entity in l
            .entities_in(h, at.map(|x| x - 1.5), at.map(|x| x + 1.5))
            .unwrap_or_default()
        {
            let _ = entity.hurt(h, "minecraft:explosion", 6., None, None);
        }
        let mut targets = Vec::new();
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    let p = [pos[0] + x, pos[1] + y, pos[2] + z];
                    let d2 = x * x + y * y + z * z;
                    if d2 == 0 || d2 > 2 {
                        continue;
                    }
                    if crate::storage::block_is(h, l, p, ID) {
                        prime(h, l, p, 12);
                        continue;
                    }
                    if let Some(ExplosionResistance::Resists(r)) = l.explosion_resistance(
                        h,
                        p,
                        None,
                        at,
                        0.2,
                        false,
                        ExplosionInteraction::Tnt,
                    ) && breaks(d2, r)
                    {
                        targets.push(p);
                    }
                }
            }
        }
        let _ = l.explosion_destroy_blocks(
            h,
            &targets,
            None,
            at,
            0.2,
            false,
            ExplosionInteraction::Tnt,
        );
    }
}
#[test]
fn tiny_blast_stays_local() {
    assert!(breaks(1, 6.));
    assert!(!breaks(2, 6.));
    assert!(!breaks(1, 1200.));
    assert!(!breaks(3, 0.));
}

#[test]
fn tnt_gravity_accelerates_without_skipping_more_than_two_cells(){
    let (mut v,mut y)=(0,0);
    for _ in 0..6{(v,y)=integrate(v,y);}
    assert!(y<10000);
    assert!(integrate(v,y).1>=10000);
    assert!(integrate(i32::MAX,i32::MAX).1<30000);
}
