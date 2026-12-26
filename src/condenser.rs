//! The Matter Condenser (`CondenserBlockEntity`, `CondenserMenu`,
//! `CondenserScreen`): it voids every item and fluid put into it, turning them
//! into stored "power" (1 per item, 1 per 125 mB), capped by the storage
//! component in its cell slot (8 per byte). With enough power it fills its
//! output with matter balls (256 each) or singularities (256,000 each).

use mod_api::*;

pub(crate) const BLOCK: &str = "ae2:condenser";
pub(crate) const MATTER_BALL: &str = "ae2:matter_ball";
pub(crate) const SINGULARITY: &str = "ae2:singularity";

const INPUT: usize = 0;
const OUTPUT: usize = 1;
const STORAGE: usize = 2;
const SLOTS: usize = 3;
/// The tank fluids go into before they are condensed, one bucket at a time.
const TANK: i32 = 1000;
/// `CondenseResourceHandler`'s fluid energy factor: 1 per 125 mB.
const MB_PER_POWER: u32 = 125;
/// `CondenserBlockEntity.BYTE_MULTIPLIER`.
const BYTE_MULTIPLIER: u64 = 8;
const POWER: &str = "storedPower";
const MODE: &str = "condenser_output";
const MODE_BUTTON: i32 = 1;
const HEIGHT: f32 = 199.0;

/// `CondenserOutput` with `AEConfig`'s default costs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Output { Trash, MatterBalls, Singularity }

impl Output {
    const ALL: [Self; 3] = [Self::Trash, Self::MatterBalls, Self::Singularity];
    fn of(index: i32) -> Self { Self::ALL[index.rem_euclid(3) as usize] }
    pub(crate) fn required_power(self) -> u64 { match self { Self::Trash => 0, Self::MatterBalls => 256, Self::Singularity => 256_000 } }
    fn item(self) -> Option<&'static str> { match self { Self::Trash => None, Self::MatterBalls => Some(MATTER_BALL), Self::Singularity => Some(SINGULARITY) } }
    /// `Icon.CONDENSER_OUTPUT_*` in `states.png`.
    fn icon(self) -> [f32; 2] { [16.0 * self as u8 as f32, 112.0] }
    fn label(self) -> &'static str {
        match self { Self::Trash => "gui.tooltips.ae2.Trash", Self::MatterBalls => "gui.tooltips.ae2.MatterBalls", Self::Singularity => "gui.tooltips.ae2.Singularity" }
    }
}

/// `CondenserBlockEntity.getStorage`: the power a storage component in the cell slot can hold.
pub(crate) fn capacity(component: Option<&str>) -> u64 {
    let kb = match component {
        Some("ae2:cell_component_1k") => 1,
        Some("ae2:cell_component_4k") => 4,
        Some("ae2:cell_component_16k") => 16,
        Some("ae2:cell_component_64k") => 64,
        Some("ae2:cell_component_256k") => 256,
        _ => 0,
    };
    kb * 1024 * BYTE_MULTIPLIER
}

/// `CondenserBlockEntity.fillOutput`: how many outputs the stored power makes,
/// limited to what the output slot takes; returns (made, power left).
pub(crate) fn fill(power: u64, required: u64, room: u32) -> (u32, u64) {
    if required == 0 { return (0, power); }
    let made = (power / required).min(u64::from(room)) as u32;
    (made, power - required * u64::from(made))
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let key = r.block_key(BLOCK);
    let entity = r.block_entity_type(BLOCK).blocks(&[BLOCK]).build();
    r.block_entity_part(&entity, Condenser).expect("register condenser");
    r.block_container(&key, ModContainer { slots: SLOTS,
        faces: std::array::from_fn(|_| vec![INPUT, OUTPUT]), inputs: vec![INPUT], outputs: vec![OUTPUT],
        menu: Some(BLOCK.into()) });
    let mut tanks = ModFluidTanks::default();
    tanks.tanks = vec![TANK];
    tanks.faces = std::array::from_fn(|_| vec![0]);
    tanks.inputs = vec![0];
    r.block_fluids(&key, tanks);
    r.menu_part(BLOCK, CondenserMenu);
}

fn long(nbt: &Compound, key: &str) -> u64 {
    match nbt.get(&key.into()) { Some(Tag::Long(v)) => (*v).max(0) as u64, Some(Tag::Double(v)) => f64::from_bits(*v).max(0.0) as u64, Some(Tag::Int(v)) => (*v).max(0) as u64, _ => 0 }
}

fn int(nbt: &Compound, key: &str) -> i32 { match nbt.get(&key.into()) { Some(Tag::Int(v)) => *v, _ => 0 } }

