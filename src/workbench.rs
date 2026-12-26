use crate::{storage, terminal, upgrades::{self, Card}};
use mod_api::*;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

pub(crate) const BLOCK: &str = "ae2:cell_workbench";
const FILTERS: usize = 63;
const CELL: usize = 0;
const FILTER_START: usize = CELL + 1;
const CARD_START: usize = FILTER_START + FILTERS;
const FUZZY: usize = CARD_START + 4;
const PARTITION: usize = FUZZY + 1;
pub(crate) const TOOLBOX_START: usize = PARTITION + 1;
const SLOTS: usize = TOOLBOX_START + upgrades::TOOLBOX_SIZE;

#[derive(Default)]
pub(crate) struct Workbenches(Mutex<HashMap<u128, Session>>);

#[derive(Clone, Copy)]
struct Session { window: i32, level: LevelRef, pos: [i32; 3] }

impl Session {
    fn cell(self) -> ItemPlace { ItemPlace::BlockEntity { level: self.level, pos: self.pos, side: None, slot: 0 } }
}

impl Workbenches {
    pub(crate) fn register(self: &Arc<Self>, registrar: &mut dyn Registrar) {
        let key = registrar.block_key(BLOCK);
        registrar.block_part(key, Bench(self.clone()));
        let entity = registrar.block_entity_type(BLOCK).blocks(&[BLOCK]).build();
        registrar.block_entity_part(&entity, BenchEntity).expect("register cell workbench");
        registrar.block_container(&key, ModContainer { slots: 1, faces: std::array::from_fn(|_| Vec::new()),
            inputs: vec![0], outputs: vec![0], menu: None });
        registrar.menu_part(BLOCK, BenchScreen);
    }

    fn open(&self, host: &mut dyn ServerHost, click: &BlockClick<'_>) -> Option<InteractionResult> {
        if click.hand != Hand::Main { return None; }
        let player = host.player(click.player)?;
        let level = player.level(host)?;
        let key = host.menu_keys().into_iter().find(|&key| key.id(host) == BLOCK)?;
        let window = player.open_mod_menu(host, key, Text::translate("block.ae2.cell_workbench", Vec::new()),
            Vec::new(), Some(click.pos), MenuReplace::CloseFirst).ok()??;
        let session = Session { window, level, pos: click.pos };
        self.0.lock().unwrap().insert(click.player, session);
        sync(host, click.player, session);
        Some(crate::swing_and_consume(host, click.player, click.hand))
    }

    pub(crate) fn close(&self, player: u128, window: i32) {
        let mut sessions = self.0.lock().unwrap();
        if sessions.get(&player).is_some_and(|session| session.window == window) { sessions.remove(&player); }
    }

