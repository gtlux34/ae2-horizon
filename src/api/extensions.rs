use super::*;

/// A registered kind is independent of items and fluids. Its id must stay stable in saved worlds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResourceType {
    pub id: &'static str,
    pub unit: &'static str,
    pub per_unit: u32,
    pub per_ae: u32,
    pub per_byte: u32,
}
static TYPES: Mutex<Vec<ResourceType>> = Mutex::new(Vec::new());
pub fn register_resource_type(r: ResourceType) -> bool {
    if Identifier::parse(r.id).is_err()
        || !r.id.contains(':')
        || matches!(r.id, "ae2:i" | "ae2:f")
        || r.per_unit == 0
        || r.per_ae == 0
        || r.per_byte == 0
        || r.unit.is_empty()
    {
        return false;
    }
    let mut types = TYPES.lock().unwrap();
    if let Some(old) = types.iter().find(|d| d.id == r.id) {
        return old == &r;
    }
    types.push(r);
    true
}
pub fn resource_type(id: &str) -> Option<ResourceType> {
    TYPES.lock().unwrap().iter().find(|d| d.id == id).copied()
}
pub fn encode_key(key: &AeKey) -> String {
    storage::key_text(key)
}
pub fn decode_key(text: &str) -> Option<AeKey> {
    storage::parse_key(text)
}

/// Each opening must return an isolated snapshot. Only commit may change the world.
pub trait ExternalStorage: StorageCell {
    fn commit(
        &mut self,
        host: &mut dyn ServerHost,
        tx: &Transaction,
        level: LevelRef,
        pos: Pos,
    ) -> bool;
}
pub type StorageProvider = fn(&dyn Host, LevelRef, Pos) -> Option<(i32, Box<dyn ExternalStorage>)>;
pub type UpgradeEffect = fn(&mut dyn ServerHost, LevelRef, Pos, usize);
pub type ConnectionRule = fn(&dyn Host, LevelRef, Pos, Direction) -> bool;
pub type PatternSlots = fn(&dyn Host, LevelRef, Pos) -> Vec<u32>;
pub type AccessProvider = fn(&dyn Host, BlockSide) -> Option<Box<dyn MeStorageAccess>>;

