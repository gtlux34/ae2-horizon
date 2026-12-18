//! An ME terminal exposes virtual slots. The only real changes are to the cells and the player.

use crate::core::{Actionable, AeKey};
use crate::crafting_terminal;
use crate::placement::face_name;
use crate::power::{Power, PoweredStorage};
use crate::storage::{Storage, block_is, key_for_stack, stack_for_key};
use crate::terminal_view::{self, COLUMNS, ClearGrid, Count, CraftOrder, Order, Query, ROWS, SLOTS, Status, TITLE, View};
use mod_api::*;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

pub(crate) const BLOCK: &str = "ae2:terminal";
const PICKUP: i32 = 0;
const QUICK_MOVE: i32 = 1;

#[derive(Clone)]
struct Session {
    window: i32,
    level: LevelRef,
    terminal: [i32; 3],
    powered: bool,
    crafting: bool,
    displayed: Vec<Option<AeKey>>,
    query: Arc<Query>,
    view: View,
    items: Arc<Vec<Option<ItemStack>>>,
}

#[derive(Default)]
pub(crate) struct Terminals {
    sessions: Mutex<HashMap<u128, Session>>,
    pending: Mutex<HashMap<u128, Query>>,
    pending_clears: Mutex<HashMap<u128, ClearGrid>>,
    pending_orders: Mutex<HashMap<u128, CraftOrder>>,
    compact_players: Mutex<HashSet<u128>>,
    craft_heights: Mutex<HashMap<u128, u8>>,
}

pub(crate) struct TerminalBlock(pub Arc<Terminals>, pub Arc<Power>, pub bool);

#[mod_api::horizon_part]
impl BlockPart for TerminalBlock {
    fn state_for_placement(
        &self,
        level: &dyn LevelHost,
        event: &mut StateForPlacementEvent<'_>,
    ) -> Option<Option<BlockState>> {
        let state = level.state_with_property(event.state, "facing", face_name(event.context.face))?;
        Some(Some(state))
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, event: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        self.0.open(host, &self.1, event.click, self.2)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        self.0.open(host, &self.1, event.click, self.2)
    }
}

impl Terminals {
    fn open(&self, host: &mut dyn ServerHost, power: &Power, click: &BlockClick<'_>, crafting: bool) -> Option<InteractionResult> {
        if click.hand != Hand::Main { return None; }
        let player = host.player(click.player)?;
        let level = player.level(host)?;
        let compact = self.compact_players.lock().unwrap().contains(&click.player);
        let pattern_rows = if crafting { self.craft_heights.lock().unwrap().get(&click.player).copied().unwrap_or(3) } else { 0 };
        let mut session = Session {
            window: 0, level, terminal: click.pos, powered: false, crafting, displayed: Vec::new(),
            query: Arc::new(Query { compact, pattern_rows, ..Query::default() }), view: View::default(), items: Arc::default(),
        };
        let access = power.access(host, level, click.pos);
        let view = session.view(host, access.as_ref());
        session.items = Arc::new(view.clone());
        session.window = if crafting {
            let id = crafting_terminal::menu_id(pattern_rows);
            let key = host.menu_keys().into_iter().find(|&key| key.id(host) == id)?;
            let window = player.open_mod_menu(host, key, Text::translate(crafting_terminal::TITLE, Vec::new()),
                Vec::new(), Some(click.pos), MenuReplace::CloseFirst).ok()??;
            host.menu_set_items(click.player, window, view).ok()?;
            window
        } else {
            host.open_menu(click.player, if compact { 3 } else { ROWS }, Text::translate(TITLE, Vec::new()), view, MenuReplace::CloseFirst).ok()??
        };
        session.view.window = session.window;
        terminal_view::send_view(host, click.player, &session.view);
        self.sessions.lock().unwrap().insert(click.player, session);
        Some(crate::swing_and_consume(host, click.player, click.hand))
    }

