use crate::cables::sync_machine_links;
use crate::autocrafting::{self, Requester};
use crate::core::{Actionable, AeKey, PartitionList};
use crate::placement::face_name;
use crate::power::{PoweredStorage, access_network};
use crate::storage::{Storage, key_for_stack};
use crate::terminal::{in_reach, inventory_click, mark_changed, player_slot};
use crate::upgrades::{self, Card};
use mod_api::*;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

pub(crate) const IMPORT: &str = "ae2:import_bus";
pub(crate) const EXPORT: &str = "ae2:export_bus";
const FILTER: &str = "ae2_filter";
const HEIGHT: f32 = 253.0;
const FILTERS: usize = 63;
const FILTER_START: usize = 0;
const CARD_START: usize = FILTER_START + FILTERS;
const UPGRADE_SLOTS: usize = 5;
const FUZZY: usize = CARD_START + UPGRADE_SLOTS;
const REDSTONE: usize = FUZZY + 1;
const CRAFTING: usize = FUZZY + 2;
pub(crate) const TOOLBOX_START: usize = CRAFTING + 1;
const SLOTS: usize = TOOLBOX_START + upgrades::TOOLBOX_SIZE;

struct Settings {
    filters: [Option<ItemStack>; FILTERS],
    cards: [Option<Card>; UPGRADE_SLOTS],
    fuzzy: u8,
    redstone: u8,
    craft_only: bool,
}

impl Settings {
    fn read(host: &dyn Host, data: &Compound, mount: Option<Direction>) -> Self {
        let mut settings = Self { filters: std::array::from_fn(|_| None), cards: [None; UPGRADE_SLOTS], fuzzy: 0, redstone: 0, craft_only: false };
        settings.filters[0] = filter_stack(host, data, mount);
        let Some(Tag::Compound(extra)) = data.get(&settings_key(mount).into()) else { return settings };
        for (index, slot) in settings.filters.iter_mut().enumerate().skip(1) {
            if let Some(Tag::Compound(stack)) = extra.get(&index.to_string().as_str().into()) { *slot = ItemStack::from_nbt(host, stack); }
        }
        if let Some(Tag::List(cards)) = extra.get(&"cards".into()) {
            for (slot, card) in settings.cards.iter_mut().zip(cards) {
                if let Tag::String(id) = card { *slot = id.to_string().ok().and_then(|id| Card::from_id(&id)); }
            }
        }
        settings.fuzzy = byte(extra, "fuzzy").min(4);
        settings.redstone = byte(extra, "redstone").min(3);
        settings.craft_only = byte(extra, "craft_only") != 0;
        settings
    }

    fn write(&self, host: &dyn Host, data: &mut Compound, mount: Option<Direction>) -> Option<()> {
        let first = filter_key(mount).into();
        if let Some(stack) = &self.filters[0] { data.insert(first, Tag::Compound(stack.to_nbt(host)?)); }
        else { data.remove(&first); }
        let mut extra = Compound::new();
        for (index, stack) in self.filters.iter().enumerate().skip(1).filter_map(|(i, stack)| stack.as_ref().map(|stack| (i, stack))) {
            extra.insert(index.to_string().as_str().into(), Tag::Compound(stack.to_nbt(host)?));
        }
        extra.insert("cards".into(), Tag::List(self.cards.iter().map(|card| Tag::String(card.map_or("", |card| card.id()).into())).collect()));
        extra.insert("fuzzy".into(), Tag::Byte(self.fuzzy as i8));
        extra.insert("redstone".into(), Tag::Byte(self.redstone as i8));
        extra.insert("craft_only".into(), Tag::Byte(i8::from(self.craft_only)));
        data.insert(settings_key(mount).into(), Tag::Compound(extra));
        Some(())
    }

    fn count(&self, card: Card) -> usize { self.cards.iter().filter(|&&slot| slot == Some(card)).count() }
    fn has(&self, card: Card) -> bool { self.cards.contains(&Some(card)) }
    fn available(&self) -> usize { (18 + self.count(Card::Capacity) * 9).min(FILTERS) }

