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
pub(crate) const STORAGE: &str = "ae2:storage_bus";
const FILTER: &str = "ae2_filter";
const FILTERS: usize = 63;
const FILTER_START: usize = 0;
const CARD_START: usize = FILTER_START + FILTERS;
const UPGRADE_SLOTS: usize = 5;
const FUZZY: usize = CARD_START + UPGRADE_SLOTS;
const REDSTONE: usize = FUZZY + 1;
const CRAFTING: usize = FUZZY + 2;
pub(crate) const TOOLBOX_START: usize = CRAFTING + 1;
const SLOTS: usize = TOOLBOX_START + upgrades::TOOLBOX_SIZE;
const STORAGE_FILTER: usize = SLOTS;
const STORAGE_PARTITION: usize = SLOTS + 1;
const STORAGE_VISIBLE: usize = SLOTS + 2;

struct Settings {
    filters: [Option<ItemStack>; FILTERS],
    cards: [Option<Card>; UPGRADE_SLOTS],
    fuzzy: u8,
    redstone: u8,
    craft_only: bool,
    priority: i32,
    access: u8,
    filter_extract: bool,
    show_inaccessible: bool,
}

impl Settings {
    fn read(host: &dyn Host, data: &Compound, mount: Option<Direction>) -> Self {
        let mut settings = Self { filters: std::array::from_fn(|_| None), cards: [None; UPGRADE_SLOTS], fuzzy: 0, redstone: 0, craft_only: false,
            priority: 0, access: 0, filter_extract: true, show_inaccessible: false };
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
        settings.priority = match extra.get(&"priority".into()) { Some(Tag::Int(value)) => *value, _ => 0 };
        settings.access = byte(extra, "access").min(2);
        settings.filter_extract = !matches!(extra.get(&"filter_extract".into()), Some(Tag::Byte(0)));
        settings.show_inaccessible = byte(extra, "show_inaccessible") != 0;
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
        extra.insert("priority".into(), Tag::Int(self.priority));
        extra.insert("access".into(), Tag::Byte(self.access as i8));
        extra.insert("filter_extract".into(), Tag::Byte(i8::from(self.filter_extract)));
        extra.insert("show_inaccessible".into(), Tag::Byte(i8::from(self.show_inaccessible)));
        data.insert(settings_key(mount).into(), Tag::Compound(extra));
        Some(())
    }

    fn count(&self, card: Card) -> usize { self.cards.iter().filter(|&&slot| slot == Some(card)).count() }
    fn has(&self, card: Card) -> bool { self.cards.contains(&Some(card)) }
    fn available(&self) -> usize { (18 + self.count(Card::Capacity) * 9).min(FILTERS) }

    fn display(&self, host: &dyn Host, kind: Kind) -> Vec<Option<ItemStack>> {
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
        if kind == Kind::Storage {
            slots.resize(SLOTS + 3, None);
            for (slot, item, label) in [
                (REDSTONE, "minecraft:hopper", ["Read / Write", "Insert only", "Extract only"][usize::from(self.access)].to_owned()),
                (CRAFTING, "minecraft:comparator", format!("Priority: {}", self.priority)),
                (STORAGE_FILTER, "minecraft:paper", if self.filter_extract { "Filter insertion and extraction" } else { "Filter insertion only" }.to_owned()),
                (STORAGE_PARTITION, "minecraft:chest", "Partition from adjacent inventory (right-click to clear)".to_owned()),
                (STORAGE_VISIBLE, "minecraft:glass", if self.show_inaccessible { "Show inaccessible items" } else { "Hide inaccessible items" }.to_owned()),
            ] {
                if let Some(mut icon) = crate::storage::item_stack(host, item, 1) {
                    let _ = icon.set_display(host, Some(&Text::literal(label)), &[]);
                    slots[slot] = Some(icon);
                }
            }
        }
        slots
    }
}

