//! Single-writer recovery record for the interval between dimension ticks.
//! Persist names and properties because registry ordinals can change on reload.
use super::*;

const FILE: &str = "spatial-transition.nbt";
const MAX_BYTES: usize = 8 * 1024 * 1024;
const BATCH: usize = 128;
static RECOVERY: Mutex<Recovery> = Mutex::new(Recovery::Probe);
enum Recovery {
    Probe,
    Ready,
    Pending(Compound, u32),
    Blocked,
}
fn path() -> ConfigPath {
    ConfigPath::new(FILE).expect("static mod path")
}
pub(super) fn reset() {
    *RECOVERY.lock().unwrap() = Recovery::Probe;
}
fn coord(t: &Tag) -> Option<Pos> {
    let Tag::IntArray(v) = t else { return None };
    v.as_slice().try_into().ok()
}
fn string(t: &Tag) -> Option<String> {
    let Tag::String(s) = t else { return None };
    s.to_string().ok()
}

fn image(h: &dyn Host, i: &Image) -> Option<Tag> {
    let mut id = i.state.block().id(h);
    let mut props = Vec::new();
    i.state
        .visit_properties(&h.block_states(), |k, v| props.push(format!("{k}={v}")))
        .ok()?;
    if !props.is_empty() {
        id.push_str(&format!("[{}]", props.join(",")));
    }
    if h.block_state_id(&id) != Some(i.state) {
        return None;
    }
    let mut t = Compound::new();
    t.insert("state".into(), Tag::String(id.as_str().into()));
    if let Some(data) = &i.data {
        t.insert("data".into(), Tag::Compound(data.clone()));
    }
    Some(Tag::Compound(t))
}
fn restore(h: &dyn Host, t: &Tag) -> Option<Image> {
    let state = h.block_state_id(&string(t.get("state")?)?)?;
    let data = match t.get("data") {
        None => None,
        Some(Tag::Compound(c)) => Some(c.clone()),
        _ => return None,
    };
    if h.block_states().has_block_entity(state)? != data.is_some() {
        return None;
    }
    Some(Image { state, data })
}
fn record(h: &dyn Host, swap: &Swap) -> Option<Tag> {
    let list = swap
        .changes
        .iter()
        .map(|c| {
            Some(Tag::Compound(
                [
                    ("p".into(), Tag::IntArray(c.pos.to_vec())),
                    ("before".into(), image(h, &c.before)?),
                    ("after".into(), image(h, &c.after)?),
                ]
                .into(),
            ))
        })
        .collect::<Option<Vec<_>>>()?;
    Some(Tag::List(list))
}
fn unpack(h: &dyn Host, l: LevelRef, t: &Tag, min: Pos, max: Pos) -> Option<Swap> {
    let Tag::List(list) = t else { return None };
    let mut seen = std::collections::HashSet::new();
    let mut changes = Vec::new();
    for e in list {
        let p = coord(e.get("p")?)?;
        if !seen.insert(p) || !(0..3).all(|i| (min[i]..=max[i]).contains(&p[i])) {
            return None;
        }
        changes.push(Change {
            level: l,
            pos: p,
            before: restore(h, e.get("before")?)?,
            after: restore(h, e.get("after")?)?,
        });
    }
    Some(Swap {
        changes,
        written: 0,
    })
}
fn encode(c: Compound) -> Option<Vec<u8>> {
    let bytes = Tag::Compound(c).to_network_bytes().ok()?;
    (bytes.len() <= MAX_BYTES).then_some(bytes)
}
fn decode(bytes: &[u8]) -> Option<Compound> {
    if bytes.len() > MAX_BYTES {
        return None;
    }
    let (Tag::Compound(c), used) = Tag::from_network_bytes(bytes, None).ok()? else {
        return None;
    };
    (used == bytes.len() && c.get(&"version".into()) == Some(&Tag::Int(1))).then_some(c)
}