    pub(crate) fn close(&self, uuid: u128, window: i32) {
        let mut sessions = self.sessions.lock().unwrap();
        if sessions.get(&uuid).is_some_and(|session| session.window == window) {
            sessions.remove(&uuid);
        }
        drop(sessions);
        let mut pending = self.pending.lock().unwrap();
        if pending.get(&uuid).is_some_and(|query| query.window == window) {
            pending.remove(&uuid);
        }
        self.pending_clears.lock().unwrap().remove(&uuid);
        self.pending_orders.lock().unwrap().remove(&uuid);
    }

    pub(crate) fn click(&self, host: &mut dyn ServerHost, power: &Power, event: &MenuClickedEvent) {
        let Some(session) = self.for_window(event.uuid, event.window) else { return };
        let Some(menu) = host.menu(event.uuid, event.window) else {
            self.close(event.uuid, event.window);
            return;
        };
        if !session.in_reach(host, event.uuid) {
            host.close_menu(event.uuid);
            self.close(event.uuid, event.window);
            return;
        }
        if event.mode != 3 && (!matches!(event.mode, PICKUP | QUICK_MOVE) || !matches!(event.button, 0 | 1)) {
            return;
        }
        let Ok(slot) = usize::try_from(event.slot) else { return };
        let cursor = ItemPlace::PlayerCursor { menu };
        let access = power.access(host, session.level, session.terminal);
        let storage_slots = session.storage_slots();
        match slot {
            slot if slot < storage_slots => {
                if slot >= session.visible_slots() { return; }
                if let Some(network) = &access {
                    let mut storage = Storage::from_drives(host, session.level, &network.drives);
                    if let Some(key) = session.displayed.get(slot).and_then(Option::as_ref)
                        && cursor.stack(host).is_none()
                        && (event.mode == 3 || (event.mode == PICKUP && event.button == 0 && (session.query.filter == terminal_view::StockFilter::Craftable || storage.extract(key, 1, Actionable::Simulate) == 0)))
                        && terminal_view::send_craft_open(host, event.uuid, &session.view, slot, key) {
                        return;
                    }
                    if event.mode == 3 { return; }
                    if let Some(stack) = cursor.stack(host).filter(|_| event.mode == PICKUP) {
                        let count = if event.button == 1 { 1 } else { stack.count() };
                        deposit(host, session.level, network, storage, &cursor, &stack, count);
                    } else if let Some(Some(key)) = session.displayed.get(slot) {
                        if storage.extract(key, 1, Actionable::Simulate) > 0 {
                            withdraw(host, network, storage, event, &cursor, key);
                        }
                    }
                }
            }
            _ if event.mode == 3 => { return; }
            slot if session.crafting && slot < storage_slots + crafting_terminal::EXTRA_SLOTS => {
                crafting_terminal::click(host, session.level, session.terminal, access.as_ref(),
                    slot - storage_slots, event.uuid, &cursor, event.mode == QUICK_MOVE, event.button == 1);
            }
            _ => {
                let total = storage_slots + if session.crafting { crafting_terminal::EXTRA_SLOTS } else { 0 };
                let Some(slot) = player_slot(slot, total) else { return };
                let place = ItemPlace::PlayerSlot { player: event.uuid, slot };
                if event.mode == QUICK_MOVE {
                    if let Some(network) = &access
                        && let Some(stack) = place.stack(host)
                    {
                        let storage = Storage::from_drives(host, session.level, &network.drives);
                        deposit(host, session.level, network, storage, &place, &stack, stack.count());
                    }
                } else {
                    inventory_click(host, &place, &cursor, event.button == 1);
                }
            }
        }
        self.update(host, power, event.uuid, session, true);
    }

    pub(crate) fn queue_query(&self, uuid: u128, query: Query) {
        if self.for_window(uuid, query.window).is_none_or(|session| query.sequence <= session.query.sequence) {
            return;
        }
        let mut pending = self.pending.lock().unwrap();
        if pending.get(&uuid).is_none_or(|queued| queued.window != query.window || queued.sequence < query.sequence) {
            pending.insert(uuid, query);
        }
    }

    pub(crate) fn queue_clear(&self, uuid: u128, clear: ClearGrid) {
        if self.for_window(uuid, clear.window).is_some_and(|session| session.crafting) {
            self.pending_clears.lock().unwrap().insert(uuid, clear);
        }
    }

