use crate::{core::FuzzyMode, network_status::TOOL, terminal};
use mod_api::*;
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Card { Capacity, Crafting, Equal, Energy, Fuzzy, Inverter, Redstone, Speed, Void }

impl Card {
    pub(crate) const ALL: [Self; 9] = [Self::Capacity, Self::Crafting, Self::Equal, Self::Energy,
        Self::Fuzzy, Self::Inverter, Self::Redstone, Self::Speed, Self::Void];

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Capacity => "ae2:capacity_card", Self::Crafting => "ae2:crafting_card",
            Self::Equal => "ae2:equal_distribution_card", Self::Energy => "ae2:energy_card",
            Self::Fuzzy => "ae2:fuzzy_card", Self::Inverter => "ae2:inverter_card",
            Self::Redstone => "ae2:redstone_card", Self::Speed => "ae2:speed_card", Self::Void => "ae2:void_card",
        }
    }

    pub(crate) fn from_id(id: &str) -> Option<Self> { Self::ALL.into_iter().find(|card| card.id() == id) }
    pub(crate) fn of(host: &dyn Host, stack: &ItemStack) -> Option<Self> { Self::from_id(&stack.item().id(host)) }

    pub(crate) fn limit(self, device: &str) -> usize {
        use Card::*;
        match (device, self) {
            (id, Energy) if crate::wireless::has_energy_panel(id) => 2,
            (crate::devices::IO, Speed) => 3,
            (crate::devices::IO, Redstone) | (crate::devices::EMITTER, Fuzzy | Crafting) => 1,
            (crate::autocrafting::ASSEMBLER, Speed) => 5,
            (crate::inscriber::BLOCK | crate::buses::IMPORT | crate::buses::EXPORT, Speed) => 4,
            ("ae2:vibration_chamber", Energy | Speed) => 3,
            (crate::buses::IMPORT | crate::buses::EXPORT, Capacity) => 5,
            (crate::buses::IMPORT | crate::buses::EXPORT, Redstone | Fuzzy) => 1,
            (crate::buses::IMPORT, Inverter) | (crate::buses::EXPORT, Crafting) => 1,
            (crate::buses::STORAGE | crate::parts::FORMATION, Capacity) => 5,
            (crate::parts::FORMATION, Fuzzy | Inverter) => 1,
            (crate::buses::STORAGE, Fuzzy | Inverter | Void) => 1,
            (crate::interface::BLOCK | crate::interface::FLAT, Fuzzy | Crafting) => 1,
            (crate::workbench::BLOCK, Fuzzy | Inverter | Equal | Void) => 1,
            _ => 0,
        }
    }
}

pub(crate) fn slot_rule(host: &dyn Host, event: &mut MenuSlotRulesEvent<'_>, start: usize, end: usize) {
    event.max_stack = 1;
    // AE2's own limits and those add-ons registered (api::register_upgrade), by item id.
    let card = event.stack.item();
    let limit = crate::api::max_upgrades(&card.id(host), event.menu);
    event.may_place &= limit > 0 && {
        let installed = (start..end).filter(|&slot| slot != event.slot)
            .filter_map(|slot| event.context.slot(MenuContainer::Main, slot))
            .filter(|stack| stack.item() == card).count();
        installed < limit
    };
}

pub(crate) fn count(host: &dyn Host, items: &[Option<ItemStack>], start: usize, card: Card) -> usize {
    items.iter().skip(start).flatten().filter(|stack| Card::of(host, stack) == Some(card)).count()
}

pub(crate) const FUZZY_MODES: [FuzzyMode; 5] = [FuzzyMode::IgnoreAll, FuzzyMode::Percent99,
    FuzzyMode::Percent75, FuzzyMode::Percent50, FuzzyMode::Percent25];

pub(crate) fn upgrade_slot(index: usize) -> [f32; 2] {
    [179.0, 6.0 + index as f32 * 18.0]
}