/// The fluid in the condenser's tank, in mB, emptied.
fn drain_tank(nbt: &mut Compound) -> u32 {
    let Some(Tag::List(tanks)) = nbt.get_mut(&"fluids".into()) else { return 0 };
    let mut drained = 0;
    for tank in tanks.iter_mut() {
        if let Tag::Compound(tank) = tank && let Some(Tag::Int(amount)) = tank.get(&"Amount".into()) {
            drained += (*amount).max(0) as u32;
        }
    }
    nbt.remove(&"fluids".into());
    drained
}

struct Condenser;

#[mod_api::horizon_part]
impl BlockPart for Condenser {}

#[mod_api::horizon_part]
impl BlockEntityPart for Condenser {
    /// `CondenseItemHandler.isItemValid`: nothing goes in while the output is full.
    fn can_place_item(&self, e: &mut CanPlaceItemEvent<'_>) -> Option<bool> {
        match e.slot as usize {
            INPUT => Some(!output_full(e.entity.items.get(OUTPUT).cloned().flatten().as_ref(), Output::of(int(&e.entity.nbt, MODE)), e.entity.items.get(STORAGE).cloned().flatten().is_some())),
            _ => Some(false),
        }
    }

    fn block_entity_ticks(&self, _: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) { e.ticks = true; }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let mut changed = false;
        let mut power = long(&e.entity.nbt, POWER);
        let storage = capacity(e.entity.items[STORAGE].as_ref().map(|stack| stack.item().id(host)).as_deref());
        if let Some(stack) = e.entity.items[INPUT].take() {
            power += u64::from(stack.count());
            changed = true;
        }
        let mb = drain_tank(&mut e.entity.nbt);
        if mb > 0 {
            let carry = int(&e.entity.nbt, "fluid_remainder").max(0) as u32 + mb;
            power += u64::from(carry / MB_PER_POWER);
            e.entity.nbt.insert("fluid_remainder".into(), Tag::Int((carry % MB_PER_POWER) as i32));
            changed = true;
        }
        power = power.min(storage);
        let output = Output::of(int(&e.entity.nbt, MODE));
        if let Some(id) = output.item() && let Some(one) = crate::storage::item_stack(host, id, 1) {
            let current = e.entity.items[OUTPUT].clone();
            let same = current.as_ref().is_none_or(|stack| stack.item() == one.item());
            let max = host.max_stack_size(one.item()).unwrap_or(64);
            let room = if same { max - current.as_ref().map_or(0, ItemStack::count) } else { 0 };
            let (made, left) = fill(power, output.required_power(), room);
            if made > 0 && let Some(stack) = crate::storage::item_stack(host, id, current.map_or(0, |s| s.count()) + made) {
                e.entity.items[OUTPUT] = Some(stack);
                power = left;
                changed = true;
            }
        }
        if power != long(&e.entity.nbt, POWER) {
            e.entity.nbt.insert(POWER.into(), Tag::Long(power as i64));
            changed = true;
        }
        let data = vec![(power >> 15) as i32 & 0x7fff, power as i32 & 0x7fff, (storage >> 15) as i32 & 0x7fff, storage as i32 & 0x7fff, output as i32];
        if e.entity.data != data { e.entity.data = data; changed = true; }
        if changed { *e.reply = BlockEntityTickReply::Changed; }
    }

    fn screen(&self, _: &dyn Host, _: &mut ScreenEvent<'_>) -> Option<Screen> {
        Some(Screen { width: 176.0, height: HEIGHT,
            slots: vec![crate::screen_slot([51.0, 52.0]), crate::screen_slot([105.0, 52.0]), crate::screen_slot([101.0, 26.0])],
            inventory_x: 8.0, inventory_y: HEIGHT - 82.0, own_background: true, own_labels: true, ..Screen::default() })
    }

    fn screen_click(&self, _: &dyn ClientHost, e: &mut ScreenClickEvent<'_>) -> Option<i32> {
        let [x, y] = e.at;
        ((129.0..145.0).contains(&x) && (53.0..69.0).contains(&y)).then_some(MODE_BUTTON)
    }

    fn menu_button(&self, _: &mut dyn ServerHost, e: &mut MenuButtonEvent<'_>) {
        if e.context.id != MODE_BUTTON { return; }
        let nbt = &mut e.entity.nbt;
        let next = (int(nbt, MODE) + 1).rem_euclid(3);
        nbt.insert(MODE.into(), Tag::Int(next));
    }

    fn screen_draw(&self, host: &dyn ClientHost, e: &mut ScreenDrawEvent<'_>) {
        let [x, y] = e.origin;
        let texture = "ae2:gui/condenser";
        e.draw.sprite(texture, [0.0, 0.0, 176.0, HEIGHT], [x, y, 176.0, HEIGHT], crate::terminal_ui::tint());
        let title = host.translate("gui.ae2.Condenser").unwrap_or_else(|| "Matter Condenser".into());
        e.draw.text(&title, [x + 8.0, y + 6.0], crate::terminal_ui::ink(), false);
        let inventory = host.translate("container.inventory").unwrap_or_else(|| "Inventory".into());
        e.draw.text(&inventory, [x + 8.0, y + HEIGHT - 94.0], crate::terminal_ui::ink(), false);
        let get = |i: usize| e.data.get(i).copied().unwrap_or(0).max(0) as u64;
        let (power, max) = ((get(0) << 15) | get(1), (get(2) << 15) | get(3));
        if max > 0 && power > 0 {
            let bar = (18.0 * power as f32 / max as f32).ceil().min(18.0);
            e.draw.sprite(texture, [176.0, 18.0 - bar, 6.0, bar], [x + 120.0, y + 25.0 + 18.0 - bar, 6.0, bar], None);
        }
        let output = Output::of(e.data.get(4).copied().unwrap_or(0));
        crate::upgrades::draw_setting_button(e.draw, [x + 129.0, y + 53.0], output.icon());
        *SHOWN.lock().unwrap() = (power, max, output);
    }
}

