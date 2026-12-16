use crate::terminal_view::{self, CATALOG_LIMIT, COLUMNS, Order, Query, ROWS, SEARCH_LENGTH, Status, TITLE, View};
use mod_api::client::widgets::{Outcome, TextField, WidgetId, Widgets};
use mod_api::text::TextContent;
use mod_api::*;
use std::sync::Mutex;

const TERMINAL: &str = "ae2:gui/ae2_terminal";
const TEXT_FIELD: &str = "ae2:gui/ae2_text_field";
const STATES: &str = "ae2:gui/ae2_states";
const SCROLLER: &str = "ae2:gui/ae2_big_scroller";
const SCROLLER_DISABLED: &str = "ae2:gui/ae2_big_scroller_disabled";
const ROW_HEIGHT: f32 = ROWS as f32 * 18.0;
const INK: u32 = 0xff404040;
const WHITE: u32 = 0xffeeeeee;
const NO_POWER_INK: u32 = 0xffa11e26;
const SEARCH_DELAY: u64 = 80;

#[derive(Default)]
pub(crate) struct TerminalUi(Mutex<ClientState>);

#[derive(Default)]
struct ClientState {
    pane: Option<Pane>,
    view: Option<View>,
    catalog: Option<Vec<CatalogEntry>>,
}

struct CatalogEntry {
    id: i32,
    name: String,
}

struct Pane {
    widgets: Widgets,
    search: WidgetId,
    order: Order,
    descending: bool,
    row: i32,
    sequence: i32,
    sent: i32,
    edited_at: u64,
    scrolling: bool,
}

impl Pane {
    fn new(host: &dyn ClientHost, origin: [f32; 2]) -> Self {
        let mut widgets = Widgets::new();
        let mut field = TextField::new(search_text_box(origin), SEARCH_LENGTH);
        field.bordered = false;
        field.text_color = WHITE;
        field.message = translated(host, "gui.ae2.horizon.search", "Search");
        let search = widgets.add_text_field(field);
        Self {
            widgets, search, order: Order::Name, descending: false, row: 0,
            sequence: 1, sent: 0, edited_at: host.millis(), scrolling: false,
        }
    }

    fn change(&mut self, host: &dyn ClientHost, reset_row: bool) {
        if reset_row { self.row = 0; }
        self.sequence = self.sequence.saturating_add(1);
        self.edited_at = host.millis();
    }

    fn edit_result(&mut self, host: &dyn ClientHost, outcome: Outcome) -> Flow {
        match outcome {
            Outcome::Changed(_) => self.change(host, true),
            Outcome::Submitted(_) => self.widgets.set_focus(host, None),
            Outcome::Ignored => return Flow::Continue,
            _ => {}
        }
        Flow::Cancel
    }

    fn scroll_to(&mut self, host: &dyn ClientHost, screen: &ScreenView<'_>, view: &View) {
        let [_, y, _, _] = scroll_bar(origin(screen));
        let fraction = ((screen.mouse[1] - y - 7.5) / (ROW_HEIGHT - 16.0)).clamp(0.0, 1.0);
        let row = (fraction * view.last_row as f32).round() as i32;
        if self.row != row {
            self.row = row;
            self.change(host, false);
        }
    }
}

impl TerminalUi {
    pub(crate) fn receive(&self, mut view: View) {
        view.last_row = view.last_row.max(0);
        view.row = view.row.clamp(0, view.last_row);
        view.counts.retain(|entry| usize::from(entry.slot) < terminal_view::SLOTS && entry.amount > 0);
        let mut state = self.0.lock().unwrap();
        if state.view.as_ref().is_some_and(|shown| shown.window != view.window) {
            state.pane = None;
        }
        if let Some(pane) = &mut state.pane
            && pane.sequence == view.sequence
        {
            pane.row = view.row;
        }
        state.view = Some(view);
    }

    pub(crate) fn close(&self) {
        let mut state = self.0.lock().unwrap();
        state.pane = None;
        state.view = None;
    }

    pub(crate) fn reload(&self) {
        self.0.lock().unwrap().catalog = None;
    }

    pub(crate) fn tick(&self, host: &mut dyn ClientHost) {
        let mut state = self.0.lock().unwrap();
        let ClientState { pane: Some(pane), view: Some(view), catalog } = &mut *state else { return };
        if pane.sequence == pane.sent || host.millis().saturating_sub(pane.edited_at) < SEARCH_DELAY {
            return;
        }
        let catalog = catalog.get_or_insert_with(|| catalog_entries(host));
        let search = pane.widgets.text_field(pane.search).map_or("", TextField::value).to_owned();
        let folded = search.trim().to_lowercase();
        let matching_ids = if folded.is_empty() || folded.starts_with('@') {
            Vec::new()
        } else {
            catalog.iter().filter(|entry| entry.name.contains(&folded)).map(|entry| entry.id).collect()
        };
        let sent = terminal_view::send_query(host, &Query {
            window: view.window,
            sequence: pane.sequence,
            search,
            order: pane.order,
            descending: pane.descending,
            row: pane.row,
            matching_ids,
            localized_order: catalog.iter().map(|entry| entry.id).collect(),
        });
        if sent {
            pane.sent = pane.sequence;
        }
    }

