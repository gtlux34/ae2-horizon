use crate::core::{Actionable, AeKey, GenericStack, KeyCounter};
use crate::crafting::{self, CalculationStrategy, Pattern, PatternBook, PatternInput};
use crate::storage::{self, Storage, key_for_stack, key_text, parse_key, stack_for_key};
use crate::{buses, patterns::{self, Mode, GRID}, power::{self, PoweredStorage}, terminal, upgrades::{self, Card}};
use mod_api::*;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Mutex;
use std::rc::Rc;

pub(crate) type Pos = [i32; 3];
pub(crate) const PROVIDER: &str = "ae2:pattern_provider";
pub(crate) const ASSEMBLER: &str = "ae2:molecular_assembler";
pub(crate) const BLANK: &str = "ae2:blank_pattern";
pub(crate) const MONITOR: &str = "ae2:crafting_monitor";
pub(crate) const CPU_BLOCKS: [&str; 8] = ["ae2:crafting_unit", "ae2:crafting_accelerator", "ae2:crafting_monitor",
    "ae2:1k_crafting_storage", "ae2:4k_crafting_storage", "ae2:16k_crafting_storage",
    "ae2:64k_crafting_storage", "ae2:256k_crafting_storage"];
const JOB_DATA: &str = "ae2_crafting_job";
const MACHINE_TIME: &str = "ae2_crafting_until";
const MONITOR_DATA: &str = "ae2_crafting_display";
const PATTERNS: usize = 9;
const RETURNED: usize = 9;
const ASSEMBLER_PATTERN: usize = GRID;
const ASSEMBLER_OUTPUT: usize = GRID + 1;
const UPGRADES: usize = 5;
const UPGRADE_START: usize = ASSEMBLER_OUTPUT + 1;
const ASSEMBLER_SLOTS: usize = UPGRADE_START + UPGRADES;
// Use the full unsigned CraftOrder range. CPU capacity, the planning
// work budget and storage simulation still apply to every request.
pub(crate) const MAX_REQUEST: u32 = u16::MAX as u32;
pub(crate) fn provider_slots(host:&dyn Host,level:LevelRef,pos:Pos)->Vec<u32>{
    if let Some(f)=level.block(host,pos).and_then(|b|crate::api::provider(&b.id(host))){
        let mut seen=HashSet::new();
        return f(host,level,pos).into_iter().filter(|n|seen.insert(*n)).collect();
    }
    let base=crate::devices::provider_offset(host,level,pos);
    (base..base+PATTERNS as u32).collect()
}
const CPU_FRAME: f32 = 185.0;
const CPU_DETAIL_SIZE: usize = 7;
const CPU_PAGE_SIZE: usize = 18;
const CPU_DATA_SLOTS: usize = 10 + CPU_PAGE_SIZE * CPU_DETAIL_SIZE;
static CPU_PAGES: Mutex<Option<HashMap<(LevelRef, Pos), usize>>> = Mutex::new(None);
static MACHINE_TICKS: Mutex<Vec<(LevelRef, Machine, Pos)>> = Mutex::new(Vec::new());
static CPU_ACTIONS: Mutex<Vec<(LevelRef, Pos, i32)>> = Mutex::new(Vec::new());

pub(crate) fn neighbor(pos: Pos, side: Direction) -> Pos {
    let offset = side.normal();
    std::array::from_fn(|axis| pos[axis] + offset[axis])
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Cluster {
    pub(crate) anchor: Pos,
    pub(crate) members: Vec<Pos>,
    pub(crate) bytes: i64,
    pub(crate) coprocessors: usize,
}

pub(crate) fn clusters(host: &dyn Host, level: LevelRef, positions: impl IntoIterator<Item = Pos>) -> Vec<Cluster> {
    let mut remaining: BTreeSet<_> = positions.into_iter().collect();
    let mut result = Vec::new();
    while let Some(anchor) = remaining.pop_first() {
        let mut members = vec![anchor];
        let mut scan = 0;
        let mut min = anchor;
        let mut max = anchor;
        let mut bytes = 0;
        let mut coprocessors = 0;
        while scan < members.len() {
            let pos = members[scan];
            scan += 1;
            match level.block(host, pos).map(|block| block.id(host)).as_deref() {
                Some("ae2:1k_crafting_storage") => bytes += 1_024,
                Some("ae2:4k_crafting_storage") => bytes += 4_096,
                Some("ae2:16k_crafting_storage") => bytes += 16_384,
                Some("ae2:64k_crafting_storage") => bytes += 65_536,
                Some("ae2:256k_crafting_storage") => bytes += 262_144,
                Some("ae2:crafting_accelerator") => coprocessors += 1,
                _ => {}
            }
            for axis in 0..3 {
                min[axis] = min[axis].min(pos[axis]);
                max[axis] = max[axis].max(pos[axis]);
            }
            for side in Direction::ALL {
                let next = neighbor(pos, side);
                if remaining.remove(&next) { members.push(next); }
            }
        }
        let edges = std::array::from_fn::<_, 3, _>(|axis| i64::from(max[axis]) - i64::from(min[axis]) + 1);
        if bytes > 0 && edges.iter().all(|&edge| edge <= 16) && edges.iter().product::<i64>() == members.len() as i64 {
            result.push(Cluster { anchor, members, bytes, coprocessors });
        }
    }
    result
}

#[derive(Clone)]
struct Decoded {
    mode: Mode,
    pattern: Pattern,
    input: KeyCounter,
    results: KeyCounter,
}

fn decode(host: &dyn Host, level: LevelRef, stack: &ItemStack) -> Option<Decoded> {
    let layout = patterns::layout(host, stack)?;
    let (outputs, remainders) = if layout.mode == Mode::Processing {
        (layout.outputs, Vec::new())
    } else {
        let matched = patterns::recipe(host, level, layout.mode, &layout.grid, Some(&layout.recipe))?;
        (vec![Some(matched.output)], matched.remainders)
    };
    let mut inputs = Vec::new();
    let mut input = KeyCounter::new();
    let mut results = KeyCounter::new();
    let outputs = outputs.iter().flatten().map(|stack| {
        let key = storage::display_key(host,stack)?;
        if matches!(key.key_type(), crate::core::KeyType::Custom(_)) { return None; }
        let amount = i64::from(storage::displayed_fluid(stack).map_or(stack.count(),|(_,amount)|amount));
        results.add(&key, amount);
        Some(GenericStack { what: key, amount })
    }).collect::<Option<Vec<_>>>()?;
    for (index, stack) in layout.grid.iter().enumerate() {
        let Some(stack) = stack else { continue; };
        let key = storage::display_key(host,stack)?;
        if matches!(key.key_type(), crate::core::KeyType::Custom(_)) { return None; }
        let amount = i64::from(storage::displayed_fluid(stack).map_or(stack.count(),|(_,amount)|amount));
        let mut spec = PatternInput::of(key.clone(), amount);
        if let Some(remainder) = remainders.get(index).and_then(Option::as_ref) {
            let remains = key_for_stack(host, remainder)?;
            spec.remainders.push((key.clone(), remains.clone()));
            results.add(&remains, i64::from(remainder.count()));
        }
        input.add(&key, amount);
        inputs.push(spec);
    }
    let pattern = Pattern { definition: key_for_stack(host, stack)?, inputs, outputs };
    Some(Decoded { mode: layout.mode, pattern, input, results })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Requester { pub(crate) pos: Pos, pub(crate) face: Direction, pub(crate) mounted: bool }

#[derive(Clone)]
struct Job {
    sequence:i64,
    output: AeKey,
    remaining: u32,
    requester: Option<Requester>,
    inventory: KeyCounter,
    tasks: Vec<(AeKey, i64)>,
    work: Vec<Work>,
    pending: KeyCounter,
    paused: bool,
}

#[derive(Clone)]
struct Work { pattern: AeKey, machine: Pos, until: i64 }

impl Job {
    fn read(data: &Compound) -> Option<Self> {
        let Tag::Compound(job) = data.get(&JOB_DATA.into())? else { return None; };
        let Tag::String(output) = job.get(&"output".into())? else { return None; };
        let Tag::Int(remaining) = job.get(&"remaining".into())? else { return None; };
        let requester = if let Some(Tag::IntArray(bus)) = job.get(&"bus".into()) {
            let &[x, y, z, face, mount] = bus.as_slice() else { return None; };
            Some(Requester { pos: [x, y, z], face: *Direction::ALL.get(usize::try_from(face).ok()?)?, mounted: mount != 0 })
        } else { None };
        let mut inventory = KeyCounter::new();
        for (key, count) in read_keys(job.get(&"inventory".into())?)? { inventory.add(&key, count); }
        let mut work = Vec::new();
        if let Some(Tag::List(entries)) = job.get(&"work".into()) {
            for entry in entries {
                let (Tag::String(pattern), Tag::IntArray(pos), Tag::Long(until)) =
                    (entry.get("pattern")?, entry.get("machine")?, entry.get("until")?) else { return None; };
                work.push(Work { pattern: parse_key(&pattern.to_string().ok()?)?, machine: pos.as_slice().try_into().ok()?, until: *until });
            }
        }
        let mut pending = KeyCounter::new();
        if let Some(tag) = job.get(&"pending".into()) {
            for (key, count) in read_keys(tag)? { pending.add(&key, count); }
        }
        Some(Self { sequence: match job.get(&"sequence".into()){Some(Tag::Long(n))=>*n,_=>0}, output: parse_key(&output.to_string().ok()?)?, remaining: u32::try_from(*remaining).ok()?, requester, inventory,
            tasks: read_keys(job.get(&"tasks".into())?)?, work, pending,
            paused: matches!(job.get(&"paused".into()), Some(Tag::Byte(1))) })
    }

    fn write(&self, data: &mut Compound) {
        if self.tasks.is_empty() && self.inventory.iter().all(|(_, count)| count <= 0) && !self.waiting() {
            data.remove(&JOB_DATA.into());
            return;
        }
        let mut job: Compound = [("sequence".into(),Tag::Long(self.sequence)),("output".into(), Tag::String(key_text(&self.output).as_str().into())),
            ("remaining".into(), Tag::Int(self.remaining as i32)),
            ("inventory".into(), write_keys(self.inventory.iter())),
            ("tasks".into(), write_keys(self.tasks.iter().map(|(key, count)| (key, *count))))].into();
        if let Some(bus) = self.requester {
            let [x, y, z] = bus.pos;
            job.insert("bus".into(), Tag::IntArray(vec![x, y, z, bus.face as i32, i32::from(bus.mounted)]));
        }
        job.insert("work".into(), Tag::List(self.work.iter().map(|work| Tag::Compound([
            ("pattern".into(), Tag::String(key_text(&work.pattern).as_str().into())),
            ("machine".into(), Tag::IntArray(work.machine.to_vec())), ("until".into(), Tag::Long(work.until)),
        ].into())).collect()));
        if self.waiting() { job.insert("pending".into(), write_keys(self.pending.iter())); }
        if self.paused { job.insert("paused".into(), Tag::Byte(1)); }
        data.insert(JOB_DATA.into(), Tag::Compound(job));
    }

    fn waiting(&self) -> bool { self.pending.iter().any(|(_, count)| count > 0) }

    fn cancel(&mut self) {
        self.tasks.clear();
        self.work.clear();
        self.pending = KeyCounter::new();
        self.requester = None;
        self.remaining = 0;
        self.paused = false;
    }
}

fn read_keys(tag: &Tag) -> Option<Vec<(AeKey, i64)>> {
    let Tag::List(items) = tag else { return None; };
    items.iter().map(|entry| {
        let (Tag::String(key), Tag::Long(count)) = (entry.get("key")?, entry.get("count")?) else { return None; };
        (*count > 0).then_some((parse_key(&key.to_string().ok()?)?, *count))
    }).collect()
}

fn write_keys<'a>(items: impl Iterator<Item = (&'a AeKey, i64)>) -> Tag {
    Tag::List(items.filter(|(_, count)| *count > 0).map(|(key, count)| Tag::Compound([
        ("key".into(), Tag::String(key_text(key).as_str().into())), ("count".into(), Tag::Long(count)),
    ].into())).collect())
}

