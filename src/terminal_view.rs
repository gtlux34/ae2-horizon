use crate::{pattern_terminal::PatternTerminals, terminal::Terminals, terminal_ui::TerminalUi};
use mod_api::*;
use std::sync::Arc;

pub(crate) const TITLE: &str = "block.ae2.terminal";
pub(crate) const ROWS: u8 = 6;
pub(crate) const COLUMNS: usize = 9;
pub(crate) const SLOTS: usize = ROWS as usize * COLUMNS;
pub(crate) const SEARCH_LENGTH: usize = 80;
pub(crate) const CATALOG_LIMIT: usize = 4096;
const PACKET_LIMIT: usize = 32760;
const QUERY: &str = "ae2:terminal_query";
const VIEW: &str = "ae2:terminal_view";
const CLEAR_GRID: &str = "ae2:clear_crafting_grid";
const PATTERN_ACTION: &str = "ae2:pattern_action";
const CRAFT_ORDER: &str = "ae2:craft_order";
const CRAFT_PLAN: &str = "ae2:craft_plan";
const CRAFT_OPEN: &str = "ae2:craft_open";

#[derive(Clone, Copy, Default, PartialEq, Eq, PayloadCodec)]
pub(crate) enum Order {
    #[default]
    Name,
    Amount,
    Mod,
}

impl Order {
    pub(crate) fn next(self) -> Self {
        match self {
            Self::Name => Self::Amount,
            Self::Amount => Self::Mod,
            Self::Mod => Self::Name,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, PayloadCodec)]
pub(crate) enum StockFilter {
    #[default]
    All,
    Stored,
    Craftable,
}

impl StockFilter {
    pub(crate) fn next(self) -> Self {
        match self { Self::All => Self::Stored, Self::Stored => Self::Craftable, Self::Craftable => Self::All }
    }
}

#[derive(Default, PayloadCodec)]
pub(crate) struct Query {
    pub window: i32,
    pub sequence: i32,
    pub search: String,
    pub order: Order,
    pub descending: bool,
    pub row: i32,
    pub frozen: bool,
    pub compact: bool,
    pub pattern_rows: u8,
    pub filter: StockFilter,
    pub resource_filter:u8,
    pub pin_craftable:bool,
    pub matching_ids: Vec<i32>,
    pub localized_order: Vec<i32>,
}

pub(crate) fn changed_order(old: &Query, new: &Query) -> bool {
    old.search != new.search || old.order != new.order || old.descending != new.descending || old.row != new.row || old.filter != new.filter || old.resource_filter!=new.resource_filter || old.pin_craftable!=new.pin_craftable
}

#[derive(Clone, Copy, PayloadCodec)]
pub(crate) struct ClearGrid {
    pub window: i32,
    pub to_player: bool,
}

#[derive(Clone, PayloadCodec)]
pub(crate) struct CraftOrder {
    pub window: i32,
    pub target: Craftable,
    pub amount: u16,
    pub ensure: bool,
    pub preview: bool,
    pub request: i32,
    pub cpu: Option<CpuChoice>,
}

#[derive(Clone, Debug, PartialEq, Eq, PayloadCodec)]
pub(crate) struct CpuChoice {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub bytes: i64,
    pub coprocessors: u16,
}

impl CpuChoice {
    pub(crate) fn position(&self) -> [i32; 3] { [self.x, self.y, self.z] }
}

#[derive(Clone, Default, PayloadCodec)]
pub(crate) struct PlanEntry {
    pub item: String,
    pub fluid:bool,
    pub available: i64,
    pub craft: i64,
    pub missing: i64,
}

#[derive(Clone, Default, PayloadCodec)]
pub(crate) struct CraftPlan {
    pub window: i32,
    pub request: i32,
    pub bytes: i64,
    pub possible: bool,
    pub limited: bool,
    pub entries: Vec<PlanEntry>,
    pub cpus: Vec<CpuChoice>,
}

#[derive(Clone, Copy, PartialEq, Eq, PayloadCodec)]
pub(crate) struct Craftable {
    pub slot: u8,
    pub fingerprint: i64,
}

#[derive(Clone, PayloadCodec)]
pub(crate) struct CraftOpen {
    pub window: i32,
    pub target: Craftable,
    pub item: String,
    pub fluid:bool,
}

pub(crate) fn send_craft_open(host: &mut dyn ServerHost, player: u128, view: &View, slot: usize, key: &crate::core::AeKey) -> bool {
    let Some(target) = view.craftable.iter().find(|entry| usize::from(entry.slot) == slot && entry.fingerprint == fingerprint(key)).copied() else { return false; };
    let Some(player) = host.player(player) else { return false; };
    let open = CraftOpen { window: view.window, target, item: key.id().to_owned(),fluid:key.key_type()==crate::core::KeyType::Fluids };
    if let Ok(body) = encode_payload(&open, PACKET_LIMIT) {
        let _ = player.send_payload(host, &PayloadId(CRAFT_OPEN.into()), PayloadBytes(body));
    }
    true
}

pub(crate) fn fingerprint(key: &crate::core::AeKey) -> i64 {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut hash);
    hash.finish() as i64
}