    pub(crate) fn queue_order(&self, uuid: u128, order: CraftOrder) {
        if self.for_window(uuid, order.window).is_some() { self.pending_orders.lock().unwrap().insert(uuid, order); }
    }

    fn apply_query(&self, host: &mut dyn ServerHost, power: &Power, uuid: u128, query: Query) {
        let Some(mut session) = self.for_window(uuid, query.window) else { return };
        if host.menu(uuid, query.window).is_none() || !session.in_reach(host, uuid) {
            return;
        }
        if query.sequence <= session.query.sequence {
            return;
        }
        if session.crafting && (2..=4).contains(&query.pattern_rows) && session.query.pattern_rows != query.pattern_rows
            || !session.crafting && session.query.compact != query.compact {
            let Some(player) = host.player(uuid) else { return; };
            session.query = Arc::new(Query { compact: query.compact, pattern_rows: query.pattern_rows, ..Query::default() });
            session.view = View::default();
            session.displayed.clear();
            let access = power.access(host, session.level, session.terminal);
            let items = session.view(host, access.as_ref());
            let window = if session.crafting {
                let id = crafting_terminal::menu_id(query.pattern_rows);
                let Some(key) = host.menu_keys().into_iter().find(|&key| key.id(host) == id) else { return; };
                let Ok(Some(window)) = player.open_mod_menu(host, key, Text::translate(crafting_terminal::TITLE, Vec::new()), Vec::new(), Some(session.terminal), MenuReplace::InPlace) else { return; };
                window
            } else {
                let Ok(Some(window)) = host.open_menu(uuid, if query.compact { 3 } else { ROWS }, Text::translate(TITLE, Vec::new()), items.clone(), MenuReplace::InPlace) else { return; };
                window
            };
            session.window = window;
            session.view.window = window;
            session.items = Arc::new(items.clone());
            if host.menu_set_items(uuid, window, items).is_ok() {
                if session.crafting {
                    self.craft_heights.lock().unwrap().insert(uuid, query.pattern_rows);
                } else {
                    let mut preferences = self.compact_players.lock().unwrap();
                    if query.compact { preferences.insert(uuid); } else { preferences.remove(&uuid); }
                }
                terminal_view::send_view(host, uuid, &session.view);
                self.sessions.lock().unwrap().insert(uuid, session);
            }
            return;
        }
        if terminal_view::changed_order(&session.query, &query) { session.displayed.clear(); }
        session.query = Arc::new(query);
        session.view.row = session.query.row.max(0);
        self.update(host, power, uuid, session, true);
    }

    fn for_window(&self, uuid: u128, window: i32) -> Option<Session> {
        self.sessions.lock().unwrap().get(&uuid).filter(|session| session.window == window).cloned()
    }