// The definition includes all stack components. Locations and provider slots
// are always resolved live, even when reusing a decode within the same tick.
#[derive(Default)]
struct TickIndex {
    epoch:Option<(LevelRef,i64)>,
    decoded:HashMap<AeKey,Rc<Decoded>>,
    spent:u64,
}
impl TickIndex {
    fn begin(&mut self, level:LevelRef, time:Option<i64>){
        let now=time.map(|t|(level,t));
        if now.is_none() || self.epoch!=now {
            self.epoch=now;
            self.decoded.clear();
            self.spent=0;
        }
    }
}
thread_local! { static INDEX:std::cell::RefCell<TickIndex>=Default::default(); }
fn indexed_decode(h:&dyn Host,l:LevelRef,s:&ItemStack)->Option<Rc<Decoded>>{
    let key=key_for_stack(h,s)?;
    if let Some(entry)=INDEX.with_borrow(|i|i.decoded.get(&key).cloned()){return Some(entry);}
    let decoded=Rc::new(decode(h,l,s)?);
    INDEX.with_borrow_mut(|i|{i.decoded.insert(key,decoded.clone());});
    Some(decoded)
}
fn plan_for_tick(book:&PatternBook,stock:&KeyCounter,key:&AeKey,n:u32,strategy:CalculationStrategy)
    ->Result<crafting::CraftingPlan,crafting::CraftError>{
    let budget=INDEX.with_borrow(|i|40_000u64.saturating_sub(i.spent).min(20_000));
    if budget==0{return Err(crafting::CraftError::Bug("Tick budget exhausted".into()));}
    crafting::limit_calculation(budget,None);
    let plan=crafting::calculate(book,stock,key,i64::from(n),strategy);
    INDEX.with_borrow_mut(|i|i.spent+=budget.saturating_sub(crafting::remaining_steps()).max(1));
    plan
}

struct Catalog {
    routes: HashMap<AeKey,HashMap<Pos,Vec<Pos>>>,
    book: PatternBook,
    entries: HashMap<AeKey, (Decoded, Vec<Pos>)>,
}

// Terminals and add-ons only need the outputs of each distinct, usable
// definition. Routing and alternatives are needed only when planning a job.
#[derive(Default)]
struct CraftableOutputs {
    seen: HashSet<AeKey>,
    items: Vec<AeKey>,
}

impl CraftableOutputs {
    fn include(&mut self, pattern: &Pattern) {
        if self.seen.insert(pattern.definition.clone()) {
            self.items.extend(pattern.outputs.iter().map(|stack| stack.what.clone()));
        }
    }
}

pub(crate) fn craftables(host: &dyn Host, level: LevelRef, network: &PoweredStorage) -> impl Iterator<Item = AeKey> {
    let mut outputs = CraftableOutputs::default();
    visit_patterns(host, level, network, |_, decoded, _| outputs.include(&decoded.pattern));
    outputs.items.into_iter().chain(network.emitters.clone())
}

// Locations, provider faces and usable slots are checked live on both paths.
// Borrow destinations and the per-tick decode, including for repeated patterns.
fn visit_patterns(host: &dyn Host, level: LevelRef, network: &PoweredStorage,
    mut visit: impl FnMut(Pos, &Decoded, &[Pos]),
) {
    let time=level.game_time(host);
    INDEX.with_borrow_mut(|i|i.begin(level,time));
    for &provider in &network.providers {
        let Some(entity) = host.block_entity(level, provider) else { continue; };
        let face=crate::devices::provider_face(host,level,provider);
        let assemblers: Vec<_> = Direction::ALL.into_iter().filter(|&s|face.is_none_or(|f|f==s)).map(|side| neighbor(provider, side))
            .filter(|&pos| storage::block_is(host, level, pos, ASSEMBLER)).collect();
        for index in provider_slots(host,level,provider) {
            let Some(stack) = entity.item_slot(host, index).ok().flatten() else { continue; };
            let Some(pattern) = indexed_decode(host, level, &stack) else { continue; };
            let destinations = if pattern.mode == Mode::Processing {
                std::slice::from_ref(&provider)
            } else {
                assemblers.as_slice()
            };
            if !destinations.is_empty() { visit(provider, &pattern, destinations); }
        }
    }
}

fn catalog(host: &dyn Host, level: LevelRef, network: &PoweredStorage) -> Catalog {
    let mut catalog = Catalog { routes:HashMap::new(), book: PatternBook::new(), entries: HashMap::new() };
    visit_patterns(host, level, network, |provider, pattern, destinations| {
        let key = &pattern.pattern.definition;
        if pattern.mode != Mode::Processing {
            let routes = catalog.routes.entry(key.clone()).or_default();
            for &machine in destinations {
                let providers = routes.entry(machine).or_default();
                if !providers.contains(&provider) { providers.push(provider); }
            }
        }
        if let Some((_, available)) = catalog.entries.get_mut(key) {
            for &pos in destinations { if !available.contains(&pos) { available.push(pos); } }
        } else {
            // The planner mutates this copy when adding substitutions.
            catalog.entries.insert(key.clone(), (pattern.clone(), destinations.to_vec()));
        }
    });
    catalog
}

pub fn crafting_now(host:&dyn Host,level:LevelRef,net:&PoweredStorage,key:&AeKey)->bool{
    net.cpus.iter().flat_map(|c|job_holders(host,level,c)).filter_map(|(_,_,d)|Job::read(&d)).any(|j|!j.paused&&(j.output==*key||j.pending.get(key)>0))
}

/// A CPU of the network runs a job `requester` asked for (`ICraftingRequester.getRequestedJobs`).
pub(crate) fn requested_by(host: &dyn Host, level: LevelRef, network: &PoweredStorage, requester: Requester) -> bool {
    network.cpus.iter().flat_map(|cluster| job_holders(host, level, cluster))
        .filter_map(|(_, _, data)| Job::read(&data)).any(|job| job.requester == Some(requester))
}

pub(crate) fn terminal_jobs(host: &dyn Host, level: LevelRef, network: &PoweredStorage) -> Vec<crate::terminal_view::JobLine> {
    network.cpus.iter().enumerate().filter_map(|(i,cluster)| {
        let job=job_holders(host,level,cluster).into_iter().find_map(|(_,_,nbt)| Job::read(&nbt))?;
        Some(crate::terminal_view::JobLine {
            cpu: i as u16 + 1, output: job.output.id().to_owned(),
            remaining: (i64::from(job.remaining)-job.inventory.get(&job.output)).max(0),
            paused: job.paused, waiting: job.waiting(),
        })
    }).collect()
}

fn job_holders(host: &dyn Host, level: LevelRef, cluster: &Cluster) -> Vec<(Pos, BlockEntityRef, Compound)> {
    cluster.members.iter().filter_map(|&pos| {
        let entity = host.block_entity(level, pos)?;
        let data = entity.data(host)?;
        data.contains_key(&JOB_DATA.into()).then_some((pos, entity, data))
    }).collect()
}

pub(crate) fn preview(host: &mut dyn ServerHost, level: LevelRef, network: &PoweredStorage,
    key: &AeKey, amount: u32, order: &crate::terminal_view::CraftOrder) -> crate::terminal_view::CraftPlan {
    use crate::terminal_view::{CraftPlan, CpuChoice, PlanEntry};
    let mut report = CraftPlan { window: order.window, request: order.request, ..Default::default() };
    if amount == 0 || (network.providers.is_empty()&&network.emitters.is_empty()) { return report; }
    let mut storage = Storage::from_network(host, level, network);
    let mut stock = KeyCounter::new();
    for (key, count) in storage.entries() { stock.add(&key, count); }
    let catalog=expanded_catalog(host,level,network,&stock);
    let Ok(plan) = plan_for_tick(&catalog.book,&stock,key,amount,CalculationStrategy::ReportMissingItems)
        else { report.limited=true; return report; };
    report.bytes = plan.bytes;
    let mut entries = HashMap::<AeKey, PlanEntry>::new();
    for (item, count) in plan.used_items.iter() { entries.entry(item.clone()).or_default().available = count; }
    for (item,count) in plan.emitted_items.iter(){entries.entry(item.clone()).or_default().craft+=count;}
    for (item, count) in plan.missing_items.iter() { entries.entry(item.clone()).or_default().missing = count; }
    for (pattern, times) in &plan.pattern_times {
        for output in &pattern.outputs {
            let entry = entries.entry(output.what.clone()).or_default();
            entry.craft = entry.craft.saturating_add(output.amount.saturating_mul(*times));
        }
    }
    let mut entries: Vec<_> = entries.into_iter().collect();
    entries.sort_by(|(a, _), (b, _)| (a != key).cmp(&(b != key)).then_with(|| a.cmp(b)));
    if entries.len()>256 {report.limited=true;return report;}
    report.entries = entries.into_iter().map(|(key, mut entry)| { entry.item = key.id().to_owned(); entry.fluid=key.key_type()==crate::core::KeyType::Fluids; entry }).collect();
    report.cpus = network.cpus.iter().filter(|cpu| cpu.bytes >= plan.bytes && job_holders(host, level, cpu).is_empty())
        .take(64).map(|cpu| CpuChoice { x: cpu.anchor[0], y: cpu.anchor[1], z: cpu.anchor[2], bytes: cpu.bytes, coprocessors: cpu.coprocessors.min(u16::MAX as usize) as u16 }).collect();
    report.cpus.sort_by_key(|cpu| (cpu.bytes, cpu.x, cpu.y, cpu.z));
    report.possible = !plan.simulation && (!plan.pattern_times.is_empty()||!plan.emitted_items.is_empty()) && !report.cpus.is_empty();
    report
}

pub(crate) fn request(host: &mut dyn ServerHost, level: LevelRef, network: &PoweredStorage,
    key: &AeKey, amount: u32, requester: Option<Requester>,
) -> bool {
    request_with_cpu(host, level, network, key, amount, requester, None, CalculationStrategy::CraftLess)
}

// Distinguish a replacement CPU at the same position even on the same tick.
thread_local!{static LAST_SEQUENCE:std::cell::Cell<i64>=const{std::cell::Cell::new(0)};}
fn next_sequence(previous:i64,time:i64)->i64{
    let n=previous.max(LAST_SEQUENCE.get()).saturating_add(1).max(time);
    LAST_SEQUENCE.set(n);
    n
}