pub(crate) fn empty_slot_icon(host: &dyn ClientHost, draw: &mut dyn DrawContext, slot: usize, pos: [f32; 2], uv: [f32; 2]) {
    if host.screen_menu().and_then(|menu| menu.slot(host, slot)).flatten().is_none() {
        draw.sprite("ae2:gui/ae2_states", [uv[0], uv[1], 16.0, 16.0], [pos[0], pos[1], 16.0, 16.0], None);
    }
}

pub(crate) fn draw_slots(host: &dyn ClientHost, draw: &mut dyn DrawContext, [x, y]: [f32; 2], start: usize, slots: usize) {
    for slot in 0..slots {
        let [left, top] = upgrade_slot(slot);
        let pos = [x + left, y + top];
        // The upstream extra panel is a vertical strip with separate top and bottom margins.
        let first = slot == 0;
        let last = slot + 1 == slots;
        let source_y = if first { 0.0 } else { 5.0 };
        let height = 18.0 + if first { 5.0 } else { 0.0 } + if last { 7.0 } else { 0.0 };
        let dest_y = if first { y } else { y + 5.0 + slot as f32 * 18.0 };
        draw.sprite(EXTRA, [0.0, source_y, 28.0, height], [x + 178.0, dest_y, 28.0, height], if slots==2 && start>=27 {crate::terminal_ui::tint()} else {None});
        empty_slot_icon(host, draw, start + slot, pos, [240.0, 208.0]);
    }
    if slots > 0 {
        let top = y + 5.0;
        let height = 18.0 * slots as f32;
        draw.fill([x + 178.0, top, 18.0, 1.0], 0xfff2f2f2);
        draw.fill([x + 178.0, top + height - 1.0, 18.0, 1.0], 0xfff2f2f2);
        draw.fill([x + 178.0, top - 1.0, 1.0, height + 2.0], 0xfff2f2f2);
        draw.fill([x + 195.0, top - 1.0, 1.0, height + 2.0], 0xfff2f2f2);
    }
}

pub(crate) fn draw_filter_slot(draw: &mut dyn DrawContext, [x, y]: [f32; 2]) {
    draw.sprite("ae2:gui/ae2_states", [192.0, 192.0, 18.0, 18.0], [x - 1.0, y - 1.0, 18.0, 18.0], None);
}

pub(crate) fn draw_setting_button(draw: &mut dyn DrawContext, [x, y]: [f32; 2], [u, v]: [f32; 2]) {
    let states = "ae2:gui/ae2_states";
    draw.sprite(states, [176.0, 128.0, 18.0, 20.0], [x - 1.0, y - 2.0, 18.0, 20.0], None);
    draw.sprite(states, [u, v, 16.0, 16.0], [x, y, 16.0, 16.0], None);
}

const MENU: &str = "ae2:network_tool";
pub(crate) const TOOLBOX_SIZE: usize = 9;
const TOOLBOX: &str = "ae2:gui/toolbox";
const EXTRA: &str = "ae2:gui/extra_panels";
const TOOLBOX_FIRST_BUTTON: i32 = 32;
const TOOLBOX_SHIFT_FIRST_BUTTON: i32 = TOOLBOX_FIRST_BUTTON + 2 * TOOLBOX_SIZE as i32;

#[derive(Default)]
pub(crate) struct Toolbox {
    clicks: Mutex<Vec<(MenuRef, MenuClick)>>,
    intercepted: Mutex<u8>,
}

impl Toolbox {
    pub(crate) fn register(&self, registrar: &mut dyn Registrar) {
        let item = registrar.item_key(TOOL);
        registrar.item_container(&item, |_: &dyn Host| Some(TOOLBOX_SIZE as u32));
        registrar.item_part(item, Tool);
        registrar.menu_part(MENU, ToolMenu);
    }

