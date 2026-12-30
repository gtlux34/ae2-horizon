use crate::{autocrafting::{BLANK, Pos}, patterns::{self, GRID, Mode, PROCESSING_INPUTS, PROCESSING_OUTPUTS}, storage, terminal, terminal_transfer, upgrades};
use crate::{core::{Actionable, AeKey}, terminal_view::{self, CraftOrder, PatternAction, Query, View}};
use mod_api::*;
use std::{collections::HashMap, sync::{Arc, Mutex}};

pub(crate) const BLOCK: &str = "ae2:pattern_encoding_terminal";
pub(crate) const COMPACT: &str = "ae2:pattern_encoding_terminal_compact";
const TITLE: &str = "block.ae2.pattern_encoding_terminal";
pub(crate) const ROWS: usize = 3;
pub(crate) const TALL: &str = "ae2:pattern_encoding_terminal_tall";
const STOCK: usize = 36;
const PREVIEW: usize = STOCK + GRID;
const BLANK_SLOT: usize = PREVIEW + 1;
const ENCODE: usize = BLANK_SLOT + 1;
const PATTERN_SLOT: usize = ENCODE + 1;
const CLEAR: usize = PATTERN_SLOT + 1;
const PREVIOUS: usize = CLEAR + 1;
const NEXT: usize = PREVIOUS + 1;
const TABS: usize = NEXT + 1;
const PRIMARY: usize = TABS + 4;
const SECONDARY: usize = PRIMARY + 1;
const CUT_PREVIOUS: usize = SECONDARY + 1;
const CUT_NEXT: usize = CUT_PREVIOUS + 1;
const INPUT_PREVIOUS: usize = CUT_NEXT + 1;
const INPUT_NEXT: usize = INPUT_PREVIOUS + 1;
const OUTPUT_PREVIOUS: usize = CUT_PREVIOUS;
const OUTPUT_NEXT: usize = CUT_NEXT;
const CUT_CHOICES: usize = INPUT_NEXT + 1;
const SLOTS: usize = CUT_CHOICES + 8;
const OUTPUT_SLOTS: [usize; 3] = [PRIMARY, PREVIEW, SECONDARY];
const GRID_DATA: &str = "ae2_pattern_grid";

#[derive(Default)]
pub(crate) struct PatternTerminals {
    sessions: Mutex<HashMap<u128, Session>>,
    pending: Mutex<HashMap<u128, Query>>,
    orders: Mutex<HashMap<u128, CraftOrder>>,
    height_players: Mutex<HashMap<u128, u8>>,
    actions: Mutex<HashMap<u128, Vec<PatternAction>>>,
}

#[derive(Clone)]
struct Session {
    window: i32,
    level: LevelRef,
    pos: Pos,
    mode: Mode,
    query: Arc<Query>,
    view: View,
    displayed: Vec<Option<AeKey>>,
    items: Arc<Vec<Option<ItemStack>>>,
    input_page: usize,
}

struct Draft {
    grid: Vec<Option<ItemStack>>,
    outputs: Vec<Option<ItemStack>>,
    selected: Option<String>, substitutions:u8,
}

impl Default for Draft {
    fn default() -> Self { Self { grid: vec![None; GRID], outputs: vec![None; PROCESSING_OUTPUTS], selected: None,substitutions:0 } }
}

impl Draft {
    fn for_mode(mode: Mode) -> Self {
        let mut draft = Self::default();
        if mode == Mode::Processing { draft.grid.resize(PROCESSING_INPUTS, None); }
        draft
    }
    fn recipe(&self, host: &dyn Host, session: &Session) -> Option<RecipeMatch> {
        patterns::recipe(host, session.level, session.mode, &self.grid, self.selected.as_deref())
    }

    fn cycle_cut(&mut self, host: &dyn Host, forward: bool) {
        let Some(input) = &self.grid[3] else { return; };
        let recipes = patterns::stonecutting(host, input, None);
        if recipes.is_empty() { return; }
        let current = self.selected.as_ref().and_then(|id| recipes.iter().position(|recipe| recipe.recipe.to_string() == *id)).unwrap_or(0);
        let step = if forward { 1 } else { recipes.len() - 1 };
        self.selected = Some(recipes[(current + step) % recipes.len()].recipe.to_string());
    }
}

impl PatternTerminals {
    pub(crate) fn register(self: &Arc<Self>, registrar: &mut dyn Registrar) {
        let key = registrar.block_key(BLOCK);
        registrar.block_part(key, Terminal(self.clone()));
        let entity = registrar.block_entity_type(BLOCK).blocks(&[BLOCK]).build();
        registrar.block_entity_part(&entity, EncodingEntity).expect("register pattern encoding terminal");
        registrar.block_container(&key, ModContainer { slots: 2, inputs: vec![0, 1], outputs: vec![0, 1], ..Default::default() });
        registrar.menu_part(BLOCK, EncodingMenu(self.clone(), 3));
        registrar.menu_part(COMPACT, EncodingMenu(self.clone(), 2));
        registrar.menu_part(TALL, EncodingMenu(self.clone(), 4));
    }

    pub(crate) fn open(&self, host: &mut dyn ServerHost, click: &BlockClick<'_>) -> Option<InteractionResult> {
        if click.hand != Hand::Main { return None; }
        let player = host.player(click.player)?;
        let level = player.level(host)?;
        let rows = self.height_players.lock().unwrap().get(&click.player).copied().unwrap_or(3);
        let id = menu_id(rows);
        let key = host.menu_keys().into_iter().find(|&menu| menu.id(host) == id)?;
        let window = player.open_mod_menu(host, key, Text::translate(TITLE, Vec::new()), Vec::new(),
            Some(click.pos), MenuReplace::CloseFirst).ok()??;
        let mode = host.block_entity(level, click.pos).and_then(|entity| entity.item_slot(host, pattern_base(host,level,click.pos)+1).ok().flatten())
            .and_then(|stack| patterns::layout(host, &stack)).map_or(Mode::Crafting, |pattern| pattern.mode);
        let session = Session { level, pos: click.pos, window, mode, query: Arc::new(Query { pattern_rows: rows, ..Query::default() }),
            view: View { window, ..View::default() }, displayed: Vec::new(), items: Arc::default(), input_page: 0 };
        #[cfg(target_arch = "wasm32")]
        crate::transfer_index::request();
        self.sessions.lock().unwrap().insert(click.player, session.clone());
        self.sync(host, click.player, session, true);
        Some(crate::swing_and_consume(host, click.player, click.hand))
    }