#[test]
fn rebuilt_cpu_does_not_reuse_a_job_and_cancel_preserves_stock(){
    let key=AeKey::item("minecraft:iron_ingot","",0,0);
    let mut inventory=KeyCounter::new();
    inventory.add(&key,7);
    let job=Job{sequence:next_sequence(0,123),output:key.clone(),remaining:5,requester:None,
        tasks:vec![(key.clone(),3)],work:Vec::new(),inventory,pending:KeyCounter::new(),paused:true};
    let mut data=Compound::new();
    job.write(&mut data);
    let mut restored=Job::read(&data).unwrap();
    assert_eq!(restored.sequence,job.sequence);
    assert_ne!(next_sequence(0,123),restored.sequence);
    restored.cancel();
    restored.write(&mut data);
    let saved=Job::read(&data).unwrap();
    assert!(!saved.paused && saved.tasks.is_empty() && saved.remaining==0);
    assert_eq!(saved.inventory.get(&key),7);
}

// Horizon 0342a42 rebuilds a block entity during replace_data. Its persistent
// job survives but the menu slots are cleared until the next CPU tick. Keep
// them on the same handle so open menus never receive an intervening zero page.
fn save_cpu(host: &mut dyn ServerHost, cpu: BlockEntityRef, data: Compound) -> bool {
    let slots = cpu.data_slots(host);
    if cpu.replace_data(host, data) != Ok(true) { return false; }
    if let Some(slots) = slots.filter(|values| !values.is_empty()) {
        // Menu refresh is best effort. The job write already succeeded.
        let _ = cpu.set_data_slots(host, slots);
    }
    true
}

pub(crate) fn request_with_cpu(host: &mut dyn ServerHost, level: LevelRef, network: &PoweredStorage,
    key: &AeKey, amount: u32, requester: Option<Requester>, selected: Option<Pos>, strategy: CalculationStrategy,
) -> bool {
    if (network.providers.is_empty()&&network.emitters.is_empty()) || network.cpus.is_empty() || !(1..=MAX_REQUEST).contains(&amount) { return false; }
    let mut available = Vec::new();
    for cluster in &network.cpus {
        if selected.is_some_and(|pos| cluster.anchor != pos) { continue; }
        let active = job_holders(host, level, cluster);
        if !active.is_empty() {
            if requester.is_some() && active.iter().any(|(_, _, data)| Job::read(data).is_some_and(|job| job.requester == requester)) { return false; }
            continue;
        }
        let Some(entity) = host.block_entity(level, cluster.anchor) else { continue; };
        let Some(data) = entity.data(host) else { continue; };
        available.push((cluster.bytes, entity, data));
    }
    if available.is_empty() { return false; }
    let mut storage = Storage::from_network(host, level, network);
    let mut stock = KeyCounter::new();
    for (key, count) in storage.entries() { stock.add(&key, count); }
    let catalog=expanded_catalog(host,level,network,&stock);
    let Ok(plan) = plan_for_tick(&catalog.book,&stock,key,amount,strategy) else { return false; };
    if plan.simulation || (plan.pattern_times.is_empty()&&plan.emitted_items.is_empty()) { return false; }
    available.sort_by_key(|(bytes, _, _)| *bytes);
    let Some((_, cpu, mut data)) = available.into_iter().find(|(bytes, _, _)| *bytes >= plan.bytes) else { return false; };
    for (ingredient, count) in plan.used_items.iter().filter(|(_, count)| *count > 0) {
        let Ok(count) = u32::try_from(count) else { return false; };
        if storage.extract(ingredient, count, Actionable::Modulate) != count { return false; }
    }
    let previous=match data.get(&"ae2_sequence".into()){Some(Tag::Long(n))=>*n,_=>0};
    let sequence=next_sequence(previous,level.game_time(host).unwrap_or(0));
    data.insert("ae2_sequence".into(),Tag::Long(sequence));
    let job = Job { sequence, output: key.clone(), remaining: plan.final_output.amount as u32, requester, inventory: plan.used_items,
        tasks: plan.pattern_times.iter().map(|(pattern, count)| (pattern.definition.clone(), *count)).collect(), work: Vec::new(), pending: plan.emitted_items, paused: false };
    job.write(&mut data);
    let changed = host.transaction(|host, tx| {
        let changed = storage.write(host, tx)?;
        if !save_cpu(host, cpu, data) { return Err(()); }
        Ok(changed)
    });
    let success = changed.is_ok();
    terminal::mark_changed(host, changed);
    success
}

fn craft(host: &mut dyn ServerHost, level: LevelRef, network: &PoweredStorage, cpu: BlockEntityRef, origin: Pos,
    mut data: Compound, mut job: Job, time: i64, parallel: usize,
) {
    let catalog = expanded_catalog(host,level,network,&job.inventory);
    let mut reserved = KeyCounter::new();
    let mut running = KeyCounter::new();
    let mut work = std::mem::take(&mut job.work);
    let mut modified = false;
    for work in work.drain(..) {
        let Some((pattern, positions)) = catalog.entries.get(&work.pattern) else { modified = true; continue; };
        let machine = host.block_entity(level, work.machine);
        let tag = machine.and_then(|entity| entity.data(host));
        if !positions.contains(&work.machine) || !tag.as_ref().is_some_and(|tag| {
            matches!(tag.get(&"ae2_crafting_cpu".into()), Some(Tag::IntArray(pos)) if *pos == origin)
            && matches!(tag.get(&MACHINE_TIME.into()), Some(Tag::Long(until)) if *until == work.until)
        }) {
            modified = true;
            continue;
        }
        let Some((used,made))=resolve_inputs(pattern,&job.inventory,&reserved)else{modified=true;continue;};
        if work.until > time {
            reserved.add_all(&used);
            running.add(&work.pattern, 1);
            job.work.push(work);
        } else {
            modified = true;
            let Some((_, count)) = job.tasks.iter_mut().find(|(key, count)| *key == work.pattern && *count > 0) else { continue; };
            job.inventory.remove_all(&used);
            job.inventory.add_all(&made);
            if let Some(Tag::IntArray(coords))=tag.as_ref().and_then(|t|t.get(&"ae2_dispatch_provider".into()))
                && let Ok(provider)=<Pos>::try_from(coords.as_slice())
                && catalog.routes.get(&work.pattern).and_then(|r|r.get(&work.machine)).is_some_and(|v|v.contains(&provider))
                && let Some(be)=host.block_entity(level,provider)
                && let Some(mut settings)=be.data(host)
                && let Some(primary)=pattern.pattern.outputs.first()
                && crate::provider::returned(&mut settings,&primary.what,made.get(&primary.what).max(0) as u32) {
                let _=be.replace_data(host,settings);
            }
            *count -= 1;
        }
    }
    if modified {
        job.tasks.retain(|(_, count)| *count > 0);
        job.write(&mut data);
        if !save_cpu(host, cpu, data.clone()) { return; }
    }
    for _ in job.work.len()..parallel.min(16) {
        let dispatched = job.tasks.iter().enumerate().find_map(|(index, (key, _))| {
            let (pattern, providers) = catalog.entries.get(key)?;
            if pattern.mode != Mode::Processing || pattern.input.iter().any(|(key, count)| job.inventory.get(key) - reserved.get(key) < count) {
                return None;
            }
            send_processing(host, level, network, cpu, &mut data, &job, index, pattern, providers)
        });
        if let Some(next) = dispatched {
            job = next;
            continue;
        }
        let selected = job.tasks.iter().find_map(|(key, count)| {
            if *count <= running.get(key) { return None; }
            let (pattern, positions) = catalog.entries.get(key)?;
            if pattern.mode == Mode::Processing { return None; }
            let (used,_)=resolve_inputs(pattern,&job.inventory,&reserved)?;
            let (pos, machine, nbt, dispatch) = positions.iter().find_map(|&pos| {
                let entity = host.block_entity(level, pos)?;
                let nbt = entity.data(host)?;
                if !machine_ready(host, entity, &nbt, time) || entity.item_slot(host, ASSEMBLER_PATTERN as u32).ok()?.is_some(){return None;}
                let dispatch=catalog.routes.get(key)?.get(&pos)?.iter().find_map(|&provider|{
                    let be=host.block_entity(level,provider)?;
                    let mut settings=be.data(host).unwrap_or_default();
                    let high=level.has_neighbor_signal(host,provider);
                    if crate::provider::locked(&settings,high){return None;}
                    let armed=crate::provider::arm(&mut settings,high,pattern.pattern.outputs.first()?);
                    Some((provider,be,armed.then_some(settings)))
                })?;
                Some((pos,entity,nbt,dispatch))
            })?;
            Some((key.clone(), used, pos, machine, nbt,dispatch))
        });
        let Some((key, used, pos, machine, mut machine_data,(provider,be,settings))) = selected else { break; };
        let end = time + cycle_time(host, machine);
        machine_data.insert(MACHINE_TIME.into(), Tag::Long(end));
        machine_data.insert("ae2_crafting_start".into(), Tag::Long(time));
        machine_data.insert("ae2_crafting_cpu".into(), Tag::IntArray(origin.to_vec()));
        machine_data.insert("ae2_dispatch_provider".into(),Tag::IntArray(provider.to_vec()));
        job.work.push(Work { pattern: key.clone(), machine: pos, until: end });
        job.write(&mut data);
        let result = host.transaction(|host, tx| {
            if !network.pay(host, tx, 5) { return Err(()); }
            if let Some(settings)=settings && be.replace_data(host,settings)!=Ok(true){return Err(());}
            if machine.replace_data(host, machine_data) != Ok(true) || !save_cpu(host, cpu, data.clone()) { return Err(()); }
            Ok(())
        });
        if result.is_err() { break; }
        reserved.add_all(&used);
        running.add(&key, 1);
    }
}

fn send_processing(host: &mut dyn ServerHost, level: LevelRef, network: &PoweredStorage, cpu: BlockEntityRef,
    data: &mut Compound, job: &Job, task: usize, pattern: &Decoded, providers: &[Pos],
) -> Option<Job> {
    // Only item and fluid handlers participate in this transaction.
    if pattern.input.iter().chain(pattern.results.iter())
        .any(|(k,_)| matches!(k.key_type(), crate::core::KeyType::Custom(_))) { return None; }
    let ingredients=pattern.input.iter().filter(|(key,_)|key.key_type()==crate::core::KeyType::Items).map(|(key,count)|{
        Some((ItemResource::of(&stack_for_key(host,key,1)?),u32::try_from(count).ok()?))
    }).collect::<Option<Vec<_>>>()?;
    let fluids=pattern.input.iter().filter(|(key,_)|key.key_type()==crate::core::KeyType::Fluids).map(|(key,count)|{
        Some((storage::fluid_for_key(host,key)?,u32::try_from(count).ok()?))
    }).collect::<Option<Vec<_>>>()?;
    let mut next = job.clone();
    next.inventory.remove_all(&pattern.input);
    next.pending.add_all(&pattern.results);
    next.tasks[task].1 -= 1;
    next.tasks.retain(|(_, count)| *count > 0);
    let mut saved = data.clone();
    next.write(&mut saved);
    for &provider in providers {
        let face=crate::devices::provider_face(host,level,provider);
        let Some(be)=host.block_entity(level,provider) else{continue;};
        let mut settings=be.data(host).unwrap_or_default();
        let high=level.has_neighbor_signal(host,provider);
        if crate::provider::locked(&settings,high){continue;}
        let blocking=crate::devices::blocked(&settings);
        let armed=crate::provider::arm(&mut settings,high,pattern.pattern.outputs.first()?);
        for side in Direction::ALL {
            if face.is_some_and(|f|f!=side){continue;}
            let target = neighbor(provider, side);
            let Some(block) = level.block(host, target) else { continue; };
            if matches!(block.id(host).as_str(), PROVIDER | crate::DRIVE) { continue; }
            let items=level.capability(host,&ITEMS,target,Some(side.opposite()));
            let tanks=level.capability(host,&FLUIDS,target,Some(side.opposite()));
            if blocking&&(items.as_ref().is_some_and(|h|(0..h.size(host)).any(|s|h.amount(host,s)>0&&h.resource(host,s).is_some_and(|r|ingredients.iter().any(|(i,_)|*i==r))))||
                tanks.as_ref().is_some_and(|h|(0..h.size(host)).any(|s|h.amount(host,s)>0&&h.resource(host,s).is_some_and(|r|fluids.iter().any(|(i,_)|*i==r))))){continue;}
            if !ingredients.is_empty()&&items.is_none()||!fluids.is_empty()&&tanks.is_none(){continue;}
            let sent=host.transaction(|host,tx|{
                if armed && be.replace_data(host,settings.clone())!=Ok(true){return Err(());}
                for (resource,amount) in &ingredients{if items.as_ref().ok_or(())?.insert_any(host,tx,resource,*amount)!=*amount{return Err(());}}
                for (resource,amount) in &fluids{if tanks.as_ref().ok_or(())?.insert_any(host,tx,resource,*amount)!=*amount{return Err(());}}
                if !network.pay(host, tx, 5) || !save_cpu(host, cpu, saved.clone()) { return Err(()); }
                Ok(())
            });
            if sent.is_ok() {
                *data = saved;
                return Some(next);
            }
        }
    }
    None
}