    fn display(&self, host: &dyn Host) -> Vec<Option<ItemStack>> {
        let mut slots = vec![None; SLOTS];
        slots[FILTER_START..FILTER_START + self.available()].clone_from_slice(&self.filters[..self.available()]);
        for (i, card) in self.cards.iter().enumerate() {
            slots[CARD_START + i] = card.and_then(|card| crate::storage::item_stack(host, card.id(), 1));
        }
        for (slot, card, mode, modes) in [
            (FUZZY, Card::Fuzzy, usize::from(self.fuzzy), &[
                "gui.ae2.horizon.fuzzy_any", "gui.ae2.horizon.fuzzy_99", "gui.ae2.horizon.fuzzy_75",
                "gui.ae2.horizon.fuzzy_50", "gui.ae2.horizon.fuzzy_25"][..]),
            (REDSTONE, Card::Redstone, usize::from(self.redstone), &[
                "gui.ae2.horizon.redstone_ignore", "gui.ae2.horizon.redstone_low",
                "gui.ae2.horizon.redstone_high", "gui.ae2.horizon.redstone_pulse"][..]),
            (CRAFTING, Card::Crafting, usize::from(self.craft_only), &[
                "gui.ae2.horizon.crafting_stock", "gui.ae2.horizon.crafting_only"][..]),
        ] {
            if self.has(card) && let Some(mut icon) = crate::storage::item_stack(host, card.id(), 1) {
                let _ = icon.set_display(host, Some(&Text::translate(modes[mode], Vec::new())), &[]);
                slots[slot] = Some(icon);
            }
        }
        slots
    }
}

fn byte(data: &Compound, name: &str) -> u8 {
    match data.get(&name.into()) { Some(Tag::Byte(value)) => (*value).max(0) as u8, _ => 0 }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind { Import, Export }

impl Kind {
    pub(crate) fn id(self) -> &'static str {
        match self { Self::Import => IMPORT, Self::Export => EXPORT }
    }

    pub(crate) fn from_id(id: &str) -> Option<Self> {
        match id { IMPORT => Some(Self::Import), EXPORT => Some(Self::Export), _ => None }
    }

    fn title(self) -> &'static str {
        match self { Self::Import => "block.ae2.import_bus", Self::Export => "block.ae2.export_bus" }
    }
}

#[derive(Default)]
pub(crate) struct Buses(Mutex<HashMap<u128, Session>>);

#[derive(Clone, Copy)]
struct Session {
    window: i32,
    level: LevelRef,
    pos: [i32; 3],
    kind: Kind,
    mount: Option<Direction>,
    block: &'static str,
}

impl Buses {
    pub(crate) fn register(self: &Arc<Self>, registrar: &mut dyn Registrar) -> [ItemKey; 2] {
        for kind in [Kind::Import, Kind::Export] {
            let id = kind.id();
            let block = registrar.block_key(id);
            let item = registrar.item_key(id);
            registrar.item_part(item, BusItem);
            registrar.block_part(block, BusBlock { kind, sessions: self.clone() });
            let entity = registrar.block_entity_type(id).blocks(&[id]).build();
            registrar.block_entity_part(&entity, Bus { kind }).expect("register ME bus entity");
            registrar.menu_part(id, BusScreen);
        }
        [registrar.item_key(IMPORT), registrar.item_key(EXPORT)]
    }

    pub(crate) fn close(&self, uuid: u128, window: i32) {
        let mut sessions = self.0.lock().unwrap();
        if sessions.get(&uuid).is_some_and(|session| session.window == window) {
            sessions.remove(&uuid);
        }
    }