    pub(crate) fn draw(&self, host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &ScreenView<'_>) {
        if screen.menu == Some(MENU) {
            let [x, y, w, h] = screen.rect;
            draw.sprite(TOOLBOX, [0.0, 0.0, w, h], [x, y, w, h], None);
            label(host, draw, "item.ae2.network_tool", [x + 8.0, y + 6.0]);
            label(host, draw, "container.inventory", [x + 8.0, y + 73.0]);
            return;
        }
        let Some(stack) = panel_tool(host, screen) else { return };
        let rect = panel_rect(host,screen);
        draw.sprite(EXTRA, [69.0, 62.0, 59.0, 66.0], rect, None);
        let components = stack.components().map(Compound::from).unwrap_or_default();
        let Some(Tag::List(contents)) = components.get(&"minecraft:container".into()) else { return };
        for entry in contents {
            let (Some(Tag::Int(index)), Some(Tag::Compound(item))) = (entry.get("slot"), entry.get("item")) else { continue };
            let Ok(index) = usize::try_from(*index) else { continue };
            if index >= TOOLBOX_SIZE { continue }
            let Some(item) = ItemStack::from_nbt(host, item) else { continue };
            let [x, y] = panel_slot(rect, index);
            draw.item(item.item(), [x, y], 16.0);
            if item.count() > 1 {
                let count = item.count().to_string();
                let width = draw.text_width(&count);
                draw.text(&count, [x + 16.0 - width, y + 9.0], 0xffffffff, true);
            }
        }
    }

    pub(crate) fn exclusion(&self, host: &dyn ClientHost, event: &mut ScreenExclusionAreasEvent<'_>) {
        if panel_tool(host, event.screen).is_some() { event.areas.push(panel_rect(host,event.screen)); }
        if event.screen.menu.is_some_and(has_panel) {
            let [x, y, w, _] = event.screen.rect;
            let slots = event.screen.menu.map_or(0, upgrade_count);
            if slots > 0 { event.areas.push([x + w, y, 28.0, 12.0 + slots as f32 * 18.0]); }
        }
    }

    pub(crate) fn foreground(&self, host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &ScreenView<'_>) {
        let Some(device) = screen.menu.filter(|id| has_panel(id)) else { return; };
        let Some(menu) = host.screen_menu() else { return; };
        if device == crate::workbench::BLOCK && menu.slot(host, 0).flatten().is_none() { return; }
        let [x, y, _, _] = screen.rect;
        let [mx, my] = screen.mouse;
        let Some([left, top]) = (0..upgrade_count(device)).map(upgrade_slot).map(|[x,y]|[if crate::wireless::has_energy_panel(device){x+19.}else{x},y]).find(|[left, top]| {
            (x + left..x + left + 16.0).contains(&mx) && (y + top..y + top + 16.0).contains(&my)
        }) else { return; };
        let Some(slot) = menu.slot_boxes(host).and_then(|boxes| boxes.iter().position(|rect| {
            rect.is_some_and(|[sx, sy, _, _]| (sx - x - left).abs() < 1.0 && (sy - y - top).abs() < 1.0)
        })) else { return; };
        if menu.slot(host, slot).flatten().is_some() { return; }
        let mut lines = vec![host.translate("gui.ae2.horizon.compatible_upgrades").unwrap_or_else(|| "Compatible Upgrades".to_owned())];
        for card in Card::ALL {
            let amount = card.limit(device);
            if amount == 0 { continue; }
            let name = crate::terminal_view::default_name(card.id(), |key| host.translate(key));
            lines.push(format!("{name} ×{amount}"));
        }
        let width = lines.iter().map(|line| draw.text_width(line)).fold(0.0, f32::max) + 8.0;
        let height = lines.len() as f32 * 10.0 + 8.0;
        let tooltip_x = mx - width - 6.0;
        let tooltip_y = my + 4.0;
        draw.fill([tooltip_x, tooltip_y, width, height], 0xf0100010);
        for (index, line) in lines.into_iter().enumerate() {
            draw.text(&line, [tooltip_x + 4.0, tooltip_y + 4.0 + index as f32 * 10.0], if index == 0 { 0xffffffff } else { 0xffcccccc }, true);
        }
    }