    pub(crate) fn refresh(&self, host: &mut dyn ServerHost, power: &Power, level: LevelRef) {
        let Some(tick) = level.game_time(host).filter(|tick| tick % 4 == 0) else { return };
        // A payload callback can run while its player is temporarily swapped out of the
        // hub's menu table. Apply updates once the level is back in its ordinary tick.
        let mut ready = Vec::new();
        self.pending.lock().unwrap().retain(|&uuid, query| {
            let Some(session) = self.for_window(uuid, query.window) else { return false };
            if session.level != level { return true }
            ready.push((uuid, std::mem::take(query)));
            false
        });
        for (uuid, query) in ready {
            self.apply_query(host, power, uuid, query);
        }
        let mut orders = Vec::new();
        self.pending_orders.lock().unwrap().retain(|&uuid, order| {
            let Some(session) = self.for_window(uuid, order.window) else { return false; };
            if session.level != level { return true; }
            orders.push((uuid, session, order.clone()));
            false
        });
        for (uuid, session, order) in orders {
            if host.menu(uuid, order.window).is_some() && session.in_reach(host, uuid) {
                if let Some(network) = power.access(host, level, session.terminal) {
                    submit_order(host, level, uuid, &network, &session.displayed, order);
                } else if order.preview {
                    terminal_view::send_plan(host, uuid, &terminal_view::CraftPlan { window: order.window, request: order.request, ..Default::default() });
                }
            }
        }
        let mut clears = Vec::new();
        self.pending_clears.lock().unwrap().retain(|&uuid, clear| {
            let Some(session) = self.for_window(uuid, clear.window) else { return false };
            if session.level != level { return true }
            clears.push((uuid, session, clear.to_player));
            false
        });
        for (uuid, session, to_player) in clears {
            if host.menu(uuid, session.window).is_some() && session.in_reach(host, uuid) {
                let network = power.access(host, level, session.terminal);
                crafting_terminal::clear(host, level, session.terminal, network.as_ref(), uuid, to_player);
                self.update(host, power, uuid, session, true);
            }
        }
        let dimension = host.dimension();
        let changed: Vec<_> = self.sessions.lock().unwrap().iter()
            .filter(|(_, session)| session.level == level
                && (tick % 12 == 0 || session.powered != power.terminal_powered(dimension, session.terminal)))
            .map(|(&uuid, session)| (uuid, session.clone()))
            .collect();
        for (uuid, session) in changed {
            if session.in_reach(host, uuid) {
                self.update(host, power, uuid, session, false);
            }
        }
    }

    fn update(&self, host: &mut dyn ServerHost, power: &Power, uuid: u128, mut session: Session, force: bool) {
        let access = power.access(host, session.level, session.terminal);
        let previous = session.view.clone();
        let view = session.view(host, access.as_ref());
        if !force && view == *session.items && previous == session.view { return }
        session.items = Arc::new(view.clone());
        if host.menu_set_items(uuid, session.window, view).is_ok()
            && let Some(current) = self.sessions.lock().unwrap().get_mut(&uuid)
            && current.window == session.window
        {
            terminal_view::send_view(host, uuid, &session.view);
            *current = session;
        }
    }
}

pub(crate) fn submit_order(host: &mut dyn ServerHost, level: LevelRef, player: u128, network: &PoweredStorage, displayed: &[Option<AeKey>], order: CraftOrder) {
    // The displayed index may shift between closing the amount dialog and receiving
    // the request. Resolve the original fingerprint against the live craftable keys.
    let candidates: HashSet<_> = crate::autocrafting::craftables(host, level, network)
        .filter(|entry| terminal_view::fingerprint(entry) == order.target.fingerprint).collect();
    let key = displayed.get(usize::from(order.target.slot)).and_then(Option::as_ref)
        .filter(|key| candidates.contains(*key)).or_else(|| {
            if candidates.len() == 1 { candidates.iter().next() } else { None }
        });
    let Some(key) = key else {
        if order.preview { terminal_view::send_plan(host, player, &terminal_view::CraftPlan { window: order.window, request: order.request, ..Default::default() }); }
        return;
    };
    let mut amount = u32::from(order.amount);
    if order.ensure {
        let mut cells = Storage::from_drives(host, level, &network.drives);
        let stored = cells.extract(key, amount, Actionable::Simulate);
        amount = amount.saturating_sub(stored);
    }
    if order.preview {
        let plan = crate::autocrafting::preview(host, level, network, key, amount, &order);
        terminal_view::send_plan(host, player, &plan);
        return;
    }
    if amount == 0 { return; }
    let success = crate::autocrafting::request_with_cpu(host, level, network, key, amount, None,
        order.cpu.as_ref().map(terminal_view::CpuChoice::position), crate::crafting::CalculationStrategy::ReportMissingItems);
    if let Some(user) = host.player(player) {
        let key = if success { "gui.ae2.horizon.craft_started" } else { "gui.ae2.horizon.craft_unavailable" };
        let _ = user.action_bar(host, Text::translate(key, Vec::new()));
    }
}

impl Session {
    fn storage_slots(&self) -> usize {
        if self.crafting { crafting_terminal::ROWS * COLUMNS } else if self.query.compact { 3 * COLUMNS } else { SLOTS }
    }

