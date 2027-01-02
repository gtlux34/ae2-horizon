use super::*;
use std::{collections::BTreeMap, sync::Arc};

/// Immutable shared view. All observers of one network read the same sample at the end of a tick.
/// Live transfers and crafting always read the world, never this cache.
#[derive(Debug, Clone)]
pub struct Snapshot {
    pub anchor: Pos,
    /// Opaque, local to the running server. Compare for equality only.
    pub topology: u64,
    pub channels: u32,
    pub energy: i64,
    pub capacity: i64,
    pub stock: Arc<BTreeMap<AeKey, i64>>,
}
impl Snapshot {
    pub fn amount(&self, k: &AeKey) -> i64 {
        self.stock.get(k).copied().unwrap_or(0)
    }
    pub fn amounts(&self, keys: &[AeKey]) -> Vec<i64> {
        keys.iter().map(|k| self.amount(k)).collect()
    }
    pub fn search(&self, text: &str, offset: usize, limit: usize) -> Vec<(AeKey, i64)> {
        let text = text.to_ascii_lowercase();
        self.stock
            .iter()
            .filter(|(k, _)| k.id().contains(&text))
            .skip(offset)
            .take(limit.min(256))
            .map(|(k, n)| (k.clone(), *n))
            .collect()
    }
}
impl MeNetwork {
    pub fn snapshot(&self, h: &mut dyn ServerHost) -> Snapshot {
        Snapshot {
            anchor: self.network.anchor,
            topology: self.network.topology,
            channels: self.network.channels,
            energy: self.stored_energy(h),
            capacity: self.network.capacity_ae(h),
            stock: Arc::new(self.stacks(h).into_iter().collect()),
        }
    }
    pub fn amounts(&self, h: &mut dyn ServerHost, keys: &[AeKey]) -> Vec<i64> {
        self.snapshot(h).amounts(keys)
    }
    pub fn energy_capacity(&self, h: &mut dyn ServerHost) -> i64 {
        self.network.capacity_ae(h)
    }
    pub fn inject_energy(
        &self,
        h: &mut dyn ServerHost,
        tx: &Transaction,
        n: u32,
        mode: Actionable,
    ) -> TransferResult {
        self.energy_transfer(h, tx, n, true, mode)
    }
    pub fn extract_energy(
        &self,
        h: &mut dyn ServerHost,
        tx: &Transaction,
        n: u32,
        mode: Actionable,
    ) -> TransferResult {
        self.energy_transfer(h, tx, n, false, mode)
    }
    fn energy_transfer(
        &self,
        h: &mut dyn ServerHost,
        tx: &Transaction,
        n: u32,
        inject: bool,
        mode: Actionable,
    ) -> TransferResult {
        if h.transaction_current().as_ref() != Some(tx) {
            return Err(TransferError::InvalidTransaction);
        }
        let mut result = Err(TransferError::Energy);
        let outcome = h.transaction(|host, nested| {
            let moved = self
                .network
                .move_ae(host, nested, n, inject)
                .ok_or(TransferError::Energy)?;
            result = Ok(i64::from(moved));
            if mode == Actionable::Simulate {
                Err(TransferError::Energy)
            } else {
                Ok(i64::from(moved))
            }
        });
        if mode == Actionable::Simulate {
            result
        } else {
            outcome
        }
    }
}

