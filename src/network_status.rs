use crate::{power::Power, terminal::in_reach};
use mod_api::*;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

pub(crate) const TOOL: &str = "ae2:network_tool";
pub(crate) const MENU: &str = "ae2:network_status";
const UPDATE: &str = "ae2:network_status_update";
const ICONS: &str = "ae2:gui/ae2_states";
const WIDTH: f32 = 195.0;
const HEIGHT: f32 = 157.0;
const COLUMNS: usize = 5;
const ROWS: usize = 4;
const INK: u32 = 0xff404050;

pub(crate) fn predict_interact(host: &dyn ClientHost, click: &BlockClick<'_>) -> bool {
    if !click.stack.is_some_and(|stack| stack.item().id(host) == TOOL) { return false; }
    let sneaking = host.player(click.player).and_then(|player| player.is_secondary_use_active(host))
        .unwrap_or_else(|| host.modifiers().shift());
    !sneaking && host.level(host.dimension()).is_some_and(|level| crate::power::network_target(host, level, click.pos))
}

#[derive(Clone, Default, PartialEq, Eq, PayloadCodec)]
pub(crate) struct Report {
    pub window: i32,
    pub channels: i32,
    pub stored: i64,
    pub capacity: i64,
    pub input: i64,
    pub consumption: i64,
    pub channel_power: i64,
    pub creative: bool,
    pub devices: Vec<Device>,
}

#[derive(Clone, Default, PartialEq, Eq, PayloadCodec)]
pub(crate) struct Device {
    pub item: String,
    pub count: i32,
    pub missing: bool,
    pub idle: i64,
    pub generation: i64,
}

#[derive(Default)]
pub(crate) struct NetworkStatus {
    sessions: Mutex<HashMap<u128, Session>>,
    view: Mutex<View>,
}

struct Session {
    window: i32,
    level: LevelRef,
    pos: [i32; 3],
    block: String,
    last: Report,
}

#[derive(Default)]
struct View {
    report: Option<Report>,
    row: usize,
    fe: bool,
    scrolling: bool,
}

impl View {
    fn scroll_to(&mut self, screen: &ScreenView<'_>) {
        let max = self.report.as_ref().map_or(0, max_row);
        let fraction = ((screen.mouse[1] - screen.rect[1] - 46.0) / 63.0).clamp(0.0, 1.0);
        self.row = (fraction * max as f32).round() as usize;
    }
}

impl NetworkStatus {
    pub(crate) fn register(self: &Arc<Self>, registrar: &mut dyn Registrar) {
        registrar.menu_part(MENU, ScreenPart);
        registrar.payload_handlers().registrar("1").optional()
            .play_to_client(PayloadId(UPDATE.into()), Some(Arc::new(Update(self.clone()))));
    }

    pub(crate) fn interact(&self, power: &Power, host: &mut dyn ServerHost, click: &BlockClick<'_>) -> Option<InteractionResult> {
        let player = host.player(click.player)?;
        let level = player.level(host)?;
        let block = level.block(host, click.pos)?.id(host);
        let held = click.stack.map(|stack| stack.item().id(host));
        let wants_report = if held.as_deref() == Some(TOOL) {
            player.is_secondary_use_active(host) != Some(true)
        } else {
            click.hand == Hand::Main && held.is_none() && block == "ae2:controller"
        };
        if !wants_report || !in_reach(host, click.player, level, click.pos, &block) { return None; }
        let mut report = power.report(host, level, click.pos)?;
        let key = host.menu_keys().into_iter().find(|&key| key.id(host) == MENU)?;
        let window = player.open_mod_menu(host, key, Text::literal("ME Network"), Vec::new(), Some(click.pos), MenuReplace::CloseFirst).ok()??;
        award(host,click.player,report.channels.max(0) as u32);
        report.window = window;
        send(host, click.player, &report);
        self.sessions.lock().unwrap().insert(click.player, Session { window, level, pos: click.pos, block, last: report });
        Some(crate::swing_and_consume(host, click.player, click.hand))
    }

    pub(crate) fn tick(&self, power: &Power, host: &mut dyn ServerHost, level: LevelRef) {
        if !level.game_time(host).is_some_and(|tick| tick % 10 == 0) { return; }
        let mut updates = Vec::new();
        let mut closing = Vec::new();
        self.sessions.lock().unwrap().retain(|&player, session| {
            if session.level != level { return true; }
            if host.menu(player, session.window).is_none() { return false; }
            if !in_reach(host, player, level, session.pos, &session.block) {
                closing.push(player);
                return false;
            }
            if let Some(mut report) = power.report(host, level, session.pos) {
                report.window = session.window;
                if report != session.last {
                    updates.push((player, report.clone()));
                    session.last = report;
                }
            }
            true
        });
        for player in closing { host.close_menu(player); }
        for (player, report) in &updates { send(host, *player, report); }
    }

