use crate::{crafting_terminal, pattern_terminal};
use crate::terminal_view::{self, CATALOG_LIMIT, COLUMNS, Order, Query, ROWS, SEARCH_LENGTH, Status, StockFilter, TITLE, View};
use mod_api::client::widgets::{Outcome, TextField, WidgetId, Widgets};
use mod_api::client::hud_layout::{GuiDraw, PoseOp};
use mod_api::text::TextContent;
use mod_api::*;
use std::sync::Mutex;

const TERMINAL: &str = "ae2:gui/ae2_terminal";
const TEXT_FIELD: &str = "ae2:gui/ae2_text_field";
const STATES: &str = "ae2:gui/ae2_states";
const SCROLLER: &str = "ae2:gui/ae2_big_scroller";
const SCROLLER_DISABLED: &str = "ae2:gui/ae2_big_scroller_disabled";
// Client preference shared by the ME terminal family, like AEConfig.darkMode.
use std::sync::atomic::{AtomicU8,Ordering};
static THEME:AtomicU8=AtomicU8::new(0);
const THEME_FILE:&str="ae2_horizon/terminal-theme.txt";
pub(crate) fn load_theme(host:&dyn ClientHost){
    if THEME.load(Ordering::Relaxed)==0 {
        let dark=ConfigPath::new(THEME_FILE).ok().and_then(|p|host.config_files().read(&p).ok()).is_some_and(|b|b==b"dark");
        THEME.store(if dark{2}else{1},Ordering::Relaxed);
    }
}
fn dark()->bool {THEME.load(Ordering::Relaxed)==2}
fn toggle_theme(host:&dyn ClientHost){
    let next=!dark();
    THEME.store(if next {2}else{1},Ordering::Relaxed);
    if let Ok(path)=ConfigPath::new(THEME_FILE) {
        let _=host.config_files().write(&path,if next{b"dark"}else{b"light"});
    }
}
pub(crate) fn tint()->Option<u32>{dark().then_some(0xff545c72)}
pub(crate) fn ink()->u32{if dark(){0xfff2f4ff}else{0xff404040}}
fn warning()->u32{if dark(){0xffffacac}else{0xffa11e26}}
const WHITE: u32 = 0xffeeeeee;

const SEARCH_DELAY: u64 = 80;

#[derive(Default)]
pub(crate) struct TerminalUi(Mutex<ClientState>);

#[derive(Default)]
struct ClientState {
    preferences: Preferences,
    pane: Option<Pane>,
    view: Option<View>,
    catalog: Catalog,
    craft_open: Option<terminal_view::CraftOpen>,
}

struct CatalogEntry {
    id: i32,
    name: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page { Settings, Help, Jobs }

#[derive(Default, Clone)]
struct Preferences {
    pin: bool,
    results: bool,
    remember: bool,
    focus: bool,
    search: String,
}

impl ClientState {
    fn finish_pane(&mut self) {
        if let Some(pane) = self.pane.take() {
            self.preferences = pane.preferences;
            self.preferences.search = if self.preferences.remember {
                pane.widgets.text_field(pane.search).map_or("",TextField::value).to_owned()
            } else { String::new() };
        }
    }
}

fn page_origin(screen:&ScreenView<'_>) -> [f32;2] {
    let [x,y,w,h]=screen.rect;
    [(x+w/2.-100.).floor(),(y+h/2.-116.).floor()]
}

fn page_text(host:&dyn ClientHost,id:&str)->String {
    host.translate(&format!("gui.ae2.horizon.{id}")).unwrap_or_else(||id.to_owned())
}

fn fit(draw:&mut dyn DrawContext, text:&str, left:f32, top:f32, width:f32) {
    let scale=(width/draw.text_width(text).max(1.)).min(1.);
    scaled_text(draw,text,[left,top+4.*(1.-scale)],scale,ink(),false);
}

const SETTING_ROWS: [(f32,&str);5] = [(25.,"show_results"),(41.,"pin_craftable"),(176.,"remember_search"),(192.,"auto_focus"),(208.,"dark_mode")];

impl Pane {
    fn draw_page(&self, page:Page, host:&dyn ClientHost, draw:&mut dyn DrawContext, screen:&ScreenView<'_>, view:&View) {
        let [w,h]=draw.size();
        let [x,y]=page_origin(screen);
        draw.fill([0.,0.,w,h],0x90000000);
        // The same raised frame and 200 x 232 canvas as terminal_settings.json.
        for (inset,color) in if dark(){[(0.,0xff111521),(1.,0xff868ca6),(2.,0xff383e50)]}else{[(0.,0xff36364b),(1.,0xfff2f2f2),(2.,0xffcbcbd4)]} {
            draw.fill([x+inset,y+inset,200.-2.*inset,232.-2.*inset],color);
        }
        draw.fill([x+1.,y+229.,198.,2.],0xff828497);
        let label=|id:&str|page_text(host,id);
        let title=match page {Page::Settings=>"terminal_settings",Page::Help=>"terminal_help",Page::Jobs=>"craft_status"};
        fit(draw,&label(title),x+8.,y+7.,163.);
        modal_icon(draw,[x+176.,y-5.],[96.,16.]);
        match page {
            Page::Settings=>{
                let p=&self.preferences;
                for ((dy,id),on) in SETTING_ROWS.into_iter().zip([p.results,p.pin,p.remember,p.focus,dark()]) {
                    let top=y+dy;
                    let hover=contains([x+10.,top,180.,14.],screen.mouse);
                    draw.fill([x+10.,top,12.,12.],if hover {0xffffffff}else{0xff4c4d65});
                    draw.fill([x+11.,top+1.,10.,10.],0xff9c9fb4);
                    if on {draw.text("x",[x+13.,top+2.],WHITE,true);}
                    fit(draw,&label(id),x+26.,top+2.,162.);
                }
                for (i,id) in ["sort_mode","direction","resources"].into_iter().enumerate() {
                    let top=y+60.+21.*i as f32;
                    fit(draw,&label(id),x+10.,top+6.,74.);
                    let value=match i {
                        0=>match self.order {Order::Name=>"by_name",Order::Amount=>"by_amount",Order::Mod=>"by_mod"},
                        1=>if self.descending {"descending"}else{"ascending"},
                        _=>match self.resource_filter {1=>"resources_items",2=>"resources_fluids",_=>"resources_all"}
                    };
                    let rect=[x+86.,top,104.,20.];
                    let text=label(value);
                    let scale=(96./draw.text_width(&text).max(1.)).min(1.);
                    let left=x+138.-draw.text_width(&text)*scale/2.;
                    button_skin(draw,rect,if contains(rect,screen.mouse){"ae2:gui/button_highlighted"}else{"ae2:gui/button"});
                    scaled_text(draw,&text,[left,top+10.-4.*scale],scale,WHITE,true);
                }
                fit(draw,&label("search_settings"),x+8.,y+126.,180.);
                fit(draw,&label("internal_search"),x+10.,y+142.,178.);
                fit(draw,&label("search_mod_hint"),x+10.,y+158.,178.);
            }
            Page::Help=>{
                let tips = if is_portable(screen) {
                    ["portable_help", "portable_items", "portable_fluids", "portable_energy"]
                } else if is_pattern(screen) {
                    ["pattern_help", "help_encode", "help_shift", "help_craft"]
                } else if is_wireless(screen) {
                    ["help_pair", "help_roam", "help_shift", "help_craft"]
                } else {
                    ["help_store", "help_take", "help_shift", "help_craft"]
                };
                for (i,id) in tips.into_iter().chain(["help_clear","search_mod_hint"]).enumerate(){
                    let top=y+23.+i as f32*33.;
                    let line=label(id);
                    let mut part=String::new();
                    let mut dy=0.;
                    for word in line.split_whitespace(){
                        if !part.is_empty() && draw.text_width(&format!("{part} {word}"))>174. {
                            fit(draw,&part,x+12.,top+dy,174.);
                            dy+=10.;part.clear();
                        }
                        if !part.is_empty(){part.push(' ');}
                        part.push_str(word);
                    }
                    fit(draw,&part,x+12.,top+dy,174.);
                }
            }
            Page::Jobs=>{
                let n=view.jobs.len();
                let row=self.job_row.min(n.saturating_sub(6));
                fit(draw,&format!("{}   {}/{}",label("crafting_cpu"),view.pattern_jobs,view.cpus),x+8.,y+23.,178.);
                if n==0 {
                    fit(draw,&label(if view.cpus==0 {"cpu_unavailable"}else{"no_jobs"}),x+10.,y+45.,175.);
                }
                for (i,job) in view.jobs.iter().skip(row).take(6).enumerate() {
                    let top=y+38.+i as f32*30.;
                    draw.fill([x+8.,top,166.,29.],if dark(){0xff262d40}else{0xffaeb1c5});
                    let name=terminal_view::default_name(&job.output,|key|host.translate(key));
                    if let Ok(id)=Identifier::parse(&job.output) && let Some(item)=host.item_key(&id) {
                        draw.item(item,[x+12.,top+6.],16.);
                    }
                    fit(draw,&format!("{} × {}",job.remaining,name),x+33.,top+4.,137.);
                    let state=label(if job.paused {"cpu_paused"}else if job.waiting {"cpu_waiting"}else{"cpu_crafting"});
                    fit(draw,&format!("CPU {} · {state}",job.cpu),x+33.,top+16.,137.);
                }
                if n>6 {
                    draw.fill([x+183.,y+38.,5.,179.],0xff9a9cb3);
                    tile(draw,SCROLLER,[0.,0.,12.,15.],[x+179.,y+38.+164.*row as f32/(n-6) as f32]);
                }
            }
        }
    }