/// Events describe net changes between samples, including removals (new amount zero).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Online,
    Offline,
    Topology,
    Energy(i64),
    Stock(AeKey, i64),
}
fn changes(old: Option<&Snapshot>, new: Option<&Snapshot>) -> Vec<Change> {
    let Some(n) = new else {
        return if old.is_some() {
            vec![Change::Offline]
        } else {
            vec![]
        };
    };
    let mut out = Vec::new();
    if old.is_none() {
        out.push(Change::Online);
    }
    if old.is_some_and(|o| {
        o.anchor != n.anchor
            || o.topology != n.topology
            || o.channels != n.channels
            || o.capacity != n.capacity
    }) {
        out.push(Change::Topology);
    }
    if old.map(|s| s.energy) != Some(n.energy) {
        out.push(Change::Energy(n.energy));
    }
    for (k, v) in n.stock.iter() {
        if old.is_none_or(|o| o.amount(k) != *v) {
            out.push(Change::Stock(k.clone(), *v));
        }
    }
    if let Some(o) = old {
        for k in o.stock.keys() {
            if !n.stock.contains_key(k) {
                out.push(Change::Stock(k.clone(), 0));
            }
        }
    }
    out
}
pub type Service = fn(&mut dyn ServerHost, LevelRef, Pos, Option<&Snapshot>, &[Change]);
#[derive(Clone)]
struct Subscription {
    id: &'static str,
    level: LevelRef,
    pos: Pos,
    interval: i64,
    callback: Service,
    last: Option<Arc<Snapshot>>,
}
static WATCH: Mutex<Vec<Subscription>> = Mutex::new(Vec::new());
/// Subscribe once per loaded node. Services also receive quiet ticks. Remove on unload.
pub fn watch_network(
    id: &'static str,
    level: LevelRef,
    pos: Pos,
    interval: u16,
    callback: Service,
) {
    let mut all = WATCH.lock().unwrap();
    if let Some(s) = all
        .iter_mut()
        .find(|s| s.id == id && s.level == level && s.pos == pos)
    {
        s.interval = i64::from(interval.max(1));
        s.callback = callback;
        return;
    }
    all.push(Subscription {
        id,
        level,
        pos,
        interval: i64::from(interval.max(1)),
        callback,
        last: None,
    });
}
pub fn unwatch_network(id: &str, l: LevelRef, p: Pos) {
    WATCH
        .lock()
        .unwrap()
        .retain(|s| s.id != id || s.level != l || s.pos != p);
}
pub(crate) fn clear_services() {
    WATCH.lock().unwrap().clear();
}
pub(crate) fn sample_services(h: &mut dyn ServerHost, l: LevelRef) {
    if WATCH.lock().unwrap().is_empty() {
        return;
    }
    let Some(t) = l.game_time(h) else { return };
    let due: Vec<_> = WATCH
        .lock()
        .unwrap()
        .iter()
        .filter(|s| s.level == l && t % s.interval == 0)
        .cloned()
        .collect();
    let mut cache = BTreeMap::new();
    let mut nodes = BTreeMap::new();
    let mut pending = Vec::new();
    for s in due {
        let current = nodes
            .entry(s.pos)
            .or_insert_with(|| {
                network_at(h, l, s.pos).map(|net| {
                    cache
                        .entry(net.network.anchor)
                        .or_insert_with(|| Arc::new(net.snapshot(h)))
                        .clone()
                })
            })
            .clone();
        let events = changes(s.last.as_deref(), current.as_deref());
        pending.push((s, current, events));
    }
    for (s, current, events) in pending {
        {
            let mut all = WATCH.lock().unwrap();
            let Some(rec) = all
                .iter_mut()
                .find(|r| r.id == s.id && r.level == l && r.pos == s.pos)
            else {
                continue;
            };
            rec.last = current.clone();
        }
        (s.callback)(h, l, s.pos, current.as_deref(), &events);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batches_and_removals() {
        let key = AeKey::fluid("minecraft:water", "");
        let old = Snapshot {
            anchor: [0; 3],
            topology: 1,
            channels: 8,
            energy: 10,
            capacity: 100,
            stock: Arc::new([(key.clone(), 9000000000)].into()),
        };
        assert_eq!(
            old.amounts(&[key.clone(), key.clone()]),
            [9000000000, 9000000000]
        );
        assert!(changes(Some(&old), Some(&old)).is_empty());
        let split = Snapshot {
            topology: 2,
            ..old.clone()
        };
        assert_eq!(changes(Some(&old), Some(&split)), [Change::Topology]);
        let new = Snapshot {
            energy: 9,
            stock: Arc::default(),
            ..old.clone()
        };
        assert_eq!(
            changes(Some(&old), Some(&new)),
            [Change::Energy(9), Change::Stock(key, 0)]
        );
        assert_eq!(changes(Some(&new), None), [Change::Offline]);
    }
}

struct GridStatus(BlockSide);

impl GridStatus {
    fn current(&self, host: &mut dyn ServerHost) -> Option<MeNetwork> {
        let at = self.0;
        if host.level(host.dimension()) != Some(at.level)
            || !storage::block_is(host, at.level, at.pos, crate::interface::BLOCK)
        {
            return None;
        }
        network_at(host, at.level, at.pos)
    }
}

impl MeGridStatus for GridStatus {
    fn grid(&self, host: &mut dyn ServerHost) -> Option<[i64; 3]> {
        let net = self.current(host)?;
        Some([
            net.stored_energy(host),
            net.energy_capacity(host),
            i64::from(net.network.channels),
        ])
    }

    fn item_count(&self, host: &mut dyn ServerHost, id: &str) -> Option<i64> {
        if id.len() > 256 || !id.contains(':') || host.item_key(&Identifier::parse(id).ok()?).is_none() {
            return None;
        }
        Some(self.current(host)?.amount(host, &AeKey::item(id, "", 0, 0)))
    }
}

impl MeResourceGrid for GridStatus {
    fn count(&self,host:&mut dyn ServerHost,kind:&str,id:&str)->Option<i64>{
        let key=super::resources::plain_key(kind,id)?;
        Some(self.current(host)?.amount(host,&key))
    }
    fn transfer(&self,host:&mut dyn ServerHost,tx:&Transaction,kind:&str,id:&str,amount:u32,into_grid:bool,simulate:bool)->Option<u32>{
        if host.transaction_current().as_ref()!=Some(tx){return None;}
        let key=super::resources::plain_key(kind,id)?;
        let net=self.current(host)?;
        let mode=if simulate{Actionable::Simulate}else{Actionable::Modulate};
        let moved=if into_grid{net.insert(host,tx,&key,i64::from(amount),mode)}
            else{net.extract(host,tx,&key,i64::from(amount),mode)};
        u32::try_from(moved.ok()?).ok().filter(|n|*n<=amount)
    }
}

pub(crate) fn register_grid_status(r: &mut dyn Registrar) {
    r.declare_service(&ME_NETWORK);
    r.provide_service(&ME_NETWORK, || Box::new(NetworkService));
    let block = r.block_key(crate::interface::BLOCK);
    r.block_capability(&ME_RESOURCE_GRID, &block, |_, at, _, be| {
        be.map(|_| Box::new(GridStatus(at)) as Box<dyn MeResourceGrid>)
    });
    r.block_capability(&ME_GRID_STATUS, &block, |_, at, _, be| {
        be.map(|_| Box::new(GridStatus(at)) as Box<dyn MeGridStatus>)
    });
}

struct NetworkService;

fn service_network(host: &mut dyn ServerHost, pos: Pos) -> Option<MeNetwork> {
    let level = host.level(host.dimension())?;
    if !storage::block_is(host, level, pos, crate::interface::BLOCK) { return None; }
    network_at(host, level, pos)
}

fn plain_item(host: &dyn Host, id: &str) -> Option<AeKey> {
    if id.len() > 256 || !id.contains(':') { return None; }
    host.item_key(&Identifier::parse(id).ok()?)?;
    Some(AeKey::item(id, "", 0, 0))
}

impl MeNetworkService for NetworkService {
    fn status(&self, host: &mut dyn ServerHost, pos: Pos) -> Option<[i64; 3]> {
        let net = service_network(host, pos)?;
        Some([net.stored_energy(host), net.energy_capacity(host), i64::from(net.network.channels)])
    }

    fn count(&self, host: &mut dyn ServerHost, pos: Pos, id: &str) -> Option<i64> {
        let key = plain_item(host, id)?;
        Some(service_network(host, pos)?.amount(host, &key))
    }

    fn crafting(&self, host: &mut dyn ServerHost, pos: Pos, id: &str) -> Option<bool> {
        let key = plain_item(host, id)?;
        Some(service_network(host, pos)?.is_crafting(host, &key))
    }

    fn request(&self, host: &mut dyn ServerHost, pos: Pos, id: &str, amount: u32) -> bool {
        if !(1..=65535).contains(&amount) || host.transaction_current().is_some() { return false; }
        let Some(key) = plain_item(host, id) else { return false };
        let Some(net) = service_network(host, pos) else { return false };
        !net.is_crafting(host, &key) && net.request_crafting(host, &key, i64::from(amount), None).is_ok()
    }
}