    pub(crate) fn close_removed(&self, host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], side: Direction) {
        let mut players = Vec::new();
        self.0.lock().unwrap().retain(|&player, session| {
            let removed = session.level == level && session.pos == pos && session.mount == Some(side);
            if removed { players.push(player); }
            !removed
        });
        for player in players { host.close_menu(player); }
    }

    pub(crate) fn click(&self, host: &mut dyn ServerHost, event: &MenuClickedEvent) {
        let session = self.0.lock().unwrap().get(&event.uuid).copied();
        let Some(session) = session.filter(|session| session.window == event.window) else { return };
        let Some(menu) = host.menu(event.uuid, event.window) else { return };
        let block = session.block;
        if !in_reach(host, event.uuid, session.level, session.pos, block) {
            host.close_menu(event.uuid);
            return;
        }
        let Some(entity) = host.block_entity(session.level, session.pos) else { return };
        let Some(mut data) = entity.data(host) else { return };
        if session.mount.is_some_and(|face| crate::cables::installed(&data, face) != Some(session.kind)) {
            host.close_menu(event.uuid);
            return;
        }
        let Some(index) = usize::try_from(event.slot).ok() else { return };
        let mut settings = Settings::read(host, &data, session.mount);
        let cursor = ItemPlace::PlayerCursor { menu };
        if (TOOLBOX_START..SLOTS).contains(&index) {
            upgrades::virtual_click(host, event, menu, index - TOOLBOX_START);
            return;
        }
        if event.mode == 1 {
            if (CARD_START..FUZZY).contains(&index) {
                let slot = index - CARD_START;
                if let Some(card) = settings.cards[slot]
                    && let Some(target) = upgrades::card_destination(host, event.uuid, card) {
                    set_card(host, &target, entity, &data, session, &mut settings, slot, None);
                }
            } else if let Some(slot) = player_slot(index, SLOTS) {
                let source = ItemPlace::PlayerSlot { player: event.uuid, slot };
                if let Some(card) = source.stack(host).and_then(|stack| Card::of(host, &stack)) {
                    while let Some(slot) = settings.cards.iter().position(Option::is_none) {
                        if !set_card(host, &source, entity, &data, session, &mut settings, slot, Some(card)) { break; }
                        let Some(updated) = entity.data(host) else { break; };
                        data = updated;
                    }
                }
            }
        } else if event.mode != 0 || !matches!(event.button, 0 | 1) { return }
        else if index < FILTER_START + settings.available() {
            let stack = cursor.stack(host).and_then(|mut stack| {
                stack.set_count(1).ok()?;
                Some(stack)
            });
            settings.filters[index - FILTER_START] = stack;
            save(host, entity, &mut data, session.mount, &settings);
        } else if (CARD_START..FUZZY).contains(&index) {
            let stack = cursor.stack(host);
            let card = stack.as_ref().and_then(|stack| Card::of(host, stack));
            if stack.is_none() || card.is_some() { set_card(host, &cursor, entity, &data, session, &mut settings, index - CARD_START, card); }
        } else if (FUZZY..=CRAFTING).contains(&index) {
            match index {
                FUZZY if settings.has(Card::Fuzzy) => settings.fuzzy = (settings.fuzzy + 1) % 5,
                REDSTONE if settings.has(Card::Redstone) => settings.redstone = (settings.redstone + 1) % 4,
                CRAFTING if settings.has(Card::Crafting) => settings.craft_only = !settings.craft_only,
                _ => return,
            }
            save(host, entity, &mut data, session.mount, &settings);
        } else if let Some(slot) = player_slot(index, SLOTS) {
            inventory_click(host, &ItemPlace::PlayerSlot { player: event.uuid, slot }, &cursor, event.button == 1);
        }
        let sessions: Vec<_> = self.0.lock().unwrap().iter().filter(|(_, s)| s.level == session.level && s.pos == session.pos && s.mount == session.mount)
            .map(|(&uuid, &s)| (uuid, s.window)).collect();
        let Some(data) = entity.data(host) else { return };
        let shown = Settings::read(host, &data, session.mount).display(host);
        for (player, window) in sessions { let _ = host.menu_set_items(player, window, shown.clone()); }
    }

    pub(crate) fn open(&self, host: &mut dyn ServerHost, click: &BlockClick<'_>, kind: Kind, mount: Option<Direction>) -> Option<InteractionResult> {
        if click.hand != Hand::Main { return None; }
        let player = host.player(click.player)?;
        let level = player.level(host)?;
        let block = if mount.is_some() { crate::cables::mounted_id(host, level, click.pos)? } else { kind.id() };
        let entity = host.block_entity(level, click.pos)?;
        let settings = Settings::read(host, &entity.data(host)?, mount);
        let key = host.menu_keys().into_iter().find(|&key| key.id(host) == kind.id())?;
        let window = player.open_mod_menu(host, key, Text::translate(kind.title(), Vec::new()),
            Vec::new(), Some(click.pos), MenuReplace::CloseFirst).ok()??;
        host.menu_set_items(click.player, window, settings.display(host)).ok()?;
        self.0.lock().unwrap().insert(click.player, Session { window, level, pos: click.pos, kind, mount, block });
        Some(crate::swing_and_consume(host, click.player, click.hand))
    }
}

