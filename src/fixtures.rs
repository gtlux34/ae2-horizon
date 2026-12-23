//! The Charged Quartz Fixture (`QuartzFixtureBlock`) and the Light Detecting
//! Fixture (`LightDetectorBlock`, `LightDetectorBlockEntity`). Both are small
//! rods on the face of a block; the data files give them the amethyst
//! cluster's placement, survival and waterlogging, and this module adds AE2's
//! `odd` model variant and the detector's redstone signal.

use mod_api::*;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

type Pos = [i32; 3];

pub(crate) const FIXTURE: &str = "ae2:quartz_fixture";
pub(crate) const DETECTOR: &str = "ae2:light_detector";
/// `LightDetectorBlockEntity.commonTick`: the light is read every 30 ticks.
const CHECK_EVERY: i64 = 30;

/// The light each detector last read (`lastLight`).
static LIGHT: LazyLock<Mutex<HashMap<Pos, u8>>> = LazyLock::new(Default::default);

pub(crate) fn reset() { LIGHT.lock().unwrap().clear(); }

/// `QuartzFixtureBlock.getStateForPlacement`: the model alternates on odd positions.
pub(crate) fn odd(pos: Pos) -> bool { (pos[0] + pos[1] + pos[2]).rem_euclid(2) != 0 }

/// `LightDetectorBlock.getSignal`: the raw brightness minus 6, once it saw any light.
pub(crate) fn signal(light: u8) -> i32 { if light == 0 { 0 } else { (i32::from(light) - 6).max(0) } }

/// `Level.getMaxLocalRawBrightness`: the larger of the darkened sky light and the block light.
pub(crate) fn raw_brightness(sky: i32, block: i32, darken: i32) -> u8 { (sky - darken).max(block).clamp(0, 15) as u8 }

pub(crate) fn register(r: &mut dyn Registrar) {
    for id in [FIXTURE, DETECTOR] {
        let key = r.block_key(id);
        r.block_part(key, Fixture { detector: id == DETECTOR });
    }
    let entity = r.block_entity_type(DETECTOR).blocks(&[DETECTOR]).build();
    r.block_entity_part(&entity, Detector).expect("register light detector");
}

struct Fixture { detector: bool }

#[mod_api::horizon_part]
impl BlockPart for Fixture {
    fn state_for_placement(&self, level: &dyn LevelHost, e: &mut StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let pos = [e.context.pos.x, e.context.pos.y, e.context.pos.z];
        let state = level.state_with_property(e.state, "facing", crate::placement::face_name(e.context.face))?;
        let state = level.state_with_property(state, "odd", if odd(pos) { "true" } else { "false" })?;
        Some(Some(state))
    }

    fn is_signal_source(&self, _: &dyn LevelHost, e: &mut IsSignalSourceEvent) { if self.detector { e.source = true; } }

    fn block_signal(&self, _: &dyn LevelHost, e: &mut BlockSignalEvent) {
        if !self.detector { return; }
        let light = LIGHT.lock().unwrap().get(&[e.pos.x, e.pos.y, e.pos.z]).copied().unwrap_or(0);
        e.signal = e.signal.max(signal(light));
    }
}

struct Detector;

#[mod_api::horizon_part]
impl BlockPart for Detector {}

#[mod_api::horizon_part]
impl BlockEntityPart for Detector {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) { e.ticks = true; }

    /// `LightDetectorBlockEntity.updateLight`: tell the neighbours when the light changed.
    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let Some(level) = host.level(host.dimension()) else { return };
        if level.game_time(host).unwrap_or(0) % CHECK_EVERY != 0 { return; }
        let sky = level.brightness(host, LightLayer::Sky, e.pos).unwrap_or(0);
        let block = level.brightness(host, LightLayer::Block, e.pos).unwrap_or(0);
        let light = raw_brightness(sky, block, level.get_sky_darken(host).unwrap_or(0));
        if LIGHT.lock().unwrap().insert(e.pos, light) != Some(light)
            && let Some(state) = level.block_state(host, e.pos) {
            let _ = level.update_neighbors(host, e.pos, state, NeighbourUpdate::Neighbours);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn odd_alternates() {
        assert!(!odd([0, 0, 0]));
        assert!(odd([1, 0, 0]));
        assert!(odd([-1, 0, 0]));
        assert!(!odd([1, -1, 2]));
    }

    #[test]
    fn detector_signal_follows_light() {
        assert_eq!(signal(0), 0);
        assert_eq!(signal(5), 0);
        assert_eq!(signal(15), 9);
        assert_eq!(raw_brightness(15, 3, 11), 4);
        assert_eq!(raw_brightness(15, 3, 0), 15);
        assert_eq!(raw_brightness(0, 12, 0), 12);
    }
}