    pub(crate) fn background(&self, host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &ScreenView<'_>) {
        if !is_terminal(screen) { return }
        let mut state = self.0.lock().unwrap();
        let [x, y] = origin(screen);
        let last_row = state.view.as_ref().map_or(0, |view| view.last_row);
        let pane = state.pane.get_or_insert_with(|| Pane::new(host, [x, y]));
        tile(draw, TERMINAL, [0.0, 0.0, 195.0, 17.0], [x, y]);
        for row in 0..ROWS {
            let source_y = match row {
                0 => 17.0,
                row if row == ROWS - 1 => 53.0,
                _ => 35.0,
            };
            tile(draw, TERMINAL, [0.0, source_y, 195.0, 18.0], [x, y + 17.0 + f32::from(row) * 18.0]);
        }
        tile(draw, TERMINAL, [0.0, 71.0, 195.0, 99.0], [x, y + 17.0 + ROW_HEIGHT]);

        let fraction = if last_row == 0 { 0.0 } else { pane.row.min(last_row) as f32 / last_row as f32 };
        let [sx, sy, _, _] = scroll_bar([x, y]);
        let sprite = if last_row == 0 { SCROLLER_DISABLED } else { SCROLLER };
        tile(draw, sprite, [0.0, 0.0, 12.0, 15.0], [sx + 1.0, sy + fraction * (ROW_HEIGHT - 16.0)]);

        let [fx, fy, fw, fh] = search_box([x, y]);
        let focused = pane.widgets.focused() == Some(pane.search);
        let skin_row = if focused { 24.0 } else { 0.0 };
        draw.sprite(TEXT_FIELD, [0.0, skin_row, 1.0, 12.0], [fx, fy, 1.0, fh], None);
        draw.sprite(TEXT_FIELD, [1.0, skin_row, fw - 2.0, 12.0], [fx + 1.0, fy, fw - 2.0, fh], None);
        draw.sprite(TEXT_FIELD, [127.0, skin_row, 1.0, 12.0], [fx + fw - 1.0, fy, 1.0, fh], None);
        if let Some(field) = pane.widgets.text_field_mut(pane.search) {
            field.rect = search_text_box([x, y]);
            field.suggestion = (field.value().is_empty() && !focused).then(|| field.message.clone());
        }
        let _ = pane.widgets.draw(draw, host, screen.mouse);

        let sort_icon = match pane.order {
            Order::Name => [0.0, 64.0],
            Order::Amount => [16.0, 64.0],
            Order::Mod => [96.0, 64.0],
        };
        tab(draw, sort_box([x, y]), sort_icon);
        tab(draw, direction_box([x, y]), if pane.descending { [16.0, 48.0] } else { [0.0, 48.0] });
    }

    pub(crate) fn foreground(&self, host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &ScreenView<'_>) {
        if !is_terminal(screen) { return }
        let state = self.0.lock().unwrap();
        let (Some(view), Some(pane)) = (&state.view, &state.pane) else { return };
        let [x, y] = origin(screen);
        if view.results > 0 {
            let count = view.results.to_string();
            let width = draw.text_width(&count);
            draw.text(&count, [x + 190.0 - width, y + 6.0], INK, false);
        }
        let notice = match view.status {
            Status::NoPower => Some(("gui.ae2.horizon.no_power", "ME network has no power")),
            Status::NoCells => Some(("gui.ae2.horizon.no_cells", "Install a cell in the ME Drive")),
            Status::NoResults if view.sequence == pane.sequence => {
                Some(("gui.ae2.horizon.no_results", "No matching items"))
            }
            _ => None,
        };
        if let Some((key, fallback)) = notice {
            let message = translated(host, key, fallback);
            let width = draw.text_width(&message);
            let label_x = x + (176.0 - width) / 2.0;
            let (ink, background) = if view.status == Status::NoPower {
                (NO_POWER_INK, 0xfff2d6d6)
            } else {
                (INK, 0xffe1e2e7)
            };
            draw.fill([label_x - 5.0, y + 63.0, width + 10.0, 15.0], background);
            draw.text(&message, [label_x, y + 67.0], ink, false);
        }
        for count in &view.counts {
            let slot = usize::from(count.slot);
            let label = short_count(count.amount);
            let px = x + 24.0 + (slot % COLUMNS) as f32 * 18.0 - draw.text_width(&label);
            let py = y + 27.0 + (slot / COLUMNS) as f32 * 18.0;
            draw.text(&label, [px, py], 0xffffffff, true);
        }
        let tooltip = if contains(sort_box([x, y]), screen.mouse) {
            let (key, fallback) = match pane.order {
                Order::Name => ("gui.ae2.horizon.by_name", "name"),
                Order::Amount => ("gui.ae2.horizon.by_amount", "amount"),
                Order::Mod => ("gui.ae2.horizon.by_mod", "mod"),
            };
            let sort = translated(host, key, fallback);
            Some(translated(host, "gui.ae2.horizon.sort", "Sort by %s").replace("%s", &sort))
        } else if contains(direction_box([x, y]), screen.mouse) {
            Some(if pane.descending {
                translated(host, "gui.ae2.horizon.descending", "Descending")
            } else {
                translated(host, "gui.ae2.horizon.ascending", "Ascending")
            })
        } else {
            None
        };
        if let Some(text) = tooltip {
            let [mx, my] = screen.mouse;
            let width = draw.text_width(&text);
            draw.fill([mx + 3.0, my - 14.0, width + 8.0, 14.0], 0xf0100010);
            draw.text(&text, [mx + 7.0, my - 11.0], WHITE, true);
        }
    }