fn save(host: &mut dyn ServerHost, entity: BlockEntityRef, data: &mut Compound, mount: Option<Direction>, settings: &Settings) {
    if settings.write(host, data, mount).is_some() { let _ = entity.replace_data(host, data.clone()); }
}

fn set_card(host: &mut dyn ServerHost, source: &ItemPlace, entity: BlockEntityRef, data: &Compound,
    session: Session, settings: &mut Settings, index: usize, incoming: Option<Card>,
) -> bool {
    let old = settings.cards[index];
    if old == incoming || incoming.is_some_and(|card| settings.count(card) >= card.limit(session.kind.id())) { return false; }
    let removed = old.and_then(|card| crate::storage::item_stack(host, card.id(), 1)).map(|stack| ItemResource::of(&stack));
    let offered = incoming.and_then(|card| source.resource(host).filter(|resource| Card::of(host, resource.as_stack()) == Some(card)));
    if old.is_some() != removed.is_some() || incoming.is_some() != offered.is_some()
        || removed.is_some() && offered.is_some() && source.amount(host) != 1 { return false; }
    settings.cards[index] = incoming;
    let previous_filters = settings.filters.clone();
    let available = settings.available();
    settings.filters[available..].fill(None);
    let mut data = data.clone();
    let success = settings.write(host, &mut data, session.mount).is_some() && host.transaction(|host, tx| {
        if let Some(offered) = &offered && source.extract(host, tx, offered, 1) != 1 { return Err(()); }
        if let Some(removed) = &removed && source.insert(host, tx, removed, 1) != 1 { return Err(()); }
        if entity.replace_data(host, data) == Ok(true) { Ok(()) } else { Err(()) }
    }).is_ok();
    if !success { settings.cards[index] = old; settings.filters = previous_filters; }
    success
}

fn position(index: usize) -> [f32; 2] {
    match index {
        REDSTONE => [-18.0, 7.0], FUZZY => [-18.0, 27.0], CRAFTING => [-18.0, 47.0],
        CARD_START..FUZZY => upgrades::upgrade_slot(index - CARD_START),
        TOOLBOX_START..SLOTS => upgrades::virtual_slot(HEIGHT, index - TOOLBOX_START),
        _ => [8.0 + ((index - FILTER_START) % 9) as f32 * 18.0, 29.0 + ((index - FILTER_START) / 9) as f32 * 18.0],
    }
}

struct Bus {
    kind: Kind,
}

struct BusBlock {
    kind: Kind,
    sessions: Arc<Buses>,
}

struct BusScreen;

#[mod_api::horizon_part]
impl MenuPart for BusScreen {
    fn menu_screen(&self, _: &dyn ClientHost, _: &mut MenuScreenEvent<'_>) -> Option<Screen> {
        Some(Screen {
            width: 176.0, height: HEIGHT, slots: (0..SLOTS).map(|slot| Some(position(slot))).collect(), inventory_y: HEIGHT - 84.0, inventory_x: 8.0,
            own_labels: true, own_background: true, recipe_book: None, recipe_book_toggle: None,
        })
    }

}

#[mod_api::horizon_part]
impl BlockPart for BusBlock {
    fn state_for_placement(&self, level: &dyn LevelHost, event: &mut StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let state = level.state_with_property(event.state, "facing", face_name(event.context.face.opposite()))?;
        Some(Some(state))
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, event: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        self.sessions.open(host, event.click, self.kind, None)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        self.sessions.open(host, event.click, self.kind, None)
    }
}

#[mod_api::horizon_part]
impl BlockPart for Bus {}