/// Credits items awaiting a machine return. Caller extracts the source in the same transaction.
pub(crate) fn accept_processing(host: &mut dyn ServerHost, level: LevelRef, network: &PoweredStorage,
    key: &AeKey, amount: u32,
) -> Result<u32, ()> {
    let mut remaining = amount;
    for cluster in &network.cpus {
        for (_, cpu, mut data) in job_holders(host, level, cluster) {
            let Some(mut job) = Job::read(&data) else { continue; };
            let accepted = job.pending.get(key).clamp(0, i64::from(remaining)) as u32;
            if accepted == 0 { continue; }
            job.pending.remove(key, i64::from(accepted));
            job.inventory.add(key, i64::from(accepted));
            job.write(&mut data);
            if !save_cpu(host, cpu, data) { return Err(()); }
            remaining -= accepted;
            if remaining == 0 { return Ok(amount); }
        }
    }
    Ok(amount - remaining)
}

fn flush(host: &mut dyn ServerHost, level: LevelRef, network: &PoweredStorage, cpu: BlockEntityRef,
    mut data: Compound, mut job: Job,
) {
    let handler = job.requester.filter(|_|job.output.key_type()==crate::core::KeyType::Items).and_then(|bus| buses::crafting_destination(host, level, network, bus, &job.output));
    let fluid_handler=job.requester.filter(|_|job.output.key_type()==crate::core::KeyType::Fluids).and_then(|bus|buses::crafting_fluid_destination(host,level,network,bus,&job.output));
    let claimed = if handler.is_some()||fluid_handler.is_some() { job.inventory.get(&job.output).clamp(0, i64::from(job.remaining)) as u32 } else { 0 };
    let mut storage = Storage::from_network(host, level, network);
    let changed = host.transaction(|host, tx| {
        let mut modified = false;
        if let Some(handler) = handler && claimed > 0 {
            let stack = stack_for_key(host, &job.output, 1).ok_or(())?;
            let moved = handler.insert_any(host, tx, &ItemResource::of(&stack), claimed);
            job.inventory.remove(&job.output, i64::from(moved));
            job.remaining -= moved;
            modified = moved > 0;
        }
        if let Some(handler)=fluid_handler && claimed>0{
            let resource=storage::fluid_for_key(host,&job.output).ok_or(())?;
            let moved=handler.insert_any(host,tx,&resource,claimed);
            job.inventory.remove(&job.output,i64::from(moved));
            job.remaining-=moved;
            modified|=moved>0;
        }
        let contents: Vec<_> = job.inventory.iter().map(|(key, count)| (key.clone(), count)).collect();
        for (key, count) in contents {
            let reserved = if claimed > 0 && key == job.output { i64::from(job.remaining) } else { 0 };
            let moved = storage.insert(host, &key, count.saturating_sub(reserved).clamp(0, i64::from(u32::MAX)) as u32);
            job.inventory.remove(&key, i64::from(moved));
            modified |= moved > 0;
        }
        if !modified { return Err(()); }
        let changed = storage.write(host, tx)?;
        job.write(&mut data);
        if !save_cpu(host, cpu, data) { return Err(()); }
        Ok(changed)
    });
    terminal::mark_changed(host, changed);
}

fn machine_ready(host: &dyn Host, machine: BlockEntityRef, data: &Compound, time: i64) -> bool {
    !matches!(data.get(&MACHINE_TIME.into()), Some(Tag::Long(end)) if end.saturating_add(4) > time)
        && (0..GRID).all(|slot| machine.item_slot(host, slot as u32).is_ok_and(|stack| stack.is_none()))
}

const COMPONENTS:[&str;8]=["","ae2:engineering_processor","ae2:storage_monitor",
    "ae2:cell_component_1k","ae2:cell_component_4k","ae2:cell_component_16k",
    "ae2:cell_component_64k","ae2:cell_component_256k"];

fn conversion(id:&str,held:&str)->Option<(&'static str,&'static str)>{
    let old=CPU_BLOCKS.iter().position(|&b|b==id)?;
    let next=COMPONENTS.iter().position(|&c|c==held)?;
    (old!=next).then_some((CPU_BLOCKS[next],COMPONENTS[old]))
}

#[test]
fn all_cpu_components_swap_and_reverse(){
    for (&block,&component) in CPU_BLOCKS.iter().zip(&COMPONENTS).skip(1){
        assert_eq!(conversion(CPU_BLOCKS[0],component),Some((block,"")));
        assert_eq!(conversion(block,""),Some((CPU_BLOCKS[0],component)));
        assert!(conversion(block,component).is_none());
        for other in COMPONENTS.iter().skip(1).filter(|&&s|s!=component){
            assert_eq!(conversion(block,other).unwrap().1,component);
        }
    }
}

// Inspect the physical cluster, including unpowered and temporarily malformed CPUs.
fn idle_cluster(h:&dyn Host,l:LevelRef,p:Pos)->bool{
    let mut seen=HashSet::new();
    let mut queue=vec![p];
    while let Some(pos)=queue.pop(){
        if !seen.insert(pos){continue;}
        if seen.len()>4096{return false;}
        let Some(data)=h.block_entity(l,pos).and_then(|be|be.data(h)) else{return false;};
        if data.contains_key(&JOB_DATA.into()){return false;}
        for side in Direction::ALL {
            let next=neighbor(pos,side);
            if seen.contains(&next){continue;}
            let Some(block)=l.block(h,next) else{return false;};
            if CPU_BLOCKS.contains(&block.id(h).as_str()){queue.push(next);}
        }
    }
    true
}

pub(crate) fn modify_cpu(h:&mut dyn ServerHost,c:&BlockClick<'_>)->Option<InteractionResult>{
    if c.hand!=Hand::Main{return None;}
    let player=h.player(c.player)?;
    let held=match c.stack {
        Some(s)=>s.item().id(h),
        None if player.is_secondary_use_active(h)==Some(true)=>String::new(),
        None=>return None
    };
    if !COMPONENTS.contains(&held.as_str()){return None;}
    let l=player.level(h)?;
    let id=l.block(h,c.pos)?.id(h);
    let (target,old)=conversion(&id,&held)?;
    if player.may_build(h)!=Some(true)||!idle_cluster(h,l,c.pos){
        let _=player.action_bar(h,Text::translate("gui.ae2.horizon.cpu_locked",vec![]));
        return Some(InteractionResult::Fail);
    }
    let state=h.block_state_id(target)?;
    let creative=player.is_creative(h)==Some(true);
    let refund=if old.is_empty(){None}else{Some(storage::item_stack(h,old,1)?)};
    let hand=ItemPlace::PlayerHand{player:c.player,hand:c.hand};
    let done=h.transaction(|h,tx|{
        if !creative && let Some(input)=c.stack && hand.extract(h,tx,&ItemResource::of(input),1)!=1{return Err(());}
        if let Some(item)=refund && terminal::insert_inventory(h,tx,c.player,&ItemResource::of(&item),1)!=1{return Err(());}
        (l.set_block(h,c.pos,state,BlockUpdateFlags::CLIENTS|BlockUpdateFlags::NEIGHBORS)==Ok(true)).then_some(()).ok_or(())
    });
    Some(if done.is_ok(){crate::swing_and_consume(h,c.player,c.hand)}else{InteractionResult::Fail})
}

pub(crate) fn register(registrar: &mut dyn Registrar) {
    for (id, kind, slots) in [(PROVIDER, Machine::Provider, PATTERNS + RETURNED), (ASSEMBLER, Machine::Assembler, ASSEMBLER_SLOTS)]
        .into_iter().chain(CPU_BLOCKS.into_iter().map(|id| (id, Machine::Cpu, 1))) {
        let key = registrar.block_key(id);
        let entity = registrar.block_entity_type(id).blocks(&[id]).build();
        registrar.block_entity_part(&entity, kind).expect("register autocrafting block entity");
        registrar.menu_part(id, kind);
        let (inputs, outputs) = match kind {
            Machine::Provider => ((PATTERNS..slots).collect::<Vec<_>>(), Vec::new()),
            Machine::Assembler => ((0..GRID).collect(), vec![ASSEMBLER_OUTPUT]),
            Machine::Cpu => (Vec::new(), Vec::new()),
        };
        registrar.block_container(&key, ModContainer { slots, faces: std::array::from_fn(|_| inputs.iter().chain(&outputs).copied().collect()),
            inputs, outputs, menu: Some(id.to_owned()) });
        if id==PROVIDER{let mut tanks=ModFluidTanks::default();tanks.tanks=vec![16000;9];tanks.faces=std::array::from_fn(|_|(0..9).collect());tanks.inputs=(0..9).collect();registrar.block_fluids(&key,tanks);}
    }
}


#[derive(Clone, Copy)]
enum Machine { Provider, Cpu, Assembler }

impl Machine {
    fn texture(self) -> (&'static str, f32, f32) {
        match self {
            Self::Provider => ("ae2:gui/pattern_provider", 176.0, 215.0),
            Self::Assembler => ("ae2:gui/molecular_assembler", 176.0, 199.0),
            Self::Cpu => ("ae2:gui/craftingcpu", 238.0, CPU_FRAME),
        }
    }
}

#[mod_api::horizon_part]
impl BlockPart for Machine {}

#[mod_api::horizon_part]
impl BlockEntityPart for Machine {
    fn screen(&self, _: &dyn Host, _: &mut ScreenEvent<'_>) -> Option<Screen> {
        let (_, width, height) = self.texture();
        let slots = match self {
            Self::Provider => (0..PATTERNS + RETURNED).map(|slot| crate::screen_slot([8.0 + (slot % 9) as f32 * 18.0, if slot < PATTERNS { 45.0 } else { 97.0 }])).collect(),
            Self::Assembler => (0..GRID).map(|slot| crate::screen_slot([29.0 + (slot % 3) as f32 * 18.0, 31.0 + (slot / 3) as f32 * 18.0]))
                .chain([crate::screen_slot([126.0, 16.0]), crate::screen_slot([126.0, 49.0])]).chain((0..UPGRADES).map(|slot| crate::screen_slot(upgrades::upgrade_slot(slot)))).collect(),
            Self::Cpu => vec![None],
        };
        // AE2's crafting_cpu.json has the status table only. As in the
        // network report, keep Horizon's player slots outside the screen.
        let inventory_y = if matches!(self, Self::Cpu) { 2048.0 } else { height - 84.0 };
        Some(Screen { width, height, slots, inventory_x: 8.0, inventory_y,
            own_background: true, own_labels: true, ..Screen::default() })
    }

