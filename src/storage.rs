//! Persistent item and fluid cells. The payload lives on the cell item, including when it leaves the drive.

use crate::core::{Actionable, AeKey, BasicCellInventory, CellContents, CellState, CellType, CellUpgrades, FuzzyMode, KeyType, StorageTier};
use crate::grid::{MeStorage, NetworkStorage};
use crate::core::KeyCounter;
use crate::DRIVE_SLOTS;
use mod_api::*;

const CUSTOM_DATA: &str = "minecraft:custom_data";
const CELL_KEY: &str = "ae2:cell";
const CONFIG_KEY: &str = "ae2:cell_config";

mod item_view;
pub(crate) mod bridge;
pub(crate) use item_view::register_item_view;

pub(crate) fn block_is(host: &dyn Host, level: LevelRef, pos: [i32; 3], id: &str) -> bool {
    level.block(host, pos).is_some_and(|block| block.id(host) == id)
}

pub(crate) fn cell_type(id: &str) -> Option<CellType> {
    if let Some(kind) = crate::ammo::kind(id) {return Some(kind);}
    if let Some(kind) = crate::portable::cell_type(id) { return Some(kind); }
    let (size, fluid) = id.strip_prefix("ae2:item_storage_cell_").map(|size| (size,false))
        .or_else(|| id.strip_prefix("ae2:fluid_storage_cell_").map(|size|(size,true)))?;
    StorageTier::ALL.into_iter().find(|tier| tier.name_prefix == size)
        .map(|tier| if fluid {CellType::fluid_cell(tier)} else {CellType::item_cell(tier)})
}

pub(crate) fn item_stack(host: &dyn Host, id: &str, count: u32) -> Option<ItemStack> {
    ItemStack::new(host.item_key(&Identifier::parse(id).ok()?)?, count)
}

fn encode_bytes(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        text.push(char::from(HEX[usize::from(byte >> 4)]));
        text.push(char::from(HEX[usize::from(byte & 15)]));
    }
    text
}

fn decode_components(encoded: &str) -> Option<Compound> {
    if encoded.is_empty() {
        return Some(Compound::new());
    }
    if encoded.len() % 2 != 0 || encoded.len() >= usize::from(u16::MAX) {
        return None;
    }
    let bytes = (0..encoded.len())
        .step_by(2)
        .map(|start| u8::from_str_radix(encoded.get(start..start + 2)?, 16).ok())
        .collect::<Option<Vec<_>>>()?;
    match Tag::from_network_bytes(&bytes, None).ok()? {
        (Tag::Compound(patch), length) if length == bytes.len() => Some(patch),
        _ => None,
    }
}

pub(crate) fn key_text(key: &AeKey) -> String {
    if let KeyType::Custom(kind)=key.key_type(){return format!("custom|{}|{}|{}",kind,key.id(),key.components());}
    if key.key_type()==KeyType::Fluids { return format!("fluid:{}|0|0|{}",key.id(),key.components()); }
    format!("{}|{}|{}|{}", key.id(), key.fuzzy_search_value(), key.fuzzy_search_max_value(), key.components())
}

pub(crate) fn parse_key(text: &str) -> Option<AeKey> {
    let mut parts = text.splitn(4, '|');
    let id = parts.next()?;
    if id=="custom" {return AeKey::custom(parts.next()?,parts.next()?,parts.next()?);}
    let (id, fluid)=id.strip_prefix("fluid:").map_or((id,false),|id|(id,true));
    Identifier::parse(id).ok()?;
    let damage = parts.next()?.parse().ok()?;
    let max_damage = parts.next()?.parse().ok()?;
    let components=parts.next()?;
    Some(if fluid {AeKey::fluid(id,components)} else {AeKey::item(id,components,damage,max_damage)})
}

pub(crate) fn key_for_stack(host: &dyn Host, stack: &ItemStack) -> Option<AeKey> {
    let id = stack.item().id(host);
    // Never embed a nonempty or unreadable add-on cell inside another one.
    if let Some(handler)=crate::api::cell_handler(stack)
        && handler.open(host,stack).is_none_or(|cell|cell.status()!=CellState::Empty) {
        return None;
    }
    let stack_nbt = Tag::Compound(stack.to_nbt(host)?);
    let patch = stack_nbt.get("components");
    if cell_type(&id).is_some() && patch.and_then(|tag| tag.get(CUSTOM_DATA))
        .is_some_and(|tag| tag.get(CELL_KEY).is_some() || tag.get(CONFIG_KEY).is_some()) {
        return None;
    }
    let components = match patch {
        Some(tag) => encode_bytes(&tag.to_network_bytes().ok()?),
        None => String::new(),
    };
    let damage = i32::try_from(stack.damage()).ok()?;
    let max_damage = i32::try_from(host.max_damage(stack.item()).unwrap_or(0)).ok()?;
    let key = AeKey::item(&id, &components, damage, max_damage);
    // The original port's cell compound keeps each encoded key in one Java NBT string.
    (key_text(&key).len() <= usize::from(u16::MAX)).then_some(key)
}

pub(crate) fn stack_for_key(host: &dyn Host, key: &AeKey, count: u32) -> Option<ItemStack> {
    if key.key_type()!=KeyType::Items {return None;}
    let mut stack = item_stack(host, key.id(), count)?;
    stack.set_components(decode_components(key.components())?).ok()?;
    Some(stack)
}

pub(crate) fn key_for_fluid(host:&dyn Host,resource:&FluidResource)->Option<AeKey> {
    let stack=resource.to_stack(1);
    let id=match stack.fluid {FluidIdentity::Resolved(key)=>key.id(host),FluidIdentity::Unresolved(key)=>key.id(host),_=>return None};
    Identifier::parse(&id).ok()?;
    let components=stack.components.as_ref().map(|patch|Tag::Compound(patch.as_nbt().clone()).to_network_bytes().ok().map(|bytes|encode_bytes(&bytes)))
        .unwrap_or_else(||Some(String::new()))?;
    Some(AeKey::fluid(&id,&components))
}