    pub(crate) fn close(&self, player: u128, window: i32) {
        let mut sessions = self.sessions.lock().unwrap();
        if sessions.get(&player).is_some_and(|value| value.window == window) { sessions.remove(&player); }
        drop(sessions);
        self.pending.lock().unwrap().retain(|&uuid, query| uuid != player || query.window != window);
        self.orders.lock().unwrap().retain(|&uuid, order| uuid != player || order.window != window);
        let mut actions = self.actions.lock().unwrap();
        if let Some(queue) = actions.get_mut(&player) { queue.retain(|action| action.window != window); }
        actions.retain(|_, queue| !queue.is_empty());
    }

    pub(crate) fn queue_query(&self, player: u128, query: Query) -> Option<Query> {
        let found = self.sessions.lock().unwrap().get(&player).filter(|session| session.window == query.window)
            .map(|session| session.query.sequence);
        let Some(sequence) = found else { return Some(query); };
        let mut pending = self.pending.lock().unwrap();
        if query.sequence > sequence && pending.get(&player).is_none_or(|previous| previous.window != query.window || previous.sequence < query.sequence) {
            pending.insert(player, query);
        }
        None
    }

    pub(crate) fn queue_order(&self, player: u128, order: CraftOrder) -> Option<CraftOrder> {
        if self.sessions.lock().unwrap().get(&player).is_some_and(|session| session.window == order.window) {
            self.orders.lock().unwrap().insert(player, order);
            None
        } else { Some(order) }
    }

    pub(crate) fn queue_action(&self, player: u128, action: PatternAction) {
        if !self.sessions.lock().unwrap().get(&player).is_some_and(|session| session.window == action.window) { return; }
        let mut pending = self.actions.lock().unwrap();
        let queue = pending.entry(player).or_default();
        if queue.len() < 64 { queue.push(action); }
    }

    fn apply_actions(&self, host: &mut dyn ServerHost, level: LevelRef) {
        let players: Vec<_> = self.sessions.lock().unwrap().iter().filter(|(_, session)| session.level == level)
            .map(|(&player, _)| player).collect();
        for player in players {
            let actions = self.actions.lock().unwrap().remove(&player).unwrap_or_default();
            for action in actions {
                let Some(mut session) = self.sessions.lock().unwrap().get(&player).cloned() else { break; };
                if action.window != session.window || action.mode != session.mode as u8
                    || !terminal::in_reach(host, player, level, session.pos, BLOCK) || host.menu(player, session.window).is_none() { continue; }
                if action.slot == -1 {
                    session.input_page = usize::from(action.row).min(usize::from(session.view.pattern_max_row));
                    self.sync(host, player, session, true);
                } else if let Ok(slot) = usize::try_from(action.slot) {
                    let tab = (TABS..PRIMARY).contains(&slot);
                    let valid = tab || usize::from(action.row) == session.input_page
                        && (ghost_position(session.mode, slot, 251.0).is_some() || slot == CLEAR || slot == ENCODE || matches!(slot,PREVIOUS|NEXT));
                    if valid && action.button <= 2 {
                        self.click(host, &MenuClickedEvent { uuid: player, window: action.window, slot: i32::from(action.slot), button: i32::from(action.button), mode: 0 });
                    }
                }
            }
        }
    }

    pub(crate) fn refresh(&self, host: &mut dyn ServerHost, level: LevelRef) {
        let Some(tick) = level.game_time(host).filter(|tick| tick.rem_euclid(4) == 0) else { return; };
        self.apply_actions(host, level);
        let sessions: Vec<_> = self.sessions.lock().unwrap().iter().filter(|(_, session)| session.level == level)
            .map(|(&player, session)| (player, session.clone())).collect();
        for (player, mut session) in sessions {
            if terminal::in_reach(host, player, level, session.pos, BLOCK) && host.menu(player, session.window).is_some() {
                if let Some(order) = self.orders.lock().unwrap().remove(&player).filter(|order| order.window == session.window) {
                    if let Some(network) = crate::cables::access(host, level, session.pos,BLOCK) {
                        terminal::submit_order(host, level, player, &network, &session.displayed, order);
                    } else if order.preview {
                        terminal_view::send_plan(host, player, &terminal_view::CraftPlan { window: order.window, request: order.request, ..Default::default() });
                    }
                }
                let query = self.pending.lock().unwrap().remove(&player).filter(|query| {
                    query.window == session.window && query.sequence > session.query.sequence
                });
                if let Some(query) = query {
                    if (2..=4).contains(&query.pattern_rows) && query.pattern_rows != session.query.pattern_rows {
                        let Some(user) = host.player(player) else { continue; };
                        let id = menu_id(query.pattern_rows);
                        let Some(key) = host.menu_keys().into_iter().find(|&key| key.id(host) == id) else { continue; };
                        let Ok(Some(window)) = user.open_mod_menu(host, key, Text::translate(TITLE, Vec::new()), Vec::new(), Some(session.pos), MenuReplace::InPlace) else { continue; };
                        session.window = window;
                        session.view = View { window, ..View::default() };
                        self.height_players.lock().unwrap().insert(player, query.pattern_rows);
                        session.query = Arc::new(Query { pattern_rows: query.pattern_rows, ..Query::default() });
                        session.displayed.clear();
                        self.sessions.lock().unwrap().insert(player, session.clone());
                        self.sync(host, player, session, true);
                        continue;
                    }
                    if terminal_view::changed_order(&session.query, &query) { session.displayed.clear(); }
                    session.view.row = query.row.max(0);
                    session.query = Arc::new(query);
                    self.sync(host, player, session, true);
                } else if tick.rem_euclid(12) == 0 {
                    self.sync(host, player, session, false);
                }
            } else {
                self.close(player, session.window);
            }
        }
    }