    fn screen_click(&self, host: &dyn ClientHost, event: &mut ScreenClickEvent<'_>) -> Option<i32> {
        match self {
            Self::Provider if (7.0..169.0).contains(&event.at[0]) => match event.at[1] {
                16.0..34.0=>Some(if event.at[0]<111.{3}else{5}),
                65.0..84.0=>Some(if event.right{6}else{4}),
                _=>None,
            },
            Self::Assembler => upgrades::machine_button(host, event, 199.0),
            Self::Cpu if !event.right && event.data.get(2).is_some_and(|&tasks| tasks != 0) && (160.0..180.0).contains(&event.at[1]) => {
                if (163.0..213.0).contains(&event.at[0]) { Some(1) }
                else if (103.0..153.0).contains(&event.at[0]) {
                    // Two viewers can click the same button before either sees an update.
                    Some(if event.data.get(4) == Some(&1) { 3 } else { 2 })
                }
                else { None }
            }
            Self::Cpu if !event.right && (218.0..232.0).contains(&event.at[0]) && (19.0..157.0).contains(&event.at[1]) => {
                let pages = cpu_detail_count(event.data).div_ceil(CPU_PAGE_SIZE).max(1);
                let fraction = ((event.at[1] - 19.0) / 137.0).clamp(0.0, 1.0);
                Some(100 + (fraction * (pages - 1) as f32).round() as i32)
            }
            _ => None,
        }
    }

    fn screen_tooltip(&self, host: &dyn ClientHost, event: &mut ScreenTooltipEvent<'_>) {
        if !matches!(self, Self::Cpu) || !(9.0..213.0).contains(&event.at[0]) || !(20.0..157.0).contains(&event.at[1]) { return; }
        let index = ((event.at[1] - 20.0) / 23.0) as usize * 3 + ((event.at[0] - 9.0) / 68.0) as usize;
        let Some((item, counts)) = cpu_detail(event.data, index) else { return; };
        if let Some(item) = item {
            let id = item.id(host);
            event.lines.push(crate::terminal_view::default_name(&id, |key| host.translate(key)));
        }
        for (key, count) in ["cpu_stored", "cpu_crafting", "cpu_scheduled"].into_iter().zip(counts) {
            let key = format!("gui.ae2.horizon.{key}");
            event.lines.push(format!("{} {count}", host.translate(&key).unwrap_or(key)));
        }
    }

    fn screen_draw(&self, host: &dyn ClientHost, event: &mut ScreenDrawEvent<'_>) {
        let (sprite, width, height) = self.texture();
        let [x, y] = event.origin;
        event.draw.sprite(sprite, [0.0, 0.0, width, height], [x, y, width, height], crate::terminal_ui::tint());
        let title = match self {
            Self::Provider => "block.ae2.pattern_provider",
            Self::Assembler => "block.ae2.molecular_assembler",
            Self::Cpu => "gui.ae2.horizon.crafting_cpu",
        };
        upgrades::label(host, event.draw, title, [x + 8.0, y + 6.0]);
        if !matches!(self, Self::Cpu) { upgrades::label(host, event.draw, "container.inventory", [x + 8.0, y + height - 95.0]); }
        match self {
            Self::Provider => {
                let mode=event.data.get(1).copied().unwrap_or(0);
                let visible=event.data.get(2)!=Some(&1);
                let label=|key:&str|host.translate(&format!("gui.ae2.horizon.{key}")).unwrap_or_default();
                let blocking=if event.data.first()==Some(&1){"blocking_on"}else{"blocking_off"};
                for (dx,dy,w,name) in [(7.,16.,103.,label(blocking)),(111.,16.,58.,label(if visible{"shown"}else{"hidden"})),(7.,65.,162.,label(&format!("lock_{mode}")))]{
                    crate::terminal_ui::dialog_button(event.draw,[x+dx,y+dy,w,17.],&name,[-1.,-1.]);
                }
                upgrades::label(host, event.draw, "gui.ae2.horizon.patterns", [x + 8.0, y + 35.0]);
                upgrades::label(host, event.draw, "gui.ae2.horizon.crafting_returns", [x + 8.0, y + 86.0]);
                for slot in 0..PATTERNS { upgrades::empty_slot_icon(host, event.draw, slot, [x + 8.0 + slot as f32 * 18.0, y + 45.0], [240.0, 112.0]); }
            }
            Self::Assembler => {
                upgrades::draw_slots(host, event.draw, [x, y], UPGRADE_START, UPGRADES);
                upgrades::empty_slot_icon(host, event.draw, ASSEMBLER_PATTERN, [x + 126.0, y + 16.0], [240.0, 112.0]);
                for slot in 0..GRID {
                    upgrades::draw_filter_slot(event.draw, [x + 29.0 + (slot % 3) as f32 * 18.0, y + 31.0 + (slot / 3) as f32 * 18.0]);
                }
                let bar = event.data.first().copied().unwrap_or(0).clamp(0, 18) as f32;
                if bar > 0.0 { event.draw.sprite(sprite, [176.0, 18.0 - bar, 6.0, bar], [x + 148.0, y + 66.0 - bar, 6.0, bar], None); }
            }
            Self::Cpu => draw_cpu(host, event, width),
        }
    }
    fn block_entity_ticks(&self, _: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) { event.ticks = true; }

    fn block_entity_update_tag(&self, event: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        if event.entity.id() != MONITOR { return None; }
        Some(event.entity.nbt.get(&MONITOR_DATA.into()).map(|value| (MONITOR_DATA.into(), value.clone())).into_iter().collect())
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        if event.state.block().id(host) != MONITOR { return; }
        let Some(Tag::List(display)) = event.entity.nbt.get(&MONITOR_DATA.into()) else { return; };
        let Some(Tag::Compound(data)) = display.first() else { return; };
        let Some(Tag::Compound(stack)) = data.get(&"item".into()) else { return; };
        let Some(stack) = ItemStack::from_nbt(host, stack) else { return; };
        let Some(Tag::Int(remaining)) = data.get(&"remaining".into()) else { return; };
        let light = event.draw.light();
        event.draw.push();
        crate::machine_visuals::orient(host, event);
        event.draw.set_light(0xf0f0);
        event.draw.push();
        event.draw.translate([0.5, 0.58, -0.035]);
        event.draw.rotate_about([0.0, 1.0, 0.0], 180.0, [0.0; 3]);
        event.draw.scale([0.47; 3]);
        event.draw.item(&stack, ItemDisplayContext::Fixed, None, 0);
        event.draw.pop();
        let text = Text::literal(remaining.to_string());
        event.draw.translate([0.5, 0.37, -0.017]);
        event.draw.rotate_about([0.0, 1.0, 0.0], 180.0, [0.0; 3]);
        event.draw.scale([0.014, -0.014, 0.014]);
        let left = -0.5 * event.draw.text_width(&text).unwrap_or(0.0);
        let _ = event.draw.text(&text, [left, 0.0], 0xd8f4ff, true, Some(0x19142a));
        event.draw.set_light(light);
        event.draw.pop();
        event.draw.keep();
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        *event.reply = BlockEntityTickReply::Unchanged;
        let Some(level) = host.level(host.dimension()) else { return; };
        let Some(now) = level.game_time(host) else { return; };
        let offset: i64 = event.pos.into_iter().map(i64::from).sum();
        match self {
            Self::Provider => {
                if crate::provider::mode(&event.entity.nbt)==1 && crate::provider::observe(&mut event.entity.nbt,level.has_neighbor_signal(host,event.pos)){*event.reply=BlockEntityTickReply::Changed;}
                if (now+offset).rem_euclid(5)!=0{return;}
                let active=crate::devices::blocked(&event.entity.nbt);menu_data(event,vec![active as i32,crate::provider::mode(&event.entity.nbt),crate::provider::hidden(&event.entity.nbt) as i32]);
                MACHINE_TICKS.lock().unwrap().push((level, *self, event.pos));
            }
            Self::Cpu if (now + offset).rem_euclid(3) == 0 => {
                MACHINE_TICKS.lock().unwrap().push((level, *self, event.pos));
            }
            Self::Assembler => {
                assembler_tick(host, level, event, now);
                if (now + offset).rem_euclid(4) == 0 && event.entity.items.get(ASSEMBLER_OUTPUT).is_some_and(Option::is_some) {
                    MACHINE_TICKS.lock().unwrap().push((level, *self, event.pos));
                }
            }
            _ => {}
        }
    }

    fn menu_button(&self, host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>) {
        if matches!(self,Self::Provider)&&matches!(event.context.id,3..=6){crate::provider::setting(&mut event.entity.nbt,event.context.id);return;}
        if matches!(self, Self::Assembler) { upgrades::machine_click(host, event); return; }
        if !matches!(self, Self::Cpu) || !matches!(event.context.id, 1..=3 | 100..=32767) { return; }
        let Some(level) = host.level(host.dimension()) else { return; };
        // The menu callback borrows the clicked block entity and temporarily detaches it.
        // Resolve the whole cluster afterwards, including a job held by that exact block.
        CPU_ACTIONS.lock().unwrap().push((level, event.context.pos, event.context.id));
    }
}