    fn click_page(&mut self,host:&dyn ClientHost,screen:&ScreenView<'_>) {
        let [x,y]=page_origin(screen);
        if contains([x+176.,y-5.,20.,20.],screen.mouse) {
            self.page=None;
            self.pattern_intercepted=true;
            return;
        }
        if self.page!=Some(Page::Settings){return;}
        for (dy,id) in SETTING_ROWS {
            if !contains([x+10.,y+dy,180.,14.],screen.mouse) {continue;}
            let p=&mut self.preferences;
            match id {
                "pin_craftable"=>{p.pin=!p.pin;self.change(host,true);}
                "show_results"=>p.results=!p.results,
                "remember_search"=>p.remember=!p.remember,
                "dark_mode"=>toggle_theme(host),
                _=>p.focus=!p.focus,
            }
            return;
        }
        for i in 0..3 {
            if contains([x+86.,y+60.+21.*i as f32,104.,20.],screen.mouse) {
                match i {
                    0=>self.order=self.order.next(),
                    1=>self.descending=!self.descending,
                    _=>self.resource_filter=(self.resource_filter+1)%3,
                }
                self.change(host,true);
            }
        }
    }
}

struct Pane {
    preferences: Preferences,
    page: Option<Page>,
    job_row: usize,
    widgets: Widgets,
    search: WidgetId,
    order: Order,
    descending: bool,
    row: i32,
    sequence: i32,
    sent: i32,
    edited_at: u64,
    scrolling: bool,
    frozen: bool,
    compact: bool,
    pattern_rows: u8,
    pattern_drag: bool,
    pattern_intercepted: bool,
    pattern_scroll: Option<u16>,
    filter: StockFilter,
    resource_filter:u8,
    layout_sequence: i32,
    amount: Option<AmountDialog>,
}

struct AmountDialog {
    target: terminal_view::Craftable,
    item: ItemKey,
    fluid:Option<String>,
    widgets: Widgets,
    field: WidgetId,
    invalid: bool,
    order: Option<terminal_view::CraftOrder>,
    plan: Option<terminal_view::CraftPlan>,
    cpu: usize,
    plan_row: usize,
    plan_scrolling: bool,
}

impl AmountDialog {
    fn new(host: &dyn ClientHost, screen: &ScreenView<'_>, item: ItemKey, target: terminal_view::Craftable,fluid:Option<String>) -> Self {
        let [x, y] = amount_origin(screen);
        let mut widgets = Widgets::new();
        let mut input = TextField::new([x + 48.0, y + 55.0, 66.0, 12.0], 48);
        input.bordered = false;
        input.text_color = WHITE;
        input.set_value("1");
        input.edit.select_all();
        let field = widgets.add_text_field(input);
        widgets.set_focus(host, Some(field));
        Self { target, item,fluid, widgets, field, invalid: false, order: None, plan: None, cpu: 0, plan_row: 0, plan_scrolling: false }
    }

    fn value(&self) -> &str { self.widgets.text_field(self.field).map_or("", TextField::value) }

    fn next(&mut self, host: &dyn ClientHost, window: i32) {
        if self.order.is_some() { return; }
        let Some((amount, ensure)) = amount_expression(self.value()) else { self.invalid = true; return; };
        let order = terminal_view::CraftOrder { window, target: self.target, amount: u16::try_from(amount).expect("validated CraftOrder amount"), ensure,
            preview: true, request: host.millis() as i32, cpu: None };
        if terminal_view::send_order(host, &order) { self.order = Some(order); self.widgets.set_focus(host, None); }
    }

    fn start(&self, host: &dyn ClientHost) -> bool {
        let (Some(plan), Some(order)) = (&self.plan, &self.order) else { return false; };
        if !plan.possible { return false; }
        let mut order = order.clone();
        order.preview = false;
        order.cpu = self.cpu.checked_sub(1).and_then(|index| plan.cpus.get(index)).cloned();
        terminal_view::send_order(host, &order)
    }

    fn scroll_plan(&mut self, screen: &ScreenView<'_>) {
        if let Some(plan) = &self.plan {
            let range = plan.entries.len().div_ceil(3).saturating_sub(5);
            let [_,y] = plan_origin(screen);
            self.plan_row = (((screen.mouse[1]-y-26.5)/99.0).clamp(0.0,1.0)*range as f32).round() as usize;
        }
    }

    fn adjust(&mut self, increment: i64) {
        let (amount, ensure) = amount_expression(self.value()).unwrap_or((1, false));
        let count = (i64::from(amount) + increment).clamp(1, i64::from(crate::autocrafting::MAX_REQUEST));
        if let Some(field) = self.widgets.text_field_mut(self.field) { field.set_value(&format!("{}{count}", if ensure { "=" } else { "" })); }
        self.invalid = false;
    }

    fn draw(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &ScreenView<'_>) {
        let [x, y] = amount_origin(screen);
        let [width,height] = draw.size();
        draw.fill([0.0,0.0,width,height], 0x90000000);
        if self.order.is_some() {
            self.draw_plan(host, draw, screen);
            return;
        }
        draw.sprite("ae2:gui/craft_amt", [0.0, 0.0, 176.0, 107.0], [x, y, 176.0, 107.0], tint());
        draw.text(&if self.fluid.is_some(){translated(host,"gui.ae2.horizon.fluid_amount","Select Amount (mB)")}else{translated(host, "gui.ae2.horizon.craft_amount", "Select Amount")}, [x + 8.0, y + 6.0], ink(), false);
        modal_icon(draw,[x-18.0,y+2.0],[176.0,0.0]);
        if let Some(fluid)=&self.fluid{draw.fluid(fluid,[x+23.0,y+53.0],16.0);}else{draw.item(self.item, [x + 23.0, y + 53.0], 16.0);}
        for (button, text, _) in amount_buttons(screen) { dialog_button(draw, button, text, screen.mouse); }
        dialog_button(draw, [x + 120.0, y + 51.0, 38.0, 20.0], &translated(host, "gui.ae2.horizon.next", "Next"), screen.mouse);
        modal_icon(draw,[x+152.0,y-5.0],[96.0,16.0]);
        draw.sprite(TEXT_FIELD,[0.0,24.0,66.0,12.0],[x+48.0,y+55.0,66.0,12.0],None);
        if let Some(field) = self.widgets.text_field_mut(self.field) { field.rect = [x + 50.0, y + 57.0, 62.0, 10.0]; }
        let _ = self.widgets.draw(draw, host, screen.mouse);
        if self.invalid {
            draw.text(&translated(host, "gui.ae2.horizon.invalid_amount", "Invalid amount"), [x + 20.0, y + 92.0], warning(), false);
        }
    }

