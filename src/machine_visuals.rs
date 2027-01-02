use crate::{DRIVE_SLOTS, storage};
use mod_api::*;

const CELL_TEXTURE: &str = "ae2:block/drive/drive_cells";
pub(crate) const DRIVE_LED: &str = "ae2:block/drive/led";
const BAY_FRONT: f32 = 1.0;
const STAMP_TEXTURE: &str = "ae2:block/inscriber_inside";
const FULL_LIGHT: u32 = 0xf0f0;
pub(crate) const INSCRIBER_ITEMS: &str = "ae2:inscriber_items";
pub(crate) const PRESS_STARTED: &str = "ae2:press_started";
pub(crate) const PRESS_INPUTS: &str = "ae2:press_inputs";
pub(crate) const PRESS_RESULT: &str = "ae2:press_result";

/// Turn the north-facing machine's renderer with its baked block model.
pub(crate) fn orient(host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) -> Direction {
    let states = host.block_states();
    let facing = event.state.property(&states, "facing").ok().flatten();
    let (direction, axis, angle) = match facing {
        Some("east") => (Direction::East, [0.0, 1.0, 0.0], -90.0),
        Some("south") => (Direction::South, [0.0, 1.0, 0.0], 180.0),
        Some("west") => (Direction::West, [0.0, 1.0, 0.0], 90.0),
        Some("up") => (Direction::Up, [1.0, 0.0, 0.0], 90.0),
        Some("down") => (Direction::Down, [1.0, 0.0, 0.0], -90.0),
        _ => (Direction::North, [0.0, 1.0, 0.0], 0.0),
    };
    if angle != 0.0 {
        event.draw.rotate_about(axis, angle, [0.5; 3]);
    }
    if let Some(spin) = event.state.property(&states, "spin").ok().flatten()
        .and_then(|value| value.parse::<u8>().ok()).filter(|spin| (1..=3).contains(spin))
    {
        event.draw.rotate_about([0.0, 0.0, 1.0], -90.0 * f32::from(spin), [0.5; 3]);
    }
    direction
}

pub(crate) fn front_light(host: &dyn ClientHost, event: &BlockEntitySubmitEvent<'_>, facing: Direction) -> u32 {
    let light = event.draw.light();
    let Some(level) = host.level(host.dimension()) else { return light };
    let offset = crate::cables::NEIGHBORS[facing as usize];
    let front = std::array::from_fn(|axis| event.pos[axis] + offset[axis]);
    let sky = level.brightness(host, LightLayer::Sky, front).map_or(light & 0xff, |value| {
        (value.clamp(0, 15) as u32) << 4
    });
    let block = level.brightness(host, LightLayer::Block, front).map_or((light >> 8) & 0xff, |value| {
        (value.clamp(0, 15) as u32) << 4
    });
    sky | (block << 8)
}

pub(crate) fn open_light(host: &dyn ClientHost, event: &BlockEntitySubmitEvent<'_>, front: Direction) -> u32 {
    let mut light = event.draw.light();
    for side in Direction::ALL {
        if side == front.opposite() { continue; }
        let neighbor = front_light(host, event, side);
        light = (light & 0xff).max(neighbor & 0xff) | (light & 0xff00).max(neighbor & 0xff00);
    }
    light
}

pub(crate) fn drive(host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
    let Some(Tag::IntArray(bays)) = event.entity.nbt.get(&"ae2:bays".into()) else { return };
    if !bays.iter().take(DRIVE_SLOTS).any(|&data| (1..=10).contains(&(data >> 24))) {
        event.draw.keep();
        return;
    }
    let powered = event.state.property(&host.block_states(), "powered").ok().flatten() == Some("true");
    let previous_light = event.draw.light();
    event.draw.push();
    let facing = orient(host, event);
    let light = front_light(host, event, facing);
    event.draw.set_light(light);
    let led = powered.then(|| Identifier::parse(DRIVE_LED).ok().and_then(|id| host.render_assets().model(&id).ok())).flatten();
    for (index, &data) in bays.iter().take(DRIVE_SLOTS).enumerate() {
        let tier = (data >> 24) - 1;
        if !(0..10).contains(&tier) {
            continue;
        }
        // The Java drive places bay 0 on the upper left, viewed from the front.
        let x = (9 - (index % 2) as i32 * 8) as f32;
        let y = (13 - (index / 2) as i32 * 3) as f32;
        let v = ((tier % 5) * 2) as f32;
        let u = if tier>=5 {6.0}else{0.0};
        let front = CubeFace::new(CELL_TEXTURE).with_uv([u, v, u+6.0, v + 2.0]);
        let side = CubeFace::new(CELL_TEXTURE).with_uv([u+6.0, v, u, v + 2.0]);
        event.draw.cube([x, y, BAY_FRONT], [x + 6.0, y + 2.0, BAY_FRONT + 2.0],
            [Some(side), Some(side), Some(front), None, None, None], 0xffffff);

        if powered && let Some(led) = led {
            let color = data as u32 & 0xffffff;
            event.draw.set_light(FULL_LIGHT);
            event.draw.push();
            event.draw.translate([x / 16.0, y / 16.0, BAY_FRONT / 16.0]);
            let _ = event.draw.model(led, 0xff000000 | color);
            event.draw.pop();
            event.draw.set_light(light);
        }
    }
    event.draw.set_light(previous_light);
    event.draw.pop();
    event.draw.keep();
}