    pub(crate) fn set_number(&self,host:&mut dyn ServerHost,uuid:u128,window:i32,slot:i32,value:i32){
        let Some(session)=self.sessions.lock().unwrap().get(&uuid).filter(|s|s.window==window&&s.mode==Mode::Processing).cloned()else{return;};
        if !terminal::in_reach(host,uuid,session.level,session.pos,BLOCK)||host.menu(uuid,window).is_none(){return;}
        let Some(entity)=host.block_entity(session.level,session.pos)else{return;};
        let Ok(index)=usize::try_from(slot)else{return;};
        let mut draft=read_draft(host,entity,Mode::Processing);
        let Some(target)=(if index<PROCESSING_INPUTS{draft.grid.get_mut(index)}else{draft.outputs.get_mut(index-PROCESSING_INPUTS)}) else{return;};
        let Some(stack)=target.as_mut()else{return;};
        if let Some((key,_))=storage::displayed_fluid(stack){
            if !(1..=1_000_000).contains(&value){return;}
            *target=storage::fluid_icon(host,&key,value as u32);
        }else{
            if !(1..=99).contains(&value){return;}
            let _=stack.set_count(value as u32);
        }
        save_draft(host,entity,Mode::Processing,&draft);
        self.sync(host,uuid,session,true);
    }

    pub(crate) fn click(&self, host: &mut dyn ServerHost, event: &MenuClickedEvent) {
        let Some(mut session) = self.sessions.lock().unwrap().get(&event.uuid).filter(|session| session.window == event.window).cloned() else { return; };
        let Some(menu) = host.menu(event.uuid, event.window) else { return; };
        if !terminal::in_reach(host, event.uuid, session.level, session.pos, BLOCK) { host.close_menu(event.uuid); return; }
        let Some(entity) = host.block_entity(session.level, session.pos) else { return; };
        let Ok(slot) = usize::try_from(event.slot) else { return; };
        let cursor = ItemPlace::PlayerCursor { menu };
        if session.mode==Mode::Processing && event.mode==0 && event.button==2{open_processing_amount(host,event.uuid,&session,entity,slot);return;}
        let base = pattern_base(host, session.level, session.pos);
        if slot < STOCK && (event.mode == 3 || matches!(event.mode, 0 | 1) && matches!(event.button, 0 | 1)) {
            if slot >= session.displayed.len() { return; }
            stock_click(host, &session, event, &cursor, slot);
        } else if event.mode == 1 {
            if let Some(slot) = terminal::player_slot(slot, SLOTS) {
                let source = ItemPlace::PlayerSlot { player: event.uuid, slot };
                if let Some(stack) = source.stack(host) {
                    match stack.item().id(host).as_str() {
                        BLANK => {
                            terminal::click_private_slot(host, entity, base, &source, false, None);
                        }
                        _ if let Some(layout) = patterns::layout(host, &stack) => {
                            if terminal::put_single_block_slot(host, &source, entity, base + 1, false) { load_pattern(host, entity, &mut session, layout); }
                        }
                        _ => if let Some(network) = crate::cables::access(host, session.level, session.pos,BLOCK) {
                            let cells = storage::Storage::from_network(host, session.level, &network);
                            terminal::deposit(host, session.level, &network, cells, &source, &stack, stack.count());
                        },
                    }
                }
            } else if matches!(slot, BLANK_SLOT | PATTERN_SLOT) {
                terminal::click_private_slot(host, entity, base + (slot == PATTERN_SLOT) as u32, &cursor, false, Some(event.uuid));
            }
        } else if event.mode == 0 && matches!(event.button, 0 | 1) {
            match slot {
                STOCK..PREVIEW if session.mode.accepts(slot - STOCK) => {
                    let mut draft = read_draft(host, entity, session.mode);
                    let offset = if session.mode == Mode::Processing { session.input_page * 3 } else { 0 };
                    let input = &mut draft.grid[slot - STOCK + offset];
                    if session.mode == Mode::Processing {
                        let held=if event.button==1{storage::fluid_filter(host,&cursor).or_else(||cursor.stack(host))}else{cursor.stack(host)};
                        edit_processing_slot(host, input, held, event.button == 1);
                    } else {
                        *input = if event.button == 1 { None } else { cursor.stack(host).and_then(one) };
                    }
                    draft.selected = None;
                    if session.mode == Mode::Stonecutting { session.input_page = 0; }
                    save_draft(host, entity, session.mode, &draft);
                }
                PREVIEW | PRIMARY | SECONDARY if session.mode == Mode::Processing => {
                    let mut draft = read_draft(host, entity, session.mode);
                    if let Some(index) = OUTPUT_SLOTS.iter().position(|&output| output == slot) {
                        let held=if event.button==1{storage::fluid_filter(host,&cursor).or_else(||cursor.stack(host))}else{cursor.stack(host)};
                        let index = session.input_page + index;
                        edit_processing_slot(host, &mut draft.outputs[index], held, event.button == 1);
                        save_draft(host, entity, session.mode, &draft);
                    }
                }
                PREVIOUS|NEXT if session.mode==Mode::Crafting||slot==PREVIOUS&&session.mode==Mode::Smithing=>{let mut draft=read_draft(host,entity,session.mode);draft.substitutions^=if slot==PREVIOUS{1}else{2};save_draft(host,entity,session.mode,&draft);}
                CLEAR => { session.input_page = 0; save_draft(host, entity, session.mode, &Draft::for_mode(session.mode)); }
                BLANK_SLOT if cursor.stack(host).is_none_or(|stack| stack.item().id(host) == BLANK) => {
                    terminal::click_private_slot(host, entity, base, &cursor, event.button == 1, None);
                }
                PATTERN_SLOT => {
                    let held = cursor.stack(host);
                    let layout = held.as_ref().and_then(|stack| patterns::layout(host, stack));
                    if (held.is_none() || layout.is_some()) && terminal::click_private_slot(host, entity, base + 1, &cursor, event.button == 1, None) {
                        if let Some(layout) = layout { load_pattern(host, entity, &mut session, layout); }
                    }
                }
                ENCODE => encode(host, &session, entity),
                TABS..PRIMARY => { session.mode = Mode::ALL[slot - TABS]; session.input_page = 0; }
                INPUT_PREVIOUS | OUTPUT_PREVIOUS if session.mode == Mode::Processing => session.input_page = session.input_page.saturating_sub(1),
                INPUT_NEXT | OUTPUT_NEXT if session.mode == Mode::Processing => session.input_page = (session.input_page + 1).min(PROCESSING_OUTPUTS - 3),
                CUT_CHOICES..SLOTS if session.mode == Mode::Stonecutting => {
                    let mut draft = read_draft(host, entity, session.mode);
                    if let Some(input) = &draft.grid[3] && let Some(recipe) = patterns::stonecutting(host, input, None).get(session.input_page * 4 + slot - CUT_CHOICES) {
                        draft.selected = Some(recipe.recipe.to_string());
                        save_draft(host, entity, session.mode, &draft);
                    }
                }
                CUT_PREVIOUS | CUT_NEXT if session.mode == Mode::Stonecutting => {
                    let mut draft = read_draft(host, entity, session.mode);
                    draft.cycle_cut(host, slot == CUT_NEXT);
                    save_draft(host, entity, session.mode, &draft);
                }
                _ => if let Some(slot) = terminal::player_slot(slot, SLOTS) {
                    terminal::inventory_click(host, &ItemPlace::PlayerSlot { player: event.uuid, slot }, &cursor, event.button == 1);
                },
            }
        }
        self.sync(host, event.uuid, session, true);
    }