    pub(crate) fn click(&self, host: &mut dyn ServerHost, event: &MenuClickedEvent) {
        let Some(session) = self.0.lock().unwrap().get(&event.uuid).copied().filter(|s| s.window == event.window) else { return };
        if !terminal::in_reach(host, event.uuid, session.level, session.pos, BLOCK) { host.close_menu(event.uuid); return }
        let Some(menu) = host.menu(event.uuid, event.window) else { return };
        let Ok(index) = usize::try_from(event.slot) else { return };
        let cursor = ItemPlace::PlayerCursor { menu };
        let cell = session.cell();
        if (TOOLBOX_START..SLOTS).contains(&index) {
            upgrades::virtual_click(host, event, menu, index - TOOLBOX_START);
            return;
        }
        if event.mode == 1 {
            if index == CELL {
                if let Some(stack) = cell.stack(host) {
                    let resource = ItemResource::of(&stack);
                    let _ = host.transaction(|host, tx| {
                        if terminal::insert_inventory(host, tx, event.uuid, &resource, 1) == 1
                            && cell.extract(host, tx, &resource, 1) == 1 { Ok(()) } else { Err(()) }
                    });
                }
            } else if (CARD_START..FUZZY).contains(&index) {
                if let Some(stack) = cell.stack(host) {
                    let settings = storage::cell_settings(&stack);
                    let slot = index - CARD_START;
                    if let Some(card) = settings.cards[slot]
                        && let Some(target) = upgrades::card_destination(host, event.uuid, card) {
                        set_card(host, &cell, &target, stack, settings, slot, None);
                    }
                }
            } else if let Some(slot) = terminal::player_slot(index, SLOTS) {
                let source = ItemPlace::PlayerSlot { player: event.uuid, slot };
                if let Some(resource) = source.resource(host) {
                    if is_cell(host, resource.as_stack()) && cell.stack(host).is_none() {
                        upgrades::move_between(host, &source, &cell, &resource, 1);
                    } else if let Some(card) = Card::of(host, resource.as_stack())
                        && let Some(stack) = cell.stack(host) {
                        let settings = storage::cell_settings(&stack);
                        if let Some(slot) = settings.cards.iter().position(Option::is_none) {
                            set_card(host, &cell, &source, stack, settings, slot, Some(card));
                        }
                    }
                }
            }
        } else if event.mode == 0 && matches!(event.button, 0 | 1) {
            if index == CELL && cursor.stack(host).is_none_or(|stack| is_cell(host, &stack)) {
                terminal::inventory_click(host, &cell, &cursor, event.button == 1);
            } else if let Some(slot) = terminal::player_slot(index, SLOTS) {
                terminal::inventory_click(host, &ItemPlace::PlayerSlot { player: event.uuid, slot }, &cursor, event.button == 1);
            } else if let Some(stack) = cell.stack(host).filter(|stack| is_cell(host, stack)) {
                let mut settings = storage::cell_settings(&stack);
                let carried = cursor.stack(host);
                match index {
                    FILTER_START..CARD_START => {
                        let kind=storage::cell_type(&stack.item().id(host));
                        if index-FILTER_START>=kind.map_or(63, |k| k.total_types as usize) {return;}
                        let fluid=kind.is_some_and(|k| k.key_type==crate::core::KeyType::Fluids);
                        let key=if fluid || (kind.is_none() && event.button==1) {
                            storage::fluid_filter(host,&cursor).as_ref().and_then(storage::displayed_fluid).map(|(key,_)|key)
                        } else {carried.as_ref().and_then(|stack|storage::key_for_stack(host,stack))};
                        if carried.is_none() || key.is_some() {
                            settings.filters[index - FILTER_START] = key;
                            write(host, &cell, stack, &settings);
                        }
                    }
                    CARD_START..FUZZY => {
                        let card = carried.as_ref().and_then(|stack| Card::of(host, stack));
                        if carried.is_none() || card.is_some() { set_card(host, &cell, &cursor, stack, settings, index - CARD_START, card); }
                    }
                    FUZZY => {
                        if settings.cards.contains(&Some(Card::Fuzzy)) {
                            settings.mode = (settings.mode + 1) % upgrades::FUZZY_MODES.len();
                            write(host, &cell, stack, &settings);
                        }
                    }
                    PARTITION => {
                        let keys = if event.button == 1 { Vec::new() } else { storage::cell_keys(&stack) };
                        let mut keys = keys.into_iter();
                        settings.filters = std::array::from_fn(|_| keys.next());
                        write(host, &cell, stack, &settings);
                    }
                    _ => {}
                }
            }
        }
        let viewers: Vec<_> = self.0.lock().unwrap().iter().filter(|(_, s)| s.level == session.level && s.pos == session.pos)
            .map(|(&uuid, &session)| (uuid, session)).collect();
        for (player, session) in viewers { sync(host, player, session); }
    }
}

fn is_cell(host: &dyn Host, item: &ItemStack) -> bool {
    let id = item.item().id(host);
    id == storage::CREATIVE || id == crate::view_cell::ID || storage::cell_type(&id).is_some() || crate::api::cell_handler(item).is_some_and(|h| h.configurable())
}

fn write(host: &mut dyn ServerHost, place: &ItemPlace, stack: ItemStack, settings: &storage::CellSettings) {
    if let Some(stack) = storage::write_cell_settings(stack, settings) {
        let _ = host.transaction(|host, tx| {
            (place.exchange(host, tx, &ItemResource::of(&stack), 1) == 1).then_some(()).ok_or(())
        });
    }
}