fn byte(data: &Compound, name: &str) -> u8 {
    match data.get(&name.into()) { Some(Tag::Byte(value)) => (*value).max(0) as u8, _ => 0 }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind { Import, Export, Storage, Interface, Terminal, Craft, Pattern, Access, Provider, Acceptor,
    MeTunnel, ItemTunnel, FluidTunnel, FeTunnel, RedstoneTunnel, LightTunnel,
    Monitor, SemiDarkMonitor, DarkMonitor, Anchor, Toggle, InvertedToggle,
    Annihilation, Formation, StorageMonitor, ConversionMonitor }
impl Kind {
    pub const COUNT:usize=26;
    pub const ALL:[Self;Self::COUNT]=[Self::Import,Self::Export,Self::Storage,Self::Interface,Self::Terminal,Self::Craft,Self::Pattern,Self::Access,Self::Provider,Self::Acceptor,
        Self::MeTunnel,Self::ItemTunnel,Self::FluidTunnel,Self::FeTunnel,Self::RedstoneTunnel,Self::LightTunnel,
        Self::Monitor,Self::SemiDarkMonitor,Self::DarkMonitor,Self::Anchor,Self::Toggle,Self::InvertedToggle,
        Self::Annihilation,Self::Formation,Self::StorageMonitor,Self::ConversionMonitor];
    pub(crate) fn id(self)->&'static str{[IMPORT,EXPORT,STORAGE,crate::interface::FLAT,crate::terminal::BLOCK,crate::crafting_terminal::BLOCK,crate::pattern_terminal::BLOCK,crate::pattern_access::BLOCK,crate::devices::FLAT,"ae2:cable_energy_acceptor",
        crate::p2p::ME,crate::p2p::ITEM,crate::p2p::FLUID,crate::p2p::FE,crate::p2p::REDSTONE,crate::p2p::LIGHT,
        crate::parts::MONITOR,crate::parts::SEMI_DARK_MONITOR,crate::parts::DARK_MONITOR,crate::parts::ANCHOR,crate::parts::TOGGLE,crate::parts::INVERTED_TOGGLE,
        crate::parts::ANNIHILATION,crate::parts::FORMATION,crate::parts::STORAGE_MONITOR,crate::parts::CONVERSION_MONITOR][self.index()]}
    /// A P2P tunnel (`P2PTunnelPart`).
    pub(crate) fn tunnel(self)->bool{(Self::MeTunnel.index()..=Self::LightTunnel.index()).contains(&self.index())}
    /// An illuminated panel (`AbstractPanelPart`).
    pub(crate) fn panel(self)->bool{matches!(self,Self::Monitor|Self::SemiDarkMonitor|Self::DarkMonitor)}
    /// A toggle bus (`ToggleBusPart`, `InvertedToggleBusPart`).
    pub(crate) fn toggle(self)->bool{matches!(self,Self::Toggle|Self::InvertedToggle)}
    /// A storage or conversion monitor (`AbstractMonitorPart`).
    pub(crate) fn monitor(self)->bool{matches!(self,Self::StorageMonitor|Self::ConversionMonitor)}
    /// Works without a channel: the acceptor, panels and toggle buses.
    pub(crate) fn passive(self)->bool{self==Self::Acceptor||self.panel()||self.toggle()}
    /// Has no grid node at all (`CableAnchorPart`).
    pub(crate) fn nodeless(self)->bool{self==Self::Anchor}
    /// One of a kind on a cable: the terminals and the pattern provider.
    pub(crate) fn single(self)->bool{(4..10).contains(&self.index())}
    pub(crate) fn from_id(id:&str)->Option<Self>{Self::ALL.into_iter().find(|k|k.id()==id)}
    fn title(self)->&'static str{match self{Self::Import=>"block.ae2.import_bus",Self::Export=>"block.ae2.export_bus",Self::Storage=>"block.ae2.storage_bus",Self::Formation=>"item.ae2.formation_plane",_=>"block.ae2.interface"}}
    pub(crate) fn index(self)->usize{self as usize}
    fn slots(self) -> usize { if self == Self::Storage { SLOTS + 3 } else { SLOTS } }
}

#[derive(Clone)]
pub(crate) struct StorageBusConfig {
    pub(crate) filter: PartitionList,
    pub(crate) inverted: bool,
    pub(crate) priority: i32,
    pub(crate) insert: bool,
    pub(crate) extract: bool,
    pub(crate) filter_extract: bool,
    pub(crate) show_inaccessible: bool,
    pub(crate) void_overflow: bool,
}

