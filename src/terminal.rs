//! An ME terminal exposes virtual slots. The only real changes are to the cells and the player.

use crate::core::{Actionable, AeKey};
use crate::placement::face_name;
use crate::power::{Power, PoweredStorage};
use crate::storage::{Storage, block_is, key_for_stack, stack_for_key};
use crate::terminal_view::{self, COLUMNS, Count, Order, Query, ROWS, SLOTS, Status, TITLE, View};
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
    displayed: Vec<Option<AeKey>>,
    query: Arc<Query>,
    view: View,
}

#[derive(Default)]
pub(crate) struct Terminals {
    sessions: Mutex<HashMap<u128, Session>>,
    pending: Mutex<HashMap<u128, Query>>,
}

pub(crate) struct TerminalBlock(pub Arc<Terminals>, pub Arc<Power>);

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
        self.0.open(host, &self.1, event.click)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        self.0.open(host, &self.1, event.click)
    }
}

impl Terminals {
    fn open(&self, host: &mut dyn ServerHost, power: &Power, click: &BlockClick<'_>) -> Option<InteractionResult> {
        let player = host.player(click.player)?;
        let level = player.level(host)?;
        let mut session = Session {
            window: 0, level, terminal: click.pos, powered: false, displayed: Vec::new(),
            query: Arc::default(), view: View::default(),
        };
        let access = power.access(host, level, click.pos);
        let view = session.view(host, access.as_ref());
        session.window = host.open_menu(click.player, ROWS, Text::translate(TITLE, Vec::new()), view, MenuReplace::CloseFirst).ok()??;
        session.view.window = session.window;
        terminal_view::send_view(host, click.player, &session.view);
        self.sessions.lock().unwrap().insert(click.player, session);
        Some(InteractionResult::Consume)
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
        if !matches!(event.mode, PICKUP | QUICK_MOVE) || !matches!(event.button, 0 | 1) {
            return;
        }
        let Ok(slot) = usize::try_from(event.slot) else { return };
        let cursor = ItemPlace::PlayerCursor { menu };
        let access = power.access(host, session.level, session.terminal);
        match slot {
            0..SLOTS => {
                if let Some(network) = &access {
                    let storage = Storage::from_drives(host, session.level, &network.drives);
                    if let Some(stack) = cursor.stack(host).filter(|_| event.mode == PICKUP) {
                        let count = if event.button == 1 { 1 } else { stack.count() };
                        deposit(host, network, storage, &cursor, &stack, count);
                    } else if let Some(Some(key)) = session.displayed.get(slot) {
                        withdraw(host, network, storage, event, &cursor, key);
                    }
                }
            }
            _ => {
                let Some(slot) = player_slot(slot) else { return };
                let place = ItemPlace::PlayerSlot { player: event.uuid, slot };
                if event.mode == QUICK_MOVE {
                    if let Some(network) = &access
                        && let Some(stack) = place.stack(host)
                    {
                        let storage = Storage::from_drives(host, session.level, &network.drives);
                        deposit(host, network, storage, &place, &stack, stack.count());
                    }
                } else {
                    inventory_click(host, &place, &cursor, event.button == 1);
                }
            }
        }
        self.update(host, power, event.uuid, session);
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

    fn apply_query(&self, host: &mut dyn ServerHost, power: &Power, uuid: u128, query: Query) {
        let Some(mut session) = self.for_window(uuid, query.window) else { return };
        if host.menu(uuid, query.window).is_none() || !session.in_reach(host, uuid) {
            return;
        }
        if query.sequence <= session.query.sequence {
            return;
        }
        session.query = Arc::new(query);
        session.view.row = session.query.row.max(0);
        self.update(host, power, uuid, session);
    }

    fn for_window(&self, uuid: u128, window: i32) -> Option<Session> {
        self.sessions.lock().unwrap().get(&uuid).filter(|session| session.window == window).cloned()
    }

    pub(crate) fn refresh(&self, host: &mut dyn ServerHost, power: &Power, level: LevelRef) {
        if !level.game_time(host).is_some_and(|tick| tick % 4 == 0) { return }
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
        let dimension = host.dimension();
        let changed: Vec<_> = self.sessions.lock().unwrap().iter()
            .filter(|(_, session)| session.level == level
                && session.powered != power.terminal_powered(dimension, session.terminal))
            .map(|(&uuid, session)| (uuid, session.clone()))
            .collect();
        for (uuid, session) in changed {
            if session.in_reach(host, uuid) {
                self.update(host, power, uuid, session);
            }
        }
    }

    fn update(&self, host: &mut dyn ServerHost, power: &Power, uuid: u128, mut session: Session) {
        let access = power.access(host, session.level, session.terminal);
        let view = session.view(host, access.as_ref());
        if host.menu_set_items(uuid, session.window, view).is_ok()
            && let Some(current) = self.sessions.lock().unwrap().get_mut(&uuid)
            && current.window == session.window
        {
            terminal_view::send_view(host, uuid, &session.view);
            *current = session;
        }
    }
}

impl Session {
    fn in_reach(&self, host: &dyn Host, uuid: u128) -> bool {
        let Some(player) = host.player(uuid) else { return false };
        if player.level(host) != Some(self.level) || !block_is(host, self.level, self.terminal, BLOCK) {
            return false;
        }
        player.entity().position(host).is_some_and(|position| {
            position.into_iter().zip(self.terminal)
                .map(|(coord, block)| (coord - f64::from(block) - 0.5).powi(2))
                .sum::<f64>() <= 64.0
        })
    }