    pub(crate) fn close(&self, player: u128, window: i32) {
        let mut sessions = self.sessions.lock().unwrap();
        if sessions.get(&player).is_some_and(|session| session.window == window) { sessions.remove(&player); }
    }

    pub(crate) fn screen_closed(&self) {
        let mut view = self.view.lock().unwrap();
        view.report = None;
        view.row = 0;
        view.scrolling = false;
    }

    pub(crate) fn reset(&self) {
        self.sessions.lock().unwrap().clear();
        self.screen_closed();
    }

    pub(crate) fn background(&self, draw: &mut dyn DrawContext, screen: &ScreenView<'_>) {
        if screen.menu != Some(MENU) { return; }
        let [x, y] = origin(screen);
        draw.sprite("ae2:gui/networkstatus", [0.0, 0.0, WIDTH, HEIGHT], [x, y, WIDTH, HEIGHT], None);
    }

    pub(crate) fn foreground(&self, host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &ScreenView<'_>) {
        if screen.menu != Some(MENU) { return; }
        let [x, y] = origin(screen);
        let view = self.view.lock().unwrap();
        let [bx, by, _, _] = toolbar(x, y);
        let button = [bx + 2.0, by + 2.0, 16.0, 16.0];
        draw.sprite(ICONS, [128.0, 128.0, 16.0, 16.0], button, None);
        draw.sprite(ICONS, [if view.fe { 64.0 } else { 0.0 }, 160.0, 16.0, 16.0], button, None);
        let Some(report) = view.report.as_ref() else { return; };
        draw.text(&label(host, "title", "Network Details · %s channels", &report.channels.to_string()), [x + 8.0, y + 6.0], INK, false);
        let stored = if report.creative { if view.fe { "∞ FE" } else { "∞ AE" }.to_owned() } else { energy(report.stored, view.fe, false) };
        let capacity = if report.creative { stored.clone() } else { energy(report.capacity, view.fe, false) };
        for (line, key, default, value) in [
            (16.0, "stored", "Stored Power: %s", stored),
            (26.0, "capacity", "Max Power: %s", capacity),
            (123.0, "channel_power", "Channel Energy Drain: %s", energy(report.channel_power, view.fe, true)),
            (133.0, "usage", "Power Usage: %s", energy(report.consumption, view.fe, true)),
            (143.0, "input", "Power Input: %s", energy(report.input, view.fe, true)),
        ] {
            draw.text(&label(host, key, default, &value), [x + 13.0, y + line], INK, false);
        }
        let max = max_row(report);
        let row = view.row.min(max);
        let scroll = if max == 0 { 0.0 } else { row as f32 / max as f32 * 63.0 };
        let scroller = if max == 0 { "ae2:gui/big_scroller_disabled" } else { "ae2:gui/big_scroller" };
        draw.sprite(scroller, [0.0, 0.0, 12.0, 15.0],
            [x + 175.0, y + 39.0 + scroll, 12.0, 15.0], None);
        let mut hovered = None;
        for (i, device) in report.devices.iter().skip(row * COLUMNS).take(COLUMNS * ROWS).enumerate() {
            let cell = [x + 14.0 + (i % COLUMNS) as f32 * 30.0, y + 41.0 + (i / COLUMNS) as f32 * 18.0, 30.0, 18.0];
            if device.missing { draw.fill(cell, 0xffff5555); }
            if let Ok(id) = Identifier::parse(&device.item) && let Some(item) = host.item_key(&id) {
                draw.item(item, [cell[0] + 13.0, cell[1] + 1.0], 16.0);
            }
            let count = device.count.to_string();
            let count_width = draw.text_width(&count);
            draw.text(&count, [cell[0] + 12.0 - count_width, cell[1] + 5.0], INK, false);
            if contains(cell, screen.mouse) { hovered = Some(device); }
        }
        if let Some(device) = hovered {
            let name = host.translate(&format!("block.{}", device.item.replace(':', ".")))
                .or_else(|| host.translate(&format!("item.{}", device.item.replace(':', "."))))
                .unwrap_or_else(|| device.item.clone());
            let mut lines = vec![(name, 0xffffffff)];
            if device.missing { lines.push((label(host, "missing", "Missing channel", ""), 0xffff5555)); }
            lines.push((label(host, "count", "Installed: %s", &device.count.to_string()), 0xffdddddd));
            if device.idle > 0 { lines.push((label(host, "idle", "Energy Drain: %s", &energy(device.idle, view.fe, true)), 0xffdddddd)); }
            if device.generation > 0 { lines.push((label(host, "production", "Generation Capacity: %s", &energy(device.generation, view.fe, true)), 0xffdddddd)); }
            let width = lines.iter().map(|(line, _)| draw.text_width(line)).fold(0.0, f32::max) + 8.0;
            let height = lines.len() as f32 * 10.0 + 5.0;
            let tx = (screen.mouse[0] + 8.0).min(x + WIDTH - width).max(0.0);
            let ty = (screen.mouse[1] + 8.0).min(y + HEIGHT - height);
            draw.fill([tx, ty, width, height], 0xf0100010);
            for (i, (line, ink)) in lines.iter().enumerate() { draw.text(line, [tx + 4.0, ty + 3.0 + i as f32 * 10.0], *ink, true); }
        }
    }