    fn sync(&self, host: &mut dyn ServerHost, player: u128, mut session: Session, force: bool) {
        let Some(entity) = host.block_entity(session.level, session.pos) else { return; };
        let network = crate::cables::access(host, session.level, session.pos,BLOCK);
        let previous = session.view.clone();
        let visible = usize::from(session.query.pattern_rows.clamp(2, 4)) * 9;
        let (mut slots, displayed) = terminal::stock_page(host, session.level, session.pos, Some(player), network.as_ref(), &session.query, visible, &mut session.view, &session.displayed);
        slots.resize(SLOTS, None);
        let draft = read_draft(host, entity, session.mode);
        let recipes = if session.mode == Mode::Stonecutting {
            draft.grid[3].as_ref().map(|input| patterns::stonecutting(host, input, None)).unwrap_or_default()
        } else { Vec::new() };
        let max_row = match session.mode {
            Mode::Processing => PROCESSING_OUTPUTS - 3,
            Mode::Stonecutting => recipes.len().div_ceil(4).saturating_sub(2),
            _ => 0,
        };
        session.input_page = session.input_page.min(max_row);
        session.view.pattern_mode = session.mode as u8;session.view.substitutions=draft.substitutions;
        session.view.pattern_row = session.input_page as u16;
        session.view.pattern_max_row = max_row as u16;
        session.view.stone_selection = -1;
        if session.mode == Mode::Stonecutting {
            session.view.stone_selection = draft.selected.as_ref().and_then(|id| recipes.iter().position(|recipe| recipe.recipe.to_string() == *id))
                .map_or(if recipes.is_empty() { -1 } else { 0 }, |index| index as i32);
            for (index, recipe) in recipes.iter().skip(session.input_page * 4).take(8).enumerate() {
                slots[CUT_CHOICES + index] = Some(recipe.output.clone());
            }
        }
        if session.mode == Mode::Processing {
            for (index, &slot) in OUTPUT_SLOTS.iter().enumerate() {
                let index = session.input_page + index;
                slots[slot] = draft.outputs[index].clone();
            }
        } else {
            slots[PREVIEW] = draft.recipe(host, &session).map(|recipe| recipe.output);
        }
        let offset = if session.mode == Mode::Processing { session.input_page * 3 } else { 0 };
        slots[STOCK..PREVIEW].clone_from_slice(&draft.grid[offset..offset + GRID]);
        slots[BLANK_SLOT] = entity.item_slot(host, pattern_base(host,session.level,session.pos)).ok().flatten();
        slots[PATTERN_SLOT] = entity.item_slot(host, pattern_base(host,session.level,session.pos)+1).ok().flatten();
        if !force && slots == *session.items && session.view == previous && displayed == session.displayed { return; }
        session.items = Arc::new(slots.clone());
        session.displayed = displayed;
        if host.menu_set_items(player, session.window, slots).is_ok() {
            terminal_view::send_view(host, player, &session.view);
            if let Some(current) = self.sessions.lock().unwrap().get_mut(&player).filter(|current| current.window == session.window) {
                *current = session;
            }
        }
    }
}

