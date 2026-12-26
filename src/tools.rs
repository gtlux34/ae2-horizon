//! Hand tools: the quartz cutting knives (`QuartzCuttingKnifeItem`), the
//! Charged Staff (`ChargedStaffItem`) and the Entropy Manipulator
//! (`EntropyManipulatorItem`). The fluix tools are data only.

use mod_api::*;

use crate::wireless::Battery;

pub(crate) const CERTUS_KNIFE: &str = "ae2:certus_quartz_cutting_knife";
pub(crate) const NETHER_KNIFE: &str = "ae2:nether_quartz_cutting_knife";
pub(crate) const STAFF: &str = "ae2:charged_staff";
pub(crate) const ENTROPY: &str = "ae2:entropy_manipulator";

/// `AEItems.*_QUARTZ_KNIFE`: `durability(50)`.
const KNIFE_DURABILITY: u32 = 50;
/// `AEConfig.chargedStaffBattery`.
pub(crate) const STAFF_BATTERY: Battery = Battery { base: 8_000, per_card: 0 };
/// `AEConfig.entropyManipulatorBattery`.
pub(crate) const ENTROPY_BATTERY: Battery = Battery { base: 200_000, per_card: 0 };
/// `ChargedStaffItem.hurtEnemy`: 300 AE a hit, for 6 magic damage.
const STAFF_COST: u32 = 300;
/// `EntropyManipulatorItem.ENERGY_PER_USE`.
const ENTROPY_COST: u32 = 1_600;

/// The battery of a hand tool, for the Charger and the charge bar.
pub(crate) fn battery(id: &str) -> Option<Battery> {
    match id { STAFF => Some(STAFF_BATTERY), ENTROPY => Some(ENTROPY_BATTERY), _ => crate::ammo::battery(id) }
}

/// `QuartzCuttingKnifeItem` as a crafting tool: a craft wears it by one.
pub(crate) fn worn(damage: u32) -> Option<u32> { (damage + 1 < KNIFE_DURABILITY).then_some(damage + 1) }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode { Heat, Cool }

/// What an entropy recipe matches: a block, or a fluid (a source, or flowing).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Input { Block(&'static str), Fluid(&'static str) }

/// What it leaves: a block, a fluid source, flowing fluid, nothing, or a drop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Output { Block(&'static str), Source(&'static str), Flowing(&'static str), Drop(&'static str) }

/// The `ae2:entropy` recipes of AE2 v26.3.3 (`data/ae2/recipe/entropy`). The
/// recipe type is AE2's own and not loaded here, so they live in code.
pub(crate) const RECIPES: [(Mode, Input, Output); 10] = [
    (Mode::Cool, Input::Fluid("minecraft:flowing_water"), Output::Drop("minecraft:snowball")),
    (Mode::Cool, Input::Block("minecraft:grass_block"), Output::Block("minecraft:dirt")),
    (Mode::Cool, Input::Fluid("minecraft:lava"), Output::Block("minecraft:obsidian")),
    (Mode::Cool, Input::Block("minecraft:stone_bricks"), Output::Block("minecraft:cracked_stone_bricks")),
    (Mode::Cool, Input::Block("minecraft:stone"), Output::Block("minecraft:cobblestone")),
    (Mode::Cool, Input::Fluid("minecraft:water"), Output::Block("minecraft:ice")),
    (Mode::Heat, Input::Block("minecraft:cobblestone"), Output::Block("minecraft:stone")),
    (Mode::Heat, Input::Block("minecraft:ice"), Output::Source("minecraft:water")),
    (Mode::Heat, Input::Block("minecraft:snow"), Output::Flowing("minecraft:water")),
    (Mode::Heat, Input::Fluid("minecraft:water"), Output::Block("minecraft:air")),
];

/// `EntropyManipulatorItem.findRecipe`.
pub(crate) fn find(mode: Mode, block: &str, fluid: Option<&str>) -> Option<Output> {
    RECIPES.iter().find(|(m, input, _)| *m == mode && match input {
        Input::Block(id) => *id == block,
        Input::Fluid(id) => fluid == Some(id),
    }).map(|(_, _, output)| *output)
}

pub(crate) fn register(r: &mut dyn Registrar) {
    for id in [CERTUS_KNIFE, NETHER_KNIFE] { let key = r.item_key(id); r.item_part(key, Knife); }
    let staff = r.item_key(STAFF);
    r.item_part(staff, Powered(STAFF_BATTERY));
    let entropy = r.item_key(ENTROPY);
    r.item_part(entropy, Powered(ENTROPY_BATTERY));
}

struct Knife;