fn set_card(host: &mut dyn ServerHost, cell: &ItemPlace, source: &ItemPlace, stack: ItemStack,
    mut settings: storage::CellSettings, index: usize, incoming: Option<Card>,
) {
    let id=stack.item().id(host);
    let tool=crate::ammo::slots(&id);
    if tool>0 {
        if index>=tool || incoming.is_some_and(|card|settings.cards.iter().filter(|&&c|c==Some(card)).count()>=crate::ammo::limit(&id,card)){return;}
    }else if id==crate::view_cell::ID {
        if index>=2 || !matches!(incoming,None|Some(Card::Fuzzy|Card::Inverter)) {return;}
    } else {
        let Some(kind)=storage::cell_type(&id) else{return;};
        if index>=kind.upgrade_slots() || (kind.key_type==crate::core::KeyType::Fluids && incoming==Some(Card::Fuzzy)) {return;}
    }
    let old = settings.cards[index];
    if old == incoming { return }
    if tool==0 && incoming.is_some_and(|card| card.limit(BLOCK) == 0 || settings.cards.contains(&Some(card))) { return }
    let removed = old.and_then(|card| storage::item_stack(host, card.id(), 1)).map(|stack| ItemResource::of(&stack));
    let offered = incoming.and_then(|card| source.resource(host).filter(|resource| Card::of(host, resource.as_stack()) == Some(card)));
    if old.is_some() != removed.is_some() || incoming.is_some() != offered.is_some()
        || removed.is_some() && offered.is_some() && source.amount(host) != 1 { return; }
    settings.cards[index] = incoming;
    let Some(mut stack) = storage::write_cell_settings(stack, &settings) else { return };
    if let Some(b)=crate::ammo::battery(&id){
        let (stored,_)=crate::wireless::energy(b,&stack);
        let mut d=crate::wireless::data(&stack);d.insert("ae2_battery".into(),Tag::Int(stored));
        if !crate::wireless::save(&mut stack,d){return;}
    }
    let _ = host.transaction(|host, tx| {
        if let Some(offered) = &offered && source.extract(host, tx, offered, 1) != 1 { return Err(()); }
        if let Some(removed) = &removed && source.insert(host, tx, removed, 1) != 1 { return Err(()); }
        if cell.exchange(host, tx, &ItemResource::of(&stack), 1) == 1 { Ok(()) } else { Err(()) }
    });
}

fn sync(host: &mut dyn ServerHost, player: u128, session: Session) {
    let mut slots = vec![None; SLOTS];
    slots[CELL] = session.cell().stack(host);
    if let Some(stack) = slots[CELL].as_ref() {
        let settings = storage::cell_settings(stack);
        let kind=storage::cell_type(&stack.item().id(host));
        for (index, filter) in settings.filters.iter().take(kind.map_or(63,|kind|kind.total_types as usize)).enumerate() {
            slots[index + FILTER_START] = filter.as_ref().and_then(|key| storage::display_resource(host, key, if key.key_type()==crate::core::KeyType::Fluids {1000}else{1}));
        }
        for (index, card) in settings.cards.into_iter().take(kind.map_or(2,|kind|kind.upgrade_slots())).enumerate() {
            slots[CARD_START + index] = card.and_then(|card| storage::item_stack(host, card.id(), 1));
        }
    }
    let _ = host.menu_set_items(player, session.window, slots);
}

fn position(index: usize, height: f32) -> [f32; 2] {
    match index {
        CELL => [152., if height < 253. { 4. } else { 8. }],
        FILTER_START..CARD_START => [8.0 + ((index - FILTER_START) % 9) as f32 * 18.0, upgrades::filter_top(height) + ((index - FILTER_START) / 9) as f32 * 18.0],
        FUZZY => [-18.0, 7.0], PARTITION => [-18.0, 27.0],
        TOOLBOX_START..SLOTS => upgrades::virtual_slot(height, index - TOOLBOX_START),
        _ => upgrades::upgrade_slot(index - CARD_START),
    }
}

pub(crate) fn inactive_slot(host:&dyn ClientHost,slot:usize)->bool {
    if !(FILTER_START..FUZZY).contains(&slot) { return false; }
    let Some(stack)=host.screen_menu().and_then(|menu|menu.slot(host,CELL).flatten()) else {return true;};
    let id=stack.item().id(host);
    let kind=storage::cell_type(&id);
    if slot<CARD_START {
        return slot-FILTER_START>=kind.map_or(63,|c|c.total_types as usize);
    }
    let count=if id==storage::CREATIVE || crate::ammo::slots(&id)>0 {
        crate::ammo::slots(&id)
    } else {kind.map_or(2,|c|c.upgrade_slots())};
    slot-CARD_START>=count
}

