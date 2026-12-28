//! Read-only ITEM_STORAGE for standalone standard item cells. All writes still
//! require the existing AE2 paths for power, partitioning and transactions.
use super::*;

pub(crate) fn register_item_view(r: &mut dyn Registrar, id: &str, item: ItemKey, kind: CellType) {
    r.item_capability(&ITEM_STORAGE, id, move |_, at| {
        Some(Box::new(CellView { place: at.clone(), item, kind }) as Box<dyn ItemStorage>)
    });
}

struct CellView {
    place: ItemPlace,
    item: ItemKey,
    kind: CellType,
}

impl CellView {
    // Resolve the place on every call. A player may have swapped the stack
    // between two pages. Never cache an ItemStack or expose a different item.
    fn read(&self, host: &mut dyn ServerHost) -> Result<CellContents, StorageError> {
        self.place.stack(host)
            .filter(|s| s.item() == self.item && s.count() == 1)
            .and_then(|s| validated_contents(&s, self.kind))
            .ok_or_else(|| StorageError::Unavailable { owner: "ae2_horizon".into() })
    }
}

impl ItemStorage for CellView {
    fn amount(&self, host: &mut dyn ServerHost, resource: &ItemResource) -> Result<u64, StorageError> {
        let Some(key) = key_for_stack(host, resource.as_stack()) else { return Ok(0) };
        let saved = self.read(host)?;
        Ok(saved.keys.iter().position(|k| *k == key).map_or(0, |i| saved.amounts[i] as u64))
    }

    fn space_for(&self, _: &mut dyn ServerHost, _: &ItemResource) -> Result<u64, StorageError> { Ok(0) }

    fn insert(&self, _: &mut dyn ServerHost, _: &Transaction, _: &ItemResource, _: u64) -> u64 { 0 }

    fn extract(&self, _: &mut dyn ServerHost, _: &Transaction, _: &ItemResource, _: u64) -> u64 { 0 }

    fn page(&self, host: &mut dyn ServerHost, cursor: u64, page: &mut StoragePage)
        -> Result<Option<u64>, StorageError>
    {
        page.clear();
        let saved = self.read(host)?;
        // The persisted order is stable across calls. Hash map order is not.
        if cursor >= saved.keys.len() as u64 { return Ok(None); }
        for i in cursor as usize..saved.keys.len() {
            if page.room() == 0 { return Ok(Some(i as u64)); }
            if let Some(stack) = stack_for_key(host, &saved.keys[i], 1) {
                page.push(ItemResource::of(&stack), saved.amounts[i] as u64);
            }
        }
        Ok(None)
    }
}

#[test]
fn pages_are_stable_read_only_and_follow_the_current_stack() {
    let mut host = mod_api::testing::FakeHost::new();
    let id = "ae2:item_storage_cell_1k";
    host.registries.resolve_items([id, "minecraft:stone", "minecraft:dirt"]
        .map(|s| Identifier::parse(s).unwrap())).unwrap();
    let mut cell = item_stack(&host, id, 1).unwrap();
    let stone = item_stack(&host, "minecraft:stone", 1).unwrap();
    let dirt = item_stack(&host, "minecraft:dirt", 1).unwrap();
    let contents = CellContents {
        keys: vec![key_for_stack(&host, &stone).unwrap(), key_for_stack(&host, &dirt).unwrap()],
        amounts: vec![65, 2],
        item_count: 67,
    };
    write_inventory(&mut cell, &contents).unwrap();
    let view = CellView {
        place: ItemPlace::PlayerHand { player: 42, hand: Hand::Main },
        item: cell.item(),
        kind: cell_type(id).unwrap(),
    };
    host.join(42, 1).slots.insert(0, cell.clone());
    let resource = ItemResource::of(&stone);
    let mut page = StoragePage::new(1).unwrap();
    assert_eq!(view.amount(&mut host, &resource), Ok(65));
    assert_eq!(view.space_for(&mut host, &resource), Ok(0));
    assert_eq!(view.page(&mut host, 0, &mut page), Ok(Some(1)));
    assert_eq!(page.entries(), &[(resource.clone(), 65)]);
    assert_eq!(view.page(&mut host, 1, &mut page), Ok(None));
    assert_eq!(page.entries(), &[(ItemResource::of(&dirt), 2)]);
    assert_eq!(view.page(&mut host, u64::MAX, &mut page), Ok(None));
    assert!(page.entries().is_empty());
    let result: Result<(), ()> = host.transaction(|h, tx| {
        assert_eq!(view.extract(h, tx, &resource, 5), 0);
        assert_eq!(view.insert(h, tx, &resource, 5), 0);
        Ok(())
    });
    assert!(result.is_ok());
    assert_eq!(view.place.stack(&mut host), Some(cell));
    host.join(42, 1).slots.insert(0, stone);
    assert!(view.page(&mut host, 0, &mut page).is_err());
    assert!(page.entries().is_empty());
}