    pub(crate) fn press(&self, host: &dyn ClientHost, event: &ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
        let screen = event.screen;
        if !is_terminal(screen) { return Flow::Continue }
        let mut state = self.0.lock().unwrap();
        let ClientState { pane: Some(pane), view, .. } = &mut *state else { return Flow::Continue };
        let position = origin(screen);
        if contains(search_box(position), screen.mouse) {
            if event.button == 1 {
                if let Some(field) = pane.widgets.text_field_mut(pane.search) { field.set_value(""); }
                pane.widgets.set_focus(host, Some(pane.search));
                pane.change(host, true);
            } else {
                pane.widgets.mouse_pressed(host, screen.mouse, event.button, event.modifiers);
                pane.widgets.set_focus(host, Some(pane.search));
            }
            return Flow::Cancel;
        }
        pane.widgets.set_focus(host, None);
        if contains(sort_box(position), screen.mouse) {
            if event.button == 0 {
                pane.order = pane.order.next();
                pane.change(host, true);
            }
            return Flow::Cancel;
        }
        if contains(direction_box(position), screen.mouse) {
            if event.button == 0 {
                pane.descending = !pane.descending;
                pane.change(host, true);
            }
            return Flow::Cancel;
        }
        if contains(scroll_bar(position), screen.mouse) {
            if let Some(view) = view && event.button == 0 {
                pane.scrolling = true;
                pane.scroll_to(host, screen, view);
            }
            return Flow::Cancel;
        }
        let [x, y] = position;
        if view.as_ref().is_some_and(|view| view.sequence != pane.sequence)
            && contains([x + 7.0, y + 17.0, 162.0, ROW_HEIGHT], screen.mouse)
        {
            return Flow::Cancel;
        }
        Flow::Continue
    }

    pub(crate) fn drag(&self, host: &dyn ClientHost, event: &ScreenMouseDraggedPreEvent<'_>) -> Flow {
        if !is_terminal(event.screen) { return Flow::Continue }
        let mut state = self.0.lock().unwrap();
        let ClientState { pane: Some(pane), view, .. } = &mut *state else { return Flow::Continue };
        if pane.scrolling {
            if let Some(view) = view { pane.scroll_to(host, event.screen, view); }
            return Flow::Cancel;
        }
        let result = pane.widgets.mouse_dragged(host, event.screen.mouse, event.button);
        pane.edit_result(host, result)
    }

    pub(crate) fn release(&self, host: &dyn ClientHost, event: &ScreenMouseButtonReleasedPreEvent<'_>) -> Flow {
        if !is_terminal(event.screen) { return Flow::Continue }
        let mut state = self.0.lock().unwrap();
        let Some(pane) = &mut state.pane else { return Flow::Continue };
        if std::mem::take(&mut pane.scrolling) { return Flow::Cancel }
        let result = pane.widgets.mouse_released(event.button);
        pane.edit_result(host, result)
    }

