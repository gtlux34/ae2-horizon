use mod_api::{Direction,PlacementSource};

pub(crate) fn angles(source: PlacementSource) -> (f32,f32,bool) {
    match source {
        PlacementSource::Player { yaw, pitch, sneaking } => (yaw,pitch,sneaking),
        PlacementSource::Directional { direction } => match direction {
            Direction::South => (0.,0.,false),
            Direction::West => (90.,0.,false),
            Direction::North => (180.,0.,false),
            Direction::East => (270.,0.,false),
            Direction::Up => (0.,-90.,true),
            Direction::Down => (0.,90.,true),
        },
        _ => (0.,0.,false),
    }
}

pub(crate) fn face_name(direction: Direction) -> &'static str {
    match direction {
        Direction::Down => "down",
        Direction::Up => "up",
        Direction::North => "north",
        Direction::South => "south",
        Direction::West => "west",
        Direction::East => "east",
    }
}

pub(crate) fn drive_orientation(yaw: f32, pitch: f32) -> (Direction, &'static str) {
    let quadrant = ((f64::from(yaw) / 90.0 + 0.5).floor() as i64).rem_euclid(4) as usize;
    // As in AE2's FacingWithSpinStrategy, keep the front horizontal until the player looks steeply up or down.
    // The vertical spins keep the cabinet's top pointing along the player's horizontal look direction.
    if pitch > 65.0 {
        return (Direction::Up, ["0", "3", "2", "1"][quadrant]);
    }
    if pitch < -65.0 {
        return (Direction::Down, ["2", "3", "0", "1"][quadrant]);
    }
    let facing = [Direction::North, Direction::East, Direction::South, Direction::West][quadrant];
    (facing, "0")
}