struct Registry<T>(Mutex<Vec<(&'static str, T)>>);
impl<T: Copy> Registry<T> {
    const fn new() -> Self {
        Self(Mutex::new(Vec::new()))
    }
    fn set(&self, id: &'static str, value: T) {
        let mut all = self.0.lock().unwrap();
        if let Some(old) = all.iter_mut().find(|(key, _)| *key == id) {
            old.1 = value;
        } else {
            all.push((id, value));
        }
    }
    fn get(&self, id: &str) -> Option<T> {
        self.0
            .lock()
            .unwrap()
            .iter()
            .find(|(key, _)| *key == id)
            .map(|e| e.1)
    }
}
/// The display item never represents a transferable stack.
pub type ResourceIcon = fn(&dyn Host, &AeKey) -> Option<ItemStack>;
static ICONS: Registry<ResourceIcon> = Registry::new();
pub fn register_resource_icon(kind: &'static str, icon: ResourceIcon) {
    ICONS.set(kind, icon);
}
pub(crate) fn custom_icon(h: &dyn Host, k: &AeKey, count: i64) -> Option<ItemStack> {
    let KeyType::Custom(kind) = k.key_type() else {
        return None;
    };
    let info = resource_type(kind)?;
    let mut icon = ICONS
        .get(kind)
        .and_then(|f| f(h, k))
        .or_else(|| storage::item_stack(h, "ae2:storage_monitor", 1))?;
    icon.set_count(1).ok()?;
    let lore = vec![
        Text::literal(kind),
        Text::literal(format!(
            "{} {} ({count})",
            count as f64 / f64::from(info.per_unit),
            info.unit
        )),
    ];
    icon.set_display(h, Some(&Text::literal(k.id())), &lore)
        .ok()?;
    Some(icon)
}
/// Models face north. The cable renderer rotates the part to the mounted face.
pub type PartModel = fn(bool) -> &'static str;
static MODELS: Registry<PartModel> = Registry::new();
pub fn register_part_model(item: &'static str, f: PartModel) {
    MODELS.set(item, f);
}
pub(crate) fn part_model(item: &str, lit: bool) -> Option<&'static str> {
    Some(MODELS.get(item)?(lit))
}

/// An add-on may expose its own processing-pattern item to ME providers.
pub struct ProcessingPattern {
    pub inputs: Vec<Option<ItemStack>>,
    pub outputs: Vec<Option<ItemStack>>,
}
pub type PatternReader = fn(&dyn Host, &ItemStack) -> Option<ProcessingPattern>;
pub type PatternWriter = fn(&dyn Host, &ItemStack, ProcessingPattern) -> Option<ItemStack>;
static EDITORS: Registry<(PatternReader, PatternWriter)> = Registry::new();
pub fn register_pattern_editor(id: &'static str, read: PatternReader, write: PatternWriter) {
    EDITORS.set(id, (read, write));
}
pub(crate) fn pattern_editor(id: &str) -> Option<(PatternReader, PatternWriter)> {
    EDITORS.get(id)
}

static CONNECTIONS: Registry<ConnectionRule> = Registry::new();
static MOUNTS: Registry<StorageProvider> = Registry::new();
static SLOTS: Registry<PatternSlots> = Registry::new();
static PORTS: Registry<AccessProvider> = Registry::new();

pub fn register_connections(block: &'static str, rule: ConnectionRule) {
    CONNECTIONS.set(block, rule);
}
pub(crate) fn connects(block: &str, h: &dyn Host, l: LevelRef, p: Pos, s: Direction) -> bool {
    CONNECTIONS.get(block).is_none_or(|f| f(h, l, p, s))
}
pub fn register_storage_provider(block: &'static str, f: StorageProvider) {
    MOUNTS.set(block, f);
}
pub(crate) fn external(block: &str) -> Option<StorageProvider> {
    MOUNTS.get(block)
}
/// Expose slots containing standard encoded patterns. Processing uses the adjacent machine.
pub fn register_pattern_provider(block: &'static str, f: PatternSlots) {
    SLOTS.set(block, f);
}
pub(crate) fn provider(block: &str) -> Option<PatternSlots> {
    SLOTS.get(block)
}
pub fn register_me_access(block: &'static str, f: AccessProvider) {
    PORTS.set(block, f);
}
pub fn me_storage_on(host: &dyn Host, at: BlockSide) -> Option<Box<dyn MeStorageAccess>> {
    let id = at.level.block(host, at.pos)?.id(host);
    if matches!(
        id.as_str(),
        crate::interface::BLOCK | crate::interface::FLAT
    ) {
        Some(Box::new(InterfaceStorage(at)))
    } else {
        PORTS.get(&id)?(host, at)
    }
}

pub(crate) struct Mounted(
    pub Box<dyn ExternalStorage>,
    pub LevelRef,
    pub Pos,
    pub bool,
);
impl crate::grid::MeStorage for Mounted {
    fn insert(&mut self, k: &AeKey, n: i64, m: Actionable) -> i64 {
        let moved = self.0.insert(k, n, m);
        self.3 |= moved != 0 && m == Actionable::Modulate;
        moved.clamp(0, n.max(0))
    }
    fn extract(&mut self, k: &AeKey, n: i64, m: Actionable) -> i64 {
        let moved = self.0.extract(k, n, m);
        self.3 |= moved != 0 && m == Actionable::Modulate;
        moved.clamp(0, n.max(0))
    }
    fn available_stacks(&self, out: &mut crate::core::KeyCounter) {
        for (k, n) in self.0.stacks() {
            if n > 0 {
                out.add(&k, n)
            }
        }
    }
    fn is_preferred_for(&self, k: &AeKey) -> bool {
        self.0.is_preferred_for(k)
    }
    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// A per-machine tick effect. No registry lock is held across a callback.
#[derive(Clone, Copy)]
struct Effect {
    card: &'static str,
    device: &'static str,
    first: u32,
    end: u32,
    run: UpgradeEffect,
}
static EFFECTS: Mutex<Vec<Effect>> = Mutex::new(Vec::new());
pub fn register_upgrade_effect(
    card: &'static str,
    device: &'static str,
    slots: std::ops::Range<u32>,
    max: usize,
    run: UpgradeEffect,
) -> bool {
    if slots.is_empty() || slots.len() > 64 || max == 0 || max > slots.len() {
        return false;
    }
    register_upgrade(card, device, max);
    let mut all = EFFECTS.lock().unwrap();
    all.retain(|e| e.card != card || e.device != device);
    all.push(Effect {
        card,
        device,
        first: slots.start,
        end: slots.end,
        run,
    });
    true
}
pub fn register_card_item(card: &'static str, key: ItemKey) {
    CARD_ITEMS.set(card, key);
}
static CARD_ITEMS: Registry<ItemKey> = Registry::new();
pub(crate) fn accepts_card(item: ItemKey, device: &str, installed: usize) -> bool {
    let cards = CARD_ITEMS.0.lock().unwrap().clone();
    cards
        .iter()
        .any(|(name, key)| *key == item && max_upgrades(name, device) > installed)
}
pub(crate) fn has_effects() -> bool {
    !EFFECTS.lock().unwrap().is_empty()
}
pub fn run_upgrade_effects(h: &mut dyn ServerHost, l: LevelRef, p: Pos) {
    let Some(block) = l.block(h, p) else { return };
    let id = block.id(h);
    let all: Vec<_> = EFFECTS
        .lock()
        .unwrap()
        .iter()
        .copied()
        .filter(|e| e.device == id)
        .collect();
    if all.is_empty() {
        return;
    }
    let Some(entity) = h.block_entity(l, p) else {
        return;
    };
    for e in all {
        let count = (e.first..e.end)
            .filter_map(|s| entity.item_slot(h, s).ok().flatten())
            .filter(|s| s.item().id(h) == e.card)
            .count()
            .min(max_upgrades(e.card, e.device));
        if count > 0 {
            (e.run)(h, l, p, count);
        }
    }
}
pub fn cell_info(h: &dyn Host, s: &ItemStack) -> Option<(CellState, Option<i64>, KeyType)> {
    let c = cell_handler(s)?.open(h, s)?;
    Some((c.status(), c.capacity(), c.io_kind()))
}
/// A terminal view is server-side. The caller supplies its own menu and player authorization.
pub fn wireless_network(
    h: &mut dyn ServerHost,
    l: LevelRef,
    link: Pos,
    location: [f64; 3],
) -> Option<(MeNetwork, Pos, f64)> {
    if !location.into_iter().all(f64::is_finite) {
        return None;
    }
    let (network, signal) = power::wireless_access(h, l, link, location)?;
    Some((
        MeNetwork {
            network,
            level: l,
            pos: link,
        },
        signal.pos,
        signal.distance,
    ))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpatialEvent {
    pub dimension: String,
    pub port: Pos,
    pub operation: u128,
    pub stage: &'static str,
}
static SPATIAL: Registry<fn(&SpatialEvent)> = Registry::new();
pub fn on_spatial_stage(id: &'static str, handler: fn(&SpatialEvent)) {
    SPATIAL.set(id, handler);
}
pub(crate) fn spatial_stage(d: &str, p: Pos, op: u128, stage: &'static str) {
    let observers = SPATIAL.0.lock().unwrap().clone();
    if observers.is_empty() {
        return;
    }
    let event = SpatialEvent {
        dimension: d.to_owned(),
        port: p,
        operation: op,
        stage,
    };
    for (_, handler) in observers {
        handler(&event);
    }
}

impl StorageCell for crate::core::BasicCellInventory {
    fn io_kind(&self) -> KeyType {
        self.cell_type().key_type
    }
    fn status(&self) -> CellState {
        self.status()
    }
    fn insert(&mut self, k: &AeKey, n: i64, m: Actionable) -> i64 {
        self.insert(k, n, m)
    }
    fn extract(&mut self, k: &AeKey, n: i64, m: Actionable) -> i64 {
        self.extract(k, n, m)
    }
    fn stacks(&self) -> Vec<(AeKey, i64)> {
        let mut stock = crate::core::KeyCounter::new();
        self.available_stacks(&mut stock);
        stock.iter().map(|(k, n)| (k.clone(), n)).collect()
    }
    fn persist(&mut self, _: &dyn Host, stack: &mut ItemStack) -> bool {
        self.persist()
            .is_some_and(|s| storage::write_inventory(stack, &s).is_ok())
    }
}
pub fn cell_filters(s: &ItemStack) -> Vec<AeKey> {
    storage::cell_settings(s)
        .filters
        .into_iter()
        .flatten()
        .collect()
}
pub fn cell_cards(s: &ItemStack) -> Vec<&'static str> {
    storage::cell_settings(s)
        .cards
        .into_iter()
        .flatten()
        .map(|c| c.id())
        .collect()
}

#[derive(Clone, Copy)]
pub struct CablePart {
    pub item: ItemKey,
    pub tick: fn(&mut dyn ServerHost, &MeNetwork, Direction),
    pub interact: fn(&mut dyn ServerHost, LevelRef, Pos, Direction, u128) -> InteractionResult,
}
static PARTS: Registry<CablePart> = Registry::new();
/// A channel-consuming bus with the import bus housing and independent behavior.
pub fn register_cable_part(item: &'static str, part: CablePart) {
    PARTS.set(item, part);
}
pub(crate) fn part(id: &str) -> Option<CablePart> {
    PARTS.get(id)
}
const PART_KEYS: [&str; 6] = [
    "ae2_ext0", "ae2_ext1", "ae2_ext2", "ae2_ext3", "ae2_ext4", "ae2_ext5",
];
pub(crate) fn part_key(face: Direction) -> &'static str {
    PART_KEYS[face as usize]
}
pub(crate) fn part_id(data: &Compound, face: Direction) -> Option<String> {
    let Tag::String(id) = data.get(&part_key(face).into())? else {
        return None;
    };
    id.to_string().ok()
}
static DUE: Mutex<Vec<(LevelRef, Pos, Direction)>> = Mutex::new(Vec::new());
pub(crate) fn queue_part(l: LevelRef, p: Pos, face: Direction) {
    DUE.lock().unwrap().push((l, p, face));
}
pub(crate) fn clear_parts() {
    DUE.lock().unwrap().clear();
}
pub(crate) fn tick_parts(h: &mut dyn ServerHost, l: LevelRef) {
    let due = std::mem::take(&mut *DUE.lock().unwrap());
    for (level, p, face) in due {
        if level != l {
            queue_part(level, p, face);
            continue;
        }
        let Some(part) = crate::cables::data_at(h, l, p)
            .and_then(|d| part_id(&d, face))
            .and_then(|id| part(&id))
        else {
            continue;
        };
        if let Some((network, mask)) = power::access_mounted(h, l, p)
            && mask & (1 << face as u8) != 0
        {
            (part.tick)(
                h,
                &MeNetwork {
                    level: l,
                    pos: p,
                    network,
                },
                face,
            );
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resource_keys_survive_roundtrip() {
        let kind = ResourceType {
            id: "example:chemical",
            unit: "mB",
            per_unit: 1000,
            per_ae: 250,
            per_byte: 8000,
        };
        assert!(register_resource_type(kind));
        assert!(register_resource_type(kind));
        assert!(!register_resource_type(ResourceType { per_ae: 0, ..kind }));
        assert!(!register_resource_type(ResourceType {
            per_byte: 5,
            ..kind
        }));
        let key = AeKey::custom(kind.id, "example:oxygen", "purity|2").unwrap();
        assert_eq!(decode_key(&encode_key(&key)), Some(key.clone()));
        assert_eq!(key.key_type().amount_per_operation(), 250);
        assert_ne!(key, AeKey::fluid("example:oxygen", "purity|2"));
        assert!(decode_key("custom|unknown:kind|example:oxygen|").is_none());
    }
}