#[derive(Clone, Copy, Default, PartialEq, Eq, PayloadCodec)]
pub(crate) enum Status {
    #[default]
    Ready,
    NoPower,
    NoCells,
    NoResults,
    NoChannel,
    Unlinked,
    Battery,
    OutOfRange,
}

#[derive(Clone, Copy, PartialEq, Eq, PayloadCodec)]
pub(crate) struct Count {
    pub slot: u8,
    pub amount: i64,
    pub fluid: bool,
    pub remote_only: bool,
}

#[derive(Clone, Default, PartialEq, Eq, PayloadCodec)]
pub(crate) struct View {
    pub window: i32,
    pub sequence: i32,
    pub row: i32,
    pub last_row: i32,
    pub results: i32,
    pub active_filters: u8,
    pub status: Status,
    pub filter: StockFilter,
    pub counts: Vec<Count>,
    pub craftable: Vec<Craftable>,
    pub pattern_mode: u8,
    pub substitutions:u8,
    pub pattern_row: u16,
    pub pattern_max_row: u16,
    pub stone_selection: i32,
    pub pattern_jobs: u16,
    pub cpus: u16,
    pub jobs: Vec<JobLine>,
}

#[derive(Clone, PartialEq, Eq, PayloadCodec)]
pub(crate) struct JobLine {
    pub cpu: u16,
    pub output: String,
    pub remaining: i64,
    pub paused: bool,
    pub waiting: bool,
}

pub(crate) fn register(
    registrar: &mut dyn Registrar,
    terminals: Arc<Terminals>,
    patterns: Arc<PatternTerminals>,
    ui: Arc<TerminalUi>,
) {
    registrar.payload_handlers().registrar("1").optional()
        .play_to_server(PayloadId(CLEAR_GRID.into()), Arc::new(ClearHandler(terminals.clone())))
        .play_to_server(PayloadId(CRAFT_ORDER.into()), Arc::new(CraftHandler(terminals.clone(), patterns.clone())))
        .play_to_server(PayloadId(PATTERN_ACTION.into()), Arc::new(PatternHandler(patterns.clone())))
        .play_to_server(PayloadId(QUERY.into()), Arc::new(QueryHandler(terminals, patterns)))
        .play_to_client(PayloadId(CRAFT_PLAN.into()), Some(Arc::new(PlanHandler(ui.clone()))))
        .play_to_client(PayloadId(CRAFT_OPEN.into()), Some(Arc::new(OpenHandler(ui.clone()))))
        .play_to_client(PayloadId(VIEW.into()), Some(Arc::new(ViewHandler(ui))));
}

struct OpenHandler(Arc<TerminalUi>);
impl IPayloadHandler for OpenHandler {
    fn handle(&self, body: PayloadBytes, _: &mut dyn IPayloadContext) -> Result<(), PayloadHandleError> {
        if let Ok(open) = decode_payload::<CraftOpen>(&body.0) { self.0.receive_open(open); }
        Ok(())
    }
}

pub(crate) fn send_plan(host: &mut dyn ServerHost, uuid: u128, plan: &CraftPlan) {
    if let Some(player) = host.player(uuid) && let Ok(body) = encode_payload(plan, PACKET_LIMIT) {
        let _ = player.send_payload(host, &PayloadId(CRAFT_PLAN.into()), PayloadBytes(body));
    }
}

struct PlanHandler(Arc<TerminalUi>);
impl IPayloadHandler for PlanHandler {
    fn handle(&self, body: PayloadBytes, _: &mut dyn IPayloadContext) -> Result<(), PayloadHandleError> {
        if let Ok(plan) = decode_payload::<CraftPlan>(&body.0) { self.0.receive_plan(plan); }
        Ok(())
    }
}

pub(crate) fn send_order(host: &dyn ClientHost, order: &CraftOrder) -> bool {
    encode_payload(order, PACKET_LIMIT).ok().is_some_and(|body| {
        host.queue_payload_to_server(&PayloadId(CRAFT_ORDER.into()), PayloadBytes(body)).is_ok()
    })
}

pub(crate) fn send_clear(host: &dyn ClientHost, clear: ClearGrid) -> bool {
    encode_payload(&clear, 16).ok().is_some_and(|body| {
        host.queue_payload_to_server(&PayloadId(CLEAR_GRID.into()), PayloadBytes(body)).is_ok()
    })
}