    pub(crate) fn press(&self, host: &dyn ClientHost, event: &ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
        if !matches!(event.button, 0 | 1) || !event.screen.menu.is_some_and(|menu|has_panel(menu)||menu==crate::devices::AP) { return Flow::Continue; }
        let [x, y, width, height] = event.screen.rect;
        let [mx, my] = event.screen.mouse;
        if (x..x + width).contains(&mx) && (y..y + height).contains(&my) { return Flow::Continue; }
        let Some(menu) = host.screen_menu() else { return Flow::Continue; };
        if let Some(click) = crate::workbench::clear_click(host, event.screen) {
            self.clicks.lock().unwrap().push((menu, click));
            *self.intercepted.lock().unwrap() |= 1 << event.button;
            return Flow::Cancel;
        }
        // Horizon's vanilla input treats these side-panel coordinates as outside the window.
        // Send the real slot click before it can turn a pickup into a drop.
        let Some(slot) = menu.slot_boxes(host).and_then(|boxes| boxes.iter().position(|rect| {
            rect.is_some_and(|[sx, sy, w, h]| (sx - 1.0..sx + w + 1.0).contains(&mx) && (sy - 1.0..sy + h + 1.0).contains(&my))
        })) else { return Flow::Continue; };
        let click = if event.modifiers & 1 != 0 { MenuClick::QuickMove { slot } }
            else { MenuClick::Pickup { slot: Some(slot), button: if event.button == 1 { MouseButton::Right } else { MouseButton::Left } } };
        self.clicks.lock().unwrap().push((menu, click));
        *self.intercepted.lock().unwrap() |= 1 << event.button;
        Flow::Cancel
    }

    pub(crate) fn release(&self, event: &ScreenMouseButtonReleasedPreEvent<'_>) -> Flow {
        if !matches!(event.button, 0 | 1) { return Flow::Continue; }
        let mask = 1 << event.button;
        let mut intercepted = self.intercepted.lock().unwrap();
        if *intercepted & mask == 0 { return Flow::Continue; }
        *intercepted &= !mask;
        Flow::Cancel
    }

    pub(crate) fn client_tick(&self, host: &mut dyn ClientHost) {
        let clicks = std::mem::take(&mut *self.clicks.lock().unwrap());
        for (menu, click) in clicks { menu.click(host, &[click]); }
    }
}

pub(crate) fn machine_button(host: &dyn ClientHost, event: &ScreenClickEvent<'_>, height: f32) -> Option<i32> {
    client_tool(host)?;
    let index = (0..TOOLBOX_SIZE).find(|&slot| {
        let [x, y] = virtual_slot(height, slot);
        let [mx, my] = event.at;
        (x..x + 16.0).contains(&mx) && (y..y + 16.0).contains(&my)
    })?;
    if host.modifiers().shift() { return Some(TOOLBOX_SHIFT_FIRST_BUTTON + index as i32); }
    Some(TOOLBOX_FIRST_BUTTON + index as i32 * 2 + i32::from(event.right))
}

pub(crate) fn machine_click(host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>) -> bool {
    let shift = event.context.id - TOOLBOX_SHIFT_FIRST_BUTTON;
    if (0..TOOLBOX_SIZE as i32).contains(&shift) {
        if let Some(place) = toolbox_place(host, event.context.player, shift as usize) {
            remove_toolbox_stack(host, event.context.player, &place);
        }
        return true;
    }
    let button = event.context.id - TOOLBOX_FIRST_BUTTON;
    if !(0..2 * TOOLBOX_SIZE as i32).contains(&button) { return false }
    let Some(place) = toolbox_place(host, event.context.player, (button / 2) as usize) else { return true };
    let right = button % 2 == 1;
    if let Some(item) = event.carried.clone().filter(|item| Card::of(host, item).is_some()) {
        let resource = ItemResource::of(&item);
        let requested = if right { 1 } else { item.count() };
        let moved = host.transaction(|host, tx| Ok::<_, ()>(place.insert(host, tx, &resource, requested))).unwrap_or(0);
        if moved > 0 { *event.carried = (moved < item.count()).then(|| resource.to_stack(item.count() - moved)).flatten(); }
    } else if event.carried.is_none() && let Some(stack) = place.stack(host) {
        let count = if right { stack.count().div_ceil(2) } else { stack.count() };
        let resource = ItemResource::of(&stack);
        let moved = host.transaction(|host, tx| Ok::<_, ()>(place.extract(host, tx, &resource, count))).unwrap_or(0);
        if moved > 0 { *event.carried = resource.to_stack(moved); }
    }
    true
}

