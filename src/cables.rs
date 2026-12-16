use crate::placement::face_name;
use mod_api::*;

pub(crate) const GLASS: &str = "ae2:fluix_glass_cable";
pub(crate) const NEIGHBORS: [[i32; 3]; 6] = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]];
/// Fix cable arms saved before the Inscriber was included in the connection tag.
pub(crate) fn repair_inscriber_links(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) {
    sync_machine_links(host, level, pos, |_, _| true);
}

pub(crate) fn sync_machine_links(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    accepts: impl Fn(&dyn Host, Direction) -> bool,
) {
    let Some(cable) = host.block_key(GLASS) else { return };
    for (face, offset) in Direction::ALL.into_iter().zip(NEIGHBORS) {
        let neighbor = std::array::from_fn(|axis| pos[axis] + offset[axis]);
        let Some(state) = level.block_state(host, neighbor).filter(|state| state.block() == cable) else { continue };
        let property = face_name(face.opposite());
        let connects = if accepts(host, face) { "true" } else { "false" };
        if state.property(&host.block_states(), property).ok().flatten() != Some(connects) {
            host.set_block_property_with(neighbor, property, connects, BlockUpdateFlags::CLIENTS.bits() as i32);
        }
    }
}