/// What the open condenser screen shows, for its tooltips.
static SHOWN: std::sync::Mutex<(u64, u64, Output)> = std::sync::Mutex::new((0, 0, Output::Trash));

/// The mode button's and the power bar's tooltips.
pub(crate) fn foreground(host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &ScreenView<'_>) {
    if screen.menu != Some(BLOCK) { return; }
    let [x, y, _, _] = screen.rect;
    let [mx, my] = screen.mouse;
    let (power, max, output) = *SHOWN.lock().unwrap();
    let tip = if (129.0..145.0).contains(&(mx - x)) && (53.0..69.0).contains(&(my - y)) {
        let text = host.translate(output.label()).unwrap_or_else(|| format!("{output:?}"));
        text.replace("%s", &output.required_power().to_string()).lines().next().unwrap_or_default().to_owned()
    } else if (120.0..126.0).contains(&(mx - x)) && (25.0..43.0).contains(&(my - y)) {
        format!("{} {power} / {max}", host.translate("gui.ae2.StoredEnergy").unwrap_or_else(|| "Stored Energy".into()))
    } else { return };
    let width = draw.text_width(&tip) + 8.0;
    draw.fill([mx + 8.0, my - 12.0, width, 16.0], 0xf0100010);
    draw.text(&tip, [mx + 12.0, my - 8.0], 0xffffffff, true);
}

/// `CondenserBlockEntity.canAddOutput`.
fn output_full(output: Option<&ItemStack>, mode: Output, has_storage: bool) -> bool {
    if !has_storage { return false; }
    mode.item().is_some() && output.is_some_and(|stack| stack.count() >= 64)
}

struct CondenserMenu;

#[mod_api::horizon_part]
impl MenuPart for CondenserMenu {
    fn menu_slot_rules(&self, host: &dyn Host, e: &mut MenuSlotRulesEvent<'_>) {
        if e.container != MenuContainer::Main { return; }
        match e.slot as usize {
            OUTPUT => e.may_place = false,
            STORAGE => { e.may_place &= capacity(Some(&e.stack.item().id(host))) > 0; e.max_stack = 1; }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn components_hold_eight_power_per_byte() {
        assert_eq!(capacity(Some("ae2:cell_component_1k")), 8_192);
        assert_eq!(capacity(Some("ae2:cell_component_64k")), 524_288);
        assert_eq!(capacity(Some("minecraft:stone")), 0);
        assert!(capacity(Some("ae2:cell_component_64k")) >= Output::Singularity.required_power());
        assert!(capacity(Some("ae2:cell_component_16k")) < Output::Singularity.required_power());
    }

    #[test]
    fn fill_makes_what_power_and_room_allow() {
        assert_eq!(fill(1_000, 256, 64), (3, 232));
        assert_eq!(fill(1_000, 256, 2), (2, 488));
        assert_eq!(fill(1_000, 0, 64), (0, 1_000));
        assert_eq!(fill(300_000, 256_000, 64), (1, 44_000));
    }

    #[test]
    fn output_cycles() {
        assert_eq!(Output::of(3), Output::Trash);
        assert_eq!(Output::of(-1), Output::Singularity);
        assert_eq!(Output::MatterBalls.icon(), [16.0, 112.0]);
    }
}
