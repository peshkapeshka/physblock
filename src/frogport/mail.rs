//! Create 6.0.10 (MIT): TrainStationFrogportTarget, StationBlockEntity.attachPackagePort,
//! GlobalStation.runMailTransfer, PostboxBlockEntity. Loaded inventories share
//! the engine's transaction: partial extraction/insertion cannot lose or duplicate a parcel.
use super::*;
use crate::railway::{network, train};
use mod_api::{Hand, HostTransaction, LivingRef, PlayerRef};

pub(crate) const SELECT: &str = "create:postbox_selected_station";
pub(super) const KEY: &str = "PbTrainPostbox";
const STATION: &str = "create:track_station";
const MAX_PORTS: usize = 32768;
const MAX_CARGO: usize = 2048;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Selection {
    dim: String,
    at: IVec3,
    station: u128,
}
impl Selection {
    fn read(st: &ItemStack) -> Option<Self> {
        let Tag::Compound(n) = package::own(st, SELECT)? else {
            return None;
        };
        let dim = string(&n, "Dimension");
        if dim.is_empty() || dim.len() > 256 {
            return None;
        }
        Some(Self {
            dim,
            at: ivec(&n, "StationPos")?,
            station: stocklink::uuid_from(get(&n, "StationId"))?,
        })
    }
    fn tag(&self) -> Tag {
        Tag::Compound(Compound::from_iter([
            ("Dimension".into(), Tag::String(self.dim.as_str().into())),
            ("StationPos".into(), ivec_tag(self.at)),
            ("StationId".into(), stocklink::uuid_tag(self.station)),
        ]))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Binding {
    station: u128,
    // A new postbox at the same block coordinate is a different owner.
    postbox: u128,
    offset: IVec3,
}
impl Binding {
    fn read(n: &Compound) -> Option<Self> {
        let Tag::Compound(n) = get(n, KEY)? else {
            return None;
        };
        let offset = ivec(n, "RelativePos")?;
        let station = stocklink::uuid_from(get(n, "StationId"))?;
        let postbox = stocklink::uuid_from(get(n, "PostboxId"))?;
        (offset != IVec3::ZERO
            && offset.as_dvec3().abs().max_element() <= 6.
            && station != 0
            && postbox != 0)
            .then_some(Self {
                station,
                postbox,
                offset,
            })
    }
    fn nbt(self) -> Compound {
        let inner = Compound::from_iter([
            ("RelativePos".into(), ivec_tag(self.offset)),
            ("StationId".into(), stocklink::uuid_tag(self.station)),
            ("PostboxId".into(), stocklink::uuid_tag(self.postbox)),
        ]);
        Compound::from_iter([(KEY.into(), Tag::Compound(inner))])
    }
}

/// Что известно о ящике, пока его чанк выгружен: адрес и адреса посылок, ждущих поезда
/// (`GlobalPackagePort.address` и список его буфера).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Known {
    address: String,
    waiting: Vec<String>,
}

#[derive(Default)]
struct Ports {
    known: HashMap<IVec3, Known>,
    changed: bool,
    by_pos: HashMap<IVec3, Binding>,
    by_station: HashMap<u128, HashSet<IVec3>>,
}
impl Ports {
    fn remove(&mut self, pos: IVec3) {
        self.changed |= self.known.remove(&pos).is_some();
        if let Some(binding) = self.by_pos.remove(&pos)
            && let Some(entries) = self.by_station.get_mut(&binding.station)
        {
            entries.remove(&pos);
            if entries.is_empty() {
                self.by_station.remove(&binding.station);
            }
        }
    }
    fn observe(&mut self, pos: IVec3, binding: Option<Binding>) {
        if self.by_pos.get(&pos).copied() == binding {
            return;
        }
        self.remove(pos);
        if let Some(binding) = binding
            && self.by_pos.len() < MAX_PORTS
        {
            self.by_pos.insert(pos, binding);
            self.by_station
                .entry(binding.station)
                .or_default()
                .insert(pos);
        }
    }
}
type LastExchange = HashMap<u128, (u128, i64)>;
static LAST: LazyLock<Mutex<HashMap<String, LastExchange>>> = LazyLock::new(Default::default);
static LOADED: LazyLock<Mutex<HashMap<String, Ports>>> = LazyLock::new(Default::default);

pub(super) fn observe(dim: &str, pos: IVec3, nbt: &Compound) {
    let mut all = LOADED.lock().unwrap_or_else(|e| e.into_inner());
    let binding = Binding::read(nbt);
    if binding.is_some() {
        all.entry(dim.to_owned()).or_default().observe(pos, binding);
    } else if let Some(ports) = all.get_mut(dim) {
        ports.remove(pos);
    }
}
/// Содержимое загруженного ящика — для расписаний, пока он выгружен.
pub(super) fn note(dim: &str, pos: IVec3, address: &str, items: &[Option<ItemStack>], h: &dyn Host) {
    let mut all = LOADED.lock().unwrap_or_else(|e| e.into_inner());
    let Some(ports) = all.get_mut(dim).filter(|p| p.by_pos.contains_key(&pos)) else { return };
    let now = Known { address: address.to_owned(), waiting: waiting(h, address, items.iter().flatten()) };
    if ports.known.get(&pos) != Some(&now) {
        ports.known.insert(pos, now);
        ports.changed = true;
    }
}
fn waiting<'a>(h: &dyn Host, address: &str, items: impl Iterator<Item = &'a ItemStack>) -> Vec<String> {
    items.filter(|s| package::is_package(h, s) && !matches(s, address)).map(package::address).collect()
}