#[mod_api::horizon_part]
impl ItemPart for Knife {
    fn use_item(&self,side:HostSide<'_>,e:&mut UseItemEvent<'_>)->Option<InteractionResult>{crate::knife::open(side,e)}
    fn crafting_remainder(&self, _: &dyn Host, e: &mut CraftingRemainderEvent<'_>) {
        *e.remainder = worn(e.stack.damage()).map(|damage| { let mut knife = e.stack.clone(); knife.set_damage(damage); knife });
    }
}

/// The charge bar, the tooltip and the use of a powered hand tool.
struct Powered(Battery);

/// Take `ae` from the tool in the player's main hand, only if it holds more
/// (`getAECurrentPower(item) > cost`).
fn pay(host: &mut dyn ServerHost, player: u128, ae: u32) -> bool {
    if crate::wireless::held_charge(host, player) <= ae { return false; }
    host.transaction(|host, tx| if crate::wireless::drain(host, tx, player, ae) == ae { Ok(()) } else { Err(()) }).is_ok()
}

#[mod_api::horizon_part]
impl ItemPart for Powered {
    fn item_bar(&self, _: &dyn ClientHost, e: &mut ItemBarEvent<'_>) { *e.bar = Some(crate::wireless::charge_bar(self.0, e.stack)); }

    fn tooltip(&self, host: &dyn ClientHost, e: &mut TooltipEvent<'_>) { crate::wireless::battery_tooltip(host, self.0, e.stack, e.lines); }

    /// `ChargedStaffItem.hurtEnemy` (6 magic damage) and
    /// `EntropyManipulatorItem.hurtEnemy` (8 seconds of fire).
    fn hurt_enemy(&self, host: &mut dyn ServerHost, e: &mut HurtEnemyEvent<'_>) {
        let Some(player) = host.acting_player() else { return };
        let Some(target) = host.entity(e.entity) else { return };
        if self.0 == STAFF_BATTERY {
            if pay(host, player.uuid(), STAFF_COST) { let _ = target.hurt(host, "minecraft:magic", 6.0, None, None); }
        } else if pay(host, player.uuid(), ENTROPY_COST) {
            let _ = target.set_remaining_fire_ticks(host, 8 * 20);
        }
    }

    /// `EntropyManipulatorItem.useOn`: heat (or cool, sneaking) the block clicked.
    fn use_on(&self, side: HostSide, e: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        if self.0 != ENTROPY_BATTERY { return None; }
        let HostSide::Server(host) = side else { return Some(InteractionResult::Success) };
        Some(entropy(host, e.player, e.pos, e.face))
    }

    /// `EntropyManipulatorItem.use`: aimed at a fluid, act on it.
    fn use_item(&self, side: HostSide<'_>, e: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        if self.0 != ENTROPY_BATTERY { return None; }
        let HostSide::Server(host) = side else { return None };
        let player = host.player(e.player)?;
        let hit = player.entity().pick_with_fluids(host, 5.0, true)?;
        let level = player.level(host)?;
        if hit.miss || level.fluid_state(host, hit.block).is_none_or(|fluid| fluid.is_empty()) { return None; }
        let face = match hit.face { BlockFace::Down => [0, -1, 0], BlockFace::Up => [0, 1, 0], BlockFace::North => [0, 0, -1], BlockFace::South => [0, 0, 1], BlockFace::West => [-1, 0, 0], _ => [1, 0, 0] };
        Some(entropy(host, e.player, hit.block, face))
    }
}

fn entropy(host: &mut dyn ServerHost, uuid: u128, pos: [i32; 3], face: [i32; 3]) -> InteractionResult {
    let Some(player) = host.player(uuid) else { return InteractionResult::Pass };
    let Some(level) = player.level(host) else { return InteractionResult::Pass };
    if crate::wireless::held_charge(host, uuid) <= ENTROPY_COST { return InteractionResult::Pass; }
    if player.may_build(host) != Some(true) { return InteractionResult::Fail; }
    let cool = player.is_secondary_use_active(host) == Some(true);
    let block = level.block(host, pos).map(|key| key.id(host)).unwrap_or_default();
    let fluid = level.fluid_state(host, pos).filter(|f| !f.is_empty())
        .map(|f| f.fluid.id(host));
    let mode = if cool { Mode::Cool } else { Mode::Heat };
    if let Some(output) = find(mode, &block, fluid.as_deref()) {
        if !pay(host, uuid, ENTROPY_COST) { return InteractionResult::Fail; }
        apply(host, level, pos, output, mode);
        return InteractionResult::Success;
    }
    if cool { return InteractionResult::Fail; }
    if block == "minecraft:tnt" {
        level.remove_block(host, pos, false);
        let _ = level.spawn_entity(host, "minecraft:tnt", [f64::from(pos[0]) + 0.5, f64::from(pos[1]), f64::from(pos[2]) + 0.5], &EntitySpawn::new(SpawnBody::General));
        return InteractionResult::Success;
    }
    if smelt(host, level, uuid, pos) { return InteractionResult::Success; }
    // applyFlintAndSteelEffect: light the air in front of the face.
    let front = [pos[0] + face[0], pos[1] + face[1], pos[2] + face[2]];
    let air = level.block_state(host, front).is_some_and(|state| host.block_states().is_air(state) == Some(true));
    if air && let Some(fire) = host.block_key("minecraft:fire").and_then(|key| host.block_state_default(key)) && pay(host, uuid, ENTROPY_COST) {
        let _ = level.set_block(host, front, fire, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
        let at = front.map(|c| f64::from(c) + 0.5);
        let _ = level.play_sound(host, "minecraft:item.flintandsteel.use", at, SoundSource::Players, 1.0, 1.0);
    }
    InteractionResult::Success
}

fn set(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], id: &str) {
    if let Some(state) = host.block_key(id).and_then(|key| host.block_state_default(key)) {
        let _ = level.set_block(host, pos, state, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
    }
}

/// `EntropyManipulatorItem.applyRecipe`.
fn apply(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], output: Output, mode: Mode) {
    match output {
        Output::Block(id) | Output::Source(id) => set(host, level, pos, id),
        Output::Flowing(id) => {
            set(host, level, pos, id);
            host.set_block_property_with(pos, "level", "1", (BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS).bits() as i32);
        }
        Output::Drop(id) => {
            set(host, level, pos, "minecraft:air");
            if let Some(stack) = crate::storage::item_stack(host, id, 1) {
                let _ = level.spawn_item(host, f64::from(pos[0]) + 0.5, f64::from(pos[1]) + 0.5, f64::from(pos[2]) + 0.5, stack, 10);
            }
        }
    }
    if mode == Mode::Heat {
        let _ = level.play_sound(host, "minecraft:block.fire.extinguish", pos.map(|c| f64::from(c) + 0.5), SoundSource::Blocks, 0.5, 2.6);
    }
}

/// `EntropyManipulatorItem.performInWorldSmelting`: every drop must smelt; a
/// drop that smelts into a block other than this one becomes the block.
fn smelt(host: &mut dyn ServerHost, level: LevelRef, uuid: u128, pos: [i32; 3]) -> bool {
    let Some(block) = level.block(host, pos) else { return false };
    let Ok(Some(drops)) = level.block_drops(host, pos, None, None) else { return false };
    let Ok(kind) = Identifier::parse("minecraft:smelting") else { return false };
    let mut placed = None;
    let mut items = Vec::new();
    for drop in drops {
        let Ok(Some(found)) = level.recipe_for(host, &kind, &RecipeInput::Single(drop)) else { return false };
        let made = host.block_key(&found.output.item().id(host)).filter(|key| host.block_state_default(*key).is_some_and(|state| host.block_states().is_air(state) == Some(false)));
        if let Some(key) = made {
            if key == block { return false; }
            if placed.is_none() { placed = Some(key); continue; }
        }
        items.push(found.output);
    }
    if placed.is_none() && items.is_empty() { return false; }
    if !pay(host, uuid, ENTROPY_COST) { return false; }
    let state = placed.and_then(|key| host.block_state_default(key));
    match state { Some(state) => { let _ = level.set_block(host, pos, state, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS); } None => set(host, level, pos, "minecraft:air") }
    for stack in items { let _ = level.pop_resource(host, pos, stack); }
    let _ = level.play_sound(host, "minecraft:item.flintandsteel.use", pos.map(|c| f64::from(c) + 0.5), SoundSource::Players, 1.0, 1.0);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knife_wears_out_after_fifty_crafts() {
        assert_eq!(worn(0), Some(1));
        assert_eq!(worn(48), Some(49));
        assert_eq!(worn(49), None);
    }

    #[test]
    fn entropy_recipes_follow_mode() {
        assert_eq!(find(Mode::Heat, "minecraft:cobblestone", None), Some(Output::Block("minecraft:stone")));
        assert_eq!(find(Mode::Cool, "minecraft:stone", None), Some(Output::Block("minecraft:cobblestone")));
        assert_eq!(find(Mode::Cool, "minecraft:lava", Some("minecraft:lava")), Some(Output::Block("minecraft:obsidian")));
        assert_eq!(find(Mode::Heat, "minecraft:water", Some("minecraft:water")), Some(Output::Block("minecraft:air")));
        assert_eq!(find(Mode::Cool, "minecraft:water", Some("minecraft:flowing_water")), Some(Output::Drop("minecraft:snowball")));
        assert_eq!(find(Mode::Heat, "minecraft:dirt", None), None);
    }

    #[test]
    fn batteries() {
        assert_eq!(battery(STAFF), Some(STAFF_BATTERY));
        assert_eq!(battery(ENTROPY).map(|b| b.base), Some(200_000));
        assert_eq!(battery("ae2:wireless_terminal"), None);
    }
}
