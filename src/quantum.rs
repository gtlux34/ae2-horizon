//! The Quantum Network Bridge (`QuantumBridgeBlockEntity`, `QuantumCluster`,
//! `QuantumCalculator`): eight quantum rings around a quantum link chamber in a
//! flat 3×3 square. With a quantum entangled singularity in the chamber, the
//! bridge joins its grid to the other bridge holding the singularity's twin.
//!
//! Formation is checked from the link chamber every second. The pairs live in
//! `BRIDGES`, per dimension; the power step reads them as extra connections
//! (`partner`), as it does for ME P2P tunnels.

use mod_api::*;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

type Pos = [i32; 3];

pub(crate) const RING: &str = "ae2:quantum_ring";
pub(crate) const LINK: &str = "ae2:quantum_link";
/// The custom-data key of an entangled singularity's frequency
/// (`AEComponents.ENTANGLED_SINGULARITY_ID`).
const FREQUENCY: &str = "ae2_entangled_singularity_id";
const FORMED: &str = "formed";
const CHECK_EVERY: i64 = 20;
/// `QuantumBridgeBlockEntity`: 22 AE/t per block.
pub(crate) const IDLE: u32 = 22_000;

/// A formed bridge: its link, its rings and the frequency it holds.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Bridge {
    rings: [Pos; 8],
    frequency: i64,
}

static BRIDGES: LazyLock<Mutex<HashMap<&'static str, HashMap<Pos, Bridge>>>> =
    LazyLock::new(Default::default);

pub(crate) fn reset() {
    BRIDGES.lock().unwrap().clear();
    ONLINE.lock().unwrap().clear();
}

/// The eight ring positions around `center` in the plane normal to `axis`
/// (`QuantumCalculator.checkMultiblockScale`: one axis 1 wide, two 3 wide),
/// in `BlockPos.betweenClosed` order without the centre.
pub(crate) fn ring_around(center: Pos, axis: usize) -> [Pos; 8] {
    let (a, b) = match axis {
        0 => (1, 2),
        1 => (0, 2),
        _ => (0, 1),
    };
    let mut out = [center; 8];
    let mut i = 0;
    for db in -1..=1 {
        for da in -1..=1 {
            if da == 0 && db == 0 {
                continue;
            }
            out[i][a] += da;
            out[i][b] += db;
            i += 1;
        }
    }
    out
}

/// Corners connect only to neighbouring bridge blocks; the edge rings connect
/// on every side (`getGridConnectableSides`).
pub(crate) fn is_corner(center: Pos, pos: Pos) -> bool {
    (0..3).filter(|&axis| pos[axis] != center[axis]).count() == 2
}

/// Whether a bridge block at `pos` connects towards `side` on the grid.
pub(crate) fn connects(host: &dyn Host, level: LevelRef, pos: Pos, side: Direction) -> bool {
    let bridges = BRIDGES.lock().unwrap();
    let Some(map) = bridges.get(host.dimension()) else {
        return false;
    };
    let Some((&center, _)) = map
        .iter()
        .find(|(center, bridge)| **center == pos || bridge.rings.contains(&pos))
    else {
        return false;
    };
    drop(bridges);
    if center != pos && !is_corner(center, pos) {
        return true;
    }
    let n = side.normal();
    let next = [pos[0] + n[0], pos[1] + n[1], pos[2] + n[2]];
    level
        .block(host, next)
        .is_some_and(|block| [RING, LINK].contains(&block.id(host).as_str()))
}