static SAVED: mod_api::AttachmentType<Compound> = mod_api::AttachmentType {
    namespace: "physblock",
    name: "railway_postboxes",
    default: Compound::new,
    codec: Some(mod_api::AttachmentCodec { encode: |c| Ok(c.clone()), decode: |c| Ok(c.clone()) }),
    copy_on_death: false,
    sync: false,
};
static READ: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);

fn row(pos: IVec3, b: Binding, k: &Known) -> Tag {
    let mut c = b.nbt();
    c.insert("Pos".into(), ivec_tag(pos));
    c.insert("Address".into(), Tag::String(k.address.as_str().into()));
    c.insert("Waiting".into(), Tag::List(k.waiting.iter().map(|a| Tag::String(a.as_str().into())).collect()));
    Tag::Compound(c)
}
fn read_row(t: &Tag) -> Option<(IVec3, Binding, Known)> {
    let Tag::Compound(c) = t else { return None };
    let Some(Tag::List(list)) = get(c, "Waiting") else { return None };
    let waiting = list.iter().filter_map(|t| if let Tag::String(s) = t { Some(s.to_string_lossy()) } else { None }).collect();
    Some((ivec(c, "Pos")?, Binding::read(c)?, Known { address: string(c, "Address"), waiting }))
}
/// Ящики уровня, записанные с прошлого раза; чанки их могут быть выгружены.
fn sync_saved(h: &mut dyn ServerHost, dim: &str) {
    let first = READ.lock().unwrap_or_else(|e| e.into_inner()).insert(dim.to_owned());
    if first && let Ok(Some(c)) = SAVED.get_existing(h, mod_api::Holder::Level) && let Some(Tag::List(rows)) = get(&c, "Boxes") {
        let mut all = LOADED.lock().unwrap_or_else(|e| e.into_inner());
        let ports = all.entry(dim.to_owned()).or_default();
        for (pos, binding, known) in rows.iter().filter_map(read_row) {
            if !ports.by_pos.contains_key(&pos) {
                ports.observe(pos, Some(binding));
                ports.known.insert(pos, known);
            }
        }
    }
    let rows = {
        let mut all = LOADED.lock().unwrap_or_else(|e| e.into_inner());
        let Some(ports) = all.get_mut(dim).filter(|p| p.changed) else { return };
        ports.changed = false;
        let mut v: Vec<_> = ports.by_pos.iter().filter_map(|(p, b)| Some((*p, *b, ports.known.get(p)?.clone()))).collect();
        v.sort_by_key(|r| r.0.to_array());
        v
    };
    let list = rows.iter().map(|(p, b, k)| row(*p, *b, k)).collect();
    let _ = SAVED.set(h, mod_api::Holder::Level, Compound::from_iter([("Boxes".into(), Tag::List(list))]));
}