/// Both seven-row filters use the same 253px AE2 sheet. On short windows
/// remove unused margins only. The grid, inventory and hotbar stay at 1:1.
pub(crate) fn filter_height(host: &dyn ClientHost) -> f32 {
    let scale = host.gui_scale().unwrap_or(1).max(1);
    if host.window_size().is_some_and(|[_, h]| h.div_ceil(scale) < 265) { 240. } else { 253. }
}

pub(crate) fn filter_top(height: f32) -> f32 {
    if height < 253. { 20. } else { 29. }
}

pub(crate) fn filter_sheet(draw: &mut dyn DrawContext, texture: &str, [x,y,w,h]: [f32;4]) {
    if h >= 253. {
        draw.sprite(texture, [0.,0.,w,h], [x,y,w,h], crate::terminal_ui::tint());
        return;
    }
    // Preserve the cell socket and the storage bus border when splicing.
    let cuts = if texture == "ae2:gui/cellworkbench" {
        [(0., 2.), (6., 19.), (34., 219.)]
    } else {
        [(0., 17.), (26., 129.), (159., 94.)]
    };
    let mut top = y;
    for (v, length) in cuts {
        draw.sprite(texture, [0.,v,w,length], [x,top,w,length], crate::terminal_ui::tint());
        top += length;
    }
}

pub(crate) fn virtual_slot(height: f32, index: usize) -> [f32; 2] { panel_slot([178.0, height - 90.0, 59.0, 66.0], index) }

/// Keep the side inventory inaccessible when no Network Tool is carried.
pub(crate) fn wireless_tool_slots(host:&dyn ClientHost, screen:&ScreenView<'_>, start:usize) {
    let enabled=panel_tool(host,screen).is_some();
    for index in 0..TOOLBOX_SIZE {
        let pos=enabled.then(|| {
            let [x,y]=virtual_slot(screen.rect[3],index);
            [x+19.,y]
        });
        if host.screen_slot(start+index)!=pos { let _=host.set_screen_slot(start+index,pos); }
    }
}

pub(crate) fn virtual_click(host: &mut dyn ServerHost, event: &MenuClickedEvent, menu: MenuRef, index: usize) {
    let Some(place) = toolbox_place(host, event.uuid, index) else { return };
    let cursor = ItemPlace::PlayerCursor { menu };
    if event.mode == 0 && matches!(event.button, 0 | 1)
        && cursor.stack(host).is_none_or(|stack| Card::of(host, &stack).is_some()) {
        terminal::inventory_click(host, &place, &cursor, event.button == 1);
        let held = cursor.stack(host);
        sync_card_cursor(host, event.uuid, held);
    } else if event.mode == 1 {
        remove_toolbox_stack(host, event.uuid, &place);
    }
}

fn remove_toolbox_stack(host: &mut dyn ServerHost, player: u128, place: &ItemPlace) {
    let Some(stack) = place.stack(host) else { return; };
    let resource = ItemResource::of(&stack);
    let _ = host.transaction(|host, tx| {
        let count = terminal::insert_inventory(host, tx, player, &resource, stack.count());
        if count > 0 && place.extract(host, tx, &resource, count) == count { Ok(()) } else { Err(()) }
    });
}

pub(crate) fn sync_card_cursor(host: &mut dyn ServerHost, uuid: u128, stack: Option<ItemStack>) {
    let Some(player) = host.player(uuid) else { return };
    let packet = Identifier::parse("minecraft:set_cursor_item").expect("cursor packet id");
    let mut body = Vec::new();
    if let Some(stack) = stack {
        if Card::of(host, &stack).is_none() { return; }
        let registry = Identifier::parse("minecraft:item").expect("item registry id");
        let Ok(id) = Identifier::parse(&stack.item().id(host)) else { return };
        let Some(protocol) = host.registry_protocol_id(&registry, &id) else { return };
        put_varint(&mut body, stack.count());
        put_varint(&mut body, protocol as u32);
        // Upgrade cards have no required item components. The server keeps the full stack.
        body.extend([0, 0]);
    } else {
        body.push(0);
    }
    let _ = host.player_send_packet(player, ClientboundPlayPacket::new(packet, body));
}