    pub(crate) fn press(&self, event: &ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
        let screen = event.screen;
        if screen.menu != Some(MENU) || event.button != 0 { return Flow::Continue; }
        let [x, y] = origin(screen);
        let mut view = self.view.lock().unwrap();
        if contains(toolbar(x, y), screen.mouse) {
            view.fe = !view.fe;
            return Flow::Cancel;
        }
        if contains([x + 174.0, y + 39.0, 14.0, 78.0], screen.mouse) {
            view.scrolling = true;
            view.scroll_to(screen);
            return Flow::Cancel;
        }
        Flow::Continue
    }

    pub(crate) fn drag(&self, event: &ScreenMouseDraggedPreEvent<'_>) -> Flow {
        let mut view = self.view.lock().unwrap();
        if event.button != 0 || !view.scrolling { return Flow::Continue; }
        view.scroll_to(event.screen);
        Flow::Cancel
    }

    pub(crate) fn release(&self, event: &ScreenMouseButtonReleasedPreEvent<'_>) -> Flow {
        if event.button == 0 && std::mem::take(&mut self.view.lock().unwrap().scrolling) { Flow::Cancel }
        else { Flow::Continue }
    }

    pub(crate) fn wheel(&self, event: &ScreenMouseScrolledPreEvent<'_>) -> Flow {
        if event.screen.menu != Some(MENU) { return Flow::Continue; }
        let mut view = self.view.lock().unwrap();
        let max = view.report.as_ref().map_or(0, max_row);
        if event.scroll[1] > 0.0 { view.row = view.row.saturating_sub(1); }
        if event.scroll[1] < 0.0 { view.row = (view.row + 1).min(max); }
        Flow::Cancel
    }
}

fn origin(screen: &ScreenView<'_>) -> [f32; 2] {
    [screen.rect[0], screen.rect[1]]
}

fn contains([x, y, w, h]: [f32; 4], [mx, my]: [f32; 2]) -> bool { mx >= x && mx < x + w && my >= y && my < y + h }
fn toolbar(x: f32, y: f32) -> [f32; 4] { [x - 21.0, y + 7.0, 20.0, 20.0] }
fn max_row(report: &Report) -> usize { report.devices.len().div_ceil(COLUMNS).saturating_sub(ROWS) }

fn label(host: &dyn ClientHost, key: &str, fallback: &str, value: &str) -> String {
    host.translate(&format!("gui.ae2.horizon.network.{key}")).unwrap_or_else(|| fallback.to_owned()).replace("%s", value)
}

pub(crate) fn energy(raw: i64, fe: bool, rate: bool) -> String {
    let value = raw as f64 / if fe { 500.0 } else { 1_000.0 };
    let unit = if fe { "FE" } else { "AE" };
    let suffix = if rate { "/t" } else { "" };
    if value.fract() == 0.0 { format!("{value:.0} {unit}{suffix}") }
    else { format!("{value:.2} {unit}{suffix}") }
}

fn send(host: &mut dyn ServerHost, player: u128, report: &Report) {
    if let Some(player) = host.player(player) && let Ok(bytes) = encode_payload(report, 32760) {
        let _ = player.send_payload(host, &PayloadId(UPDATE.into()), PayloadBytes(bytes));
    }
}

struct Update(Arc<NetworkStatus>);
impl IPayloadHandler for Update {
    fn handle(&self, bytes: PayloadBytes, _: &mut dyn IPayloadContext) -> Result<(), PayloadHandleError> {
        if let Ok(report) = decode_payload::<Report>(&bytes.0) {
            let mut view = self.0.view.lock().unwrap();
            if view.report.as_ref().map(|old| old.window) != Some(report.window) { view.row = 0; }
            view.report = Some(report);
        }
        Ok(())
    }
}

struct ScreenPart;
#[mod_api::horizon_part]
impl MenuPart for ScreenPart {
    fn menu_screen(&self, _: &dyn ClientHost, _: &mut MenuScreenEvent<'_>) -> Option<Screen> {
        // The SDK requires one positioned container slot even for blockless, read-only menus.
        Some(Screen { width: WIDTH, height: HEIGHT, inventory_y: 2048.0,
            slots: vec![crate::screen_slot([0.0, 2048.0])], own_labels: true, own_background: true, ..Screen::default() })
    }
}

pub(crate) fn award(h:&mut dyn ServerHost,uuid:u128,channels:u32){
    let Some(player)=h.player(uuid) else{return;};
    for (goal,n) in [(8,1),(128,2),(2048,3)] {
        if channels>=goal && let Ok(id)=Identifier::parse(&format!("ae2:main/network{n}")){
            player.award_advancement(h,&id,Some("cable"));
        }
    }
}