type Endpoint = (&'static str, Pos);
type BridgeMap = HashMap<&'static str, HashMap<Pos, Bridge>>;
type Exports = HashMap<Endpoint, Arc<[Pos]>>;
static ONLINE: LazyLock<Mutex<Exports>> = LazyLock::new(Default::default);

fn twin(all: &BridgeMap, dim: &str, pos: Pos) -> Option<Endpoint> {
    let frequency = all.get(dim)?.get(&pos)?.frequency;
    if frequency == 0 {
        return None;
    }
    let mut matches = all
        .iter()
        .flat_map(|(&d, map)| map.iter().map(move |(&p, b)| (d, p, b)))
        .filter(|(d, p, b)| (*d != dim || *p != pos) && b.frequency == frequency);
    let (d, p, _) = matches.next()?;
    matches.next().is_none().then_some((d, p))
}

pub(crate) fn partner(dimension: &str, pos: Pos) -> Option<Pos> {
    let (d, p) = twin(&BRIDGES.lock().unwrap(), dimension, pos)?;
    (d == dimension).then_some(p)
}

// Publish addresses only. Cells stay in their own drives and are never mirrored.
pub(crate) fn begin_power(dim: &str) {
    ONLINE.lock().unwrap().retain(|(d, _), _| *d != dim);
}
pub(crate) fn export(dim: &'static str, center: Pos, drives: Arc<[Pos]>) {
    ONLINE.lock().unwrap().insert((dim, center), drives);
}
fn live(h: &dyn Host, dim: &str, center: Pos, bridge: &Bridge) -> Option<LevelRef> {
    let level = h.level(dim)?;
    if !crate::storage::block_is(h, level, center, LINK)
        || !bridge
            .rings
            .iter()
            .all(|&p| crate::storage::block_is(h, level, p, RING))
    {
        return None;
    }
    let stack = h.block_entity(level, center)?.item_slot(h, 0).ok()??;
    (stack.item().id(h) == "ae2:quantum_entangled_singularity"
        && frequency(&stack) == Some(bridge.frequency))
    .then_some(level)
}
pub(crate) fn remote(h: &dyn Host, center: Pos) -> Option<(LevelRef, Arc<[Pos]>)> {
    let dim = h.dimension();
    let (target, local, other) = {
        let all = BRIDGES.lock().unwrap();
        let target = twin(&all, dim, center)?;
        if target.0 == dim {
            return None;
        }
        (
            target,
            all[dim][&center].clone(),
            all[target.0][&target.1].clone(),
        )
    };
    let drives = {
        let online = ONLINE.lock().unwrap();
        online.get(&(dim, center))?;
        online.get(&target)?.clone()
    };
    live(h, dim, center, &local)?;
    let l = live(h, target.0, target.1, &other)?;
    Some((l, drives))
}

#[test]
fn twins_are_global_and_dimension_qualified() {
    let p = [8, 100, 8];
    let bridge = || Bridge {
        frequency: 71,
        rings: ring_around(p, 1),
    };
    let mut all = BridgeMap::from([
        ("a", HashMap::from([(p, bridge())])),
        ("b", HashMap::from([(p, bridge())])),
    ]);
    assert_eq!(twin(&all, "a", p), Some(("b", p)));
    assert_eq!(twin(&all, "b", p), Some(("a", p)));
    all.get_mut("a").unwrap().insert([0; 3], bridge());
    assert_eq!(twin(&all, "a", p), None);
    assert_eq!(twin(&all, "b", p), None);
    all.remove("a");
    assert_eq!(twin(&all, "b", p), None);
}

/// The frequency of an entangled singularity, if it has one.
pub(crate) fn frequency(stack: &ItemStack) -> Option<i64> {
    match stack
        .components()?
        .as_nbt()
        .get(&"minecraft:custom_data".into())?
    {
        Tag::Compound(data) => match data.get(&FREQUENCY.into())? {
            Tag::Long(f) => Some(*f),
            _ => None,
        },
        _ => None,
    }
}

/// `QuantumBridgeBlockEntity.assignFrequency`: both singularities of one
/// explosion share a new frequency.
pub(crate) fn with_frequency(mut stack: ItemStack, frequency: i64) -> ItemStack {
    let mut patch = stack.components().map(Compound::from).unwrap_or_default();
    let mut data = match patch.get(&"minecraft:custom_data".into()) {
        Some(Tag::Compound(d)) => d.clone(),
        _ => Compound::new(),
    };
    data.insert(FREQUENCY.into(), Tag::Long(frequency));
    patch.insert("minecraft:custom_data".into(), Tag::Compound(data));
    let _ = stack.set_components(patch);
    stack
}

static SEED: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

/// A new frequency: the game time with a counter, as `new Date().getTime() * 100 + seed`.
pub(crate) fn new_frequency(time: i64) -> i64 {
    time.wrapping_mul(100)
        .wrapping_add(SEED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 100)
        .max(1)
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let link = r.block_key(LINK);
    let entity = r.block_entity_type(LINK).blocks(&[LINK]).build();
    r.block_entity_part(&entity, Chamber)
        .expect("register quantum link chamber");
    r.block_container(
        &link,
        ModContainer {
            slots: 1,
            faces: std::array::from_fn(|_| vec![0]),
            inputs: vec![0],
            outputs: vec![0],
            menu: Some(LINK.into()),
        },
    );
    r.menu_part(LINK, ChamberMenu);
}

fn set_formed(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, formed: bool) {
    let value = if formed { "true" } else { "false" };
    let current = level.block_state(host, pos).and_then(|state| {
        state
            .property(&host.block_states(), FORMED)
            .ok()
            .flatten()
            .map(str::to_owned)
    });
    if current.is_some_and(|current| current != value) {
        host.set_block_property_with(pos, FORMED, value, BlockUpdateFlags::CLIENTS.bits() as i32);
    }
}

/// Look for the 3×3 square of rings around the chamber; claim it and record
/// the bridge, or drop a bridge that broke.
fn check(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, frequency: i64) {
    let dimension = host.dimension();
    let claimed: Vec<Pos> = BRIDGES
        .lock()
        .unwrap()
        .get(dimension)
        .into_iter()
        .flat_map(|map| {
            map.iter()
                .filter(|(center, _)| **center != pos)
                .flat_map(|(_, b)| b.rings)
        })
        .collect();
    let is_ring = |host: &dyn Host, p: Pos| {
        level
            .block(host, p)
            .is_some_and(|block| block.id(host) == RING)
            && !claimed.contains(&p)
    };
    let found = (0..3)
        .map(|axis| ring_around(pos, axis))
        .find(|rings| rings.iter().all(|&p| is_ring(host, p)));
    let previous = BRIDGES
        .lock()
        .unwrap()
        .get(dimension)
        .and_then(|map| map.get(&pos).cloned());
    if let Some(previous) = &previous
        && found != Some(previous.rings)
    {
        for ring in previous.rings {
            set_formed(host, level, ring, false);
        }
    }
    match found {
        Some(rings) => {
            for ring in rings {
                set_formed(host, level, ring, true);
            }
            set_formed(host, level, pos, true);
            BRIDGES
                .lock()
                .unwrap()
                .entry(dimension)
                .or_default()
                .insert(pos, Bridge { rings, frequency });
        }
        None => {
            set_formed(host, level, pos, false);
            if let Some(map) = BRIDGES.lock().unwrap().get_mut(dimension) {
                map.remove(&pos);
            }
        }
    }
}

/// The chamber was broken: free its rings.
fn dissolve(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) {
    let removed = BRIDGES
        .lock()
        .unwrap()
        .get_mut(host.dimension())
        .and_then(|map| map.remove(&pos));
    if let Some(bridge) = removed {
        for ring in bridge.rings {
            set_formed(host, level, ring, false);
        }
    }
}

/// Drop bridges whose chamber is gone (`QuantumCluster.destroy`), freeing their rings.
pub(crate) fn sweep(host: &mut dyn ServerHost, level: LevelRef) {
    if level.game_time(host).unwrap_or(0) % CHECK_EVERY != 0 {
        return;
    }
    let centers: Vec<Pos> = BRIDGES
        .lock()
        .unwrap()
        .get(host.dimension())
        .map(|map| map.keys().copied().collect())
        .unwrap_or_default();
    for center in centers {
        if !level
            .block(host, center)
            .is_some_and(|block| block.id(host) == LINK)
        {
            dissolve(host, level, center);
        }
    }
}

/// `TransformLogic.tryTransform` for the explosion recipes
/// `transform/entangled_singularity{,_from_pearl}`: a singularity caught in an
/// explosion with an ender pearl or ender dust within a block becomes two
/// entangled singularities sharing a new frequency; the items used survive
/// the blast no more.
pub(crate) fn explosion(host: &mut dyn ServerHost, entities: &mut Vec<EntityRef>) {
    let Some(level) = host.level(host.dimension()) else {
        return;
    };
    let ids = |host: &dyn Host, entity: EntityRef| {
        host.item_entity(entity)
            .and_then(|item| item.stack(host))
            .map(|stack| (stack.item().id(host), stack))
    };
    let mut used = Vec::new();
    for &entity in entities.iter() {
        if used.contains(&entity.id()) {
            continue;
        }
        let Some((id, stack)) = ids(host, entity) else {
            continue;
        };
        if id != crate::condenser::SINGULARITY || frequency(&stack).is_some() {
            continue;
        }
        let Some(at) = entity.position(host) else {
            continue;
        };
        let Some(nearby) = level.entities_in(host, at.map(|c| c - 1.0), at.map(|c| c + 1.0)) else {
            continue;
        };
        let Some((pearl, pearl_stack)) = nearby
            .into_iter()
            .filter(|other| !used.contains(&other.id()))
            .find_map(|other| {
                ids(host, other)
                    .filter(|(id, _)| {
                        matches!(id.as_str(), "minecraft:ender_pearl" | "ae2:ender_dust")
                    })
                    .map(|(_, s)| (other, s))
            })
        else {
            continue;
        };
        let Some(result) = crate::storage::item_stack(host, "ae2:quantum_entangled_singularity", 2)
        else {
            continue;
        };
        let result = with_frequency(result, new_frequency(level.game_time(host).unwrap_or(0)));
        let spawn = at.map(|c| c.floor() + 0.5);
        let (a, b) = (entity.id(), pearl.id());
        let made = host
            .transaction(|host, tx| {
                if (ItemPlace::ItemEntity { id: a }).extract(host, tx, &ItemResource::of(&stack), 1)
                    != 1
                    || (ItemPlace::ItemEntity { id: b }).extract(
                        host,
                        tx,
                        &ItemResource::of(&pearl_stack),
                        1,
                    ) != 1
                {
                    return Err(());
                }
                level
                    .spawn_item(host, spawn[0], spawn[1], spawn[2], result.clone(), 10)
                    .ok()
                    .flatten()
                    .ok_or(())?;
                Ok(())
            })
            .is_ok();
        if made {
            used.extend([a, b]);
        }
    }
    entities.retain(|entity| !used.contains(&entity.id()));
}

struct Chamber;

#[mod_api::horizon_part]
impl BlockPart for Chamber {}

#[mod_api::horizon_part]
impl BlockEntityPart for Chamber {
    /// `EntangledSingularityFilter`: only a singularity with a frequency.
    fn can_place_item(&self, e: &mut CanPlaceItemEvent<'_>) -> Option<bool> {
        Some(frequency(e.stack).is_some())
    }

    fn block_entity_ticks(&self, _: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let Some(level) = host.level(host.dimension()) else {
            return;
        };
        if level.game_time(host).unwrap_or(0) % CHECK_EVERY != 0 {
            return;
        }
        let freq = e
            .entity
            .items
            .first()
            .and_then(Option::as_ref)
            .filter(|s| s.item().id(host) == "ae2:quantum_entangled_singularity")
            .and_then(frequency)
            .unwrap_or(0);
        check(host, level, e.pos, freq);
        let dim = host.dimension();
        let target = twin(&BRIDGES.lock().unwrap(), dim, e.pos);
        let (code, count) = if !BRIDGES
            .lock()
            .unwrap()
            .get(dim)
            .is_some_and(|m| m.contains_key(&e.pos))
        {
            (0, 0)
        } else if freq == 0 {
            (1, 0)
        } else if let Some((d, p)) = target {
            let online = ONLINE.lock().unwrap();
            let local = online.contains_key(&(dim, e.pos));
            let other = online.get(&(d, p)).map(|list| list.len());
            drop(online);
            if !local {
                (3, 0)
            } else if other.is_none() {
                (4, 0)
            } else if d == dim {
                (5, 0)
            } else if let Some((_, drives)) = remote(host, e.pos) {
                (6, drives.len() as i32)
            } else {
                (7, 0)
            }
        } else {
            (2, 0)
        };
        if e.entity.data != [code, count] {
            e.entity.data = vec![code, count];
            e.entity.nbt.insert("ae2_link_state".into(), Tag::Int(code));
            e.entity
                .nbt
                .insert("ae2_peer_drives".into(), Tag::Int(count));
            *e.reply = BlockEntityTickReply::Changed;
        }
    }

    fn screen(&self, _: &dyn Host, _: &mut ScreenEvent<'_>) -> Option<Screen> {
        Some(Screen {
            width: 176.0,
            height: 168.0,
            slots: vec![crate::screen_slot([80.0, 37.0])],
            inventory_x: 8.0,
            inventory_y: 84.0,
            own_background: true,
            own_labels: true,
            ..Screen::default()
        })
    }

    fn screen_draw(&self, host: &dyn ClientHost, e: &mut ScreenDrawEvent<'_>) {
        let [x, y] = e.origin;
        e.draw.sprite(
            "ae2:gui/me_chest",
            [0.0, 0.0, 176.0, 168.0],
            [x, y, 176.0, 168.0],
            None,
        );
        let title = host
            .translate("gui.ae2.QuantumLinkChamber")
            .unwrap_or_else(|| "Quantum Link Chamber".into());
        e.draw.text(&title, [x + 8.0, y + 6.0], 0xff404040, false);
        let code = e.data.first().copied().unwrap_or_default();
        let drives = e.data.get(1).copied().unwrap_or_default();
        if let Some(label) = host.translate(&format!("gui.ae2.horizon.link.{code}")) {
            let line = label.replace("%s", &drives.to_string());
            e.draw.text(
                &line,
                [x + 8., y + 60.],
                if matches!(code, 5 | 6) {
                    0xff135434
                } else {
                    0xff773333
                },
                false,
            );
        }
        let inventory = host
            .translate("container.inventory")
            .unwrap_or_else(|| "Inventory".into());
        e.draw
            .text(&inventory, [x + 8.0, y + 74.0], 0xff404040, false);
    }
}

struct ChamberMenu;

#[mod_api::horizon_part]
impl MenuPart for ChamberMenu {
    fn menu_slot_rules(&self, _: &dyn Host, e: &mut MenuSlotRulesEvent<'_>) {
        if e.container == MenuContainer::Main {
            e.may_place &= frequency(e.stack).is_some();
            e.max_stack = 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rings_lie_in_one_plane_around_the_link() {
        let rings = ring_around([10, 64, 10], 1);
        assert!(rings.iter().all(|p| p[1] == 64));
        assert_eq!(
            rings
                .iter()
                .filter(|p| is_corner([10, 64, 10], **p))
                .count(),
            4
        );
        assert!(!rings.contains(&[10, 64, 10]));
        let rings = ring_around([0, 0, 0], 0);
        assert!(rings.iter().all(|p| p[0] == 0));
    }

    #[test]
    fn twins_pair_up_once() {
        let dim: &'static str = "test:quantum";
        let bridge = |frequency| Bridge {
            rings: [[0; 3]; 8],
            frequency,
        };
        BRIDGES.lock().unwrap().insert(
            dim,
            HashMap::from([
                ([0, 0, 0], bridge(7)),
                ([100, 0, 0], bridge(7)),
                ([200, 0, 0], bridge(8)),
            ]),
        );
        assert_eq!(partner(dim, [0, 0, 0]), Some([100, 0, 0]));
        assert_eq!(partner(dim, [100, 0, 0]), Some([0, 0, 0]));
        assert_eq!(partner(dim, [200, 0, 0]), None);
        BRIDGES
            .lock()
            .unwrap()
            .get_mut(dim)
            .unwrap()
            .insert([300, 0, 0], bridge(7));
        assert_eq!(
            partner(dim, [0, 0, 0]),
            None,
            "three of a frequency link nothing"
        );
        BRIDGES.lock().unwrap().remove(dim);
    }
}