pub(crate) fn background(host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &ScreenView<'_>) {
    if screen.menu != Some(BLOCK) { return }
    upgrades::arrange_filter(host,screen,SLOTS,position);
    let [x, y, _, height] = upgrades::filter_rect(host,screen);
    upgrades::filter_sheet(draw, "ae2:gui/cellworkbench", upgrades::filter_rect(host,screen));
    upgrades::label(host, draw, "block.ae2.cell_workbench", [x + 8.0, y + 6.0]);
    upgrades::label(host, draw, "container.inventory", [x + 8.0, y + height - 95.0]);
    upgrades::empty_slot_icon(host, draw, CELL, [x + 152., y + position(CELL, height)[1]], [240.0, 0.0]);
    let Some(stack) = host.screen_menu().and_then(|menu| menu.slot(host, CELL).flatten()) else{return;};
    let kind=storage::cell_type(&stack.item().id(host));
    if !is_cell(host,&stack) {return;}
    let settings=storage::cell_settings(&stack);
    let id=stack.item().id(host);
    let slots=if id==storage::CREATIVE||crate::ammo::slots(&id)>0{crate::ammo::slots(&id)}else{kind.map_or(2,|c|c.upgrade_slots())};
    upgrades::draw_slots(host, draw, [x, y], CARD_START, slots);
    for slot in FILTER_START..FILTER_START+kind.map_or(63,|c|c.total_types as usize) {
        let [left, top] = position(slot, height);
        upgrades::draw_filter_slot(draw, [x + left, y + top]);
    }
    for (index, icon) in [(FUZZY, [[64.0, 96.0], [48.0, 96.0], [32.0, 96.0], [16.0, 96.0], [0.0, 96.0]][settings.mode]), (PARTITION, [32.0, 64.0])] {
        if index == FUZZY && !settings.cards.contains(&Some(Card::Fuzzy)) { continue }
        let [left, top] = position(index, height);
        upgrades::draw_setting_button(draw, [x + left, y + top], icon);
    }
    upgrades::draw_setting_button(draw, [x - 18.0, y + 47.0], [96.0, 0.0]);
}

pub(crate) fn clear_click(host: &dyn ClientHost, screen: &ScreenView<'_>) -> Option<MenuClick> {
    if screen.menu != Some(BLOCK) || host.screen_menu()?.slot(host, CELL)?.is_none() { return None; }
    let [x, y, _, _] = upgrades::filter_rect(host,screen);
    let [mx, my] = screen.mouse;
    ((x - 19.0..x - 1.0).contains(&mx) && (y + 45.0..y + 65.0).contains(&my))
        .then_some(MenuClick::Pickup { slot: Some(PARTITION), button: MouseButton::Right })
}

pub(crate) fn foreground(host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &ScreenView<'_>) {
    if screen.menu != Some(BLOCK) { return; }
    let [x, y, _, height] = upgrades::filter_rect(host,screen);
    let [mx, my] = [screen.mouse[0] - x, screen.mouse[1] - y];
    if host.screen_menu().and_then(|menu| menu.slot(host, CELL)).flatten().is_none() {
        let first = upgrades::filter_top(height);
        if (8.0..170.0).contains(&mx) && (first..first + 126.0).contains(&my) {
            let slot = FILTER_START + ((my - first) / 18.0) as usize * 9 + ((mx - 8.0) / 18.0) as usize;
            let [left, top] = position(slot, height);
            draw.sprite("ae2:gui/cellworkbench", [left, top + 29.0 - first, 16.0, 16.0], [x + left, y + top, 16.0, 16.0], None);
        }
        return;
    }
    let key = if (-19.0..-1.0).contains(&mx) && (45.0..65.0).contains(&my) { "gui.ae2.horizon.clear_cell_filters" }
        else if (-19.0..-1.0).contains(&mx) && (25.0..45.0).contains(&my) { "gui.ae2.horizon.partition_cell" }
        else { return; };
    let label = host.translate(key).unwrap_or_else(|| key.to_owned());
    let width = draw.text_width(&label) + 8.0;
    let left = (screen.mouse[0] - width - 4.).max(2.);
    draw.fill([left, screen.mouse[1] + 4.0, width, 16.0], 0xf0100010);
    draw.text(&label, [left + 4., screen.mouse[1] + 8.0], 0xffffffff, true);
}

struct Bench(Arc<Workbenches>);

#[mod_api::horizon_part]
impl BlockPart for Bench {
    fn use_item_on(&self, host: &mut dyn ServerHost, event: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        self.0.open(host, event.click)
    }
    fn use_without_item(&self, host: &mut dyn ServerHost, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        self.0.open(host, event.click)
    }
}

struct BenchEntity;

#[mod_api::horizon_part]
impl BlockPart for BenchEntity {}

#[mod_api::horizon_part]
impl BlockEntityPart for BenchEntity {}

struct BenchScreen;

#[mod_api::horizon_part]
impl MenuPart for BenchScreen {
    fn menu_screen(&self, host: &dyn ClientHost, _: &mut MenuScreenEvent<'_>) -> Option<Screen> {
        let height = upgrades::filter_height(host);
        Some(Screen { width: 176.0, height, inventory_y: height - 84.0, own_background: true, own_labels: true,
            slots: (0..SLOTS).map(|index| crate::screen_slot(position(index, height))).collect(), ..Screen::default() })
    }

}
