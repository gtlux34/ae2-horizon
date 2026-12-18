//! Persistent item cells. The payload lives on the cell item, including when it leaves the drive.

use crate::core::{Actionable, AeKey, BasicCellInventory, CellContents, CellState, CellType, CellUpgrades, FuzzyMode, StorageTier};
use crate::grid::NetworkStorage;
use crate::DRIVE_SLOTS;
use mod_api::*;

const CUSTOM_DATA: &str = "minecraft:custom_data";
const CELL_KEY: &str = "ae2:cell";
const CONFIG_KEY: &str = "ae2:cell_config";

pub(crate) fn block_is(host: &dyn Host, level: LevelRef, pos: [i32; 3], id: &str) -> bool {
    level.block(host, pos).is_some_and(|block| block.id(host) == id)
}

pub(crate) fn cell_type(id: &str) -> Option<CellType> {
    let size = id.strip_prefix("ae2:item_storage_cell_")?;
    StorageTier::ALL.into_iter().find(|tier| tier.name_prefix == size).map(CellType::item_cell)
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
    format!("{}|{}|{}|{}", key.id(), key.fuzzy_search_value(), key.fuzzy_search_max_value(), key.components())
}

pub(crate) fn parse_key(text: &str) -> Option<AeKey> {
    let mut parts = text.splitn(4, '|');
    let id = parts.next()?;
    Identifier::parse(id).ok()?;
    let damage = parts.next()?.parse().ok()?;
    let max_damage = parts.next()?.parse().ok()?;
    Some(AeKey::item(id, parts.next()?, damage, max_damage))
}

pub(crate) fn key_for_stack(host: &dyn Host, stack: &ItemStack) -> Option<AeKey> {
    let id = stack.item().id(host);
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
    let mut stack = item_stack(host, key.id(), count)?;
    stack.set_components(decode_components(key.components())?).ok()?;
    Some(stack)
}

fn read_entries(cell: &Tag) -> Option<CellContents> {
    let Tag::List(keys) = cell.get("k")? else { return None };
    let Tag::LongArray(amounts) = cell.get("a")? else { return None };
    if keys.len() != amounts.len() || keys.len() > 63 {
        return None;
    }
    let mut contents = CellContents::default();
    let mut seen = std::collections::HashSet::new();
    for (entry, &amount) in keys.iter().zip(amounts) {
        let Tag::String(text) = entry else { return None };
        let key = parse_key(&text.to_string().ok()?)?;
        if amount <= 0 || !seen.insert(key.clone()) {
            return None;
        }
        contents.keys.push(key);
        contents.amounts.push(amount);
        contents.item_count = contents.item_count.checked_add(amount)?;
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

fn read_inventory(host: &dyn Host, stack: &ItemStack) -> Option<BasicCellInventory> {
    let cell_type = cell_type(&stack.item().id(host))?;
    inventory_for_type(stack, cell_type)
}

pub(crate) fn cell_status(stack: &ItemStack, tier: StorageTier) -> CellState {
    inventory_for_type(stack, CellType::item_cell(tier)).map_or(CellState::Absent, |cell| cell.status())
}

fn inventory_for_type(stack: &ItemStack, cell_type: CellType) -> Option<BasicCellInventory> {
    let patch = stack.components().map(Compound::from).unwrap_or_default();
    let contents = match patch.get(&CUSTOM_DATA.into()).and_then(|tag| tag.get(CELL_KEY)) {
        Some(tag) => read_entries(tag)?,
        None => CellContents::default(),
    };
    // Refuse malformed amounts before the capacity calculation in BasicCellInventory.
    if contents.item_count > cell_type.total_bytes * cell_type.key_type.amount_per_byte() {
        return None;
    }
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
    fn fuzzy(&self) -> FuzzyMode { FuzzyMode::VALUES[self.mode] }
}

pub(crate) fn cell_settings(stack: &ItemStack) -> CellSettings {
    let mut settings = CellSettings { filters: std::array::from_fn(|_| None), cards: [None; 4], mode: 0 };
    let patch = stack.components().map(Compound::from).unwrap_or_default();
    let Some(config) = patch.get(&CUSTOM_DATA.into()).and_then(|tag| tag.get(CONFIG_KEY)) else { return settings };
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
    let patch = stack.components().map(Compound::from).unwrap_or_default();
    patch.get(&CUSTOM_DATA.into()).and_then(|tag| tag.get(CELL_KEY)).and_then(read_entries)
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

fn write_inventory(stack: &mut ItemStack, contents: &CellContents) -> Result<(), ()> {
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

struct MountedCell {
    drive: BlockEntityRef,
    slot: u32,
    stack: ItemStack,
}

pub(crate) struct Storage {
    cells: Vec<MountedCell>,
    network: NetworkStorage<BasicCellInventory>,
}

impl Storage {
    pub(crate) fn from_drives(host: &dyn Host, level: LevelRef, drives: &[[i32; 3]]) -> Self {
        let mut storage = Self { cells: Vec::new(), network: NetworkStorage::new() };
        for &pos in drives {
            let Some(drive) = host.block_entity(level, pos) else { continue };
            for slot in 0..DRIVE_SLOTS as u32 {
                let Ok(Some(stack)) = drive.item_slot(host, slot) else { continue };
                let Some(cell) = read_inventory(host, &stack) else { continue };
                storage.network.mount(storage.cells.len() as u64, 0, cell);
                storage.cells.push(MountedCell { drive, slot, stack });
            }
        }
        storage
    }

    pub(crate) fn has_cells(&self) -> bool {
        !self.cells.is_empty()
    }

    pub(crate) fn entries(&mut self) -> Vec<(AeKey, i64)> {
        let mut entries: Vec<_> = self.network.contents().iter().map(|(key, count)| (key.clone(), count)).collect();
        entries.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        entries
    }

    pub(crate) fn insert(&mut self, key: &AeKey, amount: u32) -> u32 {
        self.network.insert(key, i64::from(amount), Actionable::Modulate) as u32
    }

    pub(crate) fn extract(&mut self, key: &AeKey, amount: u32, action: Actionable) -> u32 {
        self.network.extract(key, i64::from(amount), action) as u32
    }

    pub(crate) fn write(&mut self, host: &mut dyn ServerHost, tx: &Transaction) -> Result<Vec<BlockEntityRef>, ()> {
        let mut changed = Vec::new();
        for (id, cell) in self.cells.iter_mut().enumerate() {
            let Some(contents) = self.network.get_mut(id as u64).and_then(BasicCellInventory::persist) else { continue };
            let previous = cell.stack.clone();
            write_inventory(&mut cell.stack, &contents)?;
            if cell.stack.same_components(&previous) {
                continue;
            }
            if !cell.drive.set_item_slot(host, tx, cell.slot, Some(cell.stack.clone())).map_err(|_| ())? {
                return Err(());
            }
            if !changed.contains(&cell.drive) {
                changed.push(cell.drive);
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