pub(super) fn prepare(h: &mut dyn ServerHost, job: &Transition) -> Option<()> {
    let r = &job.request;
    let (min, max) = r.clear?;
    let mut c: Compound = [
        ("version".into(), Tag::Int(1)),
        ("dimension".into(), Tag::String(r.dimension.as_str().into())),
        ("pos".into(), Tag::IntArray(r.pos.to_vec())),
        ("min".into(), Tag::IntArray(min.to_vec())),
        ("max".into(), Tag::IntArray(max.to_vec())),
        ("input".into(), Tag::Compound(job.input.to_nbt(h)?)),
        ("output".into(), Tag::Compound(job.output.to_nbt(h)?)),
        ("source".into(), record(h, &job.source)?),
        ("plot".into(), record(h, &job.plot)?),
    ]
    .into();
    if let Some(t) = &job.original_table {
        c.insert("table".into(), Tag::Compound(t.clone()));
    }
    let bytes = encode(c)?;
    let files = h.world_data_files();
    if files.stat(&path()).ok()?.is_some() {
        return None;
    }
    files.write(&path(), &bytes).ok()?;
    Some(())
}
pub(super) fn finish(h: &mut dyn ServerHost, r: &Request) {
    if h.world_data_files().delete(&path()).is_err() {
        *RECOVERY.lock().unwrap() = Recovery::Blocked;
        status(r, "journal_locked");
    }
}
fn read_stack(h: &dyn Host, c: &Compound, k: &str) -> Option<ItemStack> {
    let Tag::Compound(s) = c.get(&k.into())? else {
        return None;
    };
    let item = ItemStack::from_nbt(h, s)?;
    (item.count() == 1 && max_region(&item.item().id(h)).is_some()).then_some(item)
}
fn normalized(mut result: Image, p: Pos) -> Image {
    if let Some(data) = &mut result.data {
        for (key, v) in ["x", "y", "z"].into_iter().zip(p) {
            if data.contains_key(&key.into()) {
                data.insert(key.into(), Tag::Int(v));
            }
        }
    }
    result
}
pub(super) fn matches(h: &dyn Host, c: &Change, after: bool) -> bool {
    let Some(found) = Image::read(h, c.level, c.pos) else {
        return false;
    };
    let expected = if after { &c.after } else { &c.before };
    if found.state != expected.state {
        return false;
    }
    found.data == expected.data
        || (found.data.is_some()
            && expected.data.is_some()
            && normalized(found, c.pos) == normalized(expected.clone(), c.pos))
}
pub(super) fn batch(h: &mut dyn ServerHost, swap: &mut Swap, limit: usize) -> Result<bool, ()> {
    let end = (swap.written + BATCH).min(limit);
    while swap.written < end {
        let c = &swap.changes[swap.written];
        if !matches(h, c, false) {
            return Err(());
        }
        swap.written += 1;
        c.after.put(h, c.level, c.pos)?;
    }
    Ok(swap.written == limit)
}

// Only roll back a staged plot when the input remains in the port and
// every source block still matches. Never guess the owner of a moved cell.
fn recover(h: &mut dyn ServerHost, l: LevelRef, c: &Compound, opening: &mut u32) -> Option<bool> {
    let dim = string(c.get(&"dimension".into())?)?;
    if dim == LEVEL {
        return None;
    }
    if h.dimension() != dim {
        return Some(false);
    }
    let pos = coord(c.get(&"pos".into())?)?;
    let min = coord(c.get(&"min".into())?)?;
    let max = coord(c.get(&"max".into())?)?;
    if min
        .iter()
        .chain(&max)
        .chain(&pos)
        .any(|v| v.unsigned_abs() > 30_001_000)
    {
        return None;
    }
    let size = std::array::from_fn(|i| max[i] - min[i] - 1);
    let input = read_stack(h, c, "input")?;
    let output = read_stack(h, c, "output")?;
    let (id, stored) = plot_info(&output)?;
    if id < 0
        || stored != size
        || !fits(size, max_region(&input.item().id(h))?)
        || input.item() != output.item()
    {
        return None;
    }
    let Some(port) = h.block_entity(l, pos) else {
        return Some(false);
    };
    let mut request = Request {
        bootstrap: false,
        operation: u128::MAX,
        age: 0,
        clear: Some((min, max)),
        dimension: dim,
        pos,
        ticks: 0,
        forced: Vec::new(),
    };
    if !crate::storage::block_is(h, l, pos, PORT) {
        return None;
    }
    let Some(plot_level) = h.level(LEVEL) else {
        // Recovery can be the first access after a restart. Opening a whole
        // dimension inside this callback would consume its Wasm tick budget.
        if *opening == 0 {
            schedule_open(h);
        }
        if *opening >= WAIT {
            status(&request, "recovery_conflict");
            return None;
        }
        *opening += 1;
        return Some(false);
    };
    let origin = plot_origin(id);
    let low = origin.map(|v| v - 1);
    let high = std::array::from_fn(|i| origin[i] + size[i]);
    let source = unpack(
        h,
        l,
        c.get(&"source".into())?,
        min.map(|v| v + 1),
        max.map(|v| v - 1),
    )?;
    let plot = unpack(h, plot_level, c.get(&"plot".into())?, low, high)?;
    let table = match c.get(&"table".into()) {
        None => None,
        Some(Tag::Compound(v)) => Some(v.clone()),
        _ => return None,
    };
    if with_plot(input.clone(), id, size).as_ref() != Some(&output)
        || match &table {
            Some(old) => select_plot(old, None, size) != Some(id) || plot_info(&input).is_some(),
            None => plot_info(&input) != Some((id, size)),
        }
    {
        status(&request, "recovery_conflict");
        return None;
    }
    let slots = (port.item_slot(h, 0).ok()?, port.item_slot(h, 1).ok()?);
    let phase = match slots {
        (Some(s), None) if s == input => Phase::Recover(false),
        (None, Some(s)) if s == output => Phase::Recover(true),
        _ => {
            status(&request, "recovery_conflict");
            return None;
        }
    };
    let &tickets = TICKETS.get()?;
    let mut wanted = chunks_of(min, max);
    wanted.push([pos[0].div_euclid(16), pos[2].div_euclid(16)]);
    wanted.sort_unstable();
    wanted.dedup();
    for (level, chunks, name) in [
        (l, wanted, request.dimension.clone()),
        (plot_level, chunks_of(low, high), LEVEL.to_owned()),
    ] {
        for chunk in chunks {
            if let Some(ch) = level.chunk_ref(h, chunk)
                && ch.set_transient_forced(h, tickets, request.operation, true, false)
            {
                request.forced.push((name.clone(), chunk));
            } else {
                release(h, &request);
                return Some(false);
            }
        }
    }
    status(&request, "recovering");
    *ACTIVE.lock().unwrap() = Some(Transition {
        request,
        input,
        output,
        original_table: table,
        plot,
        source,
        phase,
    });
    Some(true)
}

