use crate::{terminal::Terminals, terminal_ui::TerminalUi};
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

#[derive(Default, PayloadCodec)]
pub(crate) struct Query {
    pub window: i32,
    pub sequence: i32,
    pub search: String,
    pub order: Order,
    pub descending: bool,
    pub row: i32,
    pub matching_ids: Vec<i32>,
    pub localized_order: Vec<i32>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, PayloadCodec)]
pub(crate) enum Status {
    #[default]
    Ready,
    NoPower,
    NoCells,
    NoResults,
}

#[derive(Clone, Copy, PayloadCodec)]
pub(crate) struct Count {
    pub slot: u8,
    pub amount: i64,
}

#[derive(Clone, Default, PayloadCodec)]
pub(crate) struct View {
    pub window: i32,
    pub sequence: i32,
    pub row: i32,
    pub last_row: i32,
    pub results: i32,
    pub status: Status,
    pub counts: Vec<Count>,
}

pub(crate) fn register(
    registrar: &mut dyn Registrar,
    terminals: Arc<Terminals>,
    ui: Arc<TerminalUi>,
) {
    registrar.payload_handlers().registrar("1").optional()
        .play_to_server(PayloadId(QUERY.into()), Arc::new(QueryHandler(terminals)))
        .play_to_client(PayloadId(VIEW.into()), Some(Arc::new(ViewHandler(ui))));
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

struct QueryHandler(Arc<Terminals>);

impl IPayloadHandler for QueryHandler {
    fn handle(&self, body: PayloadBytes, context: &mut dyn IPayloadContext) -> Result<(), PayloadHandleError> {
        let Ok(query) = decode_payload::<Query>(&body.0) else { return Ok(()) };
        let Ok(player) = context.player() else { return Ok(()) };
        if query.search.encode_utf16().count() <= SEARCH_LENGTH {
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