pub(crate) fn fluid_for_key(host:&dyn Host,key:&AeKey)->Option<FluidResource> {
    if key.key_type()!=KeyType::Fluids {return None;}
    let mut stack=FluidStack::new(host.fluid_key(key.id())?,1);
    let components=decode_components(key.components())?;
    if !components.is_empty() {stack.components=Some(Box::new(components.into()));}
    Some(FluidResource::of(&stack))
}

const FLUID_DISPLAY:&str="ae2:fluid_display";
const FLUID_AMOUNT:&str="ae2:fluid_amount";

/// An icon sent only to virtual terminal/filter slots. The fluid key and
/// millibucket count live in custom data; the icon is never a stored bucket.
pub(crate) fn fluid_icon(host:&dyn Host,key:&AeKey,amount:u32)->Option<ItemStack> {
    if key.key_type()!=KeyType::Fluids {return None;}
    let mut stack=match host.fluid_bucket(key.id()){
        Some(bucket)=>ItemStack::of(bucket),
        None=>item_stack(host,"minecraft:bucket",1)?,
    };
    let name=key.id().split(':').next_back()?.replace('_'," ");
    let display=match key.id() {
        "minecraft:water"=>Text::translate("block.minecraft.water",Vec::new()),
        "minecraft:lava"=>Text::translate("block.minecraft.lava",Vec::new()),
        _=>Text::literal(name),
    };
    let label=Text::literal(KeyType::Fluids.format_amount(i64::from(amount),crate::core::AmountFormat::Full));
    let _=stack.set_display(host,Some(&display),&[label]);
    let mut patch=stack.components().map(Compound::from).unwrap_or_default();
    let mut custom=Compound::new();
    custom.insert(FLUID_DISPLAY.into(),Tag::String(key_text(key).as_str().into()));
    custom.insert(FLUID_AMOUNT.into(),Tag::Long(i64::from(amount)));
    patch.insert(CUSTOM_DATA.into(),Tag::Compound(custom));
    stack.set_components(patch).ok()?;
    Some(stack)
}

pub(crate) fn displayed_fluid(stack:&ItemStack)->Option<(AeKey,u32)> {
    let patch=stack.components()?;
    let data=patch.as_nbt().get(&CUSTOM_DATA.into())?;
    let Tag::String(value)=data.get(FLUID_DISPLAY)? else{return None;};
    let key=parse_key(&value.to_string().ok()?)?;
    if key.key_type()!=KeyType::Fluids {return None;}
    let Tag::Long(amount)=data.get(FLUID_AMOUNT)? else{return None;};
    Some((key,u32::try_from(*amount).ok()?))
}

pub(crate) fn display_key(host:&dyn Host,stack:&ItemStack)->Option<AeKey> {
    if let Some(patch)=stack.components()
        && let Some(Tag::String(encoded))=patch.as_nbt().get(&CUSTOM_DATA.into()).and_then(|tag|tag.get("ae2:resource_display")){
        return parse_key(&encoded.to_string().ok()?).filter(|k|matches!(k.key_type(),KeyType::Custom(_)));
    }
    displayed_fluid(stack).map(|(key,_)|key).or_else(||key_for_stack(host,stack))
}

pub(crate) fn display_resource(host:&dyn Host,key:&AeKey,amount:u32)->Option<ItemStack> {
    if matches!(key.key_type(),KeyType::Custom(_)){return crate::api::custom_icon(host,key,i64::from(amount));}
    if key.key_type()==KeyType::Fluids {fluid_icon(host,key,amount)} else {stack_for_key(host,key,amount)}
}

/// In c666da0 GameBucket::insert uses a fluid-id table that may be missing
/// in WASM. Resolve plain buckets by querying both sides of the host registry.
/// Other containers and fluids with components stay with their own handlers.
pub(crate) fn fill_bucket(
    host: &mut dyn ServerHost, tx: &Transaction, place: &ItemPlace,
    key: &AeKey, available: u32,
) -> Option<u32> {
    if key.key_type()!=KeyType::Fluids || !key.components().is_empty()
        || place.stack(host)?.item().id(host)!="minecraft:bucket" {return None;}
    let bucket=host.fluid_bucket(key.id())?;
    if host.bucket_fluid(bucket)?.id(host)!=key.id() {return None;}
    let full=ItemResource::of(&ItemStack::of(bucket));
    Some(if available>=1000 && place.exchange(host,tx,&full,1)==1 {1000} else {0})
}

pub(crate) fn fluid_filter(host:&mut dyn ServerHost,place:&ItemPlace)->Option<ItemStack> {
    let handler=place.capability(host,&ITEM_FLUIDS)?;
    let resource=(0..handler.size(host)).find_map(|slot|handler.resource(host,slot))?;
    let key=key_for_fluid(host,&resource)?;
    fluid_icon(host,&key,1000)
}

fn read_entries(cell: &Tag) -> Option<CellContents> {
    let Tag::List(keys) = cell.get("k")? else { return None };
    let Tag::LongArray(amounts) = cell.get("a")? else { return None };
    if keys.len() != amounts.len() || keys.len() > 63 {
        return None;
    }
    let mut contents = CellContents {
        keys: Vec::with_capacity(keys.len()), amounts: Vec::with_capacity(keys.len()), item_count: 0,
    };
    for (entry, &amount) in keys.iter().zip(amounts) {
        let Tag::String(text) = entry else { return None };
        let key = parse_key(&text.to_string().ok()?)?;
        if amount <= 0 {
            return None;
        }
        contents.keys.push(key);
        contents.amounts.push(amount);
        contents.item_count = contents.item_count.checked_add(amount)?;
    }
    // Compare borrowed keys only after the backing vector is complete.
    if contents.keys.len() <= 6 {
        if contents.keys.iter().enumerate().any(|(i,k)| contents.keys[..i].contains(k)) { return None; }
    } else {
        let mut seen = std::collections::HashSet::with_capacity(contents.keys.len());
        if !contents.keys.iter().all(|k| seen.insert(k)) { return None; }
    }
    Some(contents)
}

fn write_entries(contents: &CellContents) -> Tag {
    let mut payload = Compound::new();
    let keys = contents.keys.iter().map(|key| Tag::String(key_text(key).as_str().into())).collect();
    payload.insert("k".into(), Tag::List(keys));
    payload.insert("a".into(), Tag::LongArray(contents.amounts.clone()));
    Tag::Compound(payload)
}