    fn visible_slots(&self) -> usize { if self.crafting { usize::from(self.query.pattern_rows.clamp(2, 4)) * COLUMNS } else { self.storage_slots() } }

    fn in_reach(&self, host: &dyn Host, uuid: u128) -> bool {
        let id = if self.crafting { crafting_terminal::BLOCK } else { BLOCK };
        in_reach(host, uuid, self.level, self.terminal, id)
    }

    fn view(&mut self, host: &dyn ServerHost, access: Option<&PoweredStorage>) -> Vec<Option<ItemStack>> {
        self.powered = access.is_some();
        let (mut view, displayed) = stock_page(host, self.level, self.terminal, access, &self.query, self.visible_slots(), &mut self.view, &self.displayed);
        self.displayed = displayed;
        view.resize(self.storage_slots(), None);
        if self.crafting {
            view.extend(crafting_terminal::grid_view(host, self.level, self.terminal, self.powered));
        }
        view
    }
}

pub(crate) fn stock_page(host: &dyn ServerHost, level: LevelRef, pos: [i32; 3], access: Option<&PoweredStorage>,
    query: &Query, slots: usize, view: &mut View, previous: &[Option<AeKey>],
) -> (Vec<Option<ItemStack>>, Vec<Option<AeKey>>) {
    let mut storage = access.map(|network| Storage::from_drives(host, level, &network.drives));
    let mut stock: HashMap<_, _> = storage.as_mut().map_or_else(Vec::new, Storage::entries).into_iter().collect();
    let craftable: HashSet<_> = access.into_iter().flat_map(|network| crate::autocrafting::craftables(host, level, network)).collect();
    for key in &craftable { stock.entry(key.clone()).or_insert(0); }
    stock.retain(|key, count| match query.filter {
        terminal_view::StockFilter::All => true,
        terminal_view::StockFilter::Stored => *count > 0,
        terminal_view::StockFilter::Craftable => craftable.contains(key),
    });
    let entries = arrange(host, stock.into_iter().collect(), query);
    view.sequence = query.sequence;
    view.filter = query.filter;
    view.pattern_jobs = access.map_or(0, |network| crate::autocrafting::active_cpu_count(host, level, network));
    view.results = entries.len() as i32;
    view.last_row = entries.len().div_ceil(COLUMNS).saturating_sub(slots / COLUMNS) as i32;
    view.row = view.row.clamp(0, view.last_row);
    view.status = match (access.is_some(), storage.as_ref().is_some_and(Storage::has_cells), entries.is_empty()) {
        (false, _, _) if level.block_state(host, pos).is_some_and(|state| {
            state.property(&host.block_states(), "powered").ok().flatten() == Some("true")
                && state.property(&host.block_states(), "with_channel").ok().flatten() == Some("false")
        }) => Status::NoChannel,
        (false, _, _) => Status::NoPower,
        (_, _, true) if !query.search.trim().is_empty() => Status::NoResults,
        (_, false, _) => Status::NoCells,
        _ => Status::Ready,
    };
    let mut displayed = vec![None; slots];
    let mut items = vec![None; slots];
    view.counts.clear();
    view.craftable.clear();
    let page = if query.frozen && previous.len() == slots && access.is_some() {
        let mut by_key: HashMap<_, _> = entries.into_iter().map(|entry| (entry.key.clone(), entry)).collect();
        previous.iter().map(|key| key.as_ref().and_then(|key| by_key.remove(key))).collect::<Vec<_>>()
    } else {
        entries.into_iter().skip(view.row as usize * COLUMNS).take(slots).map(Some).collect()
    };
    for (slot, entry) in page.into_iter().enumerate() {
        let Some(entry) = entry else { continue; };
        let can_craft = craftable.contains(&entry.key);
        let stack = display_stack(host, entry.stack, entry.count, can_craft);
        view.counts.push(Count { slot: slot as u8, amount: entry.count });
        if can_craft { view.craftable.push(terminal_view::Craftable { slot: slot as u8, fingerprint: terminal_view::fingerprint(&entry.key) }); }
        items[slot] = Some(stack);
        displayed[slot] = Some(entry.key);
    }
    (items, displayed)
}