pub(crate) fn storage_config(host: &dyn Host, data: &Compound, mount: Option<Direction>) -> StorageBusConfig {
    let settings = Settings::read(host, data, mount);
    let filters: Vec<_> = settings.filters[..settings.available()].iter().flatten().filter_map(|stack| crate::storage::display_key(host, stack)).collect();
    StorageBusConfig {
        filter: PartitionList::build(&filters, settings.has(Card::Fuzzy).then_some(upgrades::FUZZY_MODES[usize::from(settings.fuzzy)])),
        inverted: settings.has(Card::Inverter),
        priority: settings.priority,
        insert: settings.access != 2,
        extract: settings.access != 1,
        filter_extract: settings.filter_extract,
        show_inaccessible: settings.show_inaccessible,
        void_overflow: settings.has(Card::Void),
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
    pub(crate) fn register(self: &Arc<Self>, registrar: &mut dyn Registrar) -> [ItemKey; Kind::COUNT] {
        // FormationPlanePart's menu: filter and cards, like the storage bus without its own buttons.
        registrar.menu_part(crate::parts::FORMATION, BusScreen { kind: Kind::Formation });
        for kind in [Kind::Import, Kind::Export, Kind::Storage] {
            let id = kind.id();
            let block = registrar.block_key(id);
            let item = registrar.item_key(id);
            registrar.item_part(item, BusItem);
            registrar.block_part(block, BusBlock { kind, sessions: self.clone() });
            let entity = registrar.block_entity_type(id).blocks(&[id]).build();
            registrar.block_entity_part(&entity, Bus { kind }).expect("register ME bus entity");
            registrar.menu_part(id, BusScreen { kind });
        }
        Kind::ALL.map(|kind|registrar.item_key(kind.id()))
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
        if session.kind == Kind::Storage && ((REDSTONE..=CRAFTING).contains(&index) || (STORAGE_FILTER..=STORAGE_VISIBLE).contains(&index)) && matches!(event.mode, 0 | 1) {
            match index {
                REDSTONE => settings.access = (settings.access + 1) % 3,
                CRAFTING => {
                    crate::numeric_ui::open(host,event.uuid,crate::numeric_ui::Number{window:event.window,slot:index as i32,value:settings.priority,min:i32::MIN,max:i32::MAX,kind:0,item:String::new(),fluid:false});
                    return;
                }
                FUZZY if settings.has(Card::Fuzzy) => settings.fuzzy = (settings.fuzzy + 1) % 5,
                STORAGE_FILTER => settings.filter_extract = !settings.filter_extract,
                STORAGE_VISIBLE => settings.show_inaccessible = !settings.show_inaccessible,
                STORAGE_PARTITION => {
                    settings.filters.fill(None);
                    if event.button == 0 && let Some(face) = session.mount.or_else(|| inventory_face(host, session.level, session.pos)) {
                        let offset = face.normal();
                        let target = std::array::from_fn(|i| session.pos[i]+offset[i]);
                        let mut seen=std::collections::HashSet::new();
                        let mut icons=Vec::new();
                        if let Some(handler) = session.level.capability(host, &ITEMS, target, Some(face.opposite())) {
                            for slot in 0..handler.size(host) {
                                if let Some(resource)=handler.resource(host,slot) && let Some(key)=key_for_stack(host,resource.as_stack())
                                    && seen.insert(key) {
                                    let mut stack=resource.as_stack().clone();
                                    if stack.set_count(1).is_ok(){icons.push(stack);}
                                }
                            }
                        }
                        if let Some(handler)=session.level.capability(host,&FLUIDS,target,Some(face.opposite())) {
                            for slot in 0..handler.size(host) {
                                if let Some(resource)=handler.resource(host,slot) && let Some(key)=crate::storage::key_for_fluid(host,&resource)
                                    && seen.insert(key.clone()) && let Some(icon)=crate::storage::fluid_icon(host,&key,1000) {icons.push(icon);}
                            }
                        }
                        if let Some(port)=crate::api::block_port(host,session.level,target,face.opposite()){
                            for (key,n) in crate::api::port_keys(host,&port){
                                if seen.insert(key.clone()) && let Some(icon)=crate::api::custom_icon(host,&key,n){icons.push(icon);}
                            }
                        }
                        let available=settings.available();
                        for (entry,icon) in settings.filters[..available].iter_mut().zip(icons) {
                            *entry=Some(icon);
                        }
                    }
                }
                _ => return,
            }
            save(host, entity, &mut data, session.mount, &settings);
        } else if event.mode == 1 {
            if (CARD_START..FUZZY).contains(&index) {
                let slot = index - CARD_START;
                if let Some(card) = settings.cards[slot]
                    && let Some(target) = upgrades::card_destination(host, event.uuid, card) {
                    set_card(host, &target, entity, &data, session, &mut settings, slot, None);
                }
            } else if let Some(slot) = player_slot(index, session.kind.slots()) {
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
            let stack = if event.button==1 {
                crate::api::container_filter(host,&cursor).and_then(|k|crate::api::custom_icon(host,&k,k.key_type().amount_per_unit()))
                    .or_else(||crate::storage::fluid_filter(host,&cursor))
            } else {None}.or_else(||cursor.stack(host).and_then(|mut stack| {
                stack.set_count(1).ok()?;
                Some(stack)
            }));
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
        } else if let Some(slot) = player_slot(index, session.kind.slots()) {
            inventory_click(host, &ItemPlace::PlayerSlot { player: event.uuid, slot }, &cursor, event.button == 1);
        }
        let sessions: Vec<_> = self.0.lock().unwrap().iter().filter(|(_, s)| s.level == session.level && s.pos == session.pos && s.mount == session.mount)
            .map(|(&uuid, &s)| (uuid, s.window)).collect();
        let Some(data) = entity.data(host) else { return };
        let shown = Settings::read(host, &data, session.mount).display(host, session.kind);
        for (player, window) in sessions { let _ = host.menu_set_items(player, window, shown.clone()); }
    }

    pub(crate) fn set_priority(&self,host:&mut dyn ServerHost,uuid:u128,window:i32,value:i32){
        let Some(session)=self.0.lock().unwrap().get(&uuid).copied().filter(|s|s.window==window && s.kind==Kind::Storage) else{return;};
        if host.menu(uuid,window).is_none()||!in_reach(host,uuid,session.level,session.pos,session.block){return;}
        let Some(entity)=host.block_entity(session.level,session.pos) else{return;};
        let Some(mut data)=entity.data(host) else{return;};
        if session.mount.is_some_and(|face|crate::cables::installed(&data,face)!=Some(Kind::Storage)){return;}
        let mut settings=Settings::read(host,&data,session.mount);
        settings.priority=value;
        save(host,entity,&mut data,session.mount,&settings);
        let shown=settings.display(host,session.kind);
        let _=host.menu_set_items(uuid,window,shown);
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
        host.menu_set_items(click.player, window, settings.display(host, kind)).ok()?;
        self.0.lock().unwrap().insert(click.player, Session { window, level, pos: click.pos, kind, mount, block });
        Some(crate::swing_and_consume(host, click.player, click.hand))
    }
}

// A memory card copies configuration only. Upgrades remain in the destination.
pub(crate) fn copy_settings(host:&dyn Host, from:&Compound, src:Option<Direction>, to:&mut Compound, dst:Option<Direction>) -> bool {
    let mut settings=Settings::read(host,from,src);
    settings.cards=Settings::read(host,to,dst).cards;
    settings.write(host,to,dst).is_some()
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

fn storage_button(height: f32) -> [f32; 2] {
    [153., if height < 253. { 2. } else { -4. }]
}

fn position(index: usize, height: f32) -> [f32; 2] {
    match index {
        STORAGE_FILTER => [-18.0, 47.0], STORAGE_PARTITION => [-18.0, 67.0], STORAGE_VISIBLE => [-18.0, 87.0],
        REDSTONE => [-18.0, 7.0], FUZZY => [-18.0, 27.0], CRAFTING => [-18.0, 47.0],
        CARD_START..FUZZY => upgrades::upgrade_slot(index - CARD_START),
        TOOLBOX_START..SLOTS => upgrades::virtual_slot(height, index - TOOLBOX_START),
        _ => [8.0 + ((index - FILTER_START) % 9) as f32 * 18.0, upgrades::filter_top(height) + ((index - FILTER_START) / 9) as f32 * 18.0],
    }
}

struct Bus {
    kind: Kind,
}

struct BusBlock {
    kind: Kind,
    sessions: Arc<Buses>,
}

struct BusScreen { kind: Kind }

#[mod_api::horizon_part]
impl MenuPart for BusScreen {
    fn menu_screen(&self, host: &dyn ClientHost, _: &mut MenuScreenEvent<'_>) -> Option<Screen> {
        let height = upgrades::filter_height(host);
        Some(Screen {
            width: 176.0, height, slots: (0..self.kind.slots()).map(|slot| crate::screen_slot(if self.kind == Kind::Storage && slot == CRAFTING { storage_button(height) } else { position(slot, height) })).collect(), inventory_y: height - 84.0, inventory_x: 8.0,
            own_labels: true, own_background: true, ..Screen::default()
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
        if crate::api::part_id(&event.entity.nbt,face).is_some() {
            crate::api::queue_part(level,event.pos,face);
            continue;
        }
        if kind.index()>=3 {continue;}
        observe_signal(host, level, event, Some(face));
        if let Some((network, mask)) = active && mask & (1 << face as u8) != 0 {
            let settings = Settings::read(host, &event.entity.nbt, Some(face));
            run(host, level, event, network, face, Some(face), kind, &settings, tick.div_euclid(5));
        }
    }
}

pub fn placer_key(mount:Option<Direction>)->String{format!("{}_placed_by",settings_key(mount))}
pub fn remember_placer(data:&mut Compound,mount:Option<Direction>,id:u128){
    data.insert(placer_key(mount).as_str().into(),Tag::String(id.to_string().as_str().into()));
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
    if kind==Kind::Storage {
        let owner=placer_key(mount);
        if let Some(Tag::String(id))=event.entity.nbt.get(&owner.as_str().into())
            && let Ok(uuid)=id.to_string().unwrap_or_default().parse::<u128>(){
            let target=crate::autocrafting::neighbor(event.pos,face);
            if (crate::storage::block_is(host,level,target,crate::interface::BLOCK)
                || crate::cables::part_face(host,level,target,Kind::Interface)==Some(face.opposite()))
                && let Some(player)=host.player(uuid)
                && let Ok(key)=Identifier::parse("ae2:main/recursive"){
                let _=player.award_advancement(host,&key,Some("recursive"));
                event.entity.nbt.remove(&owner.as_str().into());
                *event.reply=BlockEntityTickReply::Changed;
            }
        }
        return;
    }
    if kind==Kind::Interface {return;}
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
    let items = level.capability(host, &ITEMS, target, Some(face.opposite()));
    let fluids = level.capability(host, &FLUIDS, target, Some(face.opposite()));
    let filters: Vec<_> = settings.filters[..settings.available()].iter().flatten().filter_map(|stack| crate::storage::display_key(host, stack)).collect();
    let fuzzy = settings.has(Card::Fuzzy).then_some(upgrades::FUZZY_MODES[usize::from(settings.fuzzy)]);
    let filter=PartitionList::build(&filters,fuzzy);
    if let Some(port)=crate::api::block_port(host,level,target,face.opposite())
        && let Some(info)=crate::api::resource_type(&port.kind(host)){
        let import=kind==Kind::Import;
        let candidates=if import{let keys=crate::api::port_keys(host,&port);crate::api::extractable(host,&port,keys)}
            else if kind==Kind::Export && !(settings.craft_only && settings.has(Card::Crafting)){
                filters.iter().map(|k|(k.clone(),i64::from(u32::MAX))).collect()
            }else{Vec::new()};
        let budget=budget.saturating_mul(info.per_unit);
        let start=cycle as usize % candidates.len().max(1);
        // Skip unrelated resources cheaply. Open at most one network snapshot
        // per pass, rotating the first eligible tank on subsequent ticks.
        for (key,n) in candidates.iter().cycle().skip(start).take(candidates.len()){
            if key.key_type()!=crate::core::KeyType::Custom(info.id) ||
                (import && !filter.is_empty() && filter.is_listed(key)==settings.has(Card::Inverter)){continue;}
            let mut snapshot=Storage::from_network(host,level,network);
            if crate::api::move_resource(host,network,&mut snapshot,&port,key,(*n).min(i64::from(budget)) as u32,import)>0{return;}
            break;
        }
    }
    if let Some(handler)=fluids {
        let fluid_budget=network.fluid_limit(host,[1_u32,8,32,64,96][count].saturating_mul(1000));
        match kind {
            Kind::Import=>import_fluid(host,level,network,&handler,&filter,settings.has(Card::Inverter),fluid_budget),
            Kind::Export if !filters.is_empty()=>{
                let remaining=if settings.craft_only&&settings.has(Card::Crafting){fluid_budget}else{export_fluid(host,level,network,&handler,&filter,fluid_budget)};
                if remaining>0&&settings.has(Card::Crafting){
                    for key in filters.iter().filter(|key|key.key_type()==crate::core::KeyType::Fluids){
                        let Some(resource)=crate::storage::fluid_for_key(host,key)else{continue;};
                        let mut stock=Storage::from_network(host,level,network);
                        if !settings.craft_only&&stock.extract(key,1,Actionable::Simulate)>0{continue;}
                        let room=(0..handler.size(host)).filter_map(|slot|{
                            if !handler.is_valid(host,slot,&resource)||handler.resource(host,slot).is_some_and(|stored|stored!=resource){return None;}
                            Some(handler.capacity(host,slot,&resource).saturating_sub(handler.amount(host,slot)))
                        }).fold(0u32,u32::saturating_add);
                        let amount=room.min(remaining).min(crate::autocrafting::MAX_REQUEST);
                        if amount>0&&autocrafting::request(host,level,network,key,amount,Some(Requester{pos:event.pos,face,mounted:mount.is_some()})){break;}
                    }
                }
            },
            _=>{},
        }
    }
    let Some(handler)=items else{return;};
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
                let mut storage = Storage::from_network(host, level, network);
                let stock = if settings.craft_only { Vec::new() } else { storage.unsorted_entries() };
                for key in filters.iter().cycle().skip(cycle as usize % filters.len()).take(filters.len()) {
                    if !stock.is_empty() {
                        let partition = PartitionList::build(std::slice::from_ref(key), fuzzy);
                        if stock.iter().any(|(stored, count)| *count > 0 && partition.is_listed(stored)) { continue; }
                    }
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
        _ => {}
    }
}

pub(crate) fn crafting_destination(host: &mut dyn ServerHost, level: LevelRef, network: &PoweredStorage,
    requester: Requester, output: &AeKey,
) -> Option<Capability<dyn ResourceHandler<ItemResource>>> {
    let target=crafting_target(host,level,network,requester,output)?;
    level.capability(host,&ITEMS,target,Some(requester.face.opposite()))
}

pub(crate) fn crafting_fluid_destination(host:&mut dyn ServerHost,level:LevelRef,network:&PoweredStorage,requester:Requester,output:&AeKey)->Option<Capability<dyn ResourceHandler<FluidResource>>>{
    let target=crafting_target(host,level,network,requester,output)?;
    level.capability(host,&FLUIDS,target,Some(requester.face.opposite()))
}

fn crafting_target(host:&mut dyn ServerHost,level:LevelRef,network:&PoweredStorage,requester:Requester,output:&AeKey)->Option<[i32;3]>{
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
        .any(|stack| crate::storage::display_key(host, stack).as_ref() == Some(output)) { return None; }
    Some(autocrafting::neighbor(requester.pos, requester.face))
}

pub(crate) fn background(host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &ScreenView<'_>) {
    let title = match screen.menu {
        Some(IMPORT) => (Kind::Import.title(), "ME Import Bus"),
        Some(EXPORT) => (Kind::Export.title(), "ME Export Bus"),
        Some(STORAGE) => (Kind::Storage.title(), "ME Storage Bus"),
        Some(crate::parts::FORMATION) => (Kind::Formation.title(), "Formation Plane"),
        _ => return,
    };
    if let Some(kind)=screen.menu.and_then(Kind::from_id){
        upgrades::arrange_filter(host,screen,kind.slots(),|slot,h|if kind==Kind::Storage&&slot==CRAFTING{storage_button(h)}else{position(slot,h)});
    }
    let [x, y, _, height] = upgrades::filter_rect(host,screen);
    upgrades::filter_sheet(draw, "ae2:gui/ae2_storagebus", upgrades::filter_rect(host,screen));
    draw.text(&host.translate(title.0).unwrap_or_else(|| title.1.to_owned()), [x + 8.0, y + 6.0], crate::terminal_ui::ink(), false);
    draw.text(&host.translate("container.inventory").unwrap_or_else(|| "Inventory".to_owned()),
        [x + 8.0, y + height - 95.0], crate::terminal_ui::ink(), false);
    upgrades::draw_slots(host, draw, [x, y], CARD_START, UPGRADE_SLOTS);
    if screen.menu == Some(STORAGE) {
        for slot in [REDSTONE, STORAGE_FILTER, STORAGE_PARTITION, STORAGE_VISIBLE, CRAFTING] {
            let [left, top] = if slot == CRAFTING { storage_button(height) } else { position(slot, height) };
            draw.sprite("ae2:gui/ae2_states", [176.0,128.0,18.0,20.0], [x+left-1.0,y+top-2.0,18.0,20.0], None);
        }
    }
    let cards: Vec<_> = host.screen_menu().into_iter().flat_map(|menu| {
        (CARD_START..FUZZY).filter_map(move |slot| menu.slot(host, slot).flatten().and_then(|stack| Card::of(host, &stack)))
    }).collect();
    let available = (18 + 9 * cards.iter().filter(|&&card| card == Card::Capacity).count()).min(FILTERS);
    for slot in 18..available {
        let [left, top] = position(FILTER_START + slot, height);
        upgrades::draw_filter_slot(draw, [x + left, y + top]);
    }
    for (index, card) in [(FUZZY, Card::Fuzzy), (REDSTONE, Card::Redstone), (CRAFTING, Card::Crafting)] {
        if !cards.contains(&card) { continue }
        let [left, top] = position(index, height);
        draw.sprite("ae2:gui/ae2_states", [176.0, 128.0, 18.0, 20.0], [x + left - 1.0, y + top - 2.0, 18.0, 20.0], None);
    }
}

pub(crate) fn foreground(host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &ScreenView<'_>) {
    if !matches!(screen.menu, Some(IMPORT | EXPORT | STORAGE | crate::parts::FORMATION)) { return; }
    let Some(menu) = host.screen_menu() else { return; };
    let [x, y, _, height] = upgrades::filter_rect(host,screen);
    if screen.menu==Some(STORAGE) {
        for (slot,default) in [(CRAFTING,[144.0,64.0]),(REDSTONE,[32.0,144.0]),(STORAGE_FILTER,[160.0,48.0]),
            (STORAGE_PARTITION,[32.0,64.0]),(STORAGE_VISIBLE,[80.0,48.0])] {
            let name=menu.slot(host,slot).flatten().and_then(|stack|crate::terminal_view::display_component(host,&stack))
                .and_then(|text|host.text_string(&text).ok()).unwrap_or_default();
            let uv=match (slot,name.as_str()) {
                (REDSTONE,"Insert only")=>[0.0,144.0],
                (REDSTONE,"Extract only")=>[16.0,144.0],
                (STORAGE_FILTER,"Filter insertion only")=>[176.0,48.0],
                (STORAGE_VISIBLE,"Show inaccessible items")=>[96.0,48.0],
                _=>default,
            };
            let [left,top]=if slot==CRAFTING {storage_button(height)} else {position(slot, height)};
            upgrades::draw_setting_button(draw,[x+left,y+top],uv);
        }
    }
    let [mx, my] = [screen.mouse[0] - x, screen.mouse[1] - y];
    let first = upgrades::filter_top(height);
    if (8.0..170.0).contains(&mx) && (first..first + 126.0).contains(&my) {
        let row = ((my - first) / 18.0) as usize;
        let column = ((mx - 8.0) / 18.0) as usize;
        let slot = row * 9 + column;
        let capacity = (CARD_START..FUZZY).filter(|&slot| menu.slot(host, slot).flatten().is_some_and(|stack| Card::of(host, &stack) == Some(Card::Capacity))).count();
        if slot >= (18 + capacity * 9).min(FILTERS) {
            let [left, top] = position(slot, height);
            draw.sprite("ae2:gui/ae2_storagebus", [left, top + 29.0 - first, 16.0, 16.0], [x + left, y + top, 16.0, 16.0], None);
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
        let [left, top] = position(slot, height);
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
    if let Some(face) = mount { crate::p2p::clear(data, face); crate::parts::clear(data, face); }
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
        if event.stack.item().id(host)==STORAGE && let Some(placer)=event.placer{remember_placer(&mut data,None,placer.uuid());}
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
        let mut storage = Storage::from_network(host, level, network);
        let offered = budget.min(handler.amount(host, index));
        if offered == 0 { continue }
        let update = host.transaction(|host, tx| {
            let credited = autocrafting::accept_processing(host, level, network, &key, offered)?;
            let amount = credited + storage.insert(host, &key, offered - credited);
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
    let mut storage = Storage::from_network(host, level, network);
    let mut list: Vec<(AeKey, i64)> = storage.entries().into_iter().filter(|(key, _)| filter.is_listed(key)).collect();
    list.sort_unstable_by(|(a, _), (b, _)| a.id().cmp(b.id()).then_with(|| a.components().cmp(b.components())));
    for (key, _) in list {
        let Some(stack) = crate::storage::stack_for_key(host, &key, 1) else { continue };
        let resource = ItemResource::of(&stack);
        storage = Storage::from_network(host, level, network);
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

fn import_fluid(host:&mut dyn ServerHost,level:LevelRef,network:&PoweredStorage,
    handler:&Capability<dyn ResourceHandler<FluidResource>>,filter:&PartitionList,inverted:bool,mut budget:u32,
) {
    for slot in 0..handler.size(host) {
        if budget==0 {break;}
        let Some(resource)=handler.resource(host,slot) else{continue;};
        let Some(key)=crate::storage::key_for_fluid(host,&resource) else{continue;};
        if !filter.is_empty() && filter.is_listed(&key)==inverted {continue;}
        let offered=budget.min(handler.amount(host,slot));
        let mut storage=Storage::from_network(host,level,network);
        let change=host.transaction(|host,tx|{
            let credited=autocrafting::accept_processing(host,level,network,&key,offered)?;
            let moved=credited+storage.insert(host,&key,offered-credited);
            if moved==0 || handler.extract(host,tx,slot,&resource,moved)!=moved || !network.pay_fluid(host,tx,moved){return Err(());}
            Ok((moved,storage.write(host,tx)?))
        });
        if let Ok((moved,entities))=change {budget-=moved;mark_changed(host,Ok(entities));}
    }
}

fn export_fluid(host:&mut dyn ServerHost,level:LevelRef,network:&PoweredStorage,
    handler:&Capability<dyn ResourceHandler<FluidResource>>,filter:&PartitionList,mut budget:u32,
)->u32 {
    let mut storage=Storage::from_network(host,level,network);
    let keys:Vec<_>=storage.entries().into_iter().filter(|(key,_)|key.key_type()==crate::core::KeyType::Fluids&&filter.is_listed(key)).collect();
    for (key,_) in keys {
        if budget==0 {break;}
        let Some(resource)=crate::storage::fluid_for_key(host,&key) else{continue;};
        let mut storage=Storage::from_network(host,level,network);
        let available=storage.extract(&key,budget,Actionable::Simulate);
        let change=host.transaction(|host,tx|{
            let moved=handler.insert_any(host,tx,&resource,available);
            if moved==0 || storage.extract(&key,moved,Actionable::Modulate)!=moved || !network.pay_fluid(host,tx,moved){return Err(());}
            Ok((moved,storage.write(host,tx)?))
        });
        if let Ok((moved,entities))=change {budget-=moved;mark_changed(host,Ok(entities));}
    }
    budget
}