    fn draw_plan(&self, host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &ScreenView<'_>) {
        let [x,y] = plan_origin(screen);
        draw.sprite("ae2:gui/craftingreport",[0.0,0.0,238.0,206.0],[x,y,238.0,206.0],tint());
        modal_icon(draw,[x-18.0,y+2.0],[176.0,0.0]);
        let Some(plan) = &self.plan else {
            draw.text(&translated(host,"gui.ae2.horizon.plan_calculating","Calculating crafting plan..."),[x+8.0,y+7.0],ink(),false);
            dialog_button(draw,[x+6.0,y+181.0,50.0,20.0],&translated(host,"gui.ae2.horizon.cancel","Cancel"),screen.mouse);
            return;
        };
        let title = translated(host,"gui.ae2.horizon.plan_title","Crafting Plan - %s Bytes Used").replace("%s",&plan.bytes.to_string());
        draw.text(&title,[x+8.0,y+7.0],ink(),false);
        for (index,entry) in plan.entries.iter().skip(self.plan_row*3).take(15).enumerate() {
            let left=x+8.0+(index%3) as f32*68.0;
            let top=y+19.0+(index/3) as f32*23.0;
            if entry.fluid {draw.fluid(&entry.item,[left+49.0,top+3.0],16.0);}else if let Ok(id) = Identifier::parse(&entry.item) && let Some(item) = host.item_key(&id) {
                draw.item(item,[left+49.0,top+3.0],16.0);
            }
            let lines: Vec<_> = [("gui.ae2.horizon.plan_available", "Available", entry.available, ink()),
                ("gui.ae2.horizon.plan_craft", "To Craft", entry.craft,ink()),
                ("gui.ae2.horizon.plan_missing", "Missing",entry.missing,warning())].into_iter().filter(|(_,_,n,_)| *n>0).collect();
            for (line,(key, fallback, count, ink)) in lines.iter().enumerate() {
                let text=format!("{}: {}",translated(host,key,fallback),if entry.fluid{crate::core::KeyType::Fluids.format_amount(*count,crate::core::AmountFormat::Full)}else{count.to_string()});
                let scale=0.55;
                let py=top+11.0-lines.len() as f32*3.0+line as f32*6.0;
                let px = left+47.0-draw.text_width(&text)*scale;
                scaled_text(draw,&text,[px,py],scale,*ink,false);
            }
        }
        let max=plan.entries.len().div_ceil(3).saturating_sub(5);
        let fraction=if max==0 {0.0} else {self.plan_row.min(max) as f32/max as f32};
        tile(draw,if max==0 {SCROLLER_DISABLED}else{SCROLLER},[0.0,0.0,12.0,15.0],[x+218.0,y+19.0+fraction*99.0]);
        let selected=self.cpu.checked_sub(1).and_then(|index| plan.cpus.get(index));
        let label=selected.map_or_else(||translated(host,"gui.ae2.horizon.cpu_auto","Automatic"),|cpu|format!("{} {}, {}, {}",translated(host,"gui.ae2.horizon.cpu","CPU"),cpu.x,cpu.y,cpu.z));
        dialog_button(draw,[x+19.0,y+138.0,180.0,20.0],&format!("{}: {label}",translated(host,"gui.ae2.horizon.crafting_cpu","Crafting CPU")),screen.mouse);
        let status=selected.map_or_else(||translated(host,"gui.ae2.horizon.cpu_na","Storage: N/A · Co-Processors: N/A"),|cpu|format!("{}: {} B · {}: {}",translated(host,"gui.ae2.horizon.cpu_storage","Storage"),cpu.bytes,translated(host,"gui.ae2.horizon.cpu_coprocessors","Co-Processors"),cpu.coprocessors));
        let status=if !plan.possible {
            if plan.limited { translated(host,"gui.ae2.horizon.plan_limit","Plan too large or busy. Retry with fewer items.") }
            else if plan.entries.iter().any(|entry|entry.missing>0) { translated(host,"gui.ae2.horizon.plan_missing_status","Missing ingredients") }
            else if plan.cpus.is_empty() { translated(host,"gui.ae2.horizon.plan_no_cpu","No available crafting CPU") }
            else { translated(host,"gui.ae2.horizon.plan_unavailable","Plan unavailable") }
        } else { status };
        let scale=(206.0/draw.text_width(&status).max(1.0)).min(1.0);
        let px=x+109.0-draw.text_width(&status)*scale/2.0;
        scaled_text(draw,&status,[px,y+165.0],scale,if plan.possible{ink()}else{warning()},false);
        dialog_button(draw,[x+6.0,y+181.0,50.0,20.0],&translated(host,"gui.ae2.horizon.cancel","Cancel"),screen.mouse);
        if plan.possible {
            dialog_button(draw,[x+162.0,y+181.0,50.0,20.0],&translated(host,"gui.ae2.horizon.start_craft","Start"),screen.mouse);
        } else {
            button_skin(draw,[x+162.0,y+181.0,50.0,20.0],"ae2:gui/button_disabled");
            let text=translated(host,"gui.ae2.horizon.start_craft","Start");
            draw.text(&text,[x+187.0-draw.text_width(&text)/2.0,y+187.0],0xffb5b5b5,true);
        }
    }
}

impl Pane {
    fn new(host: &dyn ClientHost, origin: [f32; 2], compact: bool, pattern_rows: u8, preferences: Preferences) -> Self {
        let mut widgets = Widgets::new();
        let mut field = TextField::new(search_text_box(origin), SEARCH_LENGTH);
        field.bordered = false;
        field.text_color = WHITE;
        field.message = translated(host, "gui.ae2.horizon.search", "Search");
        if preferences.remember {field.set_value(&preferences.search);}
        let search = widgets.add_text_field(field);
        if preferences.focus {widgets.set_focus(host,Some(search));}
        Self {
            preferences, page:None, job_row:0, widgets, search, order: Order::Name, descending: false, row: 0,
            sequence: 1, sent: 0, edited_at: host.millis(), scrolling: false, frozen: false, compact, pattern_rows, pattern_drag: false, pattern_intercepted: false, pattern_scroll: None, filter: StockFilter::All,resource_filter:0, layout_sequence: 1, amount: None,
        }
    }

    fn change(&mut self, host: &dyn ClientHost, reset_row: bool) {
        if reset_row { self.row = 0; }
        self.sequence = self.sequence.saturating_add(1);
        self.layout_sequence = self.sequence;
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
        let [_, y, _, _] = scroll_bar(screen);
        let fraction = ((screen.mouse[1] - y - 7.5) / (row_height(screen) - 16.0)).clamp(0.0, 1.0);
        let row = (fraction * view.last_row as f32).round() as i32;
        if self.row != row {
            self.row = row;
            self.change(host, false);
        }
    }
}

impl TerminalUi {
    pub(crate) fn modal(&self, host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &ScreenView<'_>) -> Flow {
        if !is_terminal(screen) { return Flow::Continue; }
        let mut state = self.0.lock().unwrap();
        if let Some(open) = state.craft_open.take()
            && state.view.as_ref().is_some_and(|view| view.window == open.window)
            && let Some(pane) = &mut state.pane
            && pane.amount.is_none()
            && let Ok(id) = Identifier::parse(if open.fluid{"minecraft:bucket"}else{&open.item})
            && let Some(item) = host.item_key(&id) {
            pane.amount = Some(AmountDialog::new(host, screen, item, open.target,open.fluid.then_some(open.item)));
        }
        if let (Some(pane),Some(view))=(&state.pane,&state.view) && let Some(page)=pane.page {
            pane.draw_page(page,host,draw,screen,view);
            return Flow::Cancel;
        }
        if let Some(amount) = state.pane.as_mut().and_then(|pane| pane.amount.as_mut()) {
            amount.draw(host, draw, screen);
            return Flow::Cancel;
        }
        Flow::Continue
    }

    pub(crate) fn receive_open(&self, open: terminal_view::CraftOpen) {
        let mut state = self.0.lock().unwrap();
        if state.view.as_ref().is_some_and(|view| view.window == open.window) { state.craft_open = Some(open); }
    }

    pub(crate) fn receive_plan(&self, plan: terminal_view::CraftPlan) {
        let mut state = self.0.lock().unwrap();
        if let Some(amount) = state.pane.as_mut().and_then(|pane| pane.amount.as_mut())
            && amount.order.as_ref().is_some_and(|order| order.window == plan.window && order.request == plan.request) {
            amount.plan = Some(plan);
        }
    }

    pub(crate) fn receive(&self, mut view: View) {
        view.last_row = view.last_row.max(0);
        view.row = view.row.clamp(0, view.last_row);
        view.counts.retain(|entry| usize::from(entry.slot) < terminal_view::SLOTS && entry.amount >= 0);
        let mut state = self.0.lock().unwrap();
        if state.view.as_ref().is_some_and(|shown| shown.window != view.window) {
            state.finish_pane();
            state.craft_open = None;
        }
        let mode_changed = state.view.as_ref().is_some_and(|old| old.pattern_mode != view.pattern_mode);
        if let Some(pane) = &mut state.pane
            && pane.sequence == view.sequence
        {
            pane.row = view.row;
            if mode_changed || pane.pattern_scroll == Some(view.pattern_row) { pane.pattern_scroll = None; }
        }
        state.view = Some(view);
    }

    pub(crate) fn close(&self) {
        let mut state = self.0.lock().unwrap();
        state.finish_pane();
        state.view = None;
        state.craft_open = None;
    }

    pub(crate) fn reload(&self) {
        self.0.lock().unwrap().catalog = Catalog::default();
    }

    pub(crate) fn amount_open(&self) -> bool {
        self.0.lock().unwrap().pane.as_ref().is_some_and(|pane| pane.amount.is_some() || pane.page.is_some())
    }

