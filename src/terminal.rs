//! An ME terminal exposes virtual slots. The only real changes are to the cells and the player.

use crate::core::{Actionable, AeKey};
use crate::{crafting_terminal,wireless,upgrades};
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
    owner:u128,
    window: i32,
    level: LevelRef,
    terminal: [i32; 3],
    powered: bool,
    crafting: bool,remote:Option<wireless::Handheld>,chest:bool,
    /// A portable cell's terminal: the held cell is the whole storage.
    portable: Option<crate::portable::Held>,
    displayed: Arc<[Option<AeKey>]>,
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
    pub(crate) fn open(&self, host: &mut dyn ServerHost, power: &Power, click: &BlockClick<'_>, crafting: bool) -> Option<InteractionResult> {
        if click.hand != Hand::Main { return None; }
        self.start(host,power,click.player,click.hand,click.pos,crafting,None)
    }
    pub fn start(&self,host:&mut dyn ServerHost,power:&Power,uuid:u128,hand:Hand,pos:[i32;3],crafting:bool,remote:Option<wireless::Handheld>)->Option<InteractionResult>{
        self.start_session(host,power,uuid,hand,pos,crafting,remote,None)
    }
    /// `AbstractPortableCell.use`: the terminal of the cell in the main hand.
    pub(crate) fn start_portable(&self,host:&mut dyn ServerHost,power:&Power,uuid:u128,hand:Hand,held:crate::portable::Held)->Option<InteractionResult>{
        self.start_session(host,power,uuid,hand,[0;3],false,None,Some(held))
    }
    #[allow(clippy::too_many_arguments)]
    fn start_session(&self,host:&mut dyn ServerHost,power:&Power,uuid:u128,hand:Hand,pos:[i32;3],crafting:bool,remote:Option<wireless::Handheld>,portable:Option<crate::portable::Held>)->Option<InteractionResult>{
        let player = host.player(uuid)?;
        let level = player.level(host)?;
        let compact = self.compact_players.lock().unwrap().contains(&uuid);
        let pattern_rows = if crafting { self.craft_heights.lock().unwrap().get(&uuid).copied().unwrap_or(3) } else { 0 };
        let mut session = Session {
            owner:uuid,window: 0, level, terminal: pos, powered: false, crafting,remote,portable,
            chest:remote.is_none()&&portable.is_none()&&crate::storage::block_is(host,level,pos,crate::devices::CHEST), displayed: Arc::default(),
            query: Arc::new(Query { compact, pattern_rows, ..Query::default() }), view: View::default(), items: Arc::default(),
        };
        let access = session.refresh_access(host,power);
        let view = session.view(host, access.as_ref());
        session.items = Arc::new(view.clone());
        session.window = if crafting || session.handheld() {
            let id = session.menu_id();
            let key = host.menu_keys().into_iter().find(|&key| key.id(host) == id)?;
            let title = session.menu_title(host);
            let window = player.open_mod_menu(host, key, title,
                Vec::new(), (!session.handheld()).then_some(pos), MenuReplace::CloseFirst).ok()??;
            host.menu_set_items(uuid, window, view).ok()?;
            window
        } else {
            host.open_menu(uuid, if compact { 3 } else { ROWS }, Text::translate(TITLE, Vec::new()), view, MenuReplace::CloseFirst).ok()??
        };
        if let Some(network)=&access {crate::network_status::award(host,uuid,network.channels);}
        session.view.window = session.window;
        terminal_view::send_view(host, uuid, &session.view);
        self.sessions.lock().unwrap().insert(uuid, session);
        #[cfg(target_arch = "wasm32")]
        if crafting { crate::transfer_index::request(); }
        Some(crate::swing_and_consume(host, uuid, hand))
    }

    pub(crate) fn remote_position(&self,host:&mut dyn ServerHost,player:u128)->Option<[i32;3]>{
        let s=self.sessions.lock().unwrap().get(&player).cloned()?;
        if !s.crafting || host.menu(player,s.window).is_none() {return None;}
        Some(s.remote?.access(host,player,s.level,true)?.1.pos)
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
        let Some(mut session) = self.for_window(event.uuid, event.window) else { return };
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
        let access = session.access(host,power);
        let storage_slots = session.storage_slots();
        let first = storage_slots + if session.crafting { crafting_terminal::EXTRA_SLOTS } else { 0 };
        let total = first + if session.handheld() { wireless::PANEL } else { 0 };
        match slot {
            slot if (first..total).contains(&slot) => {
                if event.mode==3 {return;}
                let index=slot-first;
                if index<2 {
                    if wireless::edit_card(host,event.uuid,&cursor,Some(index),event.mode==QUICK_MOVE) && event.mode==PICKUP {
                        let held=cursor.stack(host);
                        upgrades::sync_card_cursor(host,event.uuid,held);
                    }
                } else {
                    upgrades::virtual_click(host,event,menu,index-2);
                }
            }
            slot if slot < storage_slots => {
                if slot >= session.visible_slots() { return; }
                if let Some(network) = &access {
                    if event.mode == QUICK_MOVE && !network.links.is_empty()
                        && let Some(Some(key)) = session.displayed.get(slot)
                        && key.key_type()==crate::core::KeyType::Items
                        && let Some(row) = session.view.counts.iter().find(|row| usize::from(row.slot)==slot)
                        && (row.remote_only || event.button==1)
                    {
                        let moved=crate::storage::bridge::exchange(host,session.level,network,key,!row.remote_only);
                        if let Some(player)=host.player(event.uuid) {
                            let text=if moved.is_some() { "gui.ae2.horizon.link.moved" } else { "gui.ae2.horizon.link.refused" };
                            let _=player.action_bar(host,Text::translate(text,vec![Text::literal(moved.unwrap_or(0).to_string())]));
                        }
                        self.update(host,power,event.uuid,session,true);
                        return;
                    }
                    let mut storage = Storage::from_network(host, session.level, network);
                    if fluid_click(host,session.level,network,&mut storage,event,&cursor,session.displayed.get(slot).and_then(Option::as_ref)) {
                        self.update(host,power,event.uuid,session,true);
                        return;
                    }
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
                if session.remote.is_some() && access.is_none() {return;}
                crafting_terminal::click(host, session.level, session.terminal, access.as_ref(),
                    slot - storage_slots, event.uuid, &cursor, event.mode == QUICK_MOVE, event.button == 1);
            }
            _ => {
                let Some(slot) = player_slot(slot, total) else { return };
                if session.handheld()&&host.player(event.uuid).and_then(|p|p.selected_slot(host))==Some(slot as usize){return;}
                let place = ItemPlace::PlayerSlot { player: event.uuid, slot };
                if event.mode == QUICK_MOVE {
                    if session.portable.is_none() && place.stack(host).is_some_and(|s| s.item().id(host)==crate::view_cell::ID) {
                        crate::view_cell::toggle(host,event.uuid,&place);
                    } else if session.handheld() && place.stack(host).is_some_and(|s| upgrades::Card::of(host,&s)==Some(upgrades::Card::Energy)) {
                        wireless::edit_card(host,event.uuid,&place,None,false);
                    } else if let Some(network) = &access
                        && let Some(stack) = place.stack(host)
                    {
                        let storage = Storage::from_network(host, session.level, network);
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
            session.displayed=Arc::default();
            let access = session.access(host,power);
            let items = session.view(host, access.as_ref());
            let window = if session.crafting || session.handheld() {
                let id = session.menu_id();
                let Some(key) = host.menu_keys().into_iter().find(|&key| key.id(host) == id) else { return; };
                let title = session.menu_title(host);
                let Ok(Some(window)) = player.open_mod_menu(host, key, title, Vec::new(), (!session.handheld()).then_some(session.terminal), MenuReplace::InPlace) else { return; };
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
        if terminal_view::changed_order(&session.query, &query) { session.displayed=Arc::default(); }
        session.query = Arc::new(query);
        session.view.row = session.query.row.max(0);
        self.update(host, power, uuid, session, true);
    }

    fn for_window(&self, uuid: u128, window: i32) -> Option<Session> {
        self.sessions.lock().unwrap().get(&uuid).filter(|session| session.window == window).cloned()
    }

    pub(crate) fn refresh(&self, host: &mut dyn ServerHost, power: &Power, level: LevelRef) {
        if self.sessions.lock().unwrap().is_empty() { return; }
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
        for (uuid, mut session, order) in orders {
            if host.menu(uuid, order.window).is_some() && session.in_reach(host, uuid) {
                if let Some(network) = session.access(host,power) {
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
        for (uuid, mut session, to_player) in clears {
            if host.menu(uuid, session.window).is_some() && session.in_reach(host, uuid) {
                let network = session.access(host,power);
                if session.remote.is_some() && network.is_none() { continue; }
                crafting_terminal::clear(host, level, session.terminal, network.as_ref(), uuid, to_player);
                self.update(host, power, uuid, session, true);
            }
        }
        let dimension = host.dimension();
        let changed: Vec<_> = self.sessions.lock().unwrap().iter()
            .filter(|(_, session)| session.level == level
                && (tick % 12 == 0 || session.handheld() || !session.chest&&!session.powered&&power.terminal_powered(dimension, session.terminal)))
            .map(|(&uuid, session)| (uuid, session.clone()))
            .collect();
        for (uuid, session) in changed {
            if session.in_reach(host, uuid) {self.update(host, power, uuid, session, false);}else{host.close_menu(uuid);}
        }
    }

    fn update(&self, host: &mut dyn ServerHost, power: &Power, uuid: u128, mut session: Session, force: bool) {
        let access = session.refresh_access(host,power);
        // The session is already a snapshot. Keep only the view fields
        // that stock_page reads, and reuse the old view for comparison.
        let previous = std::mem::take(&mut session.view);
        session.view.window = previous.window;
        session.view.row = previous.row;
        let view = session.view(host, access.as_ref());
        if !force && view == *session.items && previous == session.view {
            if session.handheld() && let Some(current)=self.sessions.lock().unwrap().get_mut(&uuid)
                && current.window==session.window {current.remote=session.remote;current.portable=session.portable;current.terminal=session.terminal;}
            return;
        }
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
        let mut cells = Storage::from_network(host, level, network);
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
    /// Wireless terminals and portable cells: opened from the hand, with the
    /// energy card panel.
    fn handheld(&self) -> bool { self.remote.is_some() || self.portable.is_some() }

    fn menu_title(&self, host: &dyn Host) -> Text {
        if let Some(held) = self.portable {
            return Text::translate(&format!("item.{}", held.item.id(host).replace(':', ".")), Vec::new());
        }
        let key = match (self.remote.is_some(), self.crafting) {
            (true, true) => "item.ae2.wireless_crafting_terminal",
            (true, false) => "item.ae2.wireless_terminal",
            (false, _) => crafting_terminal::TITLE,
        };
        Text::translate(key, Vec::new())
    }

    fn menu_id(&self)->&'static str {
        if self.portable.is_some() {return if self.query.compact {crate::portable::MENU_SMALL} else {crate::portable::MENU};}
        if self.remote.is_some() {wireless::menu_id(self.crafting,self.query.compact,self.query.pattern_rows)}
        else {crafting_terminal::menu_id(self.query.pattern_rows)}
    }

    fn refresh_access(&mut self,host:&mut dyn ServerHost,power:&Power)->Option<PoweredStorage> {
        if let Some(held)=self.portable.as_mut() {
            let network=held.access(host,self.owner,self.level)?;
            let tick=self.level.game_time(host)?;
            return held.consume(host,self.owner,tick).then_some(network);
        }
        let Some(remote)=self.remote.as_mut() else {return self.access(host,power)};
        let (network,signal)=remote.access(host,self.owner,self.level,self.crafting)?;
        self.terminal=signal.pos;
        let tick=self.level.game_time(host)?;
        remote.consume(host,self.owner,tick,signal).then_some(network)
    }
    fn storage_slots(&self) -> usize {
        if self.crafting { crafting_terminal::ROWS * COLUMNS } else if self.query.compact { 3 * COLUMNS } else { SLOTS }
    }

    fn visible_slots(&self) -> usize { if self.crafting { usize::from(self.query.pattern_rows.clamp(2, 4)) * COLUMNS } else { self.storage_slots() } }

    fn access(&mut self,host:&mut dyn ServerHost,power:&Power)->Option<PoweredStorage>{
        if let Some(held)=self.portable {return held.access(host,self.owner,self.level);}
        if let Some(remote)=self.remote {
            let (network,signal)=remote.access(host,self.owner,self.level,self.crafting)?;
            self.terminal=signal.pos;
            return Some(network);
        }
        if self.chest{
            let mut net=crate::power::access_network(host,self.level,self.terminal)?;
            if self.chest{net.chest_only(self.terminal);}
            return Some(net)
        }
        if crate::cables::mounted_id(host,self.level,self.terminal).is_some(){
            return crate::cables::access(host,self.level,self.terminal,if self.crafting{crafting_terminal::BLOCK}else{BLOCK})
        }
        power.access(host,self.level,self.terminal)
    }
    fn in_reach(&self, host: &dyn Host, uuid: u128) -> bool {
        if let Some(held)=self.portable {return held.held(host,uuid,self.level).is_some();}
        if let Some(remote)=self.remote {return remote.held(host,uuid,self.level,self.crafting).is_some();}
        let id = if self.chest{crate::devices::CHEST}else if self.crafting { crafting_terminal::BLOCK } else { BLOCK };
        in_reach(host, uuid, self.level, self.terminal, id)
    }

    fn view(&mut self, host: &mut dyn ServerHost, access: Option<&PoweredStorage>) -> Vec<Option<ItemStack>> {
        self.powered = access.is_some();
        let (mut view, displayed) = stock_page(host, self.level, self.terminal, self.portable.is_none().then_some(self.owner), access, &self.query, self.visible_slots(), &mut self.view, &self.displayed);
        self.displayed = displayed.into();
        view.resize(self.storage_slots(), None);
        if self.crafting {
            if self.remote.is_some() && !self.powered {
                view.resize(view.len()+crafting_terminal::EXTRA_SLOTS,None);
            } else {
                view.extend(crafting_terminal::grid_view(host, self.level, self.terminal, self.powered,self.owner));
            }
        }
        if self.portable.is_some() {
            view.extend(wireless::panel(host,self.owner));
            if !self.powered {self.view.status=Status::Battery;}
        }
        if let Some(remote)=self.remote {
            view.extend(wireless::panel(host,self.owner));
            if !self.powered {
                self.view.status=if remote.link.is_none() {Status::Unlinked}
                    else if host.player(self.owner).and_then(|p|p.is_creative(host))!=Some(true)
                        && remote.held(host,self.owner,self.level,self.crafting).is_some_and(|stack|wireless::empty(&stack)) {Status::Battery}
                    else {Status::OutOfRange};
            }
        }
        view
    }
}

// Keep the local count from the same sample used to sort and filter the page.
// Reopening NetworkStorage::contents per icon clones the entire local index.
fn merge_remote(
    stock: &mut HashMap<AeKey, i64>,
    entries: impl IntoIterator<Item = (AeKey, i64)>,
) -> HashMap<AeKey, (i64, i64)> {
    let mut remote = HashMap::new();
    for (key, amount) in entries {
        if amount <= 0 { continue; }
        let local = stock.get(&key).copied().unwrap_or(0);
        if local == 0 { stock.insert(key.clone(), amount); }
        remote.insert(key, (amount, local));
    }
    remote
}

#[test]
fn quantum_counts_preserve_local_quantities_and_variants() {
    let local = AeKey::item("minecraft:diamond", "", 0, 0);
    let other = AeKey::item("minecraft:diamond", "named", 0, 0);
    let empty = AeKey::item("minecraft:coal", "", 0, 0);
    let mut stock = HashMap::from([(local.clone(), 3)]);
    let remote = merge_remote(&mut stock, [(local.clone(), 9), (other.clone(), 7), (empty.clone(), 0)]);
    assert_eq!(remote[&local], (9, 3));
    assert_eq!(stock[&local], 3);
    assert_eq!(remote[&other], (7, 0));
    assert_eq!(stock[&other], 7);
    assert!(!stock.contains_key(&empty));
}

#[test]
fn remote_page_counts_match_repeated_local_samples() {
    use crate::core::KeyCounter;
    use std::time::Instant;
    let mut totals = KeyCounter::new();
    let keys: Vec<_> = (0..2000).map(|n| AeKey::item("minecraft:stone", &format!("v{n}"), 0, 0)).collect();
    for (i,k) in keys.iter().enumerate() { totals.add(k, 1+i as i64); }
    let page = &keys[..36];
    let sample = || {
        let mut snapshot = totals.clone();
        snapshot.remove_zeros();
        snapshot
    };
    // Compare the count lookup work only. No timing threshold on CI.
    let start = Instant::now();
    let old = page.iter().map(|k| sample().get(k)).collect::<Vec<_>>();
    let before = start.elapsed();
    let mut stock = totals.iter().map(|(k,v)| (k.clone(),v)).collect();
    let start = Instant::now();
    let remote = merge_remote(&mut stock, page.iter().cloned().map(|k| (k,7)));
    let current = page.iter().map(|k| remote[k].1).collect::<Vec<_>>();
    eprintln!("36 remote rows / 2000 local variants, repeated snapshots {before:?}, merged counts {:?}", start.elapsed());
    assert_eq!(old, current);
}

pub(crate) fn stock_page(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], viewer:Option<u128>, access: Option<&PoweredStorage>,
    query: &Query, slots: usize, view: &mut View, previous: &[Option<AeKey>],
) -> (Vec<Option<ItemStack>>, Vec<Option<AeKey>>) {
    let (has_cells, mut stock) = access.map(|network| {
        let storage = Storage::from_network(host, level, network);
        (storage.has_cells(), storage.terminal_stock())
    }).unwrap_or_default();
    let craftable: HashSet<_> = access.into_iter().flat_map(|network| crate::autocrafting::craftables(host, level, network)).collect();
    let remote = merge_remote(&mut stock, access.into_iter().flat_map(|net| Storage::remote_stock(host,net)));
    for key in &craftable { stock.entry(key.clone()).or_insert(0); }
    let filters=viewer.map(|player| crate::view_cell::filters(host,player)).unwrap_or_default();
    view.active_filters=filters.len() as u8;
    if !filters.is_empty() {stock.retain(|key,_|crate::view_cell::visible(&filters,key));}
    stock.retain(|key, count| match query.filter {
        terminal_view::StockFilter::All => true,
        terminal_view::StockFilter::Stored => *count > 0,
        terminal_view::StockFilter::Craftable => craftable.contains(key),
    });
    stock.retain(|key,_|match query.resource_filter{1=>key.key_type()==crate::core::KeyType::Items,2=>key.key_type()==crate::core::KeyType::Fluids,_=>true});
    let mut entries = arrange(host, stock, query);
    if query.pin_craftable { entries.sort_by_key(|e| !craftable.contains(&e.key)); }
    view.sequence = query.sequence;
    view.filter = query.filter;
    view.cpus = access.map_or(0, |net| net.cpus.len() as u16);
    view.jobs = access.map_or_else(Vec::new, |net| crate::autocrafting::terminal_jobs(host,level,net));
    view.pattern_jobs = view.jobs.len() as u16;
    view.results = entries.len() as i32;
    view.last_row = entries.len().div_ceil(COLUMNS).saturating_sub(slots / COLUMNS) as i32;
    view.row = view.row.clamp(0, view.last_row);
    view.status = match (access.is_some(), !remote.is_empty() || has_cells, entries.is_empty()) {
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
        paused_page(entries, previous, view.row as usize * COLUMNS, |e| &e.key)
    } else {
        entries.into_iter().skip(view.row as usize * COLUMNS).take(slots).map(Some).collect()
    };
    for (slot, entry) in page.into_iter().enumerate() {
        let Some(entry) = entry else { continue; };
        let can_craft = craftable.contains(&entry.key);
        let fluid=entry.key.key_type()==crate::core::KeyType::Fluids;
        let (far, local) = remote.get(&entry.key).copied().unwrap_or((0, entry.count));
        let mut stack = if fluid || matches!(entry.key.key_type(),crate::core::KeyType::Custom(_)) { entry.stack } else {display_stack(host, entry.stack, local, can_craft)};
        if far>0 {
            let mut lore=stack.lore(host);
            let name=stack.display_name(host);
            lore.push(Text::translate("gui.ae2.horizon.link.stock",vec![Text::literal(far.to_string())]));
            let _=stack.set_display(host,name.as_ref(),&lore);
        }
        view.counts.push(Count { slot: slot as u8, amount: if can_craft { local } else { entry.count }, fluid, remote_only: far>0 && local==0 });
        if can_craft { view.craftable.push(terminal_view::Craftable { slot: slot as u8, fingerprint: terminal_view::fingerprint(&entry.key) }); }
        items[slot] = Some(stack);
        displayed[slot] = Some(entry.key);
    }
    (items, displayed)
}

pub(crate) fn in_reach(host: &dyn Host, uuid: u128, level: LevelRef, pos: [i32; 3], id: &str) -> bool {
    let Some(player) = host.player(uuid) else { return false };
    player.level(host) == Some(level) && (block_is(host, level, pos, id)||crate::cables::has(host,level,pos,id))
        && player.entity().position(host).is_some_and(|position| {
            position.into_iter().zip(pos)
                .map(|(coord, block)| (coord - f64::from(block) - 0.5).powi(2))
                .sum::<f64>() <= 64.0
        })
}

/// Shift pauses reordering, not inventory updates. Pin surviving entries
/// by their complete key, then reuse holes before appending new results.
/// Only index the visible slots, even when the network holds thousands of keys.
fn paused_page<T>(entries: Vec<T>, previous: &[Option<AeKey>], offset: usize,
    key: impl Fn(&T) -> &AeKey,
) -> Vec<Option<T>> {
    let mut positions: HashMap<_, _> = previous.iter().enumerate()
        .filter_map(|(i, k)| k.as_ref().map(|k| (k, i))).collect();
    let mut page: Vec<Option<T>> = (0..previous.len()).map(|_| None).collect();
    let mut pending = Vec::with_capacity(previous.len());
    let mut free = previous.len();
    let mut skip = offset;
    for entry in entries {
        if let Some(i) = positions.remove(key(&entry)) {
            page[i] = Some(entry);
            free -= 1;
        } else if skip > 0 {
            skip -= 1;
        } else if pending.len() < free {
            pending.push(entry);
        }
        if positions.is_empty() && pending.len() >= free {
            break;
        }
    }
    for (slot, entry) in page.iter_mut().filter(|v| v.is_none()).zip(pending) {
        *slot = Some(entry);
    }
    page
}

#[test]
fn shift_shows_each_deposit_before_release_without_moving_existing_keys() {
    let item = |id| AeKey::item(id, "", 0, 0);
    let a = item("minecraft:apple");
    let b = item("minecraft:bread");
    let c = item("minecraft:carrot");
    let before = [Some(c.clone()), None, None];
    let first = paused_page(vec![(a.clone(), 4), (c.clone(), 8)], &before, 0, |v| &v.0);
    assert_eq!(first, [Some((c.clone(), 8)), Some((a.clone(), 4)), None]);
    let keys = first.iter().map(|v| v.as_ref().map(|v| v.0.clone())).collect::<Vec<_>>();
    let next = paused_page(vec![(a.clone(), 64), (b.clone(), 2), (c.clone(), 8)], &keys, 0, |v| &v.0);
    assert_eq!(next, [Some((c.clone(), 8)), Some((a.clone(), 64)), Some((b.clone(), 2))]);
    let later = paused_page(vec![a, b.clone(), c.clone()], &[Some(c.clone()), None], 1, |v| v);
    assert_eq!(later, [Some(c), Some(b)]);
}

#[test]
fn shift_reuses_gaps_and_keeps_component_variants_distinct() {
    let key = |data| AeKey::item("minecraft:paper", data, 0, 0);
    let before = [Some(key("gone")), Some(key("b"))];
    let page = paused_page(vec![key("a"), key("b"), key("c")], &before, 0, |v| v);
    assert_eq!(page, [Some(key("a")), Some(key("b"))]);
    let full = paused_page(vec![key("c"), key("b"), key("a")], &page, 0, |v| v);
    assert_eq!(full, page);
}

struct Entry {
    key: AeKey,
    count: i64,
    stack: ItemStack,
    name: String,
    localized_rank: usize,
}

fn arrange(host: &dyn ServerHost, entries: HashMap<AeKey, i64>, query: &Query) -> Vec<Entry> {
    let search = query.search.trim().to_lowercase();
    let aliases: HashSet<_> = query.matching_ids.iter().copied().collect();
    let ranks: HashMap<_, _> = query.localized_order.iter().enumerate().map(|(rank, &id)| (id, rank)).collect();
    let mut shown = Vec::with_capacity(entries.len());
    shown.extend(entries.into_iter().filter_map(|(key, count)| {
        if let Some(namespace) = search.strip_prefix('@')
            && !terminal_view::namespace(key.id()).contains(namespace) { return None; }
        let stack = if matches!(key.key_type(),crate::core::KeyType::Custom(_)){
            crate::api::custom_icon(host,&key,count)?
        }else if key.key_type()==crate::core::KeyType::Fluids {
            crate::storage::fluid_icon(host,&key,count.clamp(0,i64::from(u32::MAX)) as u32)?
        } else {stack_for_key(host,&key,1)?};
        let name = terminal_view::display_component(host, &stack)
            .map_or_else(|| terminal_view::default_name(key.id(), |key| host.translate(key)), |text| text.render(host))
            .to_lowercase();
        let protocol_id = if aliases.is_empty() && ranks.is_empty() { None } else { terminal_view::item_registry_id(host, key.id()) };
        let matches = search.is_empty() || search.starts_with('@') || {
            name.contains(&search) || key.id().contains(&search)
                || matches!(key.key_type(),crate::core::KeyType::Custom(kind) if kind.contains(&search)||crate::api::resource_type(kind).is_some_and(|t|t.unit.to_lowercase().contains(&search)))
                || key.id().replace('_', " ").contains(&search)
                || protocol_id.is_some_and(|id| aliases.contains(&id))
        };
        let localized_rank = protocol_id.and_then(|id| ranks.get(&id)).copied().unwrap_or(usize::MAX);
        matches.then_some(Entry { key, count, stack, name, localized_rank })
    }));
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
        let moved = credited + storage.insert(host, &key, offered - credited);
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

/// AE2's terminal fluid interaction. All changes to the container and ME
/// storage share a transaction, including the empty bucket withdrawn from
/// the network when a player clicks a fluid without a carried container.
pub(crate) fn fluid_click(
    host:&mut dyn ServerHost,level:LevelRef,network:&PoweredStorage,storage:&mut Storage,event:&MenuClickedEvent,
    cursor:&ItemPlace,selected:Option<&AeKey>,
)->bool {
    use crate::{core::KeyType,storage::{fluid_for_key,key_for_fluid}};
    if !matches!(event.mode,PICKUP|QUICK_MOVE) {return false;}
    if crate::api::container_click(host,network,storage,cursor,selected,event.mode==PICKUP && event.button==1){return true;}
    let fluid=selected.filter(|key|key.key_type()==KeyType::Fluids);
    if event.mode==PICKUP && event.button==1
        && let Some(handler)=cursor.capability(host,&ITEM_FLUIDS)
        && let Some((slot,resource))=(0..handler.size(host)).find_map(|slot|handler.resource(host,slot).map(|resource|(slot,resource))) {
        let Some(key)=key_for_fluid(host,&resource) else{return true;};
        let offered=handler.amount(host,slot);
        let amount=network.fluid_limit(host,offered);
        let result=host.transaction(|host,tx|{
            let credited=crate::autocrafting::accept_processing(host,level,network,&key,amount)?;
            let moved=credited+storage.insert(host,&key,amount-credited);
            if moved==0 || handler.extract(host,tx,slot,&resource,moved)!=moved || !network.pay_fluid(host,tx,moved) {return Err(());}
            storage.write(host,tx)
        });
        mark_changed(host,result);
        return true;
    }
    let Some(key)=fluid else{return false;};
    if cursor.stack(host).is_none() && storage.extract(key,1,Actionable::Simulate)==0 {return false;}
    let Some(resource)=fluid_for_key(host,key) else{return true;};
    let empty=cursor.stack(host).is_none();
    let result=host.transaction(|host,tx|{
        if empty {
            let bucket=crate::storage::item_stack(host,"minecraft:bucket",1).ok_or(())?;
            let bucket_key=key_for_stack(host,&bucket).ok_or(())?;
            if storage.extract(&bucket_key,1,Actionable::Modulate)!=1
                || cursor.insert(host,tx,&ItemResource::of(&bucket),1)!=1 || !network.pay(host,tx,1) {return Err(());}
        }
        let handler=cursor.capability(host,&ITEM_FLUIDS).ok_or(())?;
        let wanted=network.fluid_limit(host,u32::MAX);
        let available=storage.extract(key,wanted,Actionable::Simulate);
        let moved=crate::storage::fill_bucket(host,tx,cursor,key,available)
            .unwrap_or_else(||handler.insert_any(host,tx,&resource,available));
        if moved==0 || storage.extract(key,moved,Actionable::Modulate)!=moved || !network.pay_fluid(host,tx,moved) {return Err(());}
        if empty && event.mode==QUICK_MOVE {
            let stack=cursor.stack(host).ok_or(())?;
            let item=ItemResource::of(&stack);
            if insert_inventory(host,tx,event.uuid,&item,stack.count())!=stack.count()
                || cursor.extract(host,tx,&item,stack.count())!=stack.count() {return Err(());}
        }
        storage.write(host,tx)
    });
    mark_changed(host,result);
    true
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

/// Menu-owned slots (encoded patterns and upgrades) are deliberately excluded
/// from the block's automation capability. Transfer them through the entity
/// inventory after the menu has validated the item.
pub(crate) fn put_single_block_slot(
    host: &mut dyn ServerHost, source: &ItemPlace, entity: BlockEntityRef, slot: u32, swap: bool,
) -> bool {
    let Some(mut stack) = source.stack(host) else { return false; };
    if stack.set_count(1).is_err() { return false; }
    let incoming = ItemResource::of(&stack);
    let Ok(previous) = entity.item_slot(host, slot) else { return false; };
    if previous.is_some() && (!swap || source.amount(host) != 1) { return false; }
    let result = host.transaction(|host, tx| {
        if source.extract(host, tx, &incoming, 1) != 1 { return Err(()); }
        if let Some(previous) = &previous
            && source.insert(host, tx, &ItemResource::of(previous), previous.count()) != previous.count() { return Err(()); }
        if entity.set_item_slot(host, tx, slot, Some(stack)) != Ok(true) { return Err(()); }
        Ok(vec![entity])
    });
    let moved = result.is_ok();
    mark_changed(host, result);
    moved
}

pub(crate) fn take_single_block_slot(
    host: &mut dyn ServerHost, target: &ItemPlace, entity: BlockEntityRef, slot: u32,
) -> bool {
    let Ok(Some(stack)) = entity.item_slot(host, slot) else { return false; };
    let result = host.transaction(|host, tx| {
        if target.insert(host, tx, &ItemResource::of(&stack), stack.count()) != stack.count()
            || entity.set_item_slot(host, tx, slot, None) != Ok(true) { return Err(()); }
        Ok(vec![entity])
    });
    let moved = result.is_ok();
    mark_changed(host, result);
    moved
}

/// Slots inside a cable are owned by the menu. Access the actual inventory
/// index, never the shorter set of slots exposed to adjacent automation.
pub(crate) fn click_private_slot(
    host: &mut dyn ServerHost, entity: BlockEntityRef, slot: u32,
    hand: &ItemPlace, right: bool, quick_to_inventory: Option<u128>,
) -> bool {
    let Ok(previous) = entity.item_slot(host, slot) else { return false };
    let held = hand.stack(host);
    let update = host.transaction(|host, tx| {
        let after = if let Some(player) = quick_to_inventory {
            let stack = previous.ok_or(())?;
            let moved = insert_inventory(host, tx, player, &ItemResource::of(&stack), stack.count());
            if moved == 0 { return Err(()) }
            stack.shrink(moved)
        } else if let Some(mut incoming) = held {
            let item = ItemResource::of(&incoming);
            if let Some(stored) = previous.as_ref().filter(|s| !item.matches(s)) {
                if right || hand.extract(host, tx, &item, incoming.count()) != incoming.count()
                    || hand.insert(host, tx, &ItemResource::of(stored), stored.count()) != stored.count() {
                    return Err(());
                }
            } else {
                let count = previous.as_ref().map_or(0, ItemStack::count);
                let room = stack_limit(host, &incoming).saturating_sub(count);
                let moved = room.min(if right { 1 } else { incoming.count() });
                if moved == 0 || hand.extract(host, tx, &item, moved) != moved { return Err(()) }
                incoming.set_count(count + moved).map_err(|_| ())?;
            }
            Some(incoming)
        } else {
            let stored = previous.ok_or(())?;
            let moved = if right { stored.count().div_ceil(2) } else { stored.count() };
            if hand.insert(host, tx, &ItemResource::of(&stored), moved) != moved { return Err(()) }
            stored.shrink(moved)
        };
        if entity.set_item_slot(host, tx, slot, after) != Ok(true) { return Err(()) }
        Ok(vec![entity])
    });
    let changed = update.is_ok();
    mark_changed(host, update);
    changed
}