#[mod_api::horizon_part]
impl BlockEntityPart for Bus {
    fn block_entity_ticks(&self, _: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        *event.reply = BlockEntityTickReply::Unchanged;
        let Some(level) = host.level(host.dimension()) else { return };
        let Some(tick) = level.game_time(host) else { return };
        let offset: i64 = event.pos.iter().map(|&coord| i64::from(coord)).sum();
        observe_signal(host, level, event, None);
        if (tick + offset).rem_euclid(5) != 0 { return }
        let settings = Settings::read(host, &event.entity.nbt, None);
        let Some(face) = inventory_face(host, level, event.pos) else { return };
        sync_machine_links(host, level, event.pos, |_, side| side == face.opposite());
        let linked = crate::power::network_link(host, level, event.pos, face.opposite());
        let value = if linked { "true" } else { "false" };
        host.set_block_property_with(event.pos, "linked", value, BlockUpdateFlags::CLIENTS.bits() as i32);
        if !linked { return }
        let Some(network) = access_network(host, level, event.pos) else { return };
        run(host, level, event, &network, face, None, self.kind, &settings, tick.div_euclid(5));
    }
}

pub(crate) fn tick_mounts(host: &mut dyn ServerHost, level: LevelRef, event: &mut BlockEntityTickEvent<'_>, tick: i64, active: Option<(&PoweredStorage, u8)>) {
    for face in Direction::ALL {
        let Some(kind) = crate::cables::installed(&event.entity.nbt, face) else { continue };
        observe_signal(host, level, event, Some(face));
        if let Some((network, mask)) = active && mask & (1 << face as u8) != 0 {
            let settings = Settings::read(host, &event.entity.nbt, Some(face));
            run(host, level, event, network, face, Some(face), kind, &settings, tick.div_euclid(5));
        }
    }
}

fn signal_key(mount: Option<Direction>) -> String { format!("{}_pulse", settings_key(mount)) }

fn observe_signal(host: &dyn Host, level: LevelRef, event: &mut BlockEntityTickEvent<'_>, mount: Option<Direction>) {
    let Some(Tag::Compound(config)) = event.entity.nbt.get(&settings_key(mount).into()) else { return };
    if byte(config, "redstone") != 3 { return }
    let Some(Tag::List(cards)) = config.get(&"cards".into()) else { return };
    if !cards.contains(&Tag::String(Card::Redstone.id().into())) { return }
    let key = signal_key(mount);
    let old = byte(&event.entity.nbt, &key);
    let high = level.has_neighbor_signal(host, event.pos);
    let next = u8::from(high) | (old & 2) | (u8::from(high && old & 1 == 0) << 1);
    if next != old {
        event.entity.nbt.insert(key.as_str().into(), Tag::Byte(next as i8));
        *event.reply = BlockEntityTickReply::Changed;
    }
}

fn run(host: &mut dyn ServerHost, level: LevelRef, event: &mut BlockEntityTickEvent<'_>, network: &PoweredStorage,
    face: Direction, mount: Option<Direction>, kind: Kind, settings: &Settings, cycle: i64,
) {
    if settings.has(Card::Redstone) {
        match settings.redstone {
            1 if level.has_neighbor_signal(host, event.pos) => return,
            2 if !level.has_neighbor_signal(host, event.pos) => return,
            3 => {
                let key = signal_key(mount);
                let state = byte(&event.entity.nbt, &key);
                if state & 2 == 0 { return }
                event.entity.nbt.insert(key.as_str().into(), Tag::Byte((state & 1) as i8));
                *event.reply = BlockEntityTickReply::Changed;
            }
            _ => {}
        }
    }
    let count = settings.count(Card::Speed).min(4);
    let budget = network.item_limit(host, [1, 8, 32, 64, 96][count]);
    if budget == 0 { return }
    let delta = face.normal();
    let target = std::array::from_fn(|axis| event.pos[axis] + delta[axis]);
    let Some(handler) = level.capability(host, &ITEMS, target, Some(face.opposite())) else { return };
    let filters: Vec<_> = settings.filters[..settings.available()].iter().flatten().filter_map(|stack| key_for_stack(host, stack)).collect();
    let fuzzy = settings.has(Card::Fuzzy).then_some(upgrades::FUZZY_MODES[usize::from(settings.fuzzy)]);
    match kind {
        Kind::Import => {
            let filter = PartitionList::build(&filters, fuzzy);
            import(host, level, network, &handler, &filter, settings.has(Card::Inverter), budget, cycle);
        }
        Kind::Export if !filters.is_empty() => {
            let filter = PartitionList::build(&filters, fuzzy);
            let unused = if settings.craft_only && settings.has(Card::Crafting) { budget } else {
                export(host, level, network, &handler, &filter, budget)
            };
            if unused != 0 && settings.has(Card::Crafting) {
                let requester = Requester { pos: event.pos, face, mounted: mount.is_some() };
                let mut storage = Storage::from_drives(host, level, &network.drives);
                let stock = if settings.craft_only { Vec::new() } else { storage.entries() };
                for key in filters.iter().cycle().skip(cycle as usize % filters.len()).take(filters.len()) {
                    if stock.iter().any(|(stored, count)| *count > 0 && PartitionList::build(std::slice::from_ref(key), fuzzy).is_listed(stored)) { continue; }
                    let Some(stack) = crate::storage::stack_for_key(host, key, 1) else { continue; };
                    let resource = ItemResource::of(&stack);
                    let room = (0..handler.size(host)).filter_map(|slot| {
                        if !handler.is_valid(host, slot, &resource) || handler.resource(host, slot).is_some_and(|stored| stored != resource) { return None; }
                        Some(handler.capacity(host, slot, &resource).saturating_sub(handler.amount(host, slot)))
                    }).fold(0_u32, u32::saturating_add);
                    if room > 0 && autocrafting::request(host, level, network, key, room.min(unused).min(64), Some(requester)) { break; }
                }
            }
        }
        Kind::Export => {}
    }
}