    pub(crate) fn tick(&self, host: &mut dyn ClientHost) {
        let mut state = self.0.lock().unwrap();
        let ClientState { pane: Some(pane), view: Some(view), catalog, .. } = &mut *state else { return };
        // Let the terminal use the server's order and search while names load.
        // Notify the current pane once, when the complete localized index is ready.
        if catalog.advance(host) {
            pane.sequence = pane.sequence.saturating_add(1);
        }
        let frozen = host.modifiers().shift() || pane.amount.is_some();
        if pane.frozen != frozen {
            pane.frozen = frozen;
            pane.sequence = pane.sequence.saturating_add(1);
        }
        if pane.sequence == pane.sent || host.millis().saturating_sub(pane.edited_at) < SEARCH_DELAY {
            return;
        }
        let catalog = catalog.ready.as_deref().unwrap_or_default();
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
            frozen: pane.frozen,
            compact: pane.compact,
            pattern_rows: pane.pattern_rows,
            filter: pane.filter,
            resource_filter:pane.resource_filter,
            pin_craftable:pane.preferences.pin,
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
        load_theme(host);
        let view = state.view.clone().unwrap_or_default();
        let last_row = view.last_row;
        let ClientState {pane,preferences,..}=&mut *state;
        let pane = pane.get_or_insert_with(|| Pane::new(host, [x, y], compact(screen), if is_pattern(screen) || is_crafting(screen) { rows(screen) as u8 } else { 0 },preferences.clone()));
        // Use the existing server-synchronised compact layout. Cropping the
        // texture alone would leave invisible, clickable stock slots.
        if (is_pattern(screen) || is_crafting(screen)) && y < 0.0 && pane.pattern_rows > 2 {
            pane.pattern_rows = 2;
            pane.change(host, true);
        }
        if pane.amount.is_some() { return; }
        let crafting = is_crafting(screen);
        let pattern = is_pattern(screen);
        let handheld = screen.menu.is_some_and(crate::wireless::has_energy_panel);
        let texture = if pattern { "ae2:gui/pattern" } else if crafting { "ae2:gui/ae2_crafting" } else { TERMINAL };
        let rows = rows(screen);
        tile(draw, texture, [0.0, 0.0, 195.0, 17.0], [x, y]);
        for row in 0..rows {
            let source_y = match row {
                0 => 17.0,
                row if row == rows - 1 => 53.0,
                _ => 35.0,
            };
            tile(draw, texture, [0.0, source_y, 195.0, 18.0], [x, y + 17.0 + row as f32 * 18.0]);
        }
        let bottom = if crafting || pattern { 180.0 } else { 99.0 };
        tile(draw, texture, [0.0, 71.0, 195.0, bottom], [x, y + 17.0 + row_height(screen)]);
        // The generic chest menu draws its own fixed dark labels after us.
        // Keep the two strips beneath those labels bright enough to read.
        if dark() && !pattern && !crafting && !handheld {
            draw.sprite(texture,[0.,0.,195.,17.],[x,y,195.,17.],Some(0xffced4e5));
            draw.sprite(texture,[0.,72.,176.,13.],[x,y+18.+row_height(screen),176.,13.],Some(0xffced4e5));
        }
        if pattern {
            draw.text(&translated(host, "gui.ae2.horizon.pattern_terminal_title", "Terminal"), [x + 8.0, y + 6.0], ink(), false);
            pattern_terminal::background(host, draw, screen, &view);
        } else if is_portable(screen) {
            let title = page_text(host, "portable_title");
            fit(draw, &title, x + 8., y + 6., 70.);
        } else if crafting || handheld {
            let title=if crafting {translated(host,"gui.ae2.horizon.pattern_terminal_title","Terminal")}
                else {translated(host,"gui.ae2.WirelessTerminal","Wireless Term")};
            fit(draw,&title,x+8.,y+6.,70.);
            let [left, top, ..] = jobs_button(x,y);
            modal_icon(draw,[left,top],[48.0,144.0]);
            let count = view.pattern_jobs.to_string();
            let count_x=x+189.0-draw.text_width(&count)*0.75;
            scaled_text(draw,&count,[count_x,top+9.0],0.75,WHITE,true);
        }
        if handheld {
            let start=if crafting {crafting_terminal::ROWS*COLUMNS+crafting_terminal::EXTRA_SLOTS} else {rows*COLUMNS};
            crate::upgrades::draw_slots(host,draw,[x+19.,y],start,2);
            crate::upgrades::wireless_tool_slots(host,screen,start+2);
            if !crafting {
                draw.text(&translated(host,"container.inventory","Inventory"),[x+8.,y+screen.rect[3]-95.],ink(),false);
            }
        }
        if crafting {
            draw.text(&translated(host, "gui.ae2.horizon.crafting_terminal_title", "Crafting Terminal"), [x + 8.0, y + screen.rect[3] - 177.0], ink(), false);
            draw.text(&translated(host, "container.inventory", "Inventory"), [x + 8.0, y + screen.rect[3] - 95.0], ink(), false);
        }

        let fraction = if last_row == 0 { 0.0 } else { pane.row.min(last_row) as f32 / last_row as f32 };
        let [sx, sy, _, _] = scroll_bar(screen);
        let sprite = if last_row == 0 { SCROLLER_DISABLED } else { SCROLLER };
        tile(draw, sprite, [0.0, 0.0, 12.0, 15.0], [sx + 1.0, sy + fraction * (row_height(screen) - 16.0)]);

        let [fx, fy, fw, fh] = search_box([x, y]);
        let focused = pane.widgets.focused() == Some(pane.search);
        let skin_row = if focused { 24.0 } else { 0.0 };
        draw.sprite(TEXT_FIELD, [0.0, skin_row, 1.0, 12.0], [fx, fy, 1.0, fh], None);
        draw.sprite(TEXT_FIELD, [1.0, skin_row, fw - 2.0, 12.0], [fx + 1.0, fy, fw - 2.0, fh], None);
        draw.sprite(TEXT_FIELD, [127.0, skin_row, 1.0, 12.0], [fx + fw - 1.0, fy, 1.0, fh], None);
        if let Some(field) = pane.widgets.text_field_mut(pane.search) {
            field.rect = search_text_box([x, y]);
            field.suggestion = (!pattern && !crafting && !handheld && field.value().is_empty() && !focused).then(|| field.message.clone());
        }
        let _ = pane.widgets.draw(draw, host, screen.mouse);
        if (pattern || crafting || handheld) && !focused && pane.widgets.text_field(pane.search).is_some_and(|field| field.value().is_empty()) {
            draw.text(&translated(host,"gui.ae2.horizon.search","Search..."),[fx+3.0,fy+2.0],WHITE,false);
        }

        if pane.preferences.results && !focused && (pattern || crafting || handheld) {
            let count=view.results.to_string();
            let left=x+167.-draw.text_width(&count)*0.6;
            if pane.widgets.text_field(pane.search).is_some_and(|s|draw.text_width(s.value())<left-x-86.) {
                scaled_text(draw,&count,[left,y+8.],0.6,ink(),false);
            }
        }
        if view.active_filters > 0 {
            let fy = y + if handheld { 50. } else { 4. };
            draw.fill([x+197.,fy,19.,19.],0xff45495b);
            if let Some(cell)=crate::storage::item_stack(host,crate::view_cell::ID,1) {
                draw.item(cell.item(), [x+198.,fy+1.],16.);
            }
            scaled_text(draw,&view.active_filters.to_string(),[x+210.,fy+11.],0.8,WHITE,true);
        }
        let sort_icon = match pane.order {
            Order::Name => [0.0, 64.0],
            Order::Amount => [16.0, 64.0],
            Order::Mod => [96.0, 64.0],
        };
        if pattern || crafting || handheld {
            pattern_toolbar(draw, screen, 0, [176.0,0.0]);
            pattern_toolbar(draw, screen, 1, sort_icon);
            pattern_toolbar(draw, screen, 2, [match pane.filter { StockFilter::All => 32.0, StockFilter::Stored => 0.0, StockFilter::Craftable => 48.0 }, 16.0]);
            let direction = if pattern || handheld { 4 } else { 3 };
            if pattern || handheld { pattern_toolbar(draw,screen,3,resource_icon(pane.resource_filter)); }
            pattern_toolbar(draw, screen, direction, if pane.descending { [16.0,48.0] } else { [0.0,48.0] });
            pattern_toolbar(draw, screen, direction+1, [32.0,64.0]);
            pattern_toolbar(draw, screen, direction+2, [if handheld && !crafting {if pane.compact{0.}else{16.}}else{(pane.pattern_rows.saturating_sub(2) as f32)*16.0},208.0]);
            if crafting && !handheld {tab(draw,resource_box(screen),resource_icon(pane.resource_filter));}
            return;
        }
        tab(draw, [x-18.,y+113.,18.,18.],[32.,64.]);
        tab(draw, sort_box(screen), sort_icon);
        tab(draw, direction_box(screen), if pane.descending { [16.0, 48.0] } else { [0.0, 48.0] });
        tab(draw, size_box(screen), if pane.compact { [0.0, 208.0] } else { [16.0, 208.0] });
        tab(draw, filter_box(screen), [match pane.filter { StockFilter::All => 32.0, StockFilter::Stored => 0.0, StockFilter::Craftable => 48.0 }, 16.0]);
        tab(draw,resource_box(screen),resource_icon(pane.resource_filter));
    }