// A fresh cell changes exactly two registry entries. Checking only the plot
// size could discard allocations created after the journal was written.
pub(super) fn registry_matches(
    current: &Compound,
    original: Option<&Compound>,
    id: i32,
    size: Pos,
    committed: bool,
) -> bool {
    let Some(old) = original else {
        return select_plot(current, Some((id, size)), size) == Some(id);
    };
    if select_plot(old, None, size) != Some(id) {
        return false;
    }
    if !committed && current == old {
        return true;
    }
    let mut expected = old.clone();
    expected.insert(id.to_string().as_str().into(), Tag::IntArray(size.to_vec()));
    expected.insert("next".into(), Tag::Int(id + 1));
    current == &expected
}

#[test]
fn recovery_preserves_unrelated_allocations() {
    let old = Compound::new();
    let size = [2, 2, 2];
    assert!(registry_matches(&old, Some(&old), 0, size, false));
    assert!(!registry_matches(&old, Some(&old), 0, size, true));
    let mut staged = old.clone();
    staged.insert("0".into(), Tag::IntArray(size.to_vec()));
    staged.insert("next".into(), Tag::Int(1));
    assert!(registry_matches(&staged, Some(&old), 0, size, true));
    assert!(registry_matches(&staged, Some(&old), 0, size, false));
    staged.insert("1".into(), Tag::IntArray(size.to_vec()));
    staged.insert("next".into(), Tag::Int(2));
    assert!(!registry_matches(&staged, Some(&old), 0, size, false));
    assert!(!registry_matches(&staged, Some(&old), 0, size, true));
    assert!(registry_matches(&staged, None, 0, size, true));
}

pub(super) fn ready(h: &mut dyn ServerHost, l: LevelRef) -> bool {
    let state = {
        let mut state = RECOVERY.lock().unwrap();
        if matches!(*state, Recovery::Ready) {
            return true;
        }
        std::mem::replace(&mut *state, Recovery::Blocked)
    };
    let next = match state {
        Recovery::Probe => match h.world_data_files().read(&path()) {
            Err(ConfigFileError::NotFound) => Recovery::Ready,
            Ok(b) => decode(&b).map_or(Recovery::Blocked, |c| Recovery::Pending(c, 0)),
            _ => Recovery::Blocked,
        },
        Recovery::Pending(c, mut opening) => match recover(h, l, &c, &mut opening) {
            Some(false) => Recovery::Pending(c, opening),
            Some(true) => Recovery::Ready,
            None => Recovery::Blocked,
        },
        other => other,
    };
    let ready = matches!(next, Recovery::Ready);
    *RECOVERY.lock().unwrap() = next;
    ready
}

pub(super) fn conflict(h: &mut dyn ServerHost, r: &Request) {
    status(r, "recovery_conflict");
    release(h, r);
    *RECOVERY.lock().unwrap() = Recovery::Blocked;
}

#[test]
fn journal_rejects_truncation_and_unknown_version() {
    let c: Compound = [
        ("version".into(), Tag::Int(1)),
        ("p".into(), Tag::IntArray(vec![-4, 80, 15])),
    ]
    .into();
    let bytes = encode(c.clone()).unwrap();
    assert_eq!(decode(&bytes), Some(c));
    assert!(decode(&bytes[..bytes.len() - 1]).is_none());
    let mut trailing = bytes;
    trailing.push(0);
    assert!(decode(&trailing).is_none());
    assert!(decode(&encode([("version".into(), Tag::Int(2))].into()).unwrap()).is_none());
}