pub(crate) fn crafting_destination(host: &mut dyn ServerHost, level: LevelRef, network: &PoweredStorage,
    requester: Requester, output: &AeKey,
) -> Option<Capability<dyn ResourceHandler<ItemResource>>> {
    let mask = network.buses.get(&requester.pos)?;
    if mask & (1 << requester.face as u8) == 0 { return None; }
    let data = host.block_entity(level, requester.pos)?.data(host)?;
    let mount = requester.mounted.then_some(requester.face);
    if let Some(side) = mount {
        if crate::cables::installed(&data, side) != Some(Kind::Export) { return None; }
    } else if !crate::storage::block_is(host, level, requester.pos, EXPORT)
        || inventory_face(host, level, requester.pos) != Some(requester.face) { return None; }
    let settings = Settings::read(host, &data, mount);
    if !settings.has(Card::Crafting) || !settings.filters[..settings.available()].iter().flatten()
        .any(|stack| key_for_stack(host, stack).as_ref() == Some(output)) { return None; }
    level.capability(host, &ITEMS, autocrafting::neighbor(requester.pos, requester.face), Some(requester.face.opposite()))
}

pub(crate) fn background(host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &ScreenView<'_>) {
    let title = match screen.menu {
        Some(IMPORT) => (Kind::Import.title(), "ME Import Bus"),
        Some(EXPORT) => (Kind::Export.title(), "ME Export Bus"),
        _ => return,
    };
    let [x, y, _, _] = screen.rect;
    draw.sprite("ae2:gui/ae2_storagebus", [0.0, 0.0, 176.0, HEIGHT], [x, y, 176.0, HEIGHT], None);
    draw.text(&host.translate(title.0).unwrap_or_else(|| title.1.to_owned()), [x + 8.0, y + 6.0], 0xff404040, false);
    draw.text(&host.translate("container.inventory").unwrap_or_else(|| "Inventory".to_owned()),
        [x + 8.0, y + HEIGHT - 95.0], 0xff404040, false);
    upgrades::draw_slots(host, draw, [x, y], CARD_START, UPGRADE_SLOTS);
    let cards: Vec<_> = host.screen_menu().into_iter().flat_map(|menu| {
        (CARD_START..FUZZY).filter_map(move |slot| menu.slot(host, slot).flatten().and_then(|stack| Card::of(host, &stack)))
    }).collect();
    let available = (18 + 9 * cards.iter().filter(|&&card| card == Card::Capacity).count()).min(FILTERS);
    for slot in 18..available {
        let [left, top] = position(FILTER_START + slot);
        upgrades::draw_filter_slot(draw, [x + left, y + top]);
    }
    for (index, card) in [(FUZZY, Card::Fuzzy), (REDSTONE, Card::Redstone), (CRAFTING, Card::Crafting)] {
        if !cards.contains(&card) { continue }
        let [left, top] = position(index);
        draw.sprite("ae2:gui/ae2_states", [176.0, 128.0, 18.0, 20.0], [x + left - 1.0, y + top - 2.0, 18.0, 20.0], None);
    }
}