    pub(crate) fn foreground(&self, host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &ScreenView<'_>) {
        if !is_terminal(screen) { return }
        let mut state = self.0.lock().unwrap();
        let ClientState { view: Some(view), pane: Some(pane), .. } = &mut *state else { return };
        if let Some(amount) = &mut pane.amount { amount.draw(host, draw, screen); return; }
        let [x, y] = origin(screen);
        if view.results > 0 && !full_toolbar(screen) && !is_crafting(screen) {
            let count = view.results.to_string();
            let width = draw.text_width(&count);
            draw.text(&count, [x + 190.0 - width, y + 6.0], ink(), false);
        }
        let notice = match view.status {
            Status::Unlinked => Some(("chat.ae2.DeviceNotLinked","Device is not linked")),
            Status::OutOfRange => Some(("chat.ae2.OutOfRange","Wireless out of range")),
            Status::Battery => Some(("gui.ae2.OutOfPower","Out of power")),
            Status::NoPower => Some(("gui.ae2.horizon.no_power", "ME network has no power")),
            Status::NoChannel => Some(("gui.ae2.horizon.no_channel", "ME terminal has no channel")),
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
            let (ink, background) = if matches!(view.status, Status::NoPower | Status::NoChannel | Status::Battery | Status::OutOfRange) {
                (warning(), if dark(){0xff48292f}else{0xfff2d6d6})
            } else {
                (ink(), if dark(){0xff242a3b}else{0xffe1e2e7})
            };
            let top = y + 17.0 + row_height(screen) / 2.0 - 7.0;
            draw.fill([label_x - 5.0, top, width + 10.0, 15.0], background);
            draw.text(&message, [label_x, top + 4.0], ink, false);
        }
        for count in &view.counts {
            let slot = usize::from(count.slot);
            if slot >= rows(screen)*COLUMNS { continue; }
            let left = x+8.0+(slot%COLUMNS) as f32*18.0;
            let top = y+18.0+(slot/COLUMNS) as f32*18.0;
            if count.fluid && let Some(menu)=host.screen_menu() && let Some(stack)=menu.slot(host,slot).flatten() && let Some((key,_))=crate::storage::displayed_fluid(&stack){draw.fill([left,top,16.0,16.0],if dark(){0xff303443}else{0xffaaadbf});draw.fluid(key.id(),[left,top],16.0);}
            let craftable = view.craftable.iter().any(|entry| usize::from(entry.slot)==slot);
            if count.remote_only {stock_label(draw,"R",[left-11.,top-11.]);}
            if craftable && (view.filter == StockFilter::Craftable || count.amount == 0) {
                stock_label(draw,"+",[left,top]);
            } else if count.amount > 0 {
                let label=if count.fluid {crate::core::KeyType::Fluids.format_amount(count.amount,crate::core::AmountFormat::Slot)} else {short_count(count.amount)};
                stock_label(draw,&label,[left,top]);
                if craftable && !count.remote_only { stock_label(draw,"+",[left-11.0,top-11.0]); }
            }
        }
        // Outline only the slot under the pointer so fluid icons and quantities
        // remain readable. The gaps between slots belong to the frame.
        if pane.page.is_none() && view.status == Status::Ready && let Some(slot) = stock_slot(screen) {
            let left = x + 8.0 + (slot % COLUMNS) as f32 * 18.0;
            let top = y + 18.0 + (slot / COLUMNS) as f32 * 18.0;
            let edge = 0xff9692cc;
            draw.fill([left - 1.0, top - 1.0, 18.0, 1.0], edge);
            draw.fill([left - 1.0, top + 16.0, 18.0, 1.0], edge);
            draw.fill([left - 1.0, top, 1.0, 16.0], edge);
            draw.fill([left + 16.0, top, 1.0, 16.0], edge);
        }
        if is_pattern(screen) { pattern_terminal::foreground(host, draw, screen, view); }
        if is_crafting(screen) {
            for (to_player, icon, label, fallback) in [
                (false, [224.0,192.0], "gui.ae2.horizon.clear_to_network", "Return crafting grid to ME storage"),
                (true, [232.0,192.0], "gui.ae2.horizon.clear_to_inventory", "Return crafting grid to your inventory"),
            ] {
                let rect = clear_button(screen, to_player);
                let hovered = contains(rect, screen.mouse);
                draw.sprite(STATES,[icon[0],icon[1],8.0,8.0],rect,None);
                if hovered {
                    let message = translated(host, label, fallback);
                    let [mx, my] = screen.mouse;
                    draw.fill([mx + 3.0, my - 14.0, draw.text_width(&message) + 8.0, 14.0], 0xf0100010);
                    draw.text(&message, [mx + 7.0, my - 11.0], WHITE, true);
                }
            }
        }
        let tooltip = if view.active_filters>0 && contains([x+197.,y+if screen.menu.is_some_and(crate::wireless::has_energy_panel){50.}else{4.},19.,19.],screen.mouse) {
            Some(page_text(host,"view_filters"))
        } else if !full_toolbar(screen) && !is_crafting(screen) && contains([x-18.,y+113.,18.,18.],screen.mouse) {
            Some(page_text(host,"terminal_settings"))
        } else if (is_wireless(screen)||is_crafting(screen)) && contains(jobs_button(x,y),screen.mouse) {
            Some(page_text(host,"pattern_jobs").replace("%s",&view.pattern_jobs.to_string()))
        } else if is_portable(screen) && contains(toolbar_box(screen,0),screen.mouse) {
            Some(page_text(host, "portable_help"))
        } else if is_wireless(screen) && contains(toolbar_box(screen,0),screen.mouse) {
            Some(translated(host,"gui.ae2.horizon.wireless_help","Link at a Wireless Access Point. Use Energy Cards to expand capacity."))
        } else if (is_pattern(screen)||is_crafting(screen)) && contains(toolbar_box(screen, 0), screen.mouse) {
            Some(page_text(host,"terminal_help"))
        } else if contains(resource_box(screen),screen.mouse){
            Some(match pane.resource_filter{1=>translated(host,"gui.ae2.horizon.resources_items","Items"),2=>translated(host,"gui.ae2.horizon.resources_fluids","Fluids"),_=>translated(host,"gui.ae2.horizon.resources_all","Items and fluids")})
        } else if (full_toolbar(screen)||is_crafting(screen)) && contains(toolbar_box(screen, if full_toolbar(screen){5}else{4}), screen.mouse) {
            Some(page_text(host,"terminal_settings"))
        } else if contains(sort_box(screen), screen.mouse) {
            let (key, fallback) = match pane.order {
                Order::Name => ("gui.ae2.horizon.by_name", "name"),
                Order::Amount => ("gui.ae2.horizon.by_amount", "amount"),
                Order::Mod => ("gui.ae2.horizon.by_mod", "mod"),
            };
            let sort = translated(host, key, fallback);
            Some(translated(host, "gui.ae2.horizon.sort", "Sort by %s").replace("%s", &sort))
        } else if contains(direction_box(screen), screen.mouse) {
            Some(if pane.descending {
                translated(host, "gui.ae2.horizon.descending", "Descending")
            } else {
                translated(host, "gui.ae2.horizon.ascending", "Ascending")
            })
        } else if contains(size_box(screen), screen.mouse) {
            Some(translated(host, "gui.ae2.horizon.terminal_height", "Change terminal height"))
        } else if contains(filter_box(screen), screen.mouse) {
            let (key, label) = match pane.filter {
                StockFilter::All => ("gui.ae2.horizon.show_all", "Show stored and craftable"),
                StockFilter::Stored => ("gui.ae2.horizon.show_stored", "Show stored items"),
                StockFilter::Craftable => ("gui.ae2.horizon.show_craftable", "Show craftable items"),
            };
            Some(translated(host, key, label))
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
        if pane.page.is_some() {
            if event.button==0 {pane.click_page(host,screen);}
            return Flow::Cancel;
        }
        if let Some(amount) = &mut pane.amount {
            if amount.order.is_some() {
                let [x,y] = plan_origin(screen);
                if event.button == 0 {
                    if contains([x+6.0,y+181.0,50.0,20.0],screen.mouse) { pane.amount = None; }
                    else if contains([x+162.0,y+181.0,50.0,20.0],screen.mouse) && amount.start(host) { pane.amount = None; }
                    else if contains([x+19.0,y+138.0,180.0,20.0],screen.mouse) && let Some(plan) = &amount.plan { amount.cpu = (amount.cpu+1)%(plan.cpus.len()+1); }
                    else if contains([x+218.0,y+19.0,12.0,114.0],screen.mouse) {
                        amount.plan_scrolling = true;
                        amount.scroll_plan(screen);
                    }
                }
                return Flow::Cancel;
            }
            let [x, y] = amount_origin(screen);
            if event.button == 0 {
                if contains([x + 152.0, y - 5.0, 20.0, 20.0], screen.mouse) { pane.amount = None; }
                else if contains([x + 120.0, y + 51.0, 38.0, 20.0], screen.mouse) {
                    if let Some(view) = view { amount.next(host, view.window); }
                } else if let Some((_, _, delta)) = amount_buttons(screen).into_iter().find(|(rect, _, _)| contains(*rect, screen.mouse)) {
                    amount.adjust(delta);
                } else { amount.widgets.mouse_pressed(host, screen.mouse, event.button, event.modifiers); }
            }
            return Flow::Cancel;
        }
        if !full_toolbar(screen) && !is_crafting(screen) && contains([position[0]-18.,position[1]+113.,18.,18.],screen.mouse) {
            if event.button==0 {pane.page=Some(Page::Settings);pane.widgets.set_focus(host,None);}
            return Flow::Cancel;
        }
        if full_toolbar(screen)||is_crafting(screen) {
            let [x,y]=position;
            let page=if contains(toolbar_box(screen,0),screen.mouse) {Some(Page::Help)}
                else if contains(toolbar_box(screen,if full_toolbar(screen){5}else{4}),screen.mouse) {Some(Page::Settings)}
                else if !is_portable(screen) && contains(jobs_button(x,y),screen.mouse) {Some(Page::Jobs)}
                else {None};
            if page.is_some() {
                if event.button==0 {
                    pane.page=page;
                    pane.job_row=0;
                    pane.widgets.set_focus(host,None);
                }
                return Flow::Cancel;
            }
        }
        if contains(resource_box(screen),screen.mouse){if event.button==0{pane.resource_filter=(pane.resource_filter+1)%3;pane.change(host,true);}return Flow::Cancel;}
        if is_pattern(screen) && let Some(view) = view.as_ref() {
            if pattern_terminal::scroll_over(screen, view) {
                if event.button == 0 {
                    pane.pattern_drag = true;
                    let row = pattern_terminal::mouse_row(screen, view);
                    pane.pattern_scroll = Some(row);
                    terminal_view::send_pattern_action(host, view, row, -1, 0);
                }
                pane.pattern_intercepted = true;
                return Flow::Cancel;
            }
            if let Some(slot) = pattern_terminal::control(screen, view) {
                if matches!(event.button, 0 | 1 | 2) {
                    pane.widgets.set_focus(host, None);
                    terminal_view::send_pattern_action(host, view, view.pattern_row, slot as i16, event.button as u8);
                }
                pane.pattern_intercepted = true;
                return Flow::Cancel;
            }

        }
        if is_crafting(screen) {

            for to_player in [false, true] {
                if contains(clear_button(screen, to_player), screen.mouse) {
                    if let Some(view) = view && event.button == 0 {
                        terminal_view::send_clear(host, terminal_view::ClearGrid { window: view.window, to_player });
                    }
                    return Flow::Cancel;
                }
            }
        }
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
        if contains(sort_box(screen), screen.mouse) {
            if event.button == 0 {
                pane.order = pane.order.next();
                pane.change(host, true);
            }
            return Flow::Cancel;
        }
        if contains(direction_box(screen), screen.mouse) {
            if event.button == 0 {
                pane.descending = !pane.descending;
                pane.change(host, true);
            }
            return Flow::Cancel;
        }
        if contains(size_box(screen), screen.mouse) {
            if event.button == 0 {
                if is_pattern(screen) || is_crafting(screen) {
                    let next = pane.pattern_rows + 1;
                    pane.pattern_rows = if next > 4 || screen.rect[1] < 9.0 { 2 } else { next };
                } else { pane.compact = !pane.compact; }
                pane.change(host, true);
            }
            return Flow::Cancel;
        }
        if contains(filter_box(screen), screen.mouse) {
            if event.button == 0 { pane.filter = pane.filter.next(); pane.change(host, true); }
            return Flow::Cancel;
        }
        if contains(scroll_bar(screen), screen.mouse) {
            if let Some(view) = view && event.button == 0 {
                pane.scrolling = true;
                pane.scroll_to(host, screen, view);
            }
            return Flow::Cancel;
        }
        let [x, y] = position;
        if view.as_ref().is_some_and(|view| view.sequence < pane.layout_sequence)
            && contains([x + 7.0, y + 17.0, 162.0, row_height(screen)], screen.mouse)
        {
            return Flow::Cancel;
        }
        if let Some(view) = view.as_ref() && let Some(slot) = stock_slot(screen) {
            let left_craft = event.button == 0 && event.modifiers & 1 == 0
                && (view.filter == StockFilter::Craftable || view.counts.iter().any(|count| usize::from(count.slot)==slot && count.amount==0));
            let pick = mouse_key(event.button).is_some_and(|key| pick_binding(host, &key));
            if (left_craft || pick) && open_amount(host, screen, pane, view, slot) { return Flow::Cancel; }
        }
        Flow::Continue
    }

    pub(crate) fn drag(&self, host: &dyn ClientHost, event: &ScreenMouseDraggedPreEvent<'_>) -> Flow {
        if !is_terminal(event.screen) { return Flow::Continue }
        let mut state = self.0.lock().unwrap();
        let ClientState { pane: Some(pane), view, .. } = &mut *state else { return Flow::Continue };
        if pane.page.is_some(){return Flow::Cancel;}
        if let Some(amount) = &mut pane.amount {
            if amount.plan_scrolling { amount.scroll_plan(event.screen); }
            else if amount.order.is_none() { amount.widgets.mouse_dragged(host,event.screen.mouse,event.button); }
            return Flow::Cancel;
        }
        if pane.pattern_intercepted {
            if pane.pattern_drag && let Some(view) = view {
                let row = pattern_terminal::mouse_row(event.screen, view);
                if pane.pattern_scroll != Some(row) { pane.pattern_scroll = Some(row); terminal_view::send_pattern_action(host, view, row, -1, 0); }
            }
            return Flow::Cancel;
        }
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
        if pane.page.is_some(){return Flow::Cancel;}
        if let Some(amount) = &mut pane.amount { amount.plan_scrolling = false; amount.widgets.mouse_released(event.button); return Flow::Cancel; }
        if std::mem::take(&mut pane.pattern_intercepted) { pane.pattern_drag = false; return Flow::Cancel; }
        if std::mem::take(&mut pane.scrolling) { return Flow::Cancel }
        let result = pane.widgets.mouse_released(event.button);
        pane.edit_result(host, result)
    }

    pub(crate) fn wheel(&self, host: &dyn ClientHost, event: &ScreenMouseScrolledPreEvent<'_>) -> Flow {
        if !is_terminal(event.screen) || event.scroll[1] == 0.0 { return Flow::Continue }
        let [x, y] = origin(event.screen);
        let mut state = self.0.lock().unwrap();
        let ClientState { pane: Some(pane), view: Some(view), .. } = &mut *state else { return Flow::Continue };
        if let Some(page)=pane.page {
            if page==Page::Jobs {
                pane.job_row=if event.scroll[1]>0. {pane.job_row.saturating_sub(1)}
                    else {(pane.job_row+1).min(view.jobs.len().saturating_sub(6))};
            }
            return Flow::Cancel;
        }
        if let Some(amount) = &mut pane.amount {
            if let Some(plan) = &amount.plan {
                let range = plan.entries.len().div_ceil(3).saturating_sub(5);
                amount.plan_row = (amount.plan_row as i32 + if event.scroll[1] > 0.0 {-1}else{1}).clamp(0,range as i32) as usize;
            }
            return Flow::Cancel;
        }
        if is_pattern(event.screen) && pattern_terminal::panel_over(event.screen, view) {
            let row = (i32::from(pane.pattern_scroll.unwrap_or(view.pattern_row)) + if event.scroll[1] > 0.0 { -1 } else { 1 }).clamp(0, i32::from(view.pattern_max_row)) as u16;
            pane.pattern_scroll = Some(row);
            terminal_view::send_pattern_action(host, view, row, -1, 0);
            return Flow::Cancel;
        }
        if !contains([x, y + 17.0, 195.0, row_height(event.screen)], event.screen.mouse) { return Flow::Continue }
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
        let ClientState { pane: Some(pane), view, .. } = &mut *state else { return Flow::Continue };
        if pane.page.is_some(){
            if event.key=="key.keyboard.escape" {pane.page=None;}
            return Flow::Cancel;
        }
        if let Some(amount) = &mut pane.amount {
            match event.key {
                "key.keyboard.escape" => pane.amount = None,
                "key.keyboard.enter" | "key.keyboard.keypad.enter" => {
                    if amount.order.is_some() {
                        if amount.start(host) { pane.amount = None; }
                    } else if let Some(view) = view { amount.next(host, view.window); }
                }
                _ if amount.order.is_none() => { amount.widgets.key_pressed(host, event.key, event.modifiers); amount.invalid = false; }
                _ => {}
            }
            return Flow::Cancel;
        }
        let focused = pane.widgets.focused() == Some(pane.search);
        if !focused && !event.repeat && pick_binding(host,event.key) && is_pattern(event.screen) && let Some(view)=view.as_ref() && let Some(slot)=pattern_terminal::control(event.screen,view){terminal_view::send_pattern_action(host,view,view.pattern_row,slot as i16,2);return Flow::Cancel;}
        if !focused && !event.repeat && pick_binding(host, event.key)
            && let Some(view) = view.as_ref() && let Some(slot) = stock_slot(event.screen)
            && view.sequence >= pane.layout_sequence && open_amount(host,event.screen,pane,view,slot) {
            return Flow::Cancel;
        }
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
        if pane.page.is_some(){return Flow::Cancel;}
        if let Some(amount) = &mut pane.amount { if amount.order.is_none() { amount.widgets.char_typed(host, event.c); amount.invalid = false; } return Flow::Cancel; }
        let result = pane.widgets.char_typed(host, event.c);
        pane.edit_result(host, result)
    }
}

// Horizon Infinity: keep the 3,000-entry upstream limit, but never translate
// the entire registry in a single WASM hook. The cache is per client and is
// discarded with its item keys on resource reload.
#[derive(Default)]
struct Catalog {
    pending: Option<std::vec::IntoIter<ItemKey>>,
    partial: Vec<CatalogEntry>,
    ready: Option<Vec<CatalogEntry>>,
}

impl Catalog {
    fn advance(&mut self, host: &dyn ClientHost) -> bool {
        if self.ready.is_some() { return false; }
        let start = host.millis();
        let keys = self.pending.get_or_insert_with(|| {
            host.item_keys().into_iter().take(CATALOG_LIMIT.min(3000)).collect::<Vec<_>>().into_iter()
        });
        for _ in 0..48 {
            let Some(key) = keys.next() else { break };
            if let Some(entry) = catalog_entry(host, key) {
                self.partial.push(entry);
            }
            if host.millis().saturating_sub(start) >= 4 { break; }
        }
        if !keys.as_slice().is_empty() { return false; }
        self.pending = None;
        let mut entries = std::mem::take(&mut self.partial);
        entries.sort_unstable_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
        self.ready = Some(entries);
        true
    }
}

fn catalog_entry(host: &dyn ClientHost, key: ItemKey) -> Option<CatalogEntry> {
    let item = key.id(host);
    let id = terminal_view::item_registry_id(host, &item)?;
    let stack = ItemStack::new(key, 1)?;
    let name = terminal_view::display_component(host, &stack)
        .and_then(|text| host.text_string(&text).ok())
        .unwrap_or_else(|| terminal_view::default_name(&item, |key| host.translate(key)));
    Some(CatalogEntry { id, name: name.to_lowercase() })
}

fn is_portable(screen: &ScreenView<'_>) -> bool { screen.menu.is_some_and(crate::portable::is_menu) }
fn is_wireless(screen: &ScreenView<'_>) -> bool { screen.menu.is_some_and(crate::wireless::is_menu) }
fn full_toolbar(screen: &ScreenView<'_>) -> bool {
    is_pattern(screen) || screen.menu.is_some_and(crate::wireless::has_energy_panel)
}
pub(crate) fn is_terminal(screen: &ScreenView<'_>) -> bool {
    is_crafting(screen) || full_toolbar(screen)
        || matches!(screen.menu, Some("minecraft:generic_9x6" | "minecraft:generic_9x3"))
        && screen.title.is_some_and(|title| matches!(&title.content, TextContent::Translatable { key, .. } if key == TITLE))
}

fn is_crafting(screen: &ScreenView<'_>) -> bool { screen.menu.is_some_and(crate::wireless::is_crafting) || matches!(screen.menu, Some(crafting_terminal::BLOCK | crafting_terminal::COMPACT | crafting_terminal::TALL)) }
fn is_pattern(screen: &ScreenView<'_>) -> bool { matches!(screen.menu, Some(pattern_terminal::BLOCK | pattern_terminal::COMPACT | pattern_terminal::TALL)) }
fn compact(screen: &ScreenView<'_>) -> bool { matches!(screen.menu, Some("minecraft:generic_9x3" | crate::wireless::BASIC_SMALL | crate::portable::MENU_SMALL | crate::wireless::CRAFT_SMALL | crafting_terminal::COMPACT | crate::pattern_terminal::COMPACT)) }

// Share the visible and interactive bounds. Very tall menus may have
// less than five logical pixels above their panel at large GUI scales.
pub(crate) fn jobs_button(x: f32, y: f32) -> [f32; 4] {
    [x + 171.0, (y - 5.0).max(0.0), 20.0, 20.0]
}

#[test]
fn jobs_button_stays_on_screen_when_the_terminal_fills_the_height() {
    assert_eq!(jobs_button(62.0, 3.0), [233.0, 0.0, 20.0, 20.0]);
    assert_eq!(jobs_button(62.0, 25.0), [233.0, 20.0, 20.0, 20.0]);
}

fn origin(screen: &ScreenView<'_>) -> [f32; 2] {
    [screen.rect[0], screen.rect[1]]
}

fn search_box([x, y]: [f32; 2]) -> [f32; 4] { [x + 80.0, y + 4.0, 89.0, 12.0] }
fn search_text_box(origin: [f32; 2]) -> [f32; 4] {
    let [x, y, width, height] = search_box(origin);
    [x + 3.0, y + 2.0, width - 6.0, height - 2.0]
}
fn rows(screen: &ScreenView<'_>) -> usize {
    match screen.menu {
        Some(crafting_terminal::BLOCK | crate::wireless::CRAFT | crate::wireless::BASIC_SMALL | crate::portable::MENU_SMALL) => 3,
        Some(crafting_terminal::TALL | crate::wireless::CRAFT_TALL) => 4,
        Some(pattern_terminal::BLOCK) => pattern_terminal::ROWS,
        Some(pattern_terminal::TALL) => 4,
        Some(crafting_terminal::COMPACT | crate::pattern_terminal::COMPACT | crate::wireless::CRAFT_SMALL) => 2,
        Some("minecraft:generic_9x3") => 3,
        _ => usize::from(ROWS),
    }
}

fn stock_slot(screen: &ScreenView<'_>) -> Option<usize> {
    let [x,y] = origin(screen);
    let dx = screen.mouse[0] - (x + 8.0);
    let dy = screen.mouse[1] - (y + 18.0);
    if !(0.0..COLUMNS as f32 * 18.0).contains(&dx) || !(0.0..row_height(screen)).contains(&dy) {
        return None;
    }
    (dx % 18.0 < 16.0 && dy % 18.0 < 16.0)
        .then(|| (dy / 18.0) as usize * COLUMNS + (dx / 18.0) as usize)
}

fn mouse_key(button: i32) -> Option<String> {
    match button {
        0 => Some("key.mouse.left".to_owned()),
        1 => Some("key.mouse.right".to_owned()),
        2 => Some("key.mouse.middle".to_owned()),
        3..=7 => Some(format!("key.mouse.{}",button+1)),
        _ => None,
    }
}

fn pick_binding(host: &dyn ClientHost, key: &str) -> bool {
    host.all_keybinds().into_iter().find(|binding| binding.owner.is_empty() && binding.id == "key.pickItem")
        .map_or(key == "key.mouse.middle", |binding| binding.key == key)
}

fn open_amount(host: &dyn ClientHost, screen: &ScreenView<'_>, pane: &mut Pane, view: &View, slot: usize) -> bool {
    let Some(target) = view.craftable.iter().find(|entry| usize::from(entry.slot)==slot).copied() else { return false; };
    let Some(menu) = host.screen_menu() else { return false; };
    if menu.carried(host).flatten().is_some() { return false; }
    let Some(stack) = menu.slot(host,slot).flatten() else { return false; };
    pane.widgets.set_focus(host,None);
    pane.amount = Some(AmountDialog::new(host,screen,stack.item(),target,crate::storage::displayed_fluid(&stack).map(|(key,_)|key.id().to_owned())));
    true
}
fn row_height(screen: &ScreenView<'_>) -> f32 { rows(screen) as f32 * 18.0 }
fn scroll_bar(screen: &ScreenView<'_>) -> [f32; 4] {
    let [x, y] = origin(screen);
    [x + 175.0, y + 18.0, 13.0, row_height(screen) - 1.0]
}
fn toolbar_box(screen: &ScreenView<'_>, index: usize) -> [f32; 4] {
    let [x,y] = origin(screen);
    [x-18.0,y+2.0+index as f32*22.0,18.0,20.0]
}
fn pattern_toolbar(draw: &mut dyn DrawContext, screen: &ScreenView<'_>, index: usize, uv: [f32; 2]) {
    let rect = toolbar_box(screen,index);
    let u = if contains(rect,screen.mouse) { 212.0 } else { 176.0 };
    draw.sprite(STATES,[u,128.0,18.0,20.0],rect,None);
    draw.sprite(STATES,[uv[0],uv[1],16.0,16.0],[rect[0]+1.0,rect[1]+2.0,16.0,16.0],None);
}
fn sort_box(screen: &ScreenView<'_>) -> [f32; 4] { let [x,y]=origin(screen); if full_toolbar(screen)||is_crafting(screen) { toolbar_box(screen,1) } else { [x-18.0,y+17.0,18.0,18.0] } }
fn direction_box(screen: &ScreenView<'_>) -> [f32; 4] { let [x,y]=origin(screen); if full_toolbar(screen) { toolbar_box(screen,4) } else if is_crafting(screen) { toolbar_box(screen,3) } else { [x-18.0,y+36.0,18.0,18.0] } }
fn size_box(screen: &ScreenView<'_>) -> [f32; 4] { let [x,y]=origin(screen); if full_toolbar(screen) { toolbar_box(screen,6) } else if is_crafting(screen) { toolbar_box(screen,5) } else { [x-18.0,y+55.0,18.0,18.0] } }
fn resource_icon(filter:u8)->[f32;2]{match filter{1=>[128.0,16.0],2=>[144.0,16.0],_=>[160.0,16.0]}}
fn resource_box(screen:&ScreenView<'_>)->[f32;4]{
    if full_toolbar(screen){toolbar_box(screen,3)}else if is_crafting(screen){toolbar_box(screen,6)}else{let [x,y]=origin(screen);[x-18.0,y+94.0,18.0,18.0]}
}
fn filter_box(screen: &ScreenView<'_>) -> [f32; 4] { let [x,y]=origin(screen); if full_toolbar(screen)||is_crafting(screen) { toolbar_box(screen,2) } else { [x-18.0,y+74.0,18.0,18.0] } }
fn clear_button(screen: &ScreenView<'_>, to_player: bool) -> [f32; 4] {
    let [x, y] = origin(screen);
    [x + if to_player { 91.0 } else { 81.0 }, y + screen.rect[3] - 159.0, 8.0, 8.0]
}

fn amount_origin(screen: &ScreenView<'_>) -> [f32; 2] {
    [screen.rect[0] + (screen.rect[2] - 176.0) / 2.0, screen.rect[1] + (screen.rect[3] - 107.0) / 2.0]
}

fn plan_origin(screen: &ScreenView<'_>) -> [f32;2] {
    [screen.rect[0]+(screen.rect[2]-238.0)/2.0,screen.rect[1]+(screen.rect[3]-206.0)/2.0]
}

pub(crate) fn modal_icon(draw: &mut dyn DrawContext,[x,y]:[f32;2],[u,v]:[f32;2]) {
    tile(draw,STATES,[160.0,192.0,20.0,20.0],[x,y]);
    tile(draw,STATES,[u,v,16.0,16.0],[x+2.0,y+2.0]);
}

fn scaled_text(draw: &mut dyn DrawContext,text:&str,[x,y]:[f32;2],scale:f32,color:u32,shadow:bool) {
    let _ = draw.gui_paint(&[GuiDraw::Push(vec![PoseOp::Translate(x,y),PoseOp::Scale(scale,scale)]),
        GuiDraw::Text{text:Text::literal(text),x:0,y:0,color,shadow},GuiDraw::Pop]);
}

pub(crate) fn stock_label(draw: &mut dyn DrawContext, text: &str, [x,y]: [f32;2]) {
    let scale=0.666;
    let left=((x+17.0-draw.text_width(text)*scale)/scale).trunc()*scale;
    let top=((y+15.0-5.0*scale)/scale).trunc()*scale;
    scaled_text(draw,text,[left,top],scale,0xffffffff,true);
}

fn amount_buttons(screen: &ScreenView<'_>) -> [([f32; 4], &'static str, i64); 8] {
    let [x, y] = amount_origin(screen);
    std::array::from_fn(|index| {
        let (text, change) = [("+1", 1), ("+10", 10), ("+100", 100), ("+1000", 1000), ("-1", -1), ("-10", -10), ("-100", -100), ("-1000", -1000)][index];
        let (left,width)=[(20.0,22.0),(48.0,28.0),(82.0,32.0),(120.0,38.0)][index%4];
        ([x + left, y + if index < 4 { 30.0 } else { 74.0 }, width, 20.0], text, change)
    })
}

pub(crate) fn dialog_button(draw: &mut dyn DrawContext, rect: [f32; 4], label: &str, mouse: [f32; 2]) {
    let [x, y, width, height] = rect;
    button_skin(draw,rect,if contains(rect,mouse){"ae2:gui/button_highlighted"}else{"ae2:gui/button"});
    let text_width = draw.text_width(label);
    draw.text(label, [x + (width - text_width) / 2.0, y + (height - 8.0) / 2.0], WHITE, true);
}

fn button_skin(draw: &mut dyn DrawContext,[x,y,w,h]:[f32;4],texture:&str) {
    draw.sprite(texture,[0.0,0.0,3.0,20.0],[x,y,3.0,h],None);
    draw.sprite(texture,[3.0,0.0,194.0,20.0],[x+3.0,y,w-6.0,h],None);
    draw.sprite(texture,[197.0,0.0,3.0,20.0],[x+w-3.0,y,3.0,h],None);
}

/// Integer expressions used by the crafting amount field. All arithmetic is checked,
/// and the input length and final quantity are bounded before a request is sent.
fn amount_expression(input: &str) -> Option<(u32, bool)> {
    fn expr(bytes: &[u8], pos: &mut usize, min_precedence: u8) -> Option<i64> {
        let mut value = if bytes.get(*pos) == Some(&b'(') {
            *pos += 1;
            let result = expr(bytes, pos, 0)?;
            if bytes.get(*pos) != Some(&b')') { return None; }
            *pos += 1;
            result
        } else {
            let start = *pos;
            while bytes.get(*pos).is_some_and(u8::is_ascii_digit) { *pos += 1; }
            std::str::from_utf8(&bytes[start..*pos]).ok()?.parse().ok()?
        };
        while let Some(&operator) = bytes.get(*pos) {
            let precedence = match operator { b'+' | b'-' => 1, b'*' | b'/' => 2, _ => break };
            if precedence < min_precedence { break; }
            *pos += 1;
            let rhs = expr(bytes, pos, precedence + 1)?;
            value = match operator { b'+' => value.checked_add(rhs)?, b'-' => value.checked_sub(rhs)?, b'*' => value.checked_mul(rhs)?, b'/' => value.checked_div(rhs)?, _ => unreachable!() };
        }
        Some(value)
    }
    if input.len() > 48 { return None; }
    let text: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    let (ensure, text) = text.strip_prefix('=').map_or((false, text.as_str()), |text| (true, text));
    let mut pos = 0;
    let amount = u32::try_from(expr(text.as_bytes(), &mut pos, 0)?).ok()?;
    (pos == text.len() && (1..=crate::autocrafting::MAX_REQUEST).contains(&amount)).then_some((amount, ensure))
}

#[cfg(test)]
#[test]
fn crafting_quantity_expressions() {
    assert_eq!(amount_expression("3*64/2"), Some((96, false)));
    assert_eq!(amount_expression("=(3+1)*8"), Some((32, true)));
    assert_eq!(amount_expression("1+2*3"), Some((7, false)));
    assert_eq!(amount_expression("=64*128"), Some((8192, true)));
    assert_eq!(amount_expression("65535"), Some((65535, false)));
    for input in ["0", "2/0", "1-3", "65536", "256*256", "1+", "(1+2", "10000000000000000000"] {
        assert_eq!(amount_expression(input), None);
    }
}

fn tab(draw: &mut dyn DrawContext, [x, y, _, _]: [f32; 4], [u, v]: [f32; 2]) {
    tile(draw, STATES, [128.0, 128.0, 16.0, 16.0], [x + 1.0, y + 1.0]);
    tile(draw, STATES, [u, v, 16.0, 16.0], [x + 1.0, y + 1.0]);
}

fn tile(draw: &mut dyn DrawContext, texture: &str, src: [f32; 4], [x, y]: [f32; 2]) {
    draw.sprite(texture, src, [x, y, src[2], src[3]], if matches!(texture, TERMINAL | "ae2:gui/ae2_crafting" | "ae2:gui/pattern") {tint()} else {None});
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

// The AE2 frame has a four-pixel bottom shadow and two-pixel side borders.
pub fn window(draw:&mut dyn DrawContext,[x,y,w,h]:[f32;4]){
    let sprite=if dark(){"ae2:gui/window_darkmode"}else{"ae2:gui/window"};
    for (u,sw,dx,dw) in [(0.,2.,x,2.),(2.,12.,x+2.,w-4.),(14.,2.,x+w-2.,2.)]{
        for (v,sh,dy,dh) in [(0.,2.,y,2.),(2.,10.,y+2.,h-6.),(12.,4.,y+h-4.,4.)]{
            draw.sprite(sprite,[u,v,sw,sh],[dx,dy,dw,dh],None);
        }
    }
}
pub fn socket(d:&mut dyn DrawContext,x:f32,y:f32,large:bool){
    let (name,size,offset)=match (large,dark()){
        (true,true)=>("ae2:gui/slot_large_darkmode",26.,5.),
        (true,false)=>("ae2:gui/slot_large",26.,5.),
        (false,true)=>("ae2:gui/slot_darkmode",18.,1.),
        (false,false)=>("ae2:gui/slot",18.,1.),
    };
    d.sprite(name,[0.,0.,size,size],[x-offset,y-offset,size,size],None);
}
pub fn inventory(d:&mut dyn DrawContext,x:f32,y:f32){
    for row in [0.,18.,36.,58.]{
        for n in 0..9{socket(d,x+n as f32*18.,y+row,false);}
    }
}