fn draw_cpu(host: &dyn ClientHost, event: &mut ScreenDrawEvent<'_>, width: f32) {
    let [x, y] = event.origin;
    let storage = event.data.first().copied().unwrap_or(0) as u16 as u32
        | ((event.data.get(1).copied().unwrap_or(0) as u16 as u32) << 16);
    let tasks = event.data.get(2).copied().unwrap_or(0);
    let workers = event.data.get(3).copied().unwrap_or(0);
    let paused = event.data.get(4) == Some(&1);
    let waiting = event.data.get(5) == Some(&1);
    let total = event.data.get(6).copied().unwrap_or(0);
    let remaining = event.data.get(7).copied().unwrap_or(0);
    let status = if storage == 0 { "gui.ae2.horizon.cpu_unavailable" } else if paused { "gui.ae2.horizon.cpu_paused" }
        else if tasks == 0 { "gui.ae2.horizon.cpu_idle" } else if waiting { "gui.ae2.horizon.cpu_waiting" } else { "gui.ae2.horizon.cpu_working" };
    let status = host.translate(status).unwrap_or_else(|| status.to_owned());
    let status_width = event.draw.text_width(&status);
    event.draw.text(&status, [x + width - status_width - 8.0, y + 6.0], crate::terminal_ui::ink(), false);
    event.draw.text(&format!("{} KiB · {workers}×", storage / 1024), [x + 8.0, y + 165.0], crate::terminal_ui::ink(), false);
    if total > 0 {
        let progress = (total - remaining).clamp(0, total);
        event.draw.text(&format!("{progress} / {total}"), [x + 8.0, y + 175.0], crate::terminal_ui::ink(), false);
    }
    let page = cpu_page(event.data);
    let pages = cpu_detail_count(event.data).div_ceil(CPU_PAGE_SIZE).max(1);
    let scroll = if pages > 1 { page as f32 / (pages - 1) as f32 * 122.0 } else { 0.0 };
    let scroller = if pages > 1 { "ae2:gui/big_scroller" } else { "ae2:gui/big_scroller_disabled" };
    event.draw.sprite(scroller, [0.0, 0.0, 12.0, 15.0], [x + 219.0, y + 19.0 + scroll, 12.0, 15.0], None);
    for i in 0..CPU_PAGE_SIZE {
        let Some((item, [stored, crafting, scheduled])) = cpu_detail(event.data, i) else { continue; };
        let left = x + 10.0 + (i % 3) as f32 * 68.0;
        let top = y + 20.0 + (i / 3) as f32 * 23.0;
        if let Some(item) = item {
            event.draw.item(item, [left + 2.0, top + 3.0], 16.0);
        } else {
            event.draw.text("…", [left + 5.0, top + 7.0], 0xff606060, false);
        }
        let lines = [(stored, "S", 0xff30394c), (crafting, "C", 0xff187a39), (scheduled, "P", 0xff655197)];
        let mut line = 0;
        for (count, prefix, color) in lines {
            if count == 0 { continue; }
            event.draw.text(&format!("{prefix}:{}", cpu_amount(count)), [left + 21.0, top + 1.0 + line as f32 * 7.0], color, false);
            line += 1;
        }
    }
    for (left, key) in [(103.0, if paused { "gui.ae2.horizon.resume_job" } else { "gui.ae2.horizon.pause_job" }),
        (163.0, "gui.ae2.horizon.cancel_job")] {
        event.draw.fill([x + left, y + 160.0, 50.0, 20.0], 0xff61657b);
        event.draw.fill([x + left + 1.0, y + 161.0, 48.0, 18.0], if tasks == 0 { 0xffa7a9bb } else { 0xffcbcddd });
        let text = host.translate(key).unwrap_or_else(|| key.to_owned());
        let label = left + (50.0 - event.draw.text_width(&text)) / 2.0;
        event.draw.text(&text, [x + label, y + 166.0], if tasks == 0 { 0xff696b80 } else { crate::terminal_ui::ink() }, false);
    }
}

fn cpu_amount(amount: u32) -> String {
    if amount >= 1_000_000 { format!("{}M", amount / 1_000_000) }
    else if amount >= 10_000 { format!("{}K", amount / 1000) }
    else { amount.to_string() }
}

fn cpu_detail_count(data: &[i32]) -> usize { data.get(8).copied().unwrap_or(0).max(0) as usize }

fn cpu_page(data: &[i32]) -> usize { data.get(9).copied().unwrap_or(0).max(0) as usize }

fn cpu_detail(data: &[i32], index: usize) -> Option<(Option<ItemKey>, [u32; 3])> {
    if index >= CPU_PAGE_SIZE || cpu_page(data) * CPU_PAGE_SIZE + index >= cpu_detail_count(data) { return None; }
    let start = 10 + index * CPU_DETAIL_SIZE;
    let detail = data.get(start..start + CPU_DETAIL_SIZE)?;
    let item = crate::terminal_view::item_icon(i32::from(detail[0] as u16));
    let counts = std::array::from_fn(|i| u32::from(detail[1 + i * 2] as u16) | (u32::from(detail[2 + i * 2] as u16) << 16));
    Some((item, counts))
}

pub(crate) fn reset_cpu_server() {
    INDEX.set(TickIndex::default());
    LAST_SEQUENCE.set(0);
    *CPU_PAGES.lock().unwrap() = None;
    CPU_ACTIONS.lock().unwrap().clear();
    MACHINE_TICKS.lock().unwrap().clear();
}

#[mod_api::horizon_part]
impl MenuPart for Machine {
    fn menu_slot_rules(&self, host: &dyn Host, event: &mut MenuSlotRulesEvent<'_>) {
        if event.container != MenuContainer::Main { return; }
        match self {
            Self::Provider if event.slot < PATTERNS => {
                event.may_place &= patterns::layout(host, event.stack).is_some();
                event.max_stack = 1;
            }
            Self::Assembler if event.slot >= UPGRADE_START => upgrades::slot_rule(host, event, UPGRADE_START, ASSEMBLER_SLOTS),
            Self::Assembler if event.slot == ASSEMBLER_PATTERN => {
                event.may_place &= patterns::layout(host, event.stack).is_some_and(|pattern| pattern.mode != Mode::Processing);
                event.max_stack = 1;
            }
            Self::Assembler if event.slot < GRID => {
                // A shift-click is routed to the first accepting slot. Reserve upgrade
                // cards and encoded patterns for their dedicated slots unless the
                // currently encoded recipe actually calls for that exact ingredient.
                let id = event.stack.item().id(host);
                let special = id == Card::Speed.id() || Mode::ALL.into_iter().any(|mode| id == mode.item());
                if special {
                    let required = event.context.slot(MenuContainer::Main, ASSEMBLER_PATTERN)
                        .and_then(|stack| patterns::layout(host, stack))
                        .and_then(|pattern| pattern.grid.get(event.slot).cloned().flatten());
                    event.may_place &= required.and_then(|stack| key_for_stack(host, &stack))
                        .is_some_and(|key| key_for_stack(host, event.stack).as_ref() == Some(&key));
                }
            }
            _ => event.may_place = false,
        }
    }
}

fn set_flag(host: &mut dyn ServerHost, pos: Pos, name: &str, value: bool) {
    host.set_block_property_with(pos, name, if value { "true" } else { "false" }, BlockUpdateFlags::CLIENTS.bits() as i32);
}

pub(crate) fn level_tick(host: &mut dyn ServerHost, level: LevelRef) {
    // Horizon temporarily detaches the entity during its own tick. Commit work after it is back.
    let actions: Vec<_> = CPU_ACTIONS.lock().unwrap().extract_if(.., |(queued, _, _)| *queued == level).collect();
    for (_, pos, action) in actions { cpu_action(host, level, pos, action); }
    let ready: Vec<_> = MACHINE_TICKS.lock().unwrap().extract_if(.., |(queued, _, _)| *queued == level).collect();
    let Some(now) = level.game_time(host) else { return; };
    let mut visited = HashSet::new();
    for (_, machine, pos) in ready {
        match machine {
            Machine::Cpu if visited.insert(pos) => cpu_tick(host, level, pos, now, &mut visited),
            Machine::Provider => provider_tick(host, level, pos),
            Machine::Assembler => eject_assembly(host, level, pos),
            _ => {}
        }
    }
}

// A repeated click from another viewer must never toggle the state back.
fn pause_request(paused: bool, button: i32) -> Option<bool> {
    match (paused, button) {
        (false, 2) => Some(true),
        (true, 3) => Some(false),
        _ => None,
    }
}

#[test]
fn concurrent_pause_and_resume_are_idempotent() {
    assert_eq!(pause_request(false, 2), Some(true));
    assert_eq!(pause_request(true, 2), None);
    assert_eq!(pause_request(true, 3), Some(false));
    assert_eq!(pause_request(false, 3), None);
    assert_eq!(pause_request(true, 1), None);
}

fn cpu_action(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, action: i32) {
    let Some(network) = power::autocrafting_network(host, level, pos) else { return; };
    let Some(cluster) = network.cpus.iter().find(|cluster| cluster.members.contains(&pos)) else { return; };
    if action >= 100 {
        CPU_PAGES.lock().unwrap().get_or_insert_with(HashMap::new).insert((level, pos), (action - 100) as usize);
        return;
    }
    let Some((cpu, mut data, mut job)) = job_holders(host, level, cluster).into_iter().find_map(|(_, cpu, data)| {
        let job = Job::read(&data)?;
        Some((cpu, data, job))
    }) else { return; };
    if action == 1 {
        job.cancel();
    } else if let Some(paused) = pause_request(job.paused, action) {
        job.paused = paused;
    } else {
        return;
    }
    job.write(&mut data);
    save_cpu(host, cpu, data);
}

fn eject_assembly(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) {
    if !storage::block_is(host, level, pos, ASSEMBLER) { return; }
    let Some(machine) = host.block_entity(level, pos) else { return; };
    let Some(output) = machine.item_slot(host, ASSEMBLER_OUTPUT as u32).ok().flatten() else { return; };
    let product = ItemResource::of(&output);
    for side in Direction::ALL {
        let target = neighbor(pos, side);
        if storage::block_is(host, level, target, ASSEMBLER) || storage::block_is(host, level, target, crate::DRIVE) { continue; }
        let Some(inventory) = level.capability(host, &ITEMS, target, Some(side.opposite())) else { continue; };
        if host.transaction(|host, tx| {
            let moved = inventory.insert_any(host, tx, &product, output.count());
            if moved == 0 || !machine.set_item_slot(host, tx, ASSEMBLER_OUTPUT as u32, output.clone().shrink(moved)).map_err(|_| ())? {
                return Err(());
            }
            Ok(())
        }).is_ok() {
            let _ = machine.set_changed(host);
            break;
        }
    }
}

fn cpu_details(host: &dyn Host, level: LevelRef, job: Option<&Job>) -> Vec<(u16, [i64; 3])> {
    let mut details = HashMap::<AeKey, [i64; 3]>::new();
    if let Some(job) = job {
        for (key, count) in job.inventory.iter() { details.entry(key.clone()).or_default()[0] += count; }
        for (key, count) in job.pending.iter() { details.entry(key.clone()).or_default()[1] += count; }
        let mut running = KeyCounter::new();
        for work in &job.work { running.add(&work.pattern, 1); }
        for (key, count) in &job.tasks {
            let Some(pattern) = stack_for_key(host, key, 1).and_then(|stack| decode(host, level, &stack)) else { continue; };
            let active = running.get(key).min(*count);
            for (output, amount) in pattern.results.iter() {
                let values = details.entry(output.clone()).or_default();
                values[1] = values[1].saturating_add(amount.saturating_mul(active));
                values[2] = values[2].saturating_add(amount.saturating_mul(count - active));
            }
        }
    }
    let mut details: Vec<_> = details.into_iter().filter(|(_, values)| values.iter().any(|&amount| amount > 0)).collect();
    details.sort_by_cached_key(|(key, _)| key_text(key));
    details.into_iter().filter_map(|(key, values)| Some((u16::try_from(crate::terminal_view::item_registry_id(host, key.id())?).ok()?, values))).take(i16::MAX as usize).collect()
}

fn append_cpu_details(status: &mut Vec<i32>, details: &[(u16, [i64; 3])], page: usize) {
    let page = page.min(details.len().div_ceil(CPU_PAGE_SIZE).saturating_sub(1));
    status.extend([details.len() as i32, page as i32]);
    for &(item, values) in details.iter().skip(page * CPU_PAGE_SIZE).take(CPU_PAGE_SIZE) {
        status.push(i32::from(item as i16));
        for count in values {
            let amount = count.clamp(0, i64::from(u32::MAX)) as u32;
            status.extend([i32::from(amount as i16), i32::from((amount >> 16) as i16)]);
        }
    }
    status.resize(CPU_DATA_SLOTS, 0);
}