pub(crate) fn foreground(host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &ScreenView<'_>) {
    if !matches!(screen.menu, Some(IMPORT | EXPORT)) { return; }
    let Some(menu) = host.screen_menu() else { return; };
    let [x, y, _, _] = screen.rect;
    let [mx, my] = [screen.mouse[0] - x, screen.mouse[1] - y];
    if (8.0..170.0).contains(&mx) && (29.0..155.0).contains(&my) {
        let row = ((my - 29.0) / 18.0) as usize;
        let column = ((mx - 8.0) / 18.0) as usize;
        let slot = row * 9 + column;
        let capacity = (CARD_START..FUZZY).filter(|&slot| menu.slot(host, slot).flatten().is_some_and(|stack| Card::of(host, &stack) == Some(Card::Capacity))).count();
        if slot >= (18 + capacity * 9).min(FILTERS) {
            let [left, top] = position(slot);
            draw.sprite("ae2:gui/ae2_storagebus", [left, top, 16.0, 16.0], [x + left, y + top, 16.0, 16.0], None);
        }
    }
    for (slot, choices) in [
        (FUZZY, &[ ("fuzzy_any", [64.0, 96.0]), ("fuzzy_99", [48.0, 96.0]), ("fuzzy_75", [32.0, 96.0]), ("fuzzy_50", [16.0, 96.0]), ("fuzzy_25", [0.0, 96.0]) ][..]),
        (REDSTONE, &[ ("redstone_ignore", [48.0, 0.0]), ("redstone_low", [0.0, 0.0]), ("redstone_high", [16.0, 0.0]), ("redstone_pulse", [32.0, 0.0]) ][..]),
        (CRAFTING, &[ ("crafting_stock", [32.0, 16.0]), ("crafting_only", [48.0, 16.0]) ][..]),
    ] {
        let Some(stack) = menu.slot(host, slot).flatten() else { continue; };
        let Some(name) = crate::terminal_view::display_component(host, &stack).and_then(|text| host.text_string(&text).ok()) else { continue; };
        let Some((_, uv)) = choices.iter().find(|(key, _)| host.translate(&format!("gui.ae2.horizon.{key}")).as_deref() == Some(name.as_str())) else { continue; };
        let [left, top] = position(slot);
        upgrades::draw_setting_button(draw, [x + left, y + top], *uv);
    }
}

pub(crate) fn filter_key(mount: Option<Direction>) -> &'static str {
    const KEYS: [&str; 6] = ["ae2_filter_down", "ae2_filter_up", "ae2_filter_north",
        "ae2_filter_south", "ae2_filter_west", "ae2_filter_east"];
    mount.map_or(FILTER, |face| KEYS[face as usize])
}

pub(crate) fn filter_stack(host: &dyn Host, data: &Compound, mount: Option<Direction>) -> Option<ItemStack> {
    match data.get(&filter_key(mount).into())? {
        Tag::Compound(stack) => ItemStack::from_nbt(host, stack),
        _ => None,
    }
}

fn settings_key(mount: Option<Direction>) -> &'static str {
    const KEYS: [&str; 6] = ["ae2_settings_down", "ae2_settings_up", "ae2_settings_north",
        "ae2_settings_south", "ae2_settings_west", "ae2_settings_east"];
    mount.map_or("ae2_bus_settings", |face| KEYS[face as usize])
}

pub(crate) fn move_settings(data: &Compound, from: Option<Direction>, target: &mut Compound, to: Option<Direction>) {
    for (source, output) in [(filter_key(from), filter_key(to)), (settings_key(from), settings_key(to))] {
        if let Some(value) = data.get(&source.into()) { target.insert(output.into(), value.clone()); }
    }
}

pub(crate) fn clear_settings(data: &mut Compound, mount: Option<Direction>) {
    data.remove(&filter_key(mount).into());
    data.remove(&settings_key(mount).into());
    data.remove(&signal_key(mount).as_str().into());
}