pub(crate) fn read_inventory(host: &dyn Host, stack: &ItemStack) -> Option<BasicCellInventory> {
    let cell_type = cell_type(&stack.item().id(host))?;
    inventory_for_type(stack, cell_type)
}

pub(crate) fn cell_status(stack: &ItemStack, cell_type: CellType) -> CellState {
    inventory_for_type(stack, cell_type).map_or(CellState::Absent, |cell| cell.status())
}

fn cell_data<'a>(stack: &'a ItemStack, name: &str) -> Option<&'a Tag> {
    stack.components()?.as_nbt().get(&CUSTOM_DATA.into())?.get(name)
}

fn validated_contents(stack: &ItemStack, cell_type: CellType) -> Option<CellContents> {
    let contents = match cell_data(stack, CELL_KEY) {
        Some(tag) => read_entries(tag)?,
        None => CellContents::default(),
    };
    // Refuse malformed amounts before the capacity calculation in BasicCellInventory.
    if contents.item_count > cell_type.total_bytes * cell_type.key_type.amount_per_byte()
        || contents.keys.len()>cell_type.total_types as usize || contents.keys.iter().any(|key|key.key_type()!=cell_type.key_type) {
        return None;
    }
    Some(contents)
}

pub(crate) fn inventory_for_type(stack: &ItemStack, cell_type: CellType) -> Option<BasicCellInventory> {
    let contents = validated_contents(stack, cell_type)?;
    let settings = cell_settings(stack);
    let has = |card| settings.cards.contains(&Some(card));
    use crate::upgrades::Card;
    let upgrades = CellUpgrades { inverter: has(Card::Inverter), fuzzy: has(Card::Fuzzy),
        equal_distribution: has(Card::Equal), void: has(Card::Void) };
    let fuzzy = settings.fuzzy();
    let config: Vec<_> = settings.filters.into_iter().flatten().collect();
    Some(BasicCellInventory::new(cell_type, &config, fuzzy, upgrades, &contents))
}

pub(crate) struct CellSettings {
    pub filters: [Option<AeKey>; 63],
    pub cards: [Option<crate::upgrades::Card>; 4],
    pub mode: usize,
}

impl CellSettings {
    pub(crate) fn fuzzy(&self) -> FuzzyMode { FuzzyMode::VALUES[self.mode] }
}

pub(crate) fn cell_settings(stack: &ItemStack) -> CellSettings {
    let mut settings = CellSettings { filters: std::array::from_fn(|_| None), cards: [None; 4], mode: 0 };
    let Some(config) = cell_data(stack, CONFIG_KEY) else { return settings };
    if let Some(Tag::List(filters)) = config.get("filters") {
        for (slot, filter) in settings.filters.iter_mut().zip(filters) {
            if let Tag::String(text) = filter { *slot = text.to_string().ok().and_then(|text| parse_key(&text)); }
        }
    }
    if let Some(Tag::List(cards)) = config.get("cards") {
        for (slot, card) in settings.cards.iter_mut().zip(cards) {
            if let Tag::String(id) = card { *slot = id.to_string().ok().and_then(|id| crate::upgrades::Card::from_id(&id)); }
        }
    }
    if let Some(Tag::Byte(mode)) = config.get("fuzzy") { settings.mode = (*mode).clamp(0, 4) as usize; }
    settings
}

pub(crate) fn cell_keys(stack: &ItemStack) -> Vec<AeKey> {
    cell_data(stack, CELL_KEY).and_then(read_entries)
        .map(|contents| contents.keys).unwrap_or_default()
}

pub(crate) fn write_cell_settings(mut stack: ItemStack, settings: &CellSettings) -> Option<ItemStack> {
    let mut patch = stack.components().map(Compound::from).unwrap_or_default();
    let mut custom = match patch.remove(&CUSTOM_DATA.into()) {
        Some(Tag::Compound(data)) => data,
        None => Compound::new(),
        Some(_) => return None,
    };
    if settings.filters.iter().all(Option::is_none) && settings.cards.iter().all(Option::is_none) && settings.mode == 0 {
        custom.remove(&CONFIG_KEY.into());
    } else {
        let mut config = Compound::new();
        config.insert("filters".into(), Tag::List(settings.filters.iter().map(|key| {
            let value = key.as_ref().map(key_text).unwrap_or_default();
            Tag::String(value.as_str().into())
        }).collect()));
        config.insert("cards".into(), Tag::List(settings.cards.iter().map(|card| Tag::String(card.map_or("", |card| card.id()).into())).collect()));
        config.insert("fuzzy".into(), Tag::Byte(settings.mode as i8));
        custom.insert(CONFIG_KEY.into(), Tag::Compound(config));
    }
    if !custom.is_empty() {
        patch.remove(&"!minecraft:custom_data".into());
        patch.insert(CUSTOM_DATA.into(), Tag::Compound(custom));
    }
    stack.set_components(patch).ok()?;
    Some(stack)
}

pub(crate) fn write_inventory(stack: &mut ItemStack, contents: &CellContents) -> Result<(), ()> {
    let mut patch = stack.components().map(|components| components.as_nbt().clone()).unwrap_or_default();
    let mut custom = match patch.remove(&CUSTOM_DATA.into()) {
        Some(Tag::Compound(data)) => data,
        Some(_) => return Err(()),
        None => Compound::new(),
    };
    if contents.keys.is_empty() {
        custom.remove(&CELL_KEY.into());
    } else {
        custom.insert(CELL_KEY.into(), write_entries(contents));
        patch.remove(&"!minecraft:custom_data".into());
    }
    if !custom.is_empty() {
        patch.insert(CUSTOM_DATA.into(), Tag::Compound(custom));
    }
    stack.set_components(patch).map_err(|_| ())
}

pub(crate) const CREATIVE: &str = "ae2:creative_storage_cell";