fn cpu_tick(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, now: i64, visited: &mut HashSet<Pos>) {
    let Some(entity) = host.block_entity(level, pos) else { return; };
    let network = power::autocrafting_network(host, level, pos);
    let Some((network, cluster)) = network.as_ref().and_then(|network| {
        network.cpus.iter().find(|cluster| cluster.members.contains(&pos)).map(|cluster| (network, cluster))
    }) else {
        set_flag(host, pos, "busy", false);
        let _ = entity.set_data_slots(host, vec![0; CPU_DATA_SLOTS]);
        sync_monitor(host, level, pos, entity, None);
        return;
    };
    visited.extend(cluster.members.iter().copied());
    let active = job_holders(host, level, cluster).into_iter().find_map(|(owner, cpu, data)| {
        let job = Job::read(&data)?;
        Some((owner, cpu, data, job))
    });
    let tasks = active.as_ref().map_or(0, |(_, _, _, job)| job.tasks.iter().map(|(_, count)| *count).sum::<i64>().max(1));
    let job = active.as_ref().map(|(_, _, _, job)| job);
    let total = job.map_or(0, |job| job.remaining as i32);
    let remaining = job.map_or(0, |job| (i64::from(job.remaining) - job.inventory.get(&job.output)).clamp(0, i64::from(job.remaining)) as i32);
    let status = vec![i32::from(cluster.bytes as i16), i32::from((cluster.bytes >> 16) as i16),
        tasks.min(i64::from(i16::MAX)) as i32, (cluster.coprocessors + 1) as i32,
        i32::from(job.is_some_and(|job| job.paused)), i32::from(job.is_some_and(Job::waiting)), total, remaining];
    let details = cpu_details(host, level, job);
    for &member in &cluster.members {
        set_flag(host, member, "busy", active.is_some());
        if let Some(entity) = host.block_entity(level, member) {
            let mut status = status.clone();
            let page = {
                let mut pages = CPU_PAGES.lock().unwrap();
                let pages = pages.get_or_insert_with(HashMap::new);
                if details.is_empty() { pages.remove(&(level, member)); 0 } else { pages.get(&(level, member)).copied().unwrap_or(0) }
            };
            append_cpu_details(&mut status, &details, page);
            let _ = entity.set_data_slots(host, status);
            sync_monitor(host, level, member, entity, active.as_ref().map(|(_, _, _, job)| job));
        }
    }
    if let Some((owner, cpu, data, job)) = active {
        if job.paused { return; }
        if job.tasks.is_empty() {
            if !job.waiting() { flush(host, level, network, cpu, data, job); }
        }
        else { craft(host, level, network, cpu, owner, data, job, now, cluster.coprocessors + 1); }
    }
}

fn sync_monitor(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, entity: BlockEntityRef, job: Option<&Job>) {
    if !storage::block_is(host, level, pos, MONITOR) { return; }
    let entry = job.and_then(|job| {
        let stack = stack_for_key(host, &job.output, 1)?.to_nbt(host)?;
        let remaining = (i64::from(job.remaining) - job.inventory.get(&job.output)).clamp(0, i64::from(i32::MAX));
        Some(Tag::Compound([("item".into(), Tag::Compound(stack)), ("remaining".into(), Tag::Int(remaining as i32))].into()))
    });
    let display = Tag::List(entry.into_iter().collect());
    let previous = entity.data(host).and_then(|value| value.get(&MONITOR_DATA.into()).cloned());
    if previous.as_ref() == Some(&display) || (previous.is_none() && job.is_none()) { return; }
    if entity.merge_data(host, [(MONITOR_DATA.into(), display)].into()) == Ok(true) { host.block_entity_sync(pos); }
}

pub fn queue_provider(level:LevelRef,pos:Pos){MACHINE_TICKS.lock().unwrap().push((level,Machine::Provider,pos));}
fn provider_tick(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) {
    let Some(network) = power::autocrafting_network(host, level, pos) else { return; };
    let Some(entity) = host.block_entity(level, pos) else { return; };
    let mut storage = Storage::from_network(host, level, &network);
    if !network.providers.contains(&pos){return;}
    let mount=crate::cables::part_face(host,level,pos,buses::Kind::Provider);
    let first=mount.map_or(PATTERNS,|face|face as usize*11);
    let tanks=level.capability(host,&FLUIDS,pos,mount);
    let mut settings=entity.data(host).unwrap_or_default();
    let mut updated=false;
    let changed = host.transaction(|host, tx| {
        if let Some(ref tanks)=tanks{for slot in 0..tanks.size(host){let Some(resource)=tanks.resource(host,slot)else{continue;};let Some(key)=storage::key_for_fluid(host,&resource)else{continue;};let count=tanks.amount(host,slot);let credited=accept_processing(host,level,&network,&key,count)?;let amount=credited+storage.insert(host,&key,count-credited);updated|=crate::provider::returned(&mut settings,&key,amount);if amount>0&&tanks.extract(host,tx,slot,&resource,amount)!=amount{return Err(());}}}
        for slot in first..first + RETURNED {
            let Some(stack) = entity.item_slot(host, slot as u32).ok().flatten() else { continue; };
            let Some(key) = key_for_stack(host, &stack) else { continue; };
            let credited = accept_processing(host, level, &network, &key, stack.count())?;
            let amount = credited + storage.insert(host, &key, stack.count() - credited);
            updated|=crate::provider::returned(&mut settings,&key,amount);
            if amount > 0 && !entity.set_item_slot(host, tx, slot as u32, stack.clone().shrink(amount)).map_err(|_| ())? { return Err(()); }
        }
        if updated && entity.replace_data(host,settings)!=Ok(true){return Err(());}
        storage.write(host, tx)
    });
    terminal::mark_changed(host, changed);
}

fn menu_data(event: &mut BlockEntityTickEvent<'_>, data: Vec<i32>) {
    if event.entity.data != data {
        event.entity.data = data;
        *event.reply = BlockEntityTickReply::Changed;
    }
}

fn assembler_tick(host: &mut dyn ServerHost, level: LevelRef, event: &mut BlockEntityTickEvent<'_>, now: i64) {
    let progress = if let (Some(Tag::Long(start)), Some(Tag::Long(end))) =
        (event.entity.nbt.get(&"ae2_crafting_start".into()), event.entity.nbt.get(&MACHINE_TIME.into())) {
        if *end > now { ((now - *start + 1) * 18 / (*end - *start).max(1)).clamp(1, 18) as i32 } else { 0 }
    } else { 0 };
    set_flag(host, event.pos, "working", progress > 0);
    menu_data(event, vec![progress]);
    if progress > 0 || now.rem_euclid(3) != 0 { return; }
    let Some(pattern) = event.entity.items.get(ASSEMBLER_PATTERN).and_then(Option::as_ref) else { return; };
    let Some(layout) = patterns::layout(host, pattern).filter(|pattern| pattern.mode != Mode::Processing) else { return; };
    let inputs = &event.entity.items[..GRID];
    if inputs.iter().zip(&layout.grid).any(|(actual, required)| match (actual, required) {
        (Some(actual), Some(required)) => key_for_stack(host, actual) != key_for_stack(host, required),
        (None, None) => false,
        _ => true,
    }) { return; }
    let Some(result) = patterns::recipe(host, level, layout.mode, &layout.grid, Some(&layout.recipe)) else { return; };
    let output = match event.entity.items.get(ASSEMBLER_OUTPUT).and_then(Option::as_ref) {
        Some(old) if key_for_stack(host, old) == key_for_stack(host, &result.output) => {
            let count = old.count() + result.output.count();
            if count > terminal::stack_limit(host, old) { return; }
            let mut stack = old.clone();
            if stack.set_count(count).is_err() { return; }
            stack
        }
        Some(_) => return,
        None => result.output,
    };
    let mut next = Vec::with_capacity(GRID);
    for (slot, input) in inputs.iter().enumerate() {
        let remainder = result.remainders.get(slot).cloned().flatten();
        let left = input.as_ref().and_then(|stack| stack.clone().shrink(1));
        if left.is_some() && remainder.is_some() { return; }
        next.push(left.or(remainder));
    }
    if !power::pay_machine(host, event.pos, 5_000) { return; }
    let end = now + delay(upgrades::count(host, &event.entity.items, UPGRADE_START, Card::Speed));
    for (index, stack) in next.into_iter().enumerate() { event.entity.items[index] = stack; }
    event.entity.items[ASSEMBLER_OUTPUT] = Some(output);
    event.entity.nbt.insert("ae2_crafting_start".into(), Tag::Long(now));
    event.entity.nbt.insert(MACHINE_TIME.into(), Tag::Long(end));
    event.entity.nbt.remove(&"ae2_crafting_cpu".into());
    *event.reply = BlockEntityTickReply::Changed;
}

pub(crate) fn drop_job(level: &dyn LevelHost, event: &mut BlockDropsEvent<'_>) {
    let Some(id) = level.state_block(event.state).filter(|id| CPU_BLOCKS.contains(id)) else { return; };
    let Some(mut data) = event.block_entity.and_then(|entity| level.block_entity_data(entity)) else { return; };
    let Some(mut job) = Job::read(&data) else { return; };
    job.cancel();
    job.write(&mut data);
    let Some(job) = data.remove(&JOB_DATA.into()) else { return; };
    let saved: Compound = [("id".into(), Tag::String(id.into())), (JOB_DATA.into(), job)].into();
    if let Some(drop) = event.drops.first_mut() {
        let mut components = drop.stack.components().map(Compound::from).unwrap_or_default();
        components.insert("minecraft:block_entity_data".into(), Tag::Compound(saved));
        let _ = drop.stack.set_components(components);
    }
}

fn cycle_time(host: &dyn Host, assembler: BlockEntityRef) -> i64 {
    delay((UPGRADE_START..ASSEMBLER_SLOTS).filter(|&slot| assembler.item_slot(host, slot as u32).ok().flatten()
        .is_some_and(|stack| Card::of(host, &stack) == Some(Card::Speed))).count())
}

fn delay(cards: usize) -> i64 { [20, 14, 10, 7, 5, 3][cards.min(UPGRADES)] }


// Only consider alternatives that produce the *same* recipe output and residues.
// A fluid substitutes the contents of a real bucket, never its empty container.
fn alternatives(host:&dyn Host,level:LevelRef,decoded:&mut Decoded,stock:&KeyCounter){
    if !matches!(decoded.mode,Mode::Crafting|Mode::Smithing){return;}
    let Some(stack)=stack_for_key(host,&decoded.pattern.definition,1)else{return};
    let Some(layout)=patterns::layout(host,&stack).filter(|l|l.substitutions!=0)else{return};
    let Some(base)=patterns::recipe(host,level,layout.mode,&layout.grid,Some(&layout.recipe))else{return};
    let candidates:Vec<_>=if layout.substitutions&1!=0{stock.iter().filter(|(k,n)|*n>0&&k.key_type()==crate::core::KeyType::Items)
        .filter_map(|(k,_)|Some((k.clone(),stack_for_key(host,k,1)?))).collect()}else{vec![]};
    let mut grid=layout.grid.clone();
    for ((index,original),input) in layout.grid.iter().enumerate().filter_map(|(i,s)|Some((i,s.as_ref()?))).zip(&mut decoded.pattern.inputs){
        let primary=input.possible[0].what.clone();
        if layout.substitutions&2!=0&&layout.mode==Mode::Crafting&&primary.components().is_empty()
            &&input.remaining_key(&primary).is_some_and(|r|r.id()=="minecraft:bucket")
            &&let Some(what)=crate::devices::bucket_fluid(host,original){
            input.possible.push(GenericStack{what,amount:1000});input.substitute=true;
        }
        for (key,candidate) in &candidates{
            if *key==primary{continue;}
            grid[index]=Some(candidate.clone());
            if let Some(other)=patterns::recipe(host,level,layout.mode,&grid,Some(&layout.recipe))
                &&other.output==base.output&&other.remainders==base.remainders{
                if let Some(r)=input.remaining_key(&primary).cloned(){input.remainders.push((key.clone(),r));}
                input.possible.push(GenericStack{what:key.clone(),amount:1});input.substitute=true;
            }
        }
        grid[index]=Some(original.clone());
    }
}