pub(crate) fn item_settings(stack: &ItemStack) -> Compound {
    stack.components().and_then(|patch| match patch.as_nbt().get(&"minecraft:custom_data".into()) {
        Some(Tag::Compound(data)) => Some(data.clone()), _ => None,
    }).unwrap_or_default()
}

pub(crate) fn retain_settings(stack: &mut ItemStack, nbt: &Compound, mount: Option<Direction>) {
    let mut settings = Compound::new();
    move_settings(nbt, mount, &mut settings, None);
    if !settings.is_empty() {
        let mut patch = stack.components().map(Compound::from).unwrap_or_default();
        patch.insert("minecraft:custom_data".into(), Tag::Compound(settings));
        let _ = stack.set_components(patch);
    }
}

struct BusItem;

#[mod_api::horizon_part]
impl ItemPart for BusItem {
    fn on_block_placed_by(&self, host: &mut dyn ServerHost, event: &mut OnBlockPlacedByEvent<'_>) {
        let Some(level) = host.level(host.dimension()) else { return };
        let Some(entity) = host.block_entity(level, event.pos) else { return };
        let mut data = Compound::new();
        move_settings(&item_settings(event.stack), None, &mut data, None);
        if !data.is_empty() { let _ = entity.merge_data(host, data); }
    }
}

pub(crate) fn inventory_face(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<Direction> {
    let state = level.block_state(host, pos)?;
    let states = host.block_states();
    let facing = state.property(&states, "facing").ok()??;
    Direction::ALL.into_iter().find(|&face| face_name(face) == facing)
}

fn import(host: &mut dyn ServerHost, level: LevelRef, network: &PoweredStorage,
    handler: &Capability<dyn ResourceHandler<ItemResource>>, filter: &PartitionList, inverted: bool, mut budget: u32, cycle: i64,
) {
    let slots = handler.size(host);
    for offset in 0..slots {
        let index = (cycle.rem_euclid(slots as i64) as usize + offset) % slots;
        let Some(resource) = handler.resource(host, index) else { continue };
        let Some(key) = key_for_stack(host, resource.as_stack()) else { continue };
        if !filter.is_empty() && filter.is_listed(&key) == inverted { continue }
        let mut storage = Storage::from_drives(host, level, &network.drives);
        let offered = budget.min(handler.amount(host, index));
        if offered == 0 { continue }
        let update = host.transaction(|host, tx| {
            let credited = autocrafting::accept_processing(host, level, network, &key, offered)?;
            let amount = credited + storage.insert(&key, offered - credited);
            if amount == 0 || handler.extract(host, tx, index, &resource, amount) != amount || !network.pay(host, tx, amount) { return Err(()) }
            Ok((amount, storage.write(host, tx)?))
        });
        if let Ok((amount, changed)) = update {
            budget -= amount;
            mark_changed(host, Ok(changed));
        }
        if budget == 0 { break }
    }
}

fn export(host: &mut dyn ServerHost, level: LevelRef, network: &PoweredStorage,
    handler: &Capability<dyn ResourceHandler<ItemResource>>, filter: &PartitionList, mut budget: u32,
) -> u32 {
    let mut storage = Storage::from_drives(host, level, &network.drives);
    let mut list: Vec<(AeKey, i64)> = storage.entries().into_iter().filter(|(key, _)| filter.is_listed(key)).collect();
    list.sort_unstable_by(|(a, _), (b, _)| a.id().cmp(b.id()).then_with(|| a.components().cmp(b.components())));
    for (key, _) in list {
        let Some(stack) = crate::storage::stack_for_key(host, &key, 1) else { continue };
        let resource = ItemResource::of(&stack);
        storage = Storage::from_drives(host, level, &network.drives);
        let amount = storage.extract(&key, budget, Actionable::Simulate);
        let update = host.transaction(|host, tx| {
            let moved = handler.insert_any(host, tx, &resource, amount);
            if moved == 0 || !network.pay(host, tx, moved) || storage.extract(&key, moved, Actionable::Modulate) != moved { return Err(()) }
            Ok((moved, storage.write(host, tx)?))
        });
        if let Ok((moved, changed)) = update {
            budget -= moved;
            mark_changed(host, Ok(changed));
        }
        if budget == 0 { break }
    }
    budget
}