pub(crate) fn inscriber(host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
    let press = match event.entity.nbt.get(&PRESS_STARTED.into()) {
        Some(Tag::Long(start)) if *start >= 0 => {
            ((event.draw.game_time().saturating_sub(*start) as f32 + event.draw.partial()) / 16.0).clamp(0.0, 1.0)
        }
        _ => 1.0,
    };
    // Match the NeoForge press's quick approach, slight overshoot and slow release.
    let compression = if press < 0.5 {
        let x = press * 2.0 - 1.0;
        1.0 + 2.70158 * x.powi(3) + 1.70158 * x.powi(2)
    } else {
        1.0 - (press * 2.0 - 1.0).powi(5)
    };
    // Keep the two textured faces apart at the peak of the easing overshoot.
    let gap = (0.2 * (1.0 - compression)).max(-0.015);
    let previous_light = event.draw.light();
    event.draw.push();
    let facing = orient(host, event);
    event.draw.set_light(front_light(host, event, facing));
    draw_inscriber_stamps(event.draw, gap);

    if let Some(Tag::List(items)) = event.entity.nbt.get(&INSCRIBER_ITEMS.into()) {
        let inputs = match event.entity.nbt.get(&PRESS_INPUTS.into()) {
            Some(Tag::List(snapshot)) if press < 1.0 => snapshot,
            _ => items,
        };
        let result = event.entity.nbt.get(&PRESS_RESULT.into()).filter(|tag| nonempty_item(tag));
        let pressed = (0.5..1.0).contains(&press) && result.is_some();
        let plates = if pressed { items } else { inputs };
        let center = if pressed { result }
            else if inputs.iter().take(3).any(nonempty_item) { inputs.get(2) }
            else { items.get(3) };
        draw_inscriber_item(host, event.draw, plates.first(), 0.5 + gap.max(0.0));
        draw_inscriber_item(host, event.draw, plates.get(1), 0.5 - gap.max(0.0));
        draw_inscriber_item(host, event.draw, center, 0.5);
    }
    event.draw.set_light(previous_light);
    event.draw.pop();
    if press >= 1.0 {
        event.draw.keep();
    }
}

fn draw_inscriber_stamps(draw: &mut dyn BlockEntityDrawContext, gap: f32) {
    let left = 0.125;
    let right = 0.875;
    let upper = 0.52 + gap;
    let lower = 0.48 - gap;
    let top = 0.92;
    let bottom = 0.08;
    let edge = 2.0 + 16.0 * (0.4 - gap);
    let draw_face = |draw: &mut dyn BlockEntityDrawContext, corners, uv| {
        draw.quad(STAMP_TEXTURE, corners, uv, 0xffffff);
    };
    draw_face(draw, [[right, upper, left], [right, upper, right], [left, upper, right], [left, upper, left]], [2.0, 2.0, 14.0, 14.0]);
    draw_face(draw, [[left, lower, left], [left, lower, right], [right, lower, right], [right, lower, left]], [2.0, 2.0, 14.0, 14.0]);
    draw_face(draw, [[right, top, left], [right, upper, left], [left, upper, left], [left, top, left]], [14.0, edge, 2.0, 2.0]);
    draw_face(draw, [[left, top, right], [left, upper, right], [right, upper, right], [right, top, right]], [2.0, edge, 14.0, 2.0]);
    draw_face(draw, [[right, lower, left], [right, bottom, left], [left, bottom, left], [left, lower, left]], [14.0, 2.0, 2.0, edge]);
    draw_face(draw, [[left, lower, right], [left, bottom, right], [right, bottom, right], [right, lower, right]], [2.0, 2.0, 14.0, edge]);
}

fn nonempty_item(tag: &Tag) -> bool {
    matches!(tag, Tag::String(id) if id.to_string().is_ok_and(|id| !id.is_empty()))
}

fn draw_inscriber_item(
    host: &dyn ClientHost,
    draw: &mut dyn BlockEntityDrawContext,
    item: Option<&Tag>,
    y: f32,
) {
    let Some(Tag::String(id)) = item else { return };
    let Ok(id) = id.to_string() else { return };
    let Some(stack) = storage::item_stack(host, &id, 1) else { return };
    draw.push();
    draw.translate([0.5, y, 0.5]);
    draw.rotate_about([1.0, 0.0, 0.0], 90.0, [0.0; 3]);
    draw.scale([5.0 / 12.0; 3]);
    draw.item(&stack, ItemDisplayContext::OnShelf, None, 0);
    draw.pop();
}