// A creative cell exposes precisely the resources partitioned in the workbench.
// Nothing is persisted on extraction, and unlisted resources go to other cells.
struct CreativeCell(Vec<AeKey>);
impl MeStorage for CreativeCell {
    fn insert(&mut self,key:&AeKey,amount:i64,_:Actionable)->i64 {
        if self.0.contains(key) { amount.max(0) } else { 0 }
    }
    fn extract(&mut self,key:&AeKey,amount:i64,action:Actionable)->i64 { self.insert(key,amount,action) }
    fn available_stacks(&self,out:&mut KeyCounter) {
        for key in &self.0 { out.add(key, i64::from(i32::MAX)); }
    }
    fn is_preferred_for(&self,key:&AeKey)->bool { self.0.contains(key) }
    fn as_any(&mut self)->&mut dyn std::any::Any {self}
}
// Compare revisions with the same profile. Timings are diagnostic, not CI thresholds.
#[test]
#[ignore = "manual storage benchmark"]
fn storage_hot_paths() {
    use std::{hint::black_box, time::Instant};
    fn measure(name: &str, mut work: impl FnMut()) {
        work();
        let mut times = [0; 7];
        for t in &mut times {
            let start = Instant::now();
            work();
            *t = start.elapsed().as_nanos();
        }
        times.sort_unstable();
        eprintln!("{name} median {} ns", times[3]);
    }
    let mut storage = Storage { cells: Vec::new(), external: Vec::new(), network: NetworkStorage::new() };
    for size in [100, 500, 1000] {
        measure(&format!("mount {size}"), || {
            let mut network = NetworkStorage::new();
            for id in 0..size {
                network.mount(id, (id % 8) as i32, CreativeCell(Vec::new()));
            }
            black_box(network);
        });
    }
    let keys: Vec<_> = (0..2000).map(|n| AeKey::item("minecraft:stone", &format!("v{n}"), 0, 0)).collect();
    for (i, chunk) in keys.chunks(10).enumerate() {
        storage.network.mount(i as u64, (i % 8) as i32, Box::new(CreativeCell(chunk.to_vec())));
    }
    let fresh = || {
        let mut mounted = Storage { cells: Vec::new(), external: Vec::new(), network: NetworkStorage::new() };
        for (i, chunk) in keys.chunks(10).enumerate() {
            mounted.network.mount(i as u64, (i % 8) as i32, Box::new(CreativeCell(chunk.to_vec())));
        }
        mounted
    };
    let indexed = || fresh().unsorted_entries().into_iter().collect::<std::collections::HashMap<_, _>>();
    let direct = || fresh().terminal_stock();
    assert_eq!(indexed(), direct());
    measure("fresh indexed display 2000", || { black_box(indexed()); });
    measure("fresh direct display 2000", || { black_box(direct()); });
    assert_eq!(storage.unsorted_entries().len(), keys.len());
    measure("64 exact counts", || {
        for k in &keys[..64] { assert_eq!(storage.amount(black_box(k)), i64::from(i32::MAX)); }
    });
    measure("list 2000 variants", || { black_box(storage.unsorted_entries()); });
    measure("64 simulated inserts", || {
        for k in &keys[..64] { assert_eq!(storage.network.insert(black_box(k), 1, Actionable::Simulate), 1); }
    });
}

#[test]
#[ignore = "manual cell component benchmark"]
fn cell_component_reads() {
    use std::{hint::black_box, time::Instant};
    let mut host = mod_api::testing::FakeHost::new();
    let id = "ae2:item_storage_cell_1k";
    host.registries.resolve_items([Identifier::parse(id).unwrap()]).unwrap();
    let mut stack = item_stack(&host, id, 1).unwrap();
    let keys = (0..63).map(|i| AeKey::item(&format!("test:item_{i}"), "", 0, 0)).collect();
    write_inventory(&mut stack, &CellContents { keys, amounts: vec![32; 63], item_count: 2016 }).unwrap();
    let copied = || {
        let patch = black_box(&stack).components().map(Compound::from).unwrap_or_default();
        black_box(patch.get(&CUSTOM_DATA.into()).and_then(|tag| tag.get(CELL_KEY))).is_some()
    };
    let borrowed = || black_box(cell_data(black_box(&stack), CELL_KEY)).is_some();
    assert!(copied() && borrowed());
    for (name, lookup) in [("copied", &copied as &dyn Fn() -> bool), ("borrowed", &borrowed)] {
        let mut samples = [0; 7];
        for t in &mut samples {
            let start = Instant::now();
            for _ in 0..1000 { assert!(lookup()); }
            *t = start.elapsed().as_nanos();
        }
        samples.sort_unstable();
        eprintln!("1000 component lookups, {name} median {} ns", samples[3]);
    }
}

#[test]
fn amounts_span_multiple_creative_cells_without_u32_truncation() {
    let key = AeKey::item("minecraft:stone", "", 0, 0);
    let mut storage = Storage { cells: Vec::new(), external: Vec::new(), network: NetworkStorage::new() };
    for i in 0..3 {
        storage.network.mount(i,0,Box::new(CreativeCell(vec![key.clone()])));
    }
    assert_eq!(storage.terminal_stock()[&key], 3 * i64::from(i32::MAX));
    assert_eq!(storage.amount(&key), 3 * i64::from(i32::MAX));
}

#[test]
fn display_snapshot_matches_index_with_volatile_and_damage_variants() {
    let mut storage = Storage { cells: Vec::new(), external: Vec::new(), network: NetworkStorage::new() };
    let a = AeKey::item("minecraft:iron_pickaxe", "enchanted", 10, 250);
    let b = AeKey::item("minecraft:iron_pickaxe", "", 20, 250);
    let c = AeKey::item("minecraft:stone", "", 0, 0);
    storage.network.mount(0, 1, Box::new(CreativeCell(vec![a.clone(), b.clone()])));
    storage.network.mount_volatile(1, 0, Box::new(CreativeCell(vec![a.clone(), c.clone()])));
    let snapshot = storage.terminal_stock();
    assert_eq!(snapshot[&a], 2 * i64::from(i32::MAX));
    assert_eq!(snapshot[&b], i64::from(i32::MAX));
    assert_eq!(snapshot[&c], i64::from(i32::MAX));
    assert_eq!(snapshot, storage.unsorted_entries().into_iter().collect());
}