fn resolve_inputs(decoded:&Decoded,stock:&KeyCounter,reserved:&KeyCounter)->Option<(KeyCounter,KeyCounter)>{
    if !decoded.pattern.inputs.iter().any(|i|i.substitute){
        return decoded.input.iter().all(|(k,n)|stock.get(k)-reserved.get(k)>=n).then(||(decoded.input.clone(),decoded.results.clone()));
    }
    let mut used=KeyCounter::new();
    let mut made=KeyCounter::new();
    for output in &decoded.pattern.outputs{made.add(&output.what,output.amount);}
    let mut inputs:Vec<_>=decoded.pattern.inputs.iter().collect();
    inputs.sort_by_key(|i|i.possible.len());
    for spec in inputs{
        let chosen=spec.possible.iter().find(|s|stock.get(&s.what)-reserved.get(&s.what)-used.get(&s.what)>=s.amount)?;
        used.add(&chosen.what,chosen.amount);
        if let Some(remainder)=spec.remaining_key(&chosen.what){made.add(remainder,1);}
    }
    Some((used,made))
}

fn expanded_catalog(host:&dyn Host,level:LevelRef,network:&PoweredStorage,stock:&KeyCounter)->Catalog{
    let mut result=catalog(host,level,network);
    let mut candidates=stock.clone();
    for (decoded,_) in result.entries.values(){for output in &decoded.pattern.outputs{candidates.add(&output.what,output.amount);}}
    let mut book=PatternBook::new();
    let mut keys:Vec<_>=result.entries.keys().cloned().collect();
    keys.sort();
    for key in keys{
        let decoded=&mut result.entries.get_mut(&key).unwrap().0;
        alternatives(host,level,decoded,&candidates);
        book.add(decoded.pattern.clone(),0);
    }
    for key in &network.emitters{book.add_emitable(key.clone());}
    result.book=book;
    result
}

#[cfg(test)]
mod substitution_tests {
    use super::*;

    fn item(name: &str) -> AeKey {
        AeKey::item(name, "", 0, 0)
    }

    fn fixture(inputs: Vec<PatternInput>) -> Decoded {
        Decoded {
            mode: Mode::Crafting,
            pattern: Pattern {
                definition: item("ae2:crafting_pattern"),
                inputs,
                outputs: vec![GenericStack { what: item("minecraft:example"), amount: 1 }],
            },
            input: KeyCounter::new(),
            results: KeyCounter::new(),
        }
    }

    #[test]
    fn terminal_outputs_keep_byproducts_and_deduplicate_by_definition() {
        let mut a = fixture(vec![]).pattern;
        a.outputs.push(GenericStack { what: item("minecraft:bucket"), amount: 1 });
        let mut b = a.clone();
        b.definition = item("ae2:processing_pattern");
        b.outputs.pop();
        let mut outputs = CraftableOutputs::default();
        for definition in [&a, &a, &b, &b] { outputs.include(definition); }
        assert_eq!(outputs.items, [item("minecraft:example"), item("minecraft:bucket"), item("minecraft:example")]);
    }

    #[test]
    fn patterns_with_an_add_on_resource_are_refused() {
        let mut host = mod_api::testing::FakeHost::new();
        host.registries.resolve_items(["ae2:processing_pattern", "ae2:storage_monitor", "minecraft:iron_ingot"]
            .map(|id| Identifier::parse(id).unwrap())).unwrap();
        assert!(crate::api::register_resource_type(crate::api::ResourceType {
            id: "test_pattern:chemical", unit: "B", per_unit: 1000, per_ae: 125, per_byte: 8000 }));
        let iron = storage::item_stack(&host, "minecraft:iron_ingot", 1);
        let mut gas = storage::item_stack(&host, "ae2:storage_monitor", 1).unwrap();
        let shown: Compound = [("ae2:resource_display".into(), Tag::String("custom|test_pattern:chemical|mekanism:oxygen|".into()))].into();
        gas.set_components([("minecraft:custom_data".into(), Tag::Compound(shown))].into()).unwrap();
        let gas = Some(gas);
        assert!(matches!(storage::display_key(&host, gas.as_ref().unwrap()).unwrap().key_type(), crate::core::KeyType::Custom(_)));
        let level = host.level.level();
        let slots = |stacks: &[&Option<ItemStack>], size: usize| {
            let mut slots: Vec<_> = stacks.iter().map(|stack| (*stack).clone()).collect();
            slots.resize(size, None);
            slots
        };
        for (input, output, fine) in [(&iron, &iron, true), (&gas, &iron, false), (&iron, &gas, false)] {
            let grid = slots(&[&iron, input], patterns::PROCESSING_INPUTS);
            let outputs = slots(&[output], patterns::PROCESSING_OUTPUTS);
            // The fake host has no texts for the tooltip of one that is written.
            if !fine { assert!(patterns::encode(&host, Mode::Processing, None, &grid, &outputs, 0).is_none()); }
            // One written before the check existed, or by an add-on.
            let mut stack = storage::item_stack(&host, "ae2:processing_pattern", 1).unwrap();
            let payload: Compound = [("grid".into(), patterns::write_slots(&host, &grid).unwrap()),
                ("outputs".into(), patterns::write_slots(&host, &outputs).unwrap())].into();
            let data: Compound = [(patterns::DATA.into(), Tag::Compound(payload))].into();
            stack.set_components([("minecraft:custom_data".into(), Tag::Compound(data))].into()).unwrap();
            assert!(patterns::layout(&host, &stack).is_some());
            assert_eq!(decode(&host, level, &stack).is_some(), fine);
        }
    }

    #[test]
    fn substitute_consumes_one_bucket_volume_without_creating_an_empty_bucket() {
        let water = AeKey::fluid("minecraft:water", "");
        let filled = item("minecraft:water_bucket");
        let bucket = item("minecraft:bucket");
        let mut spec = PatternInput::of(filled.clone(), 1);
        spec.substitute = true;
        spec.remainders.push((filled.clone(), bucket.clone()));
        spec.possible.push(GenericStack { what: water.clone(), amount: 1000 });
        let decoded = fixture(vec![spec]);
        let mut available = KeyCounter::new();
        let reserved = KeyCounter::new();
        available.add(&water, 999);
        assert!(resolve_inputs(&decoded, &available, &reserved).is_none());
        available.add(&water, 1);
        let (used, made) = resolve_inputs(&decoded, &available, &reserved).unwrap();
        assert_eq!(used.get(&water), 1000);
        assert_eq!(made.get(&bucket), 0);
        available.add(&filled, 1);
        let (used, made) = resolve_inputs(&decoded, &available, &reserved).unwrap();
        assert_eq!(used.get(&water), 0);
        assert_eq!(used.get(&filled), 1);
        assert_eq!(made.get(&bucket), 1);
    }

    #[test]
    fn alternatives_leave_fixed_and_reserved_ingredients_alone() {
        let oak = item("minecraft:oak_planks");
        let birch = item("minecraft:birch_planks");
        let fixed = PatternInput::of(oak.clone(), 1);
        let mut any = fixed.clone();
        any.substitute = true;
        any.possible.push(GenericStack { what: birch.clone(), amount: 1 });
        let decoded = fixture(vec![any, fixed]);
        let mut reserved = KeyCounter::new();
        let mut available = KeyCounter::new();
        available.add(&oak, 2);
        reserved.add(&oak, 1);
        assert!(resolve_inputs(&decoded, &available, &reserved).is_none());
        available.add(&birch, 1);
        let (used, _) = resolve_inputs(&decoded, &available, &reserved).unwrap();
        assert_eq!(used.get(&birch), 1);
        assert_eq!(used.get(&oak), 1);
    }
}

use crate::api::{JobAction, JobId, JobStatus, Cpu};
pub(crate) fn cpu_list(h:&dyn Host,l:LevelRef,net:&PoweredStorage)->Vec<Cpu>{
    net.cpus.iter().map(|c|Cpu{pos:c.anchor,bytes:c.bytes,coprocessors:c.coprocessors,
        busy:!job_holders(h,l,c).is_empty()}).collect()
}
pub(crate) fn job_list(h:&dyn Host,l:LevelRef,net:&PoweredStorage)->Vec<JobStatus>{
    net.cpus.iter().flat_map(|c|job_holders(h,l,c)).filter_map(|(cpu,_,data)|{
        let j=Job::read(&data)?;
        Some(JobStatus{id:JobId{dimension:h.dimension().to_string(),cpu,sequence:j.sequence},
            remaining:(i64::from(j.remaining)-j.inventory.get(&j.output)).max(0),
            waiting:j.waiting(),paused:j.paused,output:j.output,requester:j.requester.map(|r|r.pos)})
    }).collect()
}
pub(crate) fn control_job(h:&mut dyn ServerHost,l:LevelRef,net:&PoweredStorage,id:&JobId,action:JobAction)->bool{
    if h.dimension()!=id.dimension{return false;}
    for (pos,be,mut data) in net.cpus.iter().flat_map(|c|job_holders(h,l,c)).collect::<Vec<_>>(){
        if pos!=id.cpu{continue;}
        let Some(mut j)=Job::read(&data)else{return false};
        if j.sequence!=id.sequence{return false;}
        match action{JobAction::Pause=>j.paused=true,JobAction::Resume=>j.paused=false,JobAction::Cancel=>j.cancel()}
        j.write(&mut data);
        return save_cpu(h, be, data)
    }
    false
}
pub(crate) fn submit_tracked(h:&mut dyn ServerHost,l:LevelRef,net:&PoweredStorage,k:&AeKey,n:u32,r:Requester,cpu:Option<Pos>)->Option<JobId>{
    if !request_with_cpu(h,l,net,k,n,Some(r),cpu,CalculationStrategy::CraftLess){return None;}
    job_list(h,l,net).into_iter().find(|j|j.requester==Some(r.pos)&&j.output==*k).map(|j|j.id)
}
pub(crate) fn addon_plan(h:&mut dyn ServerHost,l:LevelRef,net:&PoweredStorage,k:&AeKey,n:u32)->Option<crate::api::CraftPlan>{
    let mut stock=KeyCounter::new();
    for(key,count)in Storage::from_network(h,l,net).entries(){stock.add(&key,count);}
    let book=expanded_catalog(h,l,net,&stock).book;
    let plan=plan_for_tick(&book,&stock,k,n,CalculationStrategy::ReportMissingItems).ok()?;
    let cpus:Vec<_>=cpu_list(h,l,net).into_iter().filter(|c|!c.busy&&c.bytes>=plan.bytes).collect();
    let entries=|c:&KeyCounter|{let mut e:Vec<_>=c.iter().filter(|(_,n)|*n>0).map(|(k,n)|(k.clone(),n)).collect();e.sort();e};
    let mut steps:Vec<_>=plan.pattern_times.iter().map(|(p,n)|(p.definition.clone(),*n)).collect();
    steps.sort();
    Some(crate::api::CraftPlan{bytes:plan.bytes,ready:!plan.simulation&&!cpus.is_empty()&&(!steps.is_empty()||!plan.emitted_items.is_empty()),
        used:entries(&plan.used_items),missing:entries(&plan.missing_items),emitted:entries(&plan.emitted_items),steps,cpus})
}