fn open_processing_amount(host:&mut dyn ServerHost,uuid:u128,session:&Session,entity:BlockEntityRef,slot:usize){
    let draft=read_draft(host,entity,Mode::Processing);
    let (index,stack)=if (STOCK..PREVIEW).contains(&slot){
        let index=slot-STOCK+session.input_page*3;
        (index,draft.grid.get(index).and_then(Option::as_ref))
    }else if let Some(index)=OUTPUT_SLOTS.iter().position(|&output|output==slot){
        let index=index+session.input_page;
        (PROCESSING_INPUTS+index,draft.outputs.get(index).and_then(Option::as_ref))
    }else{return;};
    let Some(stack)=stack else{return;};
    let fluid=storage::displayed_fluid(stack);
    let item=stack.item().id(host); crate::numeric_ui::open(host,uuid,crate::numeric_ui::Number{window:session.window,slot:index as i32,value:fluid.as_ref().map_or(stack.count(),|(_,amount)|*amount) as i32,min:1,max:if fluid.is_some(){1_000_000}else{99},kind:3,item,fluid:fluid.is_some()});
}

fn one(mut stack: ItemStack) -> Option<ItemStack> { stack.set_count(1).ok()?; Some(stack) }

fn edit_processing_slot(host: &dyn Host, slot: &mut Option<ItemStack>, held: Option<ItemStack>, right: bool) {
    if let Some((key,amount))=held.as_ref().and_then(storage::displayed_fluid){
        let previous=slot.as_ref().and_then(storage::displayed_fluid).filter(|(other,_)|*other==key).map_or(0,|(_,amount)|amount);
        *slot=storage::fluid_icon(host,&key,previous.saturating_add(amount).min(1_000_000));return;
    }
    if held.is_none() && right && let Some((key,amount))=slot.as_ref().and_then(storage::displayed_fluid){*slot=if amount>1000{storage::fluid_icon(host,&key,amount-1000)}else{None};return;}
    let Some(mut held) = held else {
        *slot = if right { slot.take().and_then(|stack| stack.shrink(1)) } else { None };
        return;
    };
    if right {
        let current = slot.as_ref().filter(|stack| storage::key_for_stack(host, stack) == storage::key_for_stack(host, &held));
        let count = current.map_or(1, |stack| stack.count().saturating_add(1)).min(99);
        if held.set_count(count).is_err() { return; }
    }
    *slot = Some(held);
}

fn pattern_base(host:&dyn Host,level:LevelRef,pos:Pos)->u32{if crate::cables::mounted_id(host,level,pos).is_some(){75}else{0}}
fn draft_key(mode: Mode) -> String { format!("ae2_pattern_draft_{}", mode.key()) }

fn read_draft(host: &dyn Host, entity: BlockEntityRef, mode: Mode) -> Draft {
    let Some(data) = entity.data(host) else { return Draft::for_mode(mode); };
    let key = draft_key(mode);
    let Some(Tag::Compound(draft)) = data.get(&key.as_str().into()) else {
        let mut draft = Draft::for_mode(mode);
        if mode == Mode::Crafting && let Some(grid) = data.get(&GRID_DATA.into()).and_then(|tag| patterns::read_slots(host, tag, GRID)) { draft.grid = grid; }
        return draft;
    };
    let mut result = Draft::for_mode(mode);
    if let Some(tag) = draft.get(&"grid".into()) {
        let grid = if mode == Mode::Processing { patterns::read_processing_slots(host, tag, PROCESSING_INPUTS, GRID) } else { patterns::read_slots(host, tag, GRID) };
        if let Some(grid) = grid { result.grid = grid; }
    }
    if let Some(outputs) = draft.get(&"outputs".into()).and_then(|tag| patterns::read_processing_slots(host, tag, PROCESSING_OUTPUTS, 3)) { result.outputs = outputs; }
    let selected = match draft.get(&"selected".into()) { Some(Tag::String(id)) => id.to_string().ok().filter(|id| !id.is_empty()), _ => None };
    result.selected = selected;
    if let Some(Tag::Byte(bits))=draft.get(&"substitutions".into()){result.substitutions=*bits as u8&3;}
    result
}

fn save_draft(host: &mut dyn ServerHost, entity: BlockEntityRef, mode: Mode, draft: &Draft) {
    let (Some(grid), Some(outputs)) = (patterns::write_slots(host, &draft.grid), patterns::write_slots(host, &draft.outputs)) else { return; };
    let data = [("substitutions".into(),Tag::Byte(draft.substitutions as i8)),("grid".into(), grid), ("outputs".into(), outputs),
        ("selected".into(), Tag::String(draft.selected.as_deref().unwrap_or("").into()))].into();
    let _ = entity.merge_data(host, [(draft_key(mode).as_str().into(), Tag::Compound(data))].into());
}

fn load_pattern(host: &mut dyn ServerHost, entity: BlockEntityRef, session: &mut Session, layout: patterns::Layout) {
    session.mode = layout.mode;
    session.input_page = 0;
    let mut draft = Draft { grid: layout.grid,substitutions:layout.substitutions, ..Draft::default() };
    if layout.mode == Mode::Processing { draft.outputs = layout.outputs; }
    if layout.mode == Mode::Stonecutting { draft.selected = Some(layout.recipe); }
    save_draft(host, entity, session.mode, &draft);
}

fn encode(host: &mut dyn ServerHost, session: &Session, entity: BlockEntityRef) {
    if crate::cables::access(host, session.level, session.pos,BLOCK).is_none() { return; }
    let draft = read_draft(host, entity, session.mode);
    let recipe = draft.recipe(host, session);
    let base=pattern_base(host,session.level,session.pos);
    let previous=entity.item_slot(host,base+1).ok().flatten();
    let Some(encoded) = (if let Some(original)=&previous
        && let Some((_,write))=crate::api::pattern_editor(&original.item().id(host)){
        if session.mode!=Mode::Processing||original.count()!=1||patterns::layout(host,original).is_none(){return;}
        write(host,original,crate::api::ProcessingPattern{inputs:draft.grid.clone(),outputs:draft.outputs.clone()})
            .filter(|out|out.item()==original.item()&&out.count()==1&&patterns::layout(host,out).is_some())
    }else{patterns::encode(host, session.mode, recipe.as_ref(), &draft.grid, &draft.outputs,draft.substitutions)}) else { return; };
    let has_pattern = previous.is_some();
    if previous.is_some_and(|stack|stack.count()!=1||patterns::layout(host,&stack).is_none()){return;}
    let _ = host.transaction(|host, tx| {
        if !has_pattern {
            let blank = entity.item_slot(host, base).ok().flatten().ok_or(())?;
            if blank.item().id(host) != BLANK || entity.set_item_slot(host, tx, base, blank.shrink(1)) != Ok(true) { return Err(()); }
        }
        if entity.set_item_slot(host, tx, base+1, Some(encoded)).map_err(|_| ())? { Ok(()) } else { Err(()) }
    });
}