#[test]
fn creative_supplies_only_configured_resources() {
    let key=AeKey::item("minecraft:stone","",0,0);
    let mut cell=CreativeCell(vec![key.clone()]);
    for _ in 0..2 { assert_eq!(cell.extract(&key, 64, Actionable::Modulate),64); }
    assert_eq!(cell.insert(&AeKey::fluid("minecraft:water",""),1000,Actionable::Modulate),0);
}

struct MountedCell {
    /// The drive or chest holding the cell; `None` for the portable cell in
    /// `hand`.
    drive: Option<BlockEntityRef>,
    slot: u32,
    hand: Option<u128>,
    stack: ItemStack,
}

struct ExternalSlot {
    original: Option<AeKey>,
    original_count: u32,
    key: Option<AeKey>,
    count: u32,
    extractable: u32,
    capacity: u32,
}

trait StorageResource: Sized + 'static {
    const KEY_TYPE: KeyType;
    fn storage_key(&self, host:&dyn Host)->Option<AeKey>;
    fn resource_for(host:&dyn Host,key:&AeKey)->Option<Self>;
}

impl StorageResource for ItemResource {
    const KEY_TYPE:KeyType=KeyType::Items;
    fn storage_key(&self,host:&dyn Host)->Option<AeKey>{key_for_stack(host,self.as_stack())}
    fn resource_for(host:&dyn Host,key:&AeKey)->Option<Self>{stack_for_key(host,key,1).map(|stack|ItemResource::of(&stack))}
}
impl StorageResource for FluidResource {
    const KEY_TYPE:KeyType=KeyType::Fluids;
    fn storage_key(&self,host:&dyn Host)->Option<AeKey>{key_for_fluid(host,self)}
    fn resource_for(host:&dyn Host,key:&AeKey)->Option<Self>{fluid_for_key(host,key)}
}

struct ExternalInventory<R:StorageResource> {
    config: crate::buses::StorageBusConfig,
    handler: Capability<dyn ResourceHandler<R>>,
    entity: Option<BlockEntityRef>,
    slots: Vec<ExternalSlot>,
}

impl<R:StorageResource> ExternalInventory<R> {
    fn new(host: &mut dyn ServerHost, handler: Capability<dyn ResourceHandler<R>>,
        config: crate::buses::StorageBusConfig, entity: Option<BlockEntityRef>) -> Self {
        let slots = host.transaction(|host, tx| {
            let slots = (0..handler.size(host)).map(|index| {
                let resource = handler.resource(host, index);
                let key = resource.as_ref().and_then(|resource| resource.storage_key(host));
                let count = handler.amount(host, index);
                let extractable = resource.as_ref().map_or(0, |resource| handler.extract(host, tx, index, resource, count))
                    .min(count);
                ExternalSlot { original: key.clone(), original_count: count, key, count, extractable, capacity: 0 }
            }).collect::<Vec<_>>();
            // Query sided extraction without committing any change to the attached inventory.
            Err::<(), _>(slots)
        }).unwrap_err();
        Self { config, handler, entity, slots }
    }

    fn accepts(&self, key: &AeKey) -> bool {
        key.key_type()==R::KEY_TYPE && (self.config.filter.is_empty() || self.config.filter.is_listed(key) != self.config.inverted)
    }

    fn prepare_insert(&mut self, host: &mut dyn ServerHost, key: &AeKey) {
        let resource = R::resource_for(host,key);
        for (index, slot) in self.slots.iter_mut().enumerate() {
            slot.capacity = resource.as_ref().filter(|resource| self.handler.is_valid(host, index, resource))
                .map_or(0, |resource| self.handler.capacity(host, index, resource));
        }
    }

    fn write(&self, host: &mut dyn ServerHost, tx: &Transaction) -> Result<bool, ()> {
        let mut changed = false;
        for (index, slot) in self.slots.iter().enumerate() {
            if slot.key == slot.original && slot.count == slot.original_count { continue; }
            let current = self.handler.resource(host, index).and_then(|resource| resource.storage_key(host));
            if current != slot.original || self.handler.amount(host, index) != slot.original_count { return Err(()); }
            let same = slot.key == slot.original;
            let remove = if same { slot.original_count.saturating_sub(slot.count) } else { slot.original_count };
            let add = if same { slot.count.saturating_sub(slot.original_count) } else { slot.count };
            if remove > 0 {
                let resource = R::resource_for(host,slot.original.as_ref().ok_or(())?).ok_or(())?;
                if self.handler.extract(host, tx, index, &resource, remove) != remove { return Err(()); }
            }
            if add > 0 {
                let resource = R::resource_for(host,slot.key.as_ref().ok_or(())?).ok_or(())?;
                if self.handler.insert(host, tx, index, &resource, add) != add { return Err(()); }
            }
            changed = true;
        }
        Ok(changed)
    }
}

impl<R:StorageResource> MeStorage for ExternalInventory<R> {
    fn insert(&mut self, key: &AeKey, amount: i64, action: Actionable) -> i64 {
        if !self.config.insert || !self.accepts(key) { return 0; }
        let mut remaining = amount;
        for existing in [true, false] {
            for slot in &mut self.slots {
                if remaining <= 0 { return amount; }
                let matches = slot.key.as_ref() == Some(key);
                if if existing { !matches } else { slot.count != 0 } { continue; }
                let moved = remaining.min(i64::from(slot.capacity.saturating_sub(slot.count))) as u32;
                if moved == 0 { continue; }
                if action == Actionable::Modulate {
                    slot.key = Some(key.clone());
                    slot.count += moved;
                    slot.extractable = slot.extractable.saturating_add(moved);
                }
                remaining -= i64::from(moved);
            }
        }
        if self.config.void_overflow { amount } else { amount - remaining }
    }

    fn extract(&mut self, key: &AeKey, amount: i64, action: Actionable) -> i64 {
        if key.key_type()!=R::KEY_TYPE || !self.config.extract || (self.config.filter_extract && !self.accepts(key)) { return 0; }
        let mut remaining = amount;
        for slot in &mut self.slots {
            if slot.key.as_ref() != Some(key) { continue; }
            let moved = remaining.min(i64::from(slot.count.min(slot.extractable))) as u32;
            if action == Actionable::Modulate {
                slot.count -= moved;
                slot.extractable -= moved;
                if slot.count == 0 { slot.key = None; }
            }
            remaining -= i64::from(moved);
            if remaining == 0 { break; }
        }
        amount - remaining
    }