    pub(crate) fn wheel(&self, host: &dyn ClientHost, event: &ScreenMouseScrolledPreEvent<'_>) -> Flow {
        if !is_terminal(event.screen) || event.scroll[1] == 0.0 { return Flow::Continue }
        let [x, y] = origin(event.screen);
        if !contains([x, y + 17.0, 195.0, ROW_HEIGHT], event.screen.mouse) { return Flow::Continue }
        let mut state = self.0.lock().unwrap();
        let ClientState { pane: Some(pane), view: Some(view), .. } = &mut *state else { return Flow::Continue };
        let row = (pane.row + if event.scroll[1] > 0.0 { -1 } else { 1 }).clamp(0, view.last_row);
        if pane.row != row {
            pane.row = row;
            pane.change(host, false);
        }
        Flow::Cancel
    }

    pub(crate) fn key(&self, host: &dyn ClientHost, event: &ScreenKeyPressedPreEvent<'_>) -> Flow {
        if !is_terminal(event.screen) { return Flow::Continue }
        let mut state = self.0.lock().unwrap();
        let Some(pane) = &mut state.pane else { return Flow::Continue };
        let focused = pane.widgets.focused() == Some(pane.search);
        if event.key == "key.keyboard.escape" && focused {
            pane.widgets.set_focus(host, None);
            return Flow::Cancel;
        }
        let result = pane.widgets.key_pressed(host, event.key, event.modifiers);
        let handled = pane.edit_result(host, result);
        if focused { Flow::Cancel } else { handled }
    }

    pub(crate) fn typed(&self, host: &dyn ClientHost, event: &ScreenCharTypedPreEvent<'_>) -> Flow {
        if !is_terminal(event.screen) { return Flow::Continue }
        let mut state = self.0.lock().unwrap();
        let Some(pane) = &mut state.pane else { return Flow::Continue };
        let result = pane.widgets.char_typed(host, event.c);
        pane.edit_result(host, result)
    }
}

fn catalog_entries(host: &dyn ClientHost) -> Vec<CatalogEntry> {
    let mut entries: Vec<_> = host.item_keys().into_iter().take(CATALOG_LIMIT.min(3000))
        .filter_map(|key| {
            let item = key.id(host);
            let id = terminal_view::item_registry_id(host, &item)?;
            let stack = ItemStack::new(key, 1)?;
            let name = terminal_view::display_component(host, &stack)
                .and_then(|text| host.text_string(&text).ok())
                .unwrap_or_else(|| terminal_view::default_name(&item, |key| host.translate(key)));
            Some(CatalogEntry { id, name: name.to_lowercase() })
        }).collect();
    entries.sort_unstable_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
    entries
}

pub(crate) fn is_terminal(screen: &ScreenView<'_>) -> bool {
    screen.menu == Some("minecraft:generic_9x6")
        && screen.title.is_some_and(|title| matches!(&title.content, TextContent::Translatable { key, .. } if key == TITLE))
}

fn origin(screen: &ScreenView<'_>) -> [f32; 2] {
    [screen.rect[0], screen.rect[1]]
}

fn search_box([x, y]: [f32; 2]) -> [f32; 4] { [x + 80.0, y + 5.0, 89.0, 12.0] }
fn search_text_box(origin: [f32; 2]) -> [f32; 4] {
    let [x, y, width, height] = search_box(origin);
    [x + 3.0, y + 2.0, width - 6.0, height - 2.0]
}
fn scroll_bar([x, y]: [f32; 2]) -> [f32; 4] { [x + 176.0, y + 18.0, 13.0, ROW_HEIGHT - 1.0] }
fn sort_box([x, y]: [f32; 2]) -> [f32; 4] { [x - 18.0, y + 17.0, 18.0, 18.0] }
fn direction_box([x, y]: [f32; 2]) -> [f32; 4] { [x - 18.0, y + 36.0, 18.0, 18.0] }

fn tab(draw: &mut dyn DrawContext, [x, y, _, _]: [f32; 4], [u, v]: [f32; 2]) {
    tile(draw, STATES, [128.0, 128.0, 16.0, 16.0], [x + 1.0, y + 1.0]);
    tile(draw, STATES, [u, v, 16.0, 16.0], [x + 1.0, y + 1.0]);
}

fn tile(draw: &mut dyn DrawContext, texture: &str, src: [f32; 4], [x, y]: [f32; 2]) {
    draw.sprite(texture, src, [x, y, src[2], src[3]], None);
}

fn contains([x, y, w, h]: [f32; 4], [mx, my]: [f32; 2]) -> bool {
    mx >= x && mx < x + w && my >= y && my < y + h
}

fn translated(host: &dyn ClientHost, key: &str, fallback: &str) -> String {
    host.translate(key).unwrap_or_else(|| fallback.to_owned())
}

fn short_count(amount: i64) -> String {
    match amount {
        1_000_000_000.. => format!("{}G", amount / 1_000_000_000),
        1_000_000.. => format!("{}M", amount / 1_000_000),
        1_000.. => format!("{}K", amount / 1_000),
        _ => amount.to_string(),
    }
}