fn stock_click(host: &mut dyn ServerHost, session: &Session, event: &MenuClickedEvent, cursor: &ItemPlace, slot: usize) {
    let Some(network) = crate::cables::access(host, session.level, session.pos,BLOCK) else { return; };
    let mut cells = storage::Storage::from_network(host, session.level, &network);
    if terminal::fluid_click(host,session.level,&network,&mut cells,event,cursor,session.displayed.get(slot).and_then(Option::as_ref)) {return;}
    if let Some(key) = session.displayed.get(slot).and_then(Option::as_ref)
        && cursor.stack(host).is_none()
        && (event.mode == 3 || (event.mode == 0 && event.button == 0 && (session.query.filter == terminal_view::StockFilter::Craftable || cells.extract(key, 1, Actionable::Simulate) == 0)))
        && terminal_view::send_craft_open(host, event.uuid, &session.view, slot, key) {
        return;
    }
    if event.mode == 3 { return; }
    if event.mode == 0 && let Some(stack) = cursor.stack(host) {
        let amount = if event.button == 1 { 1 } else { stack.count() };
        terminal::deposit(host, session.level, &network, cells, cursor, &stack, amount);
    } else if let Some(Some(key)) = session.displayed.get(slot) {
        if cells.extract(key, 1, Actionable::Simulate) > 0 {
            terminal::withdraw(host, &network, cells, event, cursor, key);
        }
    }
}

fn menu_id(rows: u8) -> &'static str {
    match rows { 2 => COMPACT, 4 => TALL, _ => BLOCK }
}

fn position(slot: usize, height: f32, rows: usize) -> [f32; 2] {
    match slot {
        0..STOCK if slot < rows * 9 => [8.0 + (slot % 9) as f32 * 18.0, 18.0 + (slot / 9) as f32 * 18.0],
        BLANK_SLOT => [147.0, height - 165.0],
        PATTERN_SLOT => [147.0, height - 118.0],
        // Mode-dependent ghost slots are drawn and hit-tested from the synchronized view.
        _ => [-10000.0, -10000.0],
    }
}

fn mode(view: &View) -> Mode { Mode::ALL.get(view.pattern_mode as usize).copied().unwrap_or_default() }

fn ghost_position(mode: Mode, slot: usize, height: f32) -> Option<[f32; 2]> {
    let offset = slot.checked_sub(STOCK);
    if let Some(index) = offset.filter(|&index| index < GRID && mode.accepts(index)) {
        return Some(match mode {
            Mode::Crafting => [15.0 + (index % 3) as f32 * 18.0, height - 158.0 + (index / 3) as f32 * 18.0],
            Mode::Processing => [24.0 + (index % 3) as f32 * 18.0, height - 158.0 + (index / 3) as f32 * 18.0],
            Mode::Smithing => [15.0 + (index % 3) as f32 * 18.0, height - 140.0],
            Mode::Stonecutting => [15.0, height - 140.0],
        });
    }
    match mode {
        Mode::Crafting if slot == PREVIEW => Some([106.0, height - 140.0]),
        Mode::Smithing if slot == PREVIEW => Some([109.0, height - 140.0]),
        Mode::Processing => OUTPUT_SLOTS.iter().position(|&output| output == slot)
            .map(|index| [109.0, height - 158.0 + index as f32 * 18.0]),
        Mode::Stonecutting if (CUT_CHOICES..SLOTS).contains(&slot) => {
            let index = slot - CUT_CHOICES;
            Some([37.0 + (index % 4) as f32 * 20.0, height - 152.0 + (index / 4) as f32 * 22.0])
        }
        _ => None,
    }
}

fn mode_tab(index: usize, height: f32) -> [f32; 4] { [173.0, height - 174.0 + index as f32 * 21.0, 22.0, 22.0] }

fn clear_rect(mode: Mode, height: f32) -> Option<[f32; 4]> {
    Some(match mode {
        Mode::Crafting => [70.0, height - 159.0, 8.0, 8.0],
        Mode::Processing => [79.0, height - 159.0, 8.0, 8.0],
        Mode::Smithing => [14.0, height - 151.0, 8.0, 8.0],
        Mode::Stonecutting => return None,
    })
}

fn encode_rect(height: f32) -> [f32; 4] { [146.0, height - 146.0, 20.0, 20.0] }

fn scroll_rect(mode: Mode, height: f32) -> Option<[f32; 4]> {
    match mode {
        Mode::Processing => Some([15.0, height - 158.0, 7.0, 52.0]),
        Mode::Stonecutting => Some([117.0, height - 154.0, 7.0, 44.0]),
        _ => None,
    }
}

fn absolute(rect: [f32; 4], screen: &ScreenView<'_>) -> [f32; 4] {
    [rect[0] + screen.rect[0], rect[1] + screen.rect[1], rect[2], rect[3]]
}

fn status_button(screen: &ScreenView<'_>) -> [f32; 4] {
    let [x, y, w, h] = crate::terminal_ui::jobs_button(screen.rect[0], screen.rect[1]);
    [x - screen.rect[0], y - screen.rect[1], w, h]
}

fn hit(rect: [f32; 4], screen: &ScreenView<'_>) -> bool {
    let [x,y,w,h] = absolute(rect, screen);
    let [mx,my] = screen.mouse;
    (x..x+w).contains(&mx) && (y..y+h).contains(&my)
}