pub(crate) fn send_query(host: &mut dyn ClientHost, query: &Query) -> bool {
    encode_payload(query, PACKET_LIMIT).ok().is_some_and(|body| {
        host.send_payload_to_server(&PayloadId(QUERY.into()), PayloadBytes(body)).is_ok()
    })
}

pub(crate) fn send_view(host: &mut dyn ServerHost, uuid: u128, view: &View) {
    let Some(player) = host.player(uuid) else { return };
    if let Ok(body) = encode_payload(view, PACKET_LIMIT) {
        let _ = player.send_payload(host, &PayloadId(VIEW.into()), PayloadBytes(body));
    }
}

#[derive(Clone, Copy, PayloadCodec)]
pub(crate) struct PatternAction {
    pub window: i32,
    pub mode: u8,
    pub row: u16,
    pub slot: i16,
    pub button: u8,
}

pub(crate) fn send_pattern_action(host: &dyn ClientHost, view: &View, row: u16, slot: i16, button: u8) {
    let action = PatternAction { window: view.window, mode: view.pattern_mode, row, slot, button };
    if let Ok(body) = encode_payload(&action, 32) {
        let _ = host.queue_payload_to_server(&PayloadId(PATTERN_ACTION.into()), PayloadBytes(body));
    }
}

struct PatternHandler(Arc<PatternTerminals>);
impl IPayloadHandler for PatternHandler {
    fn handle(&self, body: PayloadBytes, context: &mut dyn IPayloadContext) -> Result<(), PayloadHandleError> {
        if let (Ok(action), Ok(player)) = (decode_payload::<PatternAction>(&body.0), context.player()) {
            self.0.queue_action(player.uuid(), action);
        }
        Ok(())
    }
}

struct QueryHandler(Arc<Terminals>, Arc<PatternTerminals>);

struct ClearHandler(Arc<Terminals>);
struct CraftHandler(Arc<Terminals>, Arc<PatternTerminals>);

impl IPayloadHandler for CraftHandler {
    fn handle(&self, body: PayloadBytes, context: &mut dyn IPayloadContext) -> Result<(), PayloadHandleError> {
        if let (Ok(order), Ok(player)) = (decode_payload::<CraftOrder>(&body.0), context.player())
            && (1..=crate::autocrafting::MAX_REQUEST).contains(&u32::from(order.amount)) {
            if let Some(order) = self.1.queue_order(player.uuid(), order) { self.0.queue_order(player.uuid(), order); }
        }
        Ok(())
    }
}

impl IPayloadHandler for ClearHandler {
    fn handle(&self, body: PayloadBytes, context: &mut dyn IPayloadContext) -> Result<(), PayloadHandleError> {
        if let (Ok(clear), Ok(player)) = (decode_payload::<ClearGrid>(&body.0), context.player()) {
            self.0.queue_clear(player.uuid(), clear);
        }
        Ok(())
    }
}

impl IPayloadHandler for QueryHandler {
    fn handle(&self, body: PayloadBytes, context: &mut dyn IPayloadContext) -> Result<(), PayloadHandleError> {
        let Ok(query) = decode_payload::<Query>(&body.0) else { return Ok(()) };
        let Ok(player) = context.player() else { return Ok(()) };
        if query.search.encode_utf16().count() <= SEARCH_LENGTH
            && let Some(query) = self.1.queue_query(player.uuid(), query) {
            self.0.queue_query(player.uuid(), query);
        }
        Ok(())
    }
}

struct ViewHandler(Arc<TerminalUi>);

impl IPayloadHandler for ViewHandler {
    fn handle(&self, body: PayloadBytes, _: &mut dyn IPayloadContext) -> Result<(), PayloadHandleError> {
        if let Ok(view) = decode_payload::<View>(&body.0) {
            self.0.receive(view);
        }
        Ok(())
    }
}

pub(crate) fn item_registry_id(host: &dyn Host, name: &str) -> Option<i32> {
    host.registry_protocol_id(&Identifier::parse("minecraft:item").ok()?, &Identifier::parse(name).ok()?)
}

pub(crate) fn namespace(id: &str) -> &str {
    id.split_once(':').map_or("", |(namespace, _)| namespace)
}

pub(crate) fn display_component(host: &dyn Host, stack: &ItemStack) -> Option<Text> {
    stack.display_name(host).or_else(|| {
        let component = ComponentId::new("minecraft:item_name")?;
        let value = ItemResource::of(stack).value(host, &component)?;
        host.text_from_nbt(&value).ok().flatten()
    })
}

pub(crate) fn default_name(id: &str, mut translate: impl FnMut(&str) -> Option<String>) -> String {
    let (namespace, path) = id.split_once(':').unwrap_or(("minecraft", id));
    let key = path.replace('/', ".");
    translate(&format!("item.{namespace}.{key}"))
        .or_else(|| translate(&format!("block.{namespace}.{key}")))
        .unwrap_or_else(|| path.replace(['_', '/'], " "))
}