    fn view(&mut self, host: &dyn ServerHost, access: Option<&PoweredStorage>) -> Vec<Option<ItemStack>> {
        self.powered = access.is_some();
        let mut storage = access.map(|network| Storage::from_drives(host, self.level, &network.drives));
        let mut entries = arrange(host, storage.as_mut().map_or_else(Vec::new, Storage::entries), &self.query);
        self.view.sequence = self.query.sequence;
        self.view.results = entries.len() as i32;
        self.view.last_row = entries.len().div_ceil(COLUMNS).saturating_sub(usize::from(ROWS)) as i32;
        self.view.row = self.view.row.min(self.view.last_row);
        self.view.status = match (self.powered, storage.as_ref().is_some_and(Storage::has_cells), entries.is_empty()) {
            (false, _, _) => Status::NoPower,
            (_, false, _) => Status::NoCells,
            (_, _, true) if !self.query.search.trim().is_empty() => Status::NoResults,
            _ => Status::Ready,
        };
        self.displayed = vec![None; SLOTS];
        self.view.counts.clear();
        let mut view = vec![None; SLOTS];
        let start = self.view.row as usize * COLUMNS;
        let end = (start + SLOTS).min(entries.len());
        for (slot, entry) in entries.drain(start..end).enumerate() {
            let (stack, compact) = display_stack(host, entry.stack, entry.count);
            if compact {
                self.view.counts.push(Count { slot: slot as u8, amount: entry.count });
            }
            view[slot] = Some(stack);
            self.displayed[slot] = Some(entry.key);
        }
        view
    }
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

fn display_stack(host: &dyn Host, mut stack: ItemStack, count: i64) -> (ItemStack, bool) {
    let compact = count > i64::from(stack_limit(host, &stack));
    if !compact {
        let _ = stack.set_count(count as u32);
    }
    let mut lore = stack.lore(host);
    lore.push(Text::translate("gui.ae2.horizon.stored", vec![Text::literal(count.to_string())]));
    let name = stack.display_name(host);
    let _ = stack.set_display(host, name.as_ref(), &lore);
    (stack, compact)
}

fn player_slot(menu_index: usize) -> Option<i32> {
    let inventory = menu_index.checked_sub(SLOTS)?;
    (inventory < 36).then_some(((inventory + 9) % 36) as i32)
}

fn stack_limit(host: &dyn Host, stack: &ItemStack) -> u32 {
    let component = ComponentId::new("minecraft:max_stack_size").expect("valid component identifier");
    match ItemResource::of(stack).value(host, &component) {
        Some(Tag::Int(count)) => count.clamp(1, 99) as u32,
        _ => host.max_stack_size(stack.item()).unwrap_or(64).clamp(1, 99),
    }
}

fn free_space(host: &mut dyn ServerHost, place: &ItemPlace, resource: &ItemResource) -> u32 {
    let limit = stack_limit(host, resource.as_stack());
    match place.stack(host) {
        Some(stack) if resource.matches(&stack) => limit.saturating_sub(stack.count()),
        Some(_) => 0,
        None => limit,
    }
}

fn deposit(host: &mut dyn ServerHost, network: &PoweredStorage, mut storage: Storage, source: &ItemPlace, stack: &ItemStack, amount: u32) {
    let Some(key) = key_for_stack(host, stack) else { return };
    let moved = storage.insert(&key, network.item_limit(host, amount));
    if moved == 0 {
        return;
    }
    let resource = ItemResource::of(stack);
    let update = host.transaction(|host, tx| {
        if !network.pay(host, tx, moved) || source.extract(host, tx, &resource, moved) != moved {
            return Err(());
        }
        storage.write(host, tx)
    });
    mark_changed(host, update);
}

fn withdraw(host: &mut dyn ServerHost, network: &PoweredStorage, mut storage: Storage, event: &MenuClickedEvent, cursor: &ItemPlace, key: &AeKey) {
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

fn insert_inventory(host: &mut dyn ServerHost, tx: &Transaction, player: u128, resource: &ItemResource, mut remaining: u32) -> u32 {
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

fn inventory_click(host: &mut dyn ServerHost, place: &ItemPlace, cursor: &ItemPlace, right: bool) {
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

fn mark_changed(host: &mut dyn ServerHost, update: Result<Vec<BlockEntityRef>, ()>) {
    if let Ok(drives) = update {
        for drive in drives {
            let _ = drive.set_changed(host);
        }
    }
}