    fn available_stacks(&self, out: &mut KeyCounter) {
        for slot in &self.slots {
            if let Some(key) = &slot.key && (!self.config.filter_extract || self.accepts(key)) {
                let count = if self.config.show_inaccessible { slot.count } else if self.config.extract { slot.extractable } else { 0 };
                out.add(key, i64::from(count));
            }
        }
    }

    fn is_preferred_for(&self, key: &AeKey) -> bool {
        (!self.config.filter.is_empty() && self.accepts(key)) || self.slots.iter().any(|slot| slot.key.as_ref() == Some(key))
    }

    fn as_any(&mut self) -> &mut dyn std::any::Any { self }
}

/// A Storage Bus facing an unconfigured Interface can expose a separate ME
/// network in the same way as an inventory. The recursion tracks visited
/// networks so loops and parallel buses cannot count a cell twice.
struct SubnetworkStorage {
    config: crate::buses::StorageBusConfig,
    storage: Storage,
}

impl SubnetworkStorage {
    fn accepts(&self,key:&AeKey)->bool {
        self.config.filter.is_empty() || self.config.filter.is_listed(key)!=self.config.inverted
    }
}

impl MeStorage for SubnetworkStorage {
    fn insert(&mut self,key:&AeKey,amount:i64,action:Actionable)->i64 {
        if !self.config.insert || !self.accepts(key) {return 0;}
        let moved=self.storage.network.insert(key,amount,action);
        if self.config.void_overflow {amount} else {moved}
    }
    fn extract(&mut self,key:&AeKey,amount:i64,action:Actionable)->i64 {
        if !self.config.extract || (self.config.filter_extract && !self.accepts(key)) {return 0;}
        self.storage.network.extract(key,amount,action)
    }
    fn available_stacks(&self,out:&mut KeyCounter) {
        if !self.config.extract && !self.config.show_inaccessible {return;}
        let mut stock=KeyCounter::new();
        self.storage.network.available_stacks(&mut stock);
        for (key,count) in stock.iter() {
            if !self.config.filter_extract || self.accepts(key) {out.add(key,count);}
        }
    }
    fn is_preferred_for(&self,key:&AeKey)->bool {
        if !self.config.filter.is_empty() && self.accepts(key) {return true;}
        let mut stock=KeyCounter::new();
        self.storage.network.available_stacks(&mut stock);
        stock.get(key)>0
    }
    fn as_any(&mut self)->&mut dyn std::any::Any {self}
}

pub(crate) struct Storage {
    cells: Vec<MountedCell>,
    external: Vec<u64>,
    network: NetworkStorage<Box<dyn MeStorage>>,
}

impl Storage {
    // Cross-level transfers require a validated slot pair in bridge::exchange.
    // Return only counts: no writable mount may escape into a crafting plan.
    pub(crate) fn remote_stock(host:&mut dyn ServerHost, access:&crate::power::PoweredStorage) -> Vec<(AeKey,i64)> {
        if access.links.is_empty(){return Vec::new();}
        let mut holders=std::collections::HashSet::new();
        for &link in &access.links {
            if let Some((far,remote))=crate::quantum::remote(host,link){
                for &p in remote.iter() {
                    if !holders.contains(&(far,p)) && far.block_state(host,p).is_some_and(|s|
                        matches!(s.block().id(host).as_str(),crate::DRIVE|crate::devices::CHEST)
                        &&s.property(&host.block_states(),"powered").ok().flatten()==Some("true")){
                        holders.insert((far,p));
                    }
                }
            }
        }
        let mut storage=Self {cells:Vec::new(),external:Vec::new(),network:NetworkStorage::new()};
        Self::mount_drives(&mut storage,host,holders);
        let stock = storage.display_counts();
        let mut entries = Vec::with_capacity(stock.size());
        entries.extend(stock.into_nonzero());
        entries
    }

    fn mount_drives(storage:&mut Self,host:&mut dyn ServerHost,holders:impl IntoIterator<Item=(LevelRef,[i32;3])>){
        for (level,pos) in holders {
            let Some(drive) = host.block_entity(level, pos) else { continue };
            let priority=crate::devices::priority(host,drive);
            for slot in 0..if block_is(host,level,pos,crate::devices::CHEST){1}else{DRIVE_SLOTS as u32} {
                let Ok(Some(stack)) = drive.item_slot(host, slot) else { continue };
                let cell:Box<dyn MeStorage> = if stack.item().id(host)==CREATIVE {
                    let mut keys=Vec::new();
                    for key in cell_settings(&stack).filters.into_iter().flatten() {
                        if !keys.contains(&key) { keys.push(key); }
                    }
                    Box::new(CreativeCell(keys))
                } else if let Some(inv)=read_inventory(host,&stack) { Box::new(inv) }
                else if let Some(cell)=crate::api::cell_handler(&stack).and_then(|handler|handler.open(host,&stack)) { Box::new(crate::api::AddonCell(cell)) }
                else { continue };
                storage.network.mount(storage.cells.len() as u64, priority, cell);
                storage.cells.push(MountedCell { drive: Some(drive), slot, hand: None, stack });
            }
        }
    }

    pub(crate) fn from_network(host: &mut dyn ServerHost, level: LevelRef, access: &crate::power::PoweredStorage) -> Self {
        Self::from_network_inner(host,level,access,&mut std::collections::HashSet::new(),&mut std::collections::HashSet::new(),0)
    }