/// Куда ехать за посылками или с ними.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Mail {
    /// Станции с подходящим ящиком.
    pub stations: Vec<u128>,
    /// Адрес первой посылки в грузе.
    pub first: Option<String>,
}
fn known(h: &dyn Host, l: LevelRef, dim: &str, st: &network::StationTarget) -> Vec<Known> {
    // Ящики загруженных чанков — как есть, остальные (и второго измерения) — по записи.
    let mut out: Vec<_> = mailboxes(h, l, dim, st)
        .into_iter()
        .map(|b| {
            let items: Vec<_> = (0..SLOTS as u32).filter_map(|i| b.be.item_slot(h, i).ok().flatten()).collect();
            Known { waiting: waiting(h, &b.address, items.iter()), address: b.address }
        })
        .collect();
    let all = LOADED.lock().unwrap_or_else(|e| e.into_inner());
    for (d, ports) in all.iter() {
        for p in ports.by_station.get(&st.id).into_iter().flatten() {
            if (d != dim || !l.is_loaded(h, p.to_array())) && let Some(k) = ports.known.get(p) {
                out.push(k.clone());
            }
        }
    }
    out
}
/// `DeliverPackagesInstruction.start`: станции, чьи ящики ждут посылки из груза.
pub(crate) fn deliver(h: &mut dyn ServerHost, l: LevelRef, dim: &str, cargo: &[IVec3], stations: &[network::StationTarget]) -> Mail {
    let mut parcels = Vec::new();
    for &p in cargo.iter().take(MAX_CARGO) {
        let Some(cap) = l.capability(h, &ITEMS, p.to_array(), None) else { continue };
        for i in 0..cap.size(h).min(MAX_CARGO) {
            if cap.amount(h, i) > 0 && let Some(r) = cap.resource(h, i) && package::is_package(h, r.as_stack()) {
                parcels.push(package::address(r.as_stack()));
            }
        }
    }
    let first = parcels.first().cloned();
    if first.is_none() {
        return Mail::default();
    }
    let stations = stations.iter().filter(|s| known(h, l, dim, s).iter().any(|k| parcels.iter().any(|a| package::match_address(a, &k.address)))).map(|s| s.id).collect();
    Mail { stations, first }
}
/// `FetchPackagesInstruction.start`: станции, где посылка с адресом по образцу ждёт поезда.
pub(crate) fn fetch(h: &dyn Host, l: LevelRef, dim: &str, filter: &str, stations: &[network::StationTarget]) -> Mail {
    let glob = if filter.trim().is_empty() { "*" } else { filter };
    let stations = stations.iter().filter(|s| known(h, l, dim, s).iter().any(|k| k.waiting.iter().any(|a| package::glob_matches(glob, a)))).map(|s| s.id).collect();
    Mail { stations, first: None }
}
pub(super) fn remove(dim: &str, pos: IVec3) {
    if let Some(ports) = LOADED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_mut(dim)
    {
        ports.remove(pos);
    }
}
pub(crate) fn unload(dim: &str) {
    LAST.lock().unwrap_or_else(|e| e.into_inner()).remove(dim);
    READ.lock().unwrap_or_else(|e| e.into_inner()).remove(dim);
    LOADED.lock().unwrap_or_else(|e| e.into_inner()).remove(dim);
}
pub(super) fn clear() {
    LAST.lock().unwrap_or_else(|e| e.into_inner()).clear();
    READ.lock().unwrap_or_else(|e| e.into_inner()).clear();
    LOADED.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

fn in_range(from: IVec3, at: IVec3) -> bool {
    (at.as_dvec3() - from.as_dvec3() + DVec3::Y * 0.5).length_squared() <= (cfg::PACKAGE_PORT_RANGE.get() as f64).powi(2)
}
fn station_id(h: &dyn Host, l: LevelRef, at: IVec3) -> Option<u128> {
    if !l.is_loaded(h, at.to_array()) || kinetics::block_of(&state_at(h, l, at)) != STATION {
        return None;
    }
    let data = h.block_entity(l, at.to_array())?.data(h)?;
    stocklink::uuid_from(get(&data, "StationId"))
}
fn write_selection(h: &mut dyn ServerHost, p: PlayerRef, hand: Hand, s: Option<Selection>) -> bool {
    let entity = LivingRef::new(p.entity());
    let Some(mut st) = entity
        .hand_item(h, hand)
        .filter(|st| is_postbox(&st.item().id(h)))
    else {
        return false;
    };
    package::set_component(&mut st, SELECT, s.as_ref().map(Selection::tag));
    matches!(entity.set_hand_item(h, hand, Some(st)), Ok(true))
}
pub(super) fn notice(h: &mut dyn ServerHost, p: PlayerRef, key: &str) {
    let _ = p.action_bar(
        h,
        Text::translate(format!("create.{key}"), vec![]),
    );
}
pub(super) fn select(
    h: &mut dyn ServerHost,
    e: &mod_api::OnItemUseFirstEvent<'_>,
) -> Option<InteractionResult> {
    if !is_postbox(&e.stack.item().id(h)) {
        return None;
    }
    let p = h.player(e.click.player)?;
    let l = p.entity().level(h)?;
    let at = IVec3::from_array(e.click.pos);
    if kinetics::block_of(&state_at(h, l, at)) != STATION {
        return None;
    }
    if p.may_build(h) != Some(true) {
        return Some(InteractionResult::Fail);
    }
    let dim = h.dimension().to_owned();
    let Some(station) =
        station_id(h, l, at).filter(|&id| network::station_position(&dim, id).is_some())
    else {
        notice(h, p, "gui.package_port.not_targeting_anything");
        return Some(InteractionResult::Fail);
    };
    if !write_selection(h, p, e.click.hand, Some(Selection { dim, at, station })) {
        return Some(InteractionResult::Fail);
    }
    Some(InteractionResult::Success)
}
pub(super) fn predict_or_validate(
    host: HostSide,
    e: &mod_api::UseOnEvent<'_>,
) -> Option<InteractionResult> {
    match host {
        HostSide::Client(h) => {
            let l = h.local_player()?.entity().level(h)?;
            if !is_postbox(&e.stack.item().id(h)) {
                return None;
            }
            let at = IVec3::from_array(e.pos);
            if kinetics::block_of(&state_at(h, l, at)) == STATION {
                return Some(InteractionResult::Success);
            }
            let selected = Selection::read(e.stack)?;
            let dest = if l
                .block_state(h, e.pos)
                .and_then(|s| h.block_states().replaceable(s))?
            {
                at
            } else {
                at + IVec3::from_array(e.face)
            };
            (l.dimension().id(h) != Some(selected.dim) || !in_range(dest, selected.at))
                .then_some(InteractionResult::Fail)
        }
        HostSide::Server(h) => {
            if !is_postbox(&e.stack.item().id(h)) {
                return None;
            }
            let selected = Selection::read(e.stack)?;
            let p = h.player(e.player)?;
            let l = p.entity().level(h)?;
            let pos = IVec3::from_array(e.pos);
            let dest = if h.block_states().replaceable(l.block_state(h, e.pos)?)? {
                pos
            } else {
                pos + IVec3::from_array(e.face)
            };
            let valid = selected.dim == h.dimension()
                && in_range(dest, selected.at)
                && station_id(h, l, selected.at) == Some(selected.station)
                && network::station_position(h.dimension(), selected.station).is_some();
            if !valid {
                notice(
                    h,
                    p,
                    if !in_range(dest, selected.at) {
                        "package_port.too_far"
                    } else {
                        "gui.package_port.not_targeting_anything"
                    },
                );
                return Some(InteractionResult::Fail);
            }
            None
        }
    }
}
pub(super) fn placed(
    h: &mut dyn ServerHost,
    l: LevelRef,
    p: PlayerRef,
    at: IVec3,
    item: &ItemStack,
) -> bool {
    let Some(selected) = Selection::read(item) else {
        return false;
    };
    let dim = h.dimension().to_owned();
    if selected.dim != dim
        || !in_range(at, selected.at)
        || station_id(h, l, selected.at) != Some(selected.station)
        || network::station_position(&dim, selected.station).is_none()
    {
        return false;
    }
    let Some(be) = h.block_entity(l, at.to_array()) else {
        return false;
    };
    let binding = Binding {
        station: selected.station,
        postbox: stocklink::random_uuid(),
        offset: selected.at - at,
    };
    let n = binding.nbt();
    if !matches!(be.merge_data(h, n.clone()), Ok(true)) {
        return false;
    }
    observe(&dim, at, &n);
    h.block_entity_sync(at.to_array());
    let entity = LivingRef::new(p.entity());
    for hand in [Hand::Main, Hand::Off] {
        if entity.hand_item(h, hand).as_ref().and_then(Selection::read) == Some(selected.clone()) {
            write_selection(h, p, hand, None);
            break;
        }
    }
    true
}
pub(super) fn selection_location(h: &dyn Host, l: LevelRef, item: &ItemStack) -> Option<DVec3> {
    if !is_postbox(&item.item().id(h)) {
        return None;
    }
    let s = Selection::read(item)?;
    (l.dimension().id(h).as_deref() == Some(s.dim.as_str())
        && station_id(h, l, s.at) == Some(s.station))
    .then_some(s.at.as_dvec3() + 0.5)
}
pub(super) fn attachment_location(h: &dyn Host, l: LevelRef, at: IVec3) -> Option<DVec3> {
    let n = h.block_entity(l, at.to_array())?.data(h)?;
    let t = Binding::read(&n)?;
    let station = at.checked_add(t.offset)?;
    (station_id(h, l, station) == Some(t.station)).then_some(station.as_dvec3() + 0.5)
}

struct Mailbox {
    at: IVec3,
    be: mod_api::BlockEntityRef,
    address: String,
}
fn mailboxes(
    h: &dyn Host,
    l: LevelRef,
    dim: &str,
    station: &network::StationTarget,
) -> Vec<Mailbox> {
    let mut ids: Vec<_> = {
        let world = LOADED.lock().unwrap_or_else(|e| e.into_inner());
        let Some(ports) = world.get(dim) else {
            return vec![];
        };
        ports
            .by_station
            .get(&station.id)
            .into_iter()
            .flatten()
            .filter_map(|pos| Some((*pos, *ports.by_pos.get(pos)?)))
            .collect()
    };
    ids.sort_by_key(|(p, _)| p.to_array());
    ids.into_iter()
        .filter_map(|(pos, owner)| {
            if !l.is_loaded(h, pos.to_array()) {
                return None;
            }
            if owner.offset != station.block - pos
                || !is_postbox(kinetics::block_of(&state_at(h, l, pos)))
            {
                remove(dim, pos);
                return None;
            }
            let be = h.block_entity(l, pos.to_array())?;
            let n = be.data(h)?;
            if Binding::read(&n) != Some(owner) {
                observe(dim, pos, &n);
                return None;
            }
            let address = peek(dim, pos, |p| p.address.clone()).unwrap_or_else(|| {
                if let Some(Tag::Compound(port)) = get(&n, super::KEY) {
                    string(port, "AddressFilter")
                } else {
                    String::new()
                }
            });
            Some(Mailbox {
                at: pos,
                be,
                address,
            })
        })
        .collect()
}

/// Exact counts are essential: both loaded storages participate in the same
/// host transaction, including their filters, full slots and component data.
fn exact<T: ?Sized>(
    state: &mut T,
    want: u32,
    take: impl FnOnce(&mut T) -> u32,
    put: impl FnOnce(&mut T) -> u32,
) -> Result<(), ()> {
    if want == 0 || take(state) != want || put(state) != want {
        Err(())
    } else {
        Ok(())
    }
}
fn import(h: &mut dyn ServerHost, l: LevelRef, box_: &Mailbox, cargo: &[IVec3]) -> bool {
    let mut changed = false;
    for i in 0..SLOTS as u32 {
        let Some(st) = box_.be.item_slot(h, i).ok().flatten() else {
            continue;
        };
        if !package::is_package(h, &st) || matches(&st, &box_.address) {
            continue;
        }
        let resource = ItemResource::of(&st);
        let count = st.count();
        for &p in cargo.iter().take(MAX_CARGO) {
            let Some(cap) = l.capability(h, &ITEMS, p.to_array(), None) else {
                continue;
            };
            let moved =
                h.transaction(|h, tx| {
                    exact(
                        h,
                        count,
                        |h| {
                            if box_.be.item_slot(h, i).ok().flatten().is_some_and(|s| {
                                ItemResource::of(&s) == resource && s.count() == count
                            }) && matches!(box_.be.set_item_slot(h, tx, i, None), Ok(true))
                            {
                                count
                            } else {
                                0
                            }
                        },
                        |h| cap.insert_any(h, tx, &resource, count),
                    )
                });
            if moved.is_ok() {
                changed = true;
                break;
            }
        }
    }
    changed
}
fn export(
    h: &mut dyn ServerHost,
    l: LevelRef,
    boxes: &[Mailbox],
    cargo: &[IVec3],
    dirty: &mut HashSet<IVec3>,
) {
    for &p in cargo.iter().take(MAX_CARGO) {
        let Some(cap) = l.capability(h, &ITEMS, p.to_array(), None) else {
            continue;
        };
        for i in 0..cap.size(h).min(MAX_CARGO) {
            let Some(res) = cap.resource(h, i) else {
                continue;
            };
            let count = cap.amount(h, i);
            if count == 0 || !package::is_package(h, res.as_stack()) {
                continue;
            }
            let mut moved = false;
            for mailbox in boxes.iter().filter(|b| matches(res.as_stack(), &b.address)) {
                for j in 0..SLOTS as u32 {
                    let have = match mailbox.be.item_slot(h, j) {
                        Ok(None) => 0,
                        Ok(Some(s)) if ItemResource::of(&s) == res => s.count(),
                        _ => continue,
                    };
                    let Some(full) = have.checked_add(count) else {
                        continue;
                    };
                    if full > h.max_stack_size(res.item()).unwrap_or(1) {
                        continue;
                    }
                    let mut st = res.as_stack().clone();
                    if st.set_count(full).is_err() {
                        continue;
                    }
                    if h.transaction(|h, tx| {
                        exact(
                            h,
                            count,
                            |h| cap.extract(h, tx, i, &res, count),
                            |h| {
                                if matches!(mailbox.be.set_item_slot(h, tx, j, Some(st)), Ok(true))
                                {
                                    count
                                } else {
                                    0
                                }
                            },
                        )
                    })
                    .is_ok()
                    {
                        dirty.insert(mailbox.at);
                        moved = true;
                        break;
                    }
                }
                if moved {
                    break;
                }
            }
        }
    }
}

pub(crate) fn tick(
    h: &mut dyn ServerHost,
    l: LevelRef,
    dim: &str,
    now: i64,
    trains: &[train::TrainSnapshot],
) {
    sync_saved(h, dim);
    // Exchange on arrival and then on the same 21-tick cadence as Create.
    // Transfer uses a real station identity, not proximity to a model.
    let work: Vec<_> = {
        let mut all = LAST.lock().unwrap_or_else(|e| e.into_inner());
        let prev = all.remove(dim).unwrap_or_default();
        let mut next = HashMap::new();
        let mut queue = Vec::new();
        for t in trains
            .iter()
            .filter(|t| t.speed.abs() < 1e-6 && !t.cargo.is_empty())
        {
            let Some(id) = t.station else {
                continue;
            };
            let predicted = prev
                .get(&t.id)
                .filter(|&&(old, _)| old == id)
                .map(|&(_, last)| last);
            let due = predicted.is_none_or(|last| now.saturating_sub(last) > 20 || now < last);
            next.insert(t.id, (id, if due { now } else { predicted.unwrap_or(now) }));
            if due {
                queue.push((t, id));
            }
        }
        if !next.is_empty() {
            all.insert(dim.to_owned(), next);
        }
        queue
    };
    if work.is_empty() {
        return;
    }
    let stations = network::station_targets(dim);
    let mut used = HashSet::new();
    let mut dirty = HashSet::new();
    for (t, id) in work {
        if !used.insert(id) {
            continue;
        }
        let Some(station) = stations.iter().find(|s| s.id == id) else {
            continue;
        };
        let boxes = mailboxes(h, l, dim, station);
        if boxes.is_empty() {
            continue;
        }
        for mailbox in &boxes {
            if import(h, l, mailbox, &t.cargo) {
                dirty.insert(mailbox.at);
            }
        }
        export(h, l, &boxes, &t.cargo, &mut dirty);
    }
    for p in dirty {
        h.block_entity_sync(p.to_array());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unloaded_postboxes_are_remembered_with_their_waiting_parcels() {
        let b = Binding { station: 42, postbox: 99, offset: IVec3::new(0, -3, 1) };
        let k = Known { address: "Депо *".into(), waiting: vec!["Порт".into(), "Шахта 2".into()] };
        let p = IVec3::new(23, 65, -45);
        assert_eq!(read_row(&row(p, b, &k)), Some((p, b, k.clone())));
        let mut ports = Ports::default();
        ports.observe(p, Some(b));
        ports.known.insert(p, k);
        ports.changed = false;
        ports.remove(p);
        assert!(ports.changed && ports.known.is_empty());
    }
    #[test]
    fn binding_round_trip_uses_station_uuid_and_distinct_postbox_owner() {
        let a = Binding {
            station: 42,
            postbox: 99,
            offset: IVec3::new(0, -3, 1),
        };
        let b = Binding { postbox: 100, ..a };
        let p = IVec3::new(23, 65, 45);
        assert_eq!(Binding::read(&a.nbt()), Some(a));
        assert_ne!(Binding::read(&a.nbt()), Binding::read(&b.nbt()));
        let mut ports = Ports::default();
        ports.observe(p, Some(a));
        assert_eq!(ports.by_station[&42], HashSet::from([p]));
        ports.observe(p, Some(Binding { station: 89, ..b }));
        assert!(!ports.by_station.contains_key(&42));
        ports.remove(p);
        assert!(ports.by_station.is_empty());
        assert!(in_range(p, p + a.offset));
        assert!(!in_range(p, p + IVec3::X * 6));
    }
    #[test]
    fn real_sdk_storage_moves_addressed_package_and_rolls_back_full_destination() {
        use mod_api::testing::FakeHost;
        mod_api::__private::part_tests::game_thread();
        let _phase = mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
        const BOX: &str = "create:cardboard_package_12x10";
        let mut h = FakeHost::new();
        h.registries
            .resolve_items(
                [BOX, "minecraft:stone"]
                    .into_iter()
                    .map(|s| mod_api::Identifier::parse(s).unwrap()),
            )
            .unwrap();
        h.registries
            .item_component(BOX, "minecraft:max_stack_size", Tag::Int(1));
        let mut item = sawing::stack_of(&h, BOX, 1).unwrap();
        package::set_address(&mut item, "East Depot");
        let p = IVec3::new(6, 63, 7);
        let c = IVec3::new(12, 63, 7);
        let l = h.level.level();
        h.level
            .block_entity(p.to_array())
            .with_items(SLOTS)
            .items
            .as_mut()
            .unwrap()
            .slots[0] = Some(item.clone());
        h.level
            .block_entity(c.to_array())
            .with_items(1)
            .items
            .as_mut()
            .unwrap()
            .slots[0] = sawing::stack_of(&h, "minecraft:stone", 1);
        // The pinned SDK fixtures expose the engine's vanilla container
        // capabilities, but not every FakeHost build implements raw mod-holder
        // access. Exercise the real host transaction and the transfer guard.
        let move_one = |h: &mut dyn ServerHost, from: IVec3, to: IVec3| {
            let source = l.capability(h, &ITEMS, from.to_array(), None).ok_or(())?;
            let target = l.capability(h, &ITEMS, to.to_array(), None).ok_or(())?;
            let parcel = source.resource(h, 0).ok_or(())?;
            h.transaction(|h, tx| {
                exact(
                    h,
                    1,
                    |h| source.extract(h, tx, 0, &parcel, 1),
                    |h| target.insert_any(h, tx, &parcel, 1),
                )
            })
        };
        fn first(h: &FakeHost, p: IVec3) -> Option<ItemStack> {
            h.level.block_entity_at(p.to_array())?.items.as_ref()?.slots[0].clone()
        }
        assert!(move_one(&mut h, p, c).is_err());
        assert_eq!(first(&h, p), Some(item.clone()));
        h.level
            .block_entity(c.to_array())
            .items
            .as_mut()
            .unwrap()
            .slots[0] = None;
        assert!(move_one(&mut h, p, c).is_ok());
        assert!(first(&h, p).is_none());
        assert_eq!(first(&h, c), Some(item.clone()));
        assert!(matches(&first(&h, c).unwrap(), "East *"));
        assert!(!matches(&first(&h, c).unwrap(), "West *"));
        assert!(move_one(&mut h, c, p).is_ok());
        assert!(first(&h, c).is_none());
        assert_eq!(first(&h, p), Some(item));
    }
    #[test]
    fn rejected_partial_moves_leave_both_capabilities_as_before() {
        fn run(old: (u32, u32), want: u32, max_take: u32, max_put: u32) -> (u32, u32) {
            let mut staged = old;
            if exact(
                &mut staged,
                want,
                |s| {
                    let take = max_take.min(s.0);
                    s.0 -= take;
                    take
                },
                |s| {
                    s.1 += max_put;
                    max_put
                },
            )
            .is_ok()
            {
                staged
            } else {
                old
            }
        }
        let inventory = (4, 2);
        assert_eq!(run(inventory, 1, 1, 1), (3, 3));
        assert_eq!(run(inventory, 2, 1, 2), inventory);
        assert_eq!(run(inventory, 2, 2, 1), inventory);
        assert_eq!(run(inventory, 2, 2, 0), inventory);
    }
}