fn put_varint(body: &mut Vec<u8>, mut value: u32) {
    while value >= 128 {
        body.push((value as u8 & 127) | 128);
        value >>= 7;
    }
    body.push(value as u8);
}

fn toolbox_place(host: &dyn Host, uuid: u128, index: usize) -> Option<ItemPlace> {
    let (slot, _) = player_tool(host, uuid)?;
    Some(ItemPlace::Nested { parent: Box::new(ItemPlace::PlayerSlot { player: uuid, slot }), slot: index })
}

pub(crate) fn move_between(host: &mut dyn ServerHost, from: &ItemPlace, to: &ItemPlace, resource: &ItemResource, count: u32) -> bool {
    host.transaction(|host, tx| {
        if from.extract(host, tx, resource, count) == count && to.insert(host, tx, resource, count) == count {
            Ok(())
        } else { Err(()) }
    }).is_ok()
}

/// Locate a player slot for one removed virtual upgrade, preferring an existing stack.
pub(crate) fn card_destination(host: &mut dyn ServerHost, player: u128, card: Card) -> Option<ItemPlace> {
    let stack = crate::storage::item_stack(host, card.id(), 1)?;
    let resource = ItemResource::of(&stack);
    for merge in [true, false] {
        for slot in 0..36 {
            let place = ItemPlace::PlayerSlot { player, slot };
            if place.stack(host).is_some() == merge && terminal::free_space(host, &place, &resource) > 0 { return Some(place); }
        }
    }
    None
}

const DEVICES: [&str; 12] = [crate::parts::FORMATION, crate::devices::IO,crate::devices::EMITTER,crate::inscriber::BLOCK, "ae2:vibration_chamber", crate::buses::IMPORT, crate::buses::EXPORT, crate::buses::STORAGE, crate::workbench::BLOCK, crate::autocrafting::ASSEMBLER, crate::interface::BLOCK, crate::interface::FLAT];

fn has_panel(menu: &str) -> bool { DEVICES.contains(&menu) || crate::wireless::has_energy_panel(menu) }

fn upgrade_count(menu: &str) -> usize {
    if crate::wireless::has_energy_panel(menu) { return 2; }
    match menu {
        "ae2:vibration_chamber"|crate::devices::IO => 3,
        crate::devices::EMITTER=>1,
        crate::interface::BLOCK | crate::interface::FLAT => 2,
        crate::inscriber::BLOCK | crate::workbench::BLOCK => 4,
        crate::autocrafting::ASSEMBLER | crate::buses::IMPORT | crate::buses::EXPORT | crate::buses::STORAGE | crate::parts::FORMATION => 5,
        _ => 0,
    }
}

fn player_tool(host: &dyn Host, uuid: u128) -> Option<(i32, ItemStack)> {
    let player = host.player(uuid)?;
    player.inventory_slots(host)?.into_iter().find_map(|(slot, stack)| {
        (slot < 36 && stack.item().id(host) == TOOL).then_some((slot as i32, stack))
    }).or_else(|| {
        let stack = host.living(player.entity())?.hand_item(host, Hand::Off)?;
        (stack.item().id(host) == TOOL).then_some((-106, stack))
    })
}

fn panel_tool(host: &dyn ClientHost, screen: &ScreenView<'_>) -> Option<ItemStack> {
    if !screen.menu.is_some_and(has_panel) { return None }
    client_tool(host)
}

fn client_tool(host: &dyn ClientHost) -> Option<ItemStack> {
    let player = host.local_player()?;
    player.inventory(host)?.into_iter().find(|stack| stack.item().id(host) == TOOL).or_else(|| {
        let stack = host.living(player.entity())?.hand_item(host, Hand::Off)?;
        (stack.item().id(host) == TOOL).then_some(stack)
    })
}