pub(crate) fn scroll_over(screen: &ScreenView<'_>, view: &View) -> bool {
    scroll_rect(mode(view), screen.rect[3]).is_some_and(|rect| hit(rect, screen))
}

pub(crate) fn panel_over(screen: &ScreenView<'_>, view: &View) -> bool {
    scroll_rect(mode(view), screen.rect[3]).is_some() && hit([8.0, screen.rect[3]-165.0, 124.0, 66.0], screen)
}

pub(crate) fn mouse_row(screen: &ScreenView<'_>, view: &View) -> u16 {
    let Some(rect) = scroll_rect(mode(view), screen.rect[3]) else { return 0; };
    let top = rect[1] + screen.rect[1];
    (((screen.mouse[1] - top - 7.5) / (rect[3] - 15.0)).clamp(0.0, 1.0) * f32::from(view.pattern_max_row)).round() as u16
}


pub(crate) fn control(screen: &ScreenView<'_>, view: &View) -> Option<usize> {
    let height = screen.rect[3];
    let mode = mode(view);
    for index in 0..4 { if hit(mode_tab(index, height), screen) { return Some(TABS + index); } }
    if (mode==Mode::Crafting&&hit([80.,height-159.,8.,8.],screen))||(mode==Mode::Smithing&&hit([24.,height-151.,8.,8.],screen)){return Some(PREVIOUS);}
    if mode==Mode::Crafting&&hit([90.,height-159.,8.,8.],screen){return Some(NEXT);}
    if hit(encode_rect(height), screen) { return Some(ENCODE); }
    if clear_rect(mode, height).is_some_and(|rect| hit(rect, screen)) { return Some(CLEAR); }
    for slot in STOCK..SLOTS {
        if let Some([x,y]) = ghost_position(mode, slot, height) && hit([x-1.0,y-1.0,18.0,18.0], screen) { return Some(slot); }
    }
    None
}

const STATES: &str = "ae2:gui/ae2_states";
const PANELS: &str = "ae2:gui/pattern_modes";

fn icon(draw: &mut dyn DrawContext, screen: &ScreenView<'_>, uv: [f32; 2], rect: [f32; 4]) {
    draw.sprite(STATES, [uv[0], uv[1], rect[2], rect[3]], absolute(rect, screen), None);
}

pub(crate) fn background(host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &ScreenView<'_>, view: &View) {
    let [x, y, _, height] = screen.rect;
    let mode = mode(view);
    upgrades::label(host, draw, "gui.ae2.horizon.pattern_encoding", [x + 8.0, y + height - 177.0]);
    upgrades::label(host, draw, "container.inventory", [x + 8.0, y + height - 95.0]);
    let source = match mode {
        Mode::Crafting => [0.0, 0.0, 124.0, 66.0],
        Mode::Processing => [0.0, 70.0, 124.0, 66.0],
        Mode::Smithing => [128.0, 70.0, 124.0, 66.0],
        Mode::Stonecutting => [0.0, 140.0, 124.0, 66.0],
    };
    draw.sprite(PANELS, source, [x + 8.0, y + height - 165.0, 124.0, 66.0], crate::terminal_ui::tint());
    if let Some(rect) = clear_rect(mode, height) { icon(draw, screen, [224.0, 200.0], rect); }
    match mode {
        Mode::Crafting => {
            icon(draw, screen, [if view.substitutions&1!=0{224.}else{232.},208.0], [80.0,height-159.0,8.0,8.0]);
            icon(draw, screen, [if view.substitutions&2!=0{224.}else{232.},216.0], [90.0,height-159.0,8.0,8.0]);
        }
        Mode::Smithing => icon(draw, screen, [if view.substitutions&1!=0{224.}else{232.},208.0], [24.0,height-151.0,8.0,8.0]),
        _ => {}
    }
    for slot in [BLANK_SLOT, PATTERN_SLOT] {
        let [left, top] = position(slot, height, ROWS);
        upgrades::empty_slot_icon(host, draw, slot, [x + left, y + top], [240.0, if slot == BLANK_SLOT { 128.0 } else { 112.0 }]);
    }
    let rect = encode_rect(height);
    icon(draw, screen, [160.0,192.0], rect);
    icon(draw, screen, [128.0,0.0], [rect[0]+2.0,rect[1]+2.0,16.0,16.0]);
    for index in 0..4 {
        let rect = mode_tab(index, height);
        icon(draw, screen, if index == mode as usize { [128.0,150.0] } else if hit(rect,screen) { [150.0,128.0] } else { [128.0,128.0] }, rect);
        icon(draw, screen, [index as f32 * 16.0,32.0], [rect[0]+3.0,rect[1]+3.0,16.0,16.0]);
    }
    let status_rect = status_button(screen);
    icon(draw,screen,[160.0,192.0],status_rect);
    icon(draw,screen,[48.0,144.0],[status_rect[0]+2.0,status_rect[1]+2.0,16.0,16.0]);
    let count = view.pattern_jobs.to_string();
    draw.text(&count,[x+189.0-draw.text_width(&count),y+status_rect[1]+10.0],0xffffffff,true);
    if let Some(rect) = scroll_rect(mode, height) {
        let fraction = if view.pattern_max_row == 0 { 0.0 } else { f32::from(view.pattern_row) / f32::from(view.pattern_max_row) };
        let sprite = if view.pattern_max_row == 0 { "ae2:gui/small_scroller_disabled" } else { "ae2:gui/small_scroller" };
        draw.sprite(sprite, [0.0,0.0,7.0,15.0], absolute([rect[0],rect[1]+fraction*(rect[3]-15.0),7.0,15.0], screen), None);
    }
}