pub(crate) fn in_reach(host: &dyn Host, uuid: u128, level: LevelRef, pos: [i32; 3], id: &str) -> bool {
    let Some(player) = host.player(uuid) else { return false };
    player.level(host) == Some(level) && block_is(host, level, pos, id)
        && player.entity().position(host).is_some_and(|position| {
            position.into_iter().zip(pos)
                .map(|(coord, block)| (coord - f64::from(block) - 0.5).powi(2))
                .sum::<f64>() <= 64.0
        })
}

struct Entry {
    key: AeKey,
    count: i64,
    stack: ItemStack,
    name: String,
    localized_rank: usize,
}

fn arrange(host: &dyn ServerHost, entries: Vec<(AeKey, i64)>, query: &Query) -> Vec<Entry> {
    let search = query.search.trim().to_lowercase();
    let aliases: HashSet<_> = query.matching_ids.iter().copied().collect();
    let ranks: HashMap<_, _> = query.localized_order.iter().enumerate().map(|(rank, &id)| (id, rank)).collect();
    let mut shown: Vec<_> = entries.into_iter().filter_map(|(key, count)| {
        let stack = stack_for_key(host, &key, 1)?;
        let name = terminal_view::display_component(host, &stack)
            .map_or_else(|| terminal_view::default_name(key.id(), |key| host.translate(key)), |text| text.render(host))
            .to_lowercase();
        let protocol_id = if aliases.is_empty() && ranks.is_empty() { None } else { terminal_view::item_registry_id(host, key.id()) };
        let matches = if let Some(namespace) = search.strip_prefix('@') {
            terminal_view::namespace(key.id()).contains(namespace)
        } else {
            name.contains(&search) || key.id().contains(&search)
                || key.id().replace('_', " ").contains(&search)
                || protocol_id.is_some_and(|id| aliases.contains(&id))
        };
        let localized_rank = protocol_id.and_then(|id| ranks.get(&id)).copied().unwrap_or(usize::MAX);
        matches.then_some(Entry { key, count, stack, name, localized_rank })
    }).collect();
    shown.sort_unstable_by(|a, b| {
        let by_name = || a.localized_rank.cmp(&b.localized_rank).then_with(|| a.name.cmp(&b.name));
        let primary = match query.order {
            Order::Name => by_name(),
            Order::Amount => a.count.cmp(&b.count),
            Order::Mod => terminal_view::namespace(a.key.id()).cmp(terminal_view::namespace(b.key.id())),
        };
        let primary = if query.descending { primary.reverse() } else { primary };
        primary.then_with(by_name).then_with(|| a.key.cmp(&b.key))
    });
    shown
}

fn display_stack(host: &dyn Host, mut stack: ItemStack, count: i64, craftable: bool) -> ItemStack {
    // This is one display icon. The actual network quantity is in View.counts;
    // vanilla must not draw a second item count over the terminal's small label.
    let _ = stack.set_count(1);
    let mut lore = stack.lore(host);
    if count > 0 { lore.push(Text::translate("gui.ae2.horizon.stored", vec![Text::literal(count.to_string())])); }
    if craftable {
        let label = if count == 0 { "gui.ae2.horizon.request_crafting" } else { "gui.ae2.horizon.craftable_hint" };
        lore.push(Text::translate(label, Vec::new()));
    }
    let name = stack.display_name(host);
    let _ = stack.set_display(host, name.as_ref(), &lore);
    stack
}

pub(crate) fn player_slot(menu_index: usize, container_slots: usize) -> Option<i32> {
    let inventory = menu_index.checked_sub(container_slots)?;
    (inventory < 36).then_some(((inventory + 9) % 36) as i32)
}

pub(crate) fn stack_limit(host: &dyn Host, stack: &ItemStack) -> u32 {
    let component = ComponentId::new("minecraft:max_stack_size").expect("valid component identifier");
    match ItemResource::of(stack).value(host, &component) {
        Some(Tag::Int(count)) => count.clamp(1, 99) as u32,
        _ => host.max_stack_size(stack.item()).unwrap_or(64).clamp(1, 99),
    }
}