    fn from_network_inner(host:&mut dyn ServerHost,level:LevelRef,access:&crate::power::PoweredStorage,
        visited:&mut std::collections::HashSet<[i32;3]>,seen:&mut std::collections::HashSet<[i32;3]>,depth:usize,
    )->Self {
        let mut storage = Self { cells: Vec::new(), external: Vec::new(), network: NetworkStorage::new() };
        if let Some(player) = access.portable {
            let hand = ItemPlace::PlayerHand { player, hand: Hand::Main };
            if let Some(stack) = hand.stack(host) && crate::portable::cell_type(&stack.item().id(host)).is_some()
                && let Some(cell) = read_inventory(host, &stack) {
                storage.network.mount(0, 0, Box::new(cell));
                storage.cells.push(MountedCell { drive: None, slot: 0, hand: Some(player), stack });
            }
            return storage;
        }
        if depth>=16 || !visited.insert(access.anchor) {return storage;}
        Self::mount_drives(&mut storage,host,access.drives.iter().map(|&p|(level,p)));
        for &(pos,block) in &access.addons {
            if let Some((priority,inventory))=crate::api::external(block).and_then(|open|open(host,level,pos)){
                let id=(storage.cells.len()+storage.external.len())as u64;
                storage.network.mount(id,priority,Box::new(crate::api::Mounted(inventory,level,pos,false)));
                storage.external.push(id);
            }
        }
        let mut buses: Vec<_> = access.buses.iter().collect();
        buses.sort_unstable_by_key(|&(&pos, _)| pos);
        for (&pos, &mask) in buses {
            let Some(data) = crate::cables::data_at(host,level,pos) else { continue; };
            let mounted = crate::cables::mounted_id(host, level, pos).is_some();
            for face in Direction::ALL {
                if mask & (1 << face as u8) == 0 { continue; }
                if mounted && crate::cables::installed(&data, face) == Some(crate::buses::Kind::Formation) {
                    let config = crate::buses::storage_config(host, &data, Some(face));
                    let plane = crate::parts::FormationStorage::new(host, level, pos, face, config);
                    let id = (storage.cells.len() + storage.external.len()) as u64;
                    storage.network.mount(id, plane.config.priority, Box::new(plane));
                    storage.external.push(id);
                    continue;
                }
                if mounted {
                    if crate::cables::installed(&data, face) != Some(crate::buses::Kind::Storage) { continue; }
                } else if !block_is(host, level, pos, crate::buses::STORAGE) || crate::buses::inventory_face(host, level, pos) != Some(face) { continue; }
                let target = crate::autocrafting::neighbor(pos, face);
                if access.drives.contains(&target) || access.interfaces.contains(&target) || !seen.insert(target) { continue; }
                let config = crate::buses::storage_config(host, &data, mounted.then_some(face));
                let id = (storage.cells.len() + storage.external.len()) as u64;
                if crate::interface::unconfigured(host,level,target,face.opposite()) && let Some(subnet)=if crate::cables::mounted_id(host,level,target).is_some(){crate::power::access_mounted(host,level,target).and_then(|(network,mask)|(mask&(1<<face.opposite() as u8)!=0).then_some(network))}else{crate::power::autocrafting_network(host,level,target)} {
                    if visited.contains(&subnet.anchor) {continue;}
                    let nested=Self::from_network_inner(host,level,&subnet,visited,seen,depth+1);
                    storage.network.mount(id,config.priority,Box::new(SubnetworkStorage {config,storage:nested}));
                    storage.external.push(id);
                    continue;
                }
                let target_entity = host.block_entity(level, target);
                if let Some(handler) = level.capability(host, &ITEMS, target, Some(face.opposite())) {
                    if handler.size(host)>0 {
                    let inventory = ExternalInventory::new(host, handler, config.clone(), target_entity);
                    storage.network.mount(id, inventory.config.priority, Box::new(inventory));
                    storage.external.push(id);
                    }
                }
                if let Some(port)=crate::api::block_port(host,level,target,face.opposite())
                    && let Some(inventory)=crate::api::PortStorage::new(host,port,config.clone()){
                    let id=(storage.cells.len()+storage.external.len()) as u64;
                    storage.network.mount(id,config.priority,Box::new(inventory));
                    storage.external.push(id);
                }
                if let Some(handler)=level.capability(host,&FLUIDS,target,Some(face.opposite())) && handler.size(host)>0 {
                    let id=(storage.cells.len()+storage.external.len()) as u64;
                    let inventory=ExternalInventory::new(host,handler,config,target_entity);
                    storage.network.mount(id,inventory.config.priority,Box::new(inventory));
                    storage.external.push(id);
                }
            }
        }
        storage
    }

    pub(crate) fn has_cells(&self) -> bool {
        !self.cells.is_empty() || !self.external.is_empty()
    }

    pub(crate) fn amount(&mut self, key: &AeKey) -> i64 {
        self.network.stock().get(key)
    }

    // A page is discarded after drawing. Building the extraction index here
    // would copy every key and allocate a list of holders that nobody reads.
    fn display_counts(&self) -> KeyCounter {
        let mut stock = KeyCounter::new();
        self.network.available_stacks(&mut stock);
        stock
    }

    pub(crate) fn terminal_stock(&self) -> std::collections::HashMap<AeKey, i64> {
        let stock = self.display_counts();
        let mut entries = std::collections::HashMap::with_capacity(stock.size());
        entries.extend(stock.into_nonzero());
        entries
    }

    pub(crate) fn unsorted_entries(&mut self) -> Vec<(AeKey, i64)> {
        let stock = self.network.stock();
        let mut entries = Vec::with_capacity(stock.size());
        entries.extend(stock.iter().filter(|&(_,count)| count!=0)
            .map(|(key,count)| (key.clone(),count)));
        entries
    }

    pub(crate) fn entries(&mut self) -> Vec<(AeKey, i64)> {
        let mut entries = self.unsorted_entries();
        entries.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        entries
    }

    pub(crate) fn insert(&mut self, host: &mut dyn ServerHost, key: &AeKey, amount: u32) -> u32 {
        self.insert_mode(host,key,amount,Actionable::Modulate)
    }

    pub(crate) fn insert_mode(&mut self,host:&mut dyn ServerHost,key:&AeKey,amount:u32,mode:Actionable)->u32 {
        self.prepare_insert(host,key);
        self.network.insert(key,i64::from(amount),mode) as u32
    }

    fn prepare_insert(&mut self,host:&mut dyn ServerHost,key:&AeKey) {
        for &id in &self.external {
            let Some(storage)=self.network.get_mut(id) else {continue;};
            if let Some(inventory) = storage.as_any().downcast_mut::<ExternalInventory<ItemResource>>() {
                inventory.prepare_insert(host, key);
            } else if let Some(inventory)=storage.as_any().downcast_mut::<ExternalInventory<FluidResource>>() {
                inventory.prepare_insert(host, key);
            } else if let Some(subnet)=storage.as_any().downcast_mut::<SubnetworkStorage>() {
                subnet.storage.prepare_insert(host,key);
            } else if let Some(port)=storage.as_any().downcast_mut::<crate::api::PortStorage>(){
                port.prepare(host,key);
            } else if let Some(plane)=storage.as_any().downcast_mut::<crate::parts::FormationStorage>() {
                plane.prepare_insert(host,key);
            }
        }
    }