pub(crate) fn foreground(host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &ScreenView<'_>, view: &View) {
    let Some(menu) = host.screen_menu() else { return; };
    let mode = mode(view);
    let height = screen.rect[3];
    let mut tooltip = None;
    for slot in STOCK..SLOTS {
        let Some([x,y]) = ghost_position(mode,slot,height) else { continue; };
        let Some(stack) = menu.slot(host,slot).flatten() else { continue; };
        let hovered = hit([x-1.0,y-1.0,18.0,18.0],screen);
        if mode == Mode::Stonecutting && slot >= CUT_CHOICES {
            let selected = view.stone_selection == (usize::from(view.pattern_row)*4 + slot-CUT_CHOICES) as i32;
            let v = if selected { 162.0 } else if hovered { 184.0 } else { 140.0 };
            draw.sprite(PANELS,[124.0,v,20.0,22.0],absolute([x-2.0,y-2.0,20.0,22.0],screen),None);
        }
        let [left,top,_,_] = absolute([x,y,16.0,16.0],screen);
        if let Some((key,amount))=storage::displayed_fluid(&stack){draw.fluid(key.id(),[left,top],16.0);crate::terminal_ui::stock_label(draw,&crate::core::KeyType::Fluids.format_amount(i64::from(amount),crate::core::AmountFormat::Slot),[left,top]);}else{draw.gui_draw_item_with(&stack,[left,top],None);}
        if hovered { tooltip = terminal_view::display_component(host,&stack); }
    }
    for index in 0..4 {
        if hit(mode_tab(index,height),screen) {
            tooltip = Some(Text::translate(&format!("gui.ae2.horizon.encode_{}",Mode::ALL[index].key()), Vec::new()));
        }
    }
    if hit(status_button(screen),screen) {
        tooltip = Some(Text::translate("gui.ae2.horizon.pattern_jobs",vec![Text::literal(view.pattern_jobs.to_string())]));
    }
    if let Some(line) = tooltip { let _ = draw.gui_tooltip(&[line],screen.mouse); }
}

struct Terminal(Arc<PatternTerminals>);

#[mod_api::horizon_part]
impl BlockPart for Terminal {
    fn state_for_placement(&self, level: &dyn LevelHost, event: &mut StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let state = level.state_with_property(event.state, "facing", crate::placement::face_name(event.context.face))?;
        Some(Some(state))
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, event: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> { self.0.open(host, event.click) }
    fn use_without_item(&self, host: &mut dyn ServerHost, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> { self.0.open(host, event.click) }
}

struct EncodingEntity;

#[mod_api::horizon_part]
impl BlockPart for EncodingEntity {}
#[mod_api::horizon_part]
impl BlockEntityPart for EncodingEntity {}

struct EncodingMenu(Arc<PatternTerminals>, usize);

#[mod_api::horizon_part]
impl MenuPart for EncodingMenu {
    fn menu_screen(&self, _: &dyn ClientHost, _: &mut MenuScreenEvent<'_>) -> Option<Screen> {
        let height = 17.0 + self.1 as f32 * 18.0 + 180.0;
        Some(Screen { width: 195.0, height, inventory_x: 8.0, inventory_y: height - 84.0,
            slots: (0..SLOTS).map(|slot| crate::screen_slot(position(slot, height, self.1))).collect(), own_background: true, own_labels: true, ..Screen::default() })
    }

    fn menu_transfer(&self, host: &mut dyn ServerHost, event: &mut MenuTransferEvent<'_>) -> Option<RecipeTransferResult> {
        use RecipeTransferResult::{Moves, NotIntoMenu};
        let Some(mut session) = self.0.sessions.lock().unwrap().get(&event.player).cloned() else { return Some(NotIntoMenu); };
        if !terminal::in_reach(host, event.player, session.level, session.pos, BLOCK) { return Some(NotIntoMenu); }
        let Some(entity) = host.block_entity(session.level, session.pos) else { return Some(NotIntoMenu); };
        let Some((mode, draft)) = transfer_draft(host, &session, &event.recipe) else { return Some(NotIntoMenu); };
        if !event.dry_run {
            session.mode = mode;
            session.input_page = 0;
            save_draft(host, entity, mode, &draft);
            self.0.sync(host, event.player, session, true);
        }
        Some(Moves)
    }
}

fn transfer_draft(host: &dyn Host, session: &Session, id: &str) -> Option<(Mode, Draft)> {
    let mut modes = Mode::ALL;
    modes.rotate_left(session.mode as usize);
    for mode in modes {
        let Some(kind) = mode.recipe_type() else { continue; };
        let Some(found) = crate::transfer_index::find(host, kind, id) else { continue; };
        let recipe = &found;
        let inputs: Vec<(usize, &Ingredient)> = match recipe.rule.as_ref() {
            Some(RecipeRule::SmithingTransform { template, base, addition, .. }) => {
                [(3, template.as_ref()), (4, Some(base)), (5, addition.as_ref())].into_iter().filter_map(|(slot, item)| Some((slot, item?))).collect()
            }
            Some(RecipeRule::SmithingTrim { template, base, addition, .. }) => vec![(3, template), (4, base), (5, addition)],
            Some(RecipeRule::Stonecutting { input, .. }) => vec![(3, input)],
            _ if mode == Mode::Crafting => terminal_transfer::recipe_slots(recipe)?.into_iter().map(|(slot, index)| (slot, &recipe.ingredients[index])).collect(),
            _ => continue,
        };
        let mut draft = Draft::default();
        for (slot, ingredient) in inputs {
            draft.grid[slot] = Some(ingredient.order.iter().chain(ingredient.items.iter())
                .filter_map(|id| storage::item_stack(host, id, 1)).find(|stack| ingredient.test(host, stack))?);
        }
        if mode == Mode::Stonecutting { draft.selected = Some(id.to_owned()); }
        if patterns::recipe(host, session.level, mode, &draft.grid, draft.selected.as_deref()).is_some_and(|matched| matched.recipe.to_string() == id) {
            return Some((mode, draft));
        }
    }
    None
}