pub(crate) fn free_space(host: &mut dyn ServerHost, place: &ItemPlace, resource: &ItemResource) -> u32 {
    let limit = stack_limit(host, resource.as_stack());
    match place.stack(host) {
        Some(stack) if resource.matches(&stack) => limit.saturating_sub(stack.count()),
        Some(_) => 0,
        None => limit,
    }
}

pub(crate) fn deposit(host: &mut dyn ServerHost, level: LevelRef, network: &PoweredStorage, mut storage: Storage, source: &ItemPlace, stack: &ItemStack, amount: u32) {
    let Some(key) = key_for_stack(host, stack) else { return };
    let offered = network.item_limit(host, amount);
    let resource = ItemResource::of(stack);
    let update = host.transaction(|host, tx| {
        let credited = crate::autocrafting::accept_processing(host, level, network, &key, offered)?;
        let moved = credited + storage.insert(&key, offered - credited);
        if moved == 0 || !network.pay(host, tx, moved) || source.extract(host, tx, &resource, moved) != moved {
            return Err(());
        }
        storage.write(host, tx)
    });
    mark_changed(host, update);
}

pub(crate) fn withdraw(host: &mut dyn ServerHost, network: &PoweredStorage, mut storage: Storage, event: &MenuClickedEvent, cursor: &ItemPlace, key: &AeKey) {
    let Some(stack) = stack_for_key(host, key, 1) else { return };
    let resource = ItemResource::of(&stack);
    let cap = stack_limit(host, &stack);
    let available = storage.extract(key, cap, Actionable::Simulate);
    let request = if event.button == 1 && event.mode == PICKUP { available.div_ceil(2) } else { available };
    let request = network.item_limit(host, request);
    let update = host.transaction(|host, tx| {
        let moved = if event.mode == QUICK_MOVE {
            insert_inventory(host, tx, event.uuid, &resource, request)
        } else {
            let count = request.min(free_space(host, cursor, &resource));
            cursor.insert(host, tx, &resource, count)
        };
        if moved == 0 || !network.pay(host, tx, moved) || storage.extract(key, moved, Actionable::Modulate) != moved {
            return Err(());
        }
        storage.write(host, tx)
    });
    mark_changed(host, update);
}

pub(crate) fn insert_inventory(host: &mut dyn ServerHost, tx: &Transaction, player: u128, resource: &ItemResource, mut remaining: u32) -> u32 {
    let total = remaining;
    for merge in [true, false] {
        for slot in 0..36 {
            if remaining == 0 {
                return total;
            }
            let place = ItemPlace::PlayerSlot { player, slot };
            if place.stack(host).is_some() != merge {
                continue;
            }
            let count = remaining.min(free_space(host, &place, resource));
            if count != 0 {
                remaining -= place.insert(host, tx, resource, count).min(count);
            }
        }
    }
    total - remaining
}

pub(crate) fn inventory_click(host: &mut dyn ServerHost, place: &ItemPlace, cursor: &ItemPlace, right: bool) {
    let (source, target, count) = match (cursor.stack(host), place.stack(host)) {
        (None, Some(stack)) => (place, cursor, if right { stack.count().div_ceil(2) } else { stack.count() }),
        (Some(stack), _) => (cursor, place, if right { 1 } else { stack.count() }),
        _ => return,
    };
    let Some(resource) = source.resource(host) else { return };
    let count = count.min(free_space(host, target, &resource));
    if count != 0 {
        let _ = host.transaction(|host, tx| {
            if source.extract(host, tx, &resource, count) == count && target.insert(host, tx, &resource, count) == count {
                Ok(())
            } else {
                Err(())
            }
        });
    }
}

pub(crate) fn mark_changed(host: &mut dyn ServerHost, update: Result<Vec<BlockEntityRef>, ()>) {
    if let Ok(drives) = update {
        for drive in drives {
            let _ = drive.set_changed(host);
        }
    }
}