fn panel_rect(host:&dyn ClientHost,screen: &ScreenView<'_>) -> [f32; 4] {
    let [x,y,w,h]=if matches!(screen.menu,Some(crate::workbench::BLOCK|crate::buses::STORAGE|crate::buses::IMPORT|crate::buses::EXPORT|crate::parts::FORMATION)){filter_rect(host,screen)}else{screen.rect};
    [x + w + 2.0, y + h - 90.0, 59.0, 66.0]
}

fn panel_slot([x, y, _, _]: [f32; 4], index: usize) -> [f32; 2] {
    [x + 4.0 + (index % 3) as f32 * 18.0, y + 6.0 + (index / 3) as f32 * 18.0]
}

pub(crate) fn label(host: &dyn ClientHost, draw: &mut dyn DrawContext, key: &str, at: [f32; 2]) {
    draw.text(&host.translate(key).unwrap_or_else(|| key.to_owned()), at, crate::terminal_ui::ink(), false);
}

struct Tool;

#[mod_api::horizon_part]
impl ItemPart for Tool {
    fn use_item(&self, host: HostSide<'_>, event: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        if let HostSide::Server(host) = host {
            let player = host.player(event.player)?;
            let key = host.menu_keys().into_iter().find(|&key| key.id(host) == MENU)?;
            let window = player.open_mod_menu(host, key, Text::translate("item.ae2.network_tool", Vec::new()),
                Vec::new(), None, MenuReplace::CloseFirst).ok()??;
            let slots = (0..TOOLBOX_SIZE).map(|slot| MenuSlotPlace::HeldItem { hand: event.hand, slot }).collect();
            if player.back_mod_menu_slots(host, window, slots).is_err() {
                host.close_menu(event.player);
            } else {
                return Some(crate::swing_and_consume(host, event.player, event.hand));
            }
        }
        Some(InteractionResult::Consume)
    }
}

struct ToolMenu;

#[mod_api::horizon_part]
impl MenuPart for ToolMenu {
    fn menu_screen(&self, _: &dyn ClientHost, _: &mut MenuScreenEvent<'_>) -> Option<Screen> {
        Some(Screen {
            width: 176.0, height: 168.0, inventory_y: 84.0, own_background: true, own_labels: true,
            slots: (0..TOOLBOX_SIZE).map(|slot| crate::screen_slot([62.0 + (slot % 3) as f32 * 18.0, 19.0 + (slot / 3) as f32 * 18.0])).collect(),
            ..Screen::default()
        })
    }

    fn menu_slot_rules(&self, host: &dyn Host, event: &mut MenuSlotRulesEvent<'_>) {
        if event.container == MenuContainer::Main { event.may_place &= Card::of(host, event.stack).is_some(); }
    }
}

// Keep virtual slots, the sheet and the actual inventory on one coordinate system
// when Horizon retains the menu layout across a GUI scale change.
pub fn filter_rect(host:&dyn ClientHost,s:&ScreenView<'_>)->[f32;4]{
    let [x,y,w,initial]=s.rect;
    let height=filter_height(host);
    [x,y+((initial-height)*0.5).floor(),w,height]
}
pub fn arrange_filter(host:&dyn ClientHost,screen:&ScreenView<'_>,slots:usize,position:impl Fn(usize,f32)->[f32;2]){
    let [_,top,_,height]=filter_rect(host,screen);
    let dy=top-screen.rect[1];
    let inventory=height-84.+dy;
    let first=position(0,height);
    if host.screen_slot(0)==Some([first[0],first[1]+dy]) && host.screen_slot(slots).is_none_or(|pos|pos[1]==inventory){return;}
    for i in 0..slots{
        let [x,y]=position(i,height);
        let _=host.set_screen_slot(i,Some([x,y+dy]));
    }
    for i in 0..36 {
        let y=if i>=27{58.}else{(i/9) as f32*18.};
        let _=host.set_screen_slot(slots+i,Some([8.+(i%9) as f32*18.,inventory+y]));
    }
}