    pub(crate) fn extract(&mut self, key: &AeKey, amount: u32, action: Actionable) -> u32 {
        self.network.extract(key, i64::from(amount), action) as u32
    }

    pub(crate) fn write(&mut self, host: &mut dyn ServerHost, tx: &Transaction) -> Result<Vec<BlockEntityRef>, ()> {
        let mut changed = Vec::new();
        for (id, cell) in self.cells.iter_mut().enumerate() {
            let Some(storage) = self.network.get_mut(id as u64) else { continue };
            let previous;
            let mut contents = None;
            if let Some(addon) = storage.as_any().downcast_mut::<crate::api::AddonCell>() {
                // An add-on's cell (api::CellHandler) saves itself into its stack.
                previous = cell.stack.clone();
                if !addon.0.persist(&*host, &mut cell.stack) { return Err(()); }
            } else {
                let Some(saved) = storage.as_any().downcast_mut::<BasicCellInventory>().and_then(BasicCellInventory::persist) else { continue };
                // Skip the component copy for every unmodified cell.
                previous = cell.stack.clone();
                write_inventory(&mut cell.stack, &saved)?;
                contents = Some(saved);
            }
            if cell.stack.same_components(&previous) {
                continue;
            }
            if let Some(player) = cell.hand {
                // Rewrite only the cell payload: the same transaction may already
                // have drawn power from this item's battery.
                let Some(contents) = contents else { return Err(()) };
                let mut written = false;
                let place = ItemPlace::PlayerHand { player, hand: Hand::Main };
                if !place.edit(host, tx, |s| written = write_inventory(s, &contents).is_ok()) || !written {
                    return Err(());
                }
                continue;
            }
            let Some(drive) = cell.drive else { continue };
            let current=drive.item_slot(host,cell.slot).ok().flatten().ok_or(())?;
            if current!=previous{return Err(());}
            if !drive.set_item_slot(host, tx, cell.slot, Some(cell.stack.clone())).map_err(|_| ())? {
                return Err(());
            }
            if !changed.contains(&drive) {
                changed.push(drive);
            }
        }
        for &id in &self.external {
            let Some(storage)=self.network.get_mut(id) else {continue;};
            if let Some(inventory)=storage.as_any().downcast_mut::<ExternalInventory<ItemResource>>() {
                if inventory.write(host, tx)? && let Some(entity) = inventory.entity && !changed.contains(&entity) { changed.push(entity); }
            } else if let Some(inventory)=storage.as_any().downcast_mut::<ExternalInventory<FluidResource>>() {
                if inventory.write(host, tx)? && let Some(entity) = inventory.entity && !changed.contains(&entity) { changed.push(entity); }
            } else if let Some(plane)=storage.as_any().downcast_mut::<crate::parts::FormationStorage>() {
                plane.write(host, tx)?;
            } else if let Some(port)=storage.as_any().downcast_mut::<crate::api::PortStorage>(){
                port.commit(host,tx)?;
            } else if let Some(addon)=storage.as_any().downcast_mut::<crate::api::Mounted>() {
                if addon.3 && !addon.0.commit(host,tx,addon.1,addon.2){return Err(());}
            } else if let Some(subnet)=storage.as_any().downcast_mut::<SubnetworkStorage>() {
                for entity in subnet.storage.write(host,tx)? {
                    if !changed.contains(&entity) { changed.push(entity); }
                }
            }
        }
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cell_nbt_round_trips_distinct_component_variants() {
        let mut components = Compound::new();
        components.insert("minecraft:custom_name".into(), Tag::String("Apollo".into()));
        let encoded = encode_bytes(&Tag::Compound(components.clone()).to_network_bytes().unwrap());
        let named = AeKey::item("minecraft:iron_pickaxe", &encoded, 9, 250);
        let plain = AeKey::item("minecraft:iron_pickaxe", "", 0, 250);
        let contents = CellContents { keys: vec![named.clone(), plain], amounts: vec![1, 2], item_count: 3 };
        assert_eq!(read_entries(&write_entries(&contents)), Some(contents));
        assert_eq!(decode_components(named.components()), Some(components));
    }

    #[test]
    fn duplicate_or_overflowing_cell_records_are_left_unreadable() {
        let stone = AeKey::item("minecraft:stone", "", 0, 0);
        let dirt = AeKey::item("minecraft:dirt", "", 0, 0);
        let duplicate = CellContents { keys: vec![stone.clone(), stone.clone()], amounts: vec![1, 2], item_count: 3 };
        let overflow = CellContents { keys: vec![stone, dirt], amounts: vec![i64::MAX, 1], item_count: 0 };
        assert!(read_entries(&write_entries(&duplicate)).is_none());
        assert!(read_entries(&write_entries(&overflow)).is_none());
    }
}

#[cfg(test)]
mod fluid_storage_tests {
    use super::*;

    #[test]
    fn persisted_fluid_keys_are_distinct_from_item_keys() {
        let fluid = AeKey::fluid("minecraft:water", "");
        let item = AeKey::item("minecraft:water", "", 0, 0);
        assert_ne!(key_text(&fluid), key_text(&item));
        assert_eq!(parse_key(&key_text(&fluid)), Some(fluid));
        assert_eq!(parse_key(&key_text(&item)), Some(item));
    }

    #[test]
    fn fluid_cells_use_their_own_storage_limits() {
        let fluid = cell_type("ae2:fluid_storage_cell_1k").unwrap();
        let item = cell_type("ae2:item_storage_cell_1k").unwrap();
        assert_eq!(fluid.key_type, KeyType::Fluids);
        assert_eq!(fluid.total_types, 18);
        assert_eq!(fluid.upgrade_slots(), 3);
        assert_eq!(item.total_types, 63);
    }
}
