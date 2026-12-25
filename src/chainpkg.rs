//! Create (MIT) — SmartObserverBlockEntity.tick.
//! Посылки на цепном конвейере Create: `ChainConveyorBlockEntity` (loopingPackages,
//! travellingPackages, порты, `tick`), `ChainConveyorPackage`, `ChainConveyorRoutingTable`,
//! `ChainPackageInteractionPacket`/`ChainPackageInteractionHandler` и `ChainConveyorRenderer.renderBox`.
//! Порт из Create (MIT, см. THIRD_PARTY_NOTICES.md). Модели коробок и подвесов — из jar-файла Create.
//!
//! Посылки хранятся в данных блок-сущности конвейера (`PbChainConveyor.Packages`); клиент
//! двигает их сам между обновлениями, как Create.

use crate::cfg;
use super::*;
use crate::chainconv::{self, stats};
use crate::package;
use mod_api::{ClientHost, Compound, ItemStack, Tag};
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicI32, Ordering};

/// `ChainConveyorRoutingTable.ENTRY_TIMEOUT` / `PORT_ENTRY_TIMEOUT`.
const ENTRY_TIMEOUT: i32 = 100;
const PORT_ENTRY_TIMEOUT: i32 = 20;
const PI: f32 = std::f32::consts::PI;

/// `ChainConveyorPackage.netIdGenerator`.
static NET_ID: AtomicI32 = AtomicI32::new(0);

fn next_id() -> i32 {
    NET_ID.fetch_add(1, Ordering::Relaxed) + 1
}

/// `ChainConveyorPackage`.
#[derive(Clone)]
pub(crate) struct Pkg {
    pub pos: f32,
    pub item: ItemStack,
    pub id: i32,
    just_flipped: bool,
}

impl Pkg {
    pub(crate) fn new(pos: f32, item: ItemStack) -> Self {
        Pkg { pos, item, id: next_id(), just_flipped: false }
    }
}

// ───────────────────────── таблица маршрутов ─────────────────────────

/// `RoutingTableEntry`.
#[derive(Clone, Debug, PartialEq)]
struct Entry {
    port: String,
    distance: i32,
    next: IVec3,
    timeout: i32,
    end: bool,
}

/// `ChainConveyorRoutingTable`.
#[derive(Clone, Default, Debug)]
struct Routing {
    entries: Vec<Entry>,
    last_update: i32,
    changed: bool,
}

impl Routing {
    fn tick(&mut self) {
        for e in &mut self.entries {
            e.timeout -= 1;
        }
        let before = self.entries.len();
        self.entries.retain(|e| e.timeout > 0);
        self.changed |= before != self.entries.len();
        self.last_update += 1;
    }

    fn should_advertise(&self) -> bool {
        self.changed || self.last_update > ENTRY_TIMEOUT - 20
    }

    fn receive_port_info(&mut self, filter: &str, connection: IVec3) {
        self.insert(Entry { port: filter.to_owned(), distance: if filter == "*" { 1000 } else { 0 }, next: connection, timeout: PORT_ENTRY_TIMEOUT, end: true });
    }

    fn exit_for(&self, address: &str) -> IVec3 {
        for e in &self.entries {
            if package::match_address(address, &e.port) {
                return e.next;
            }
        }
        IVec3::ZERO
    }

    fn advertise_to(&self, connection: IVec3, other: &mut Routing) {
        let back = -connection;
        for e in &self.entries {
            if e.end || connection != e.next {
                other.insert(Entry { port: e.port.clone(), distance: e.distance + 1, next: -connection, timeout: ENTRY_TIMEOUT, end: false });
            }
        }
        other.entries.retain(|e| !(e.timeout < ENTRY_TIMEOUT && !e.end && back == e.next));
    }

    fn insert(&mut self, entry: Entry) {
        let mut target = 0;
        for i in 0..self.entries.len() {
            let other = &mut self.entries[i];
            if other.distance > entry.distance {
                break;
            }
            if other.port == entry.port {
                if other.distance == entry.distance && other.next == entry.next {
                    other.timeout = ENTRY_TIMEOUT;
                }
                return;
            }
            target = i + 1;
        }
        self.entries.insert(target, entry);
        self.changed = true;
    }
}

// ───────────────────────── сервер ─────────────────────────

/// `ConnectedPort`.
#[derive(Clone, Debug)]
pub(crate) struct Port {
    pub pos: f32,
    pub conn: Option<IVec3>,
    pub filter: String,
}

#[derive(Default)]
struct Lift {
    looping: Vec<Pkg>,
    travelling: HashMap<IVec3, Vec<Pkg>>,
    routing: Routing,
    loop_ports: HashMap<IVec3, Port>,
    travel_ports: HashMap<IVec3, Port>,
    reversed: bool,
    dirty: bool,
    serial: i32,
}

impl Lift {
    fn count(&self) -> usize {
        // Create: `loopingPackages.size() + travellingPackages.size()` (число направлений).
        self.looping.len() + self.travelling.len()
    }
}

static LIFTS: Mutex<Option<HashMap<(String, IVec3), Lift>>> = Mutex::new(None);

fn lifts<R>(f: impl FnOnce(&mut HashMap<(String, IVec3), Lift>) -> R) -> R {
    let mut g = LIFTS.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new))
}

pub(crate) fn clear_server() {
    *LIFTS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn get<'a>(c: &'a Compound, k: &str) -> Option<&'a Tag> {
    c.iter().find(|(key, _)| key.to_string_lossy() == k).map(|(_, v)| v)
}

fn float(c: &Compound, k: &str) -> f32 {
    match get(c, k) {
        Some(Tag::Float(v)) => f32::from_bits(*v),
        Some(Tag::Double(v)) => f64::from_bits(*v) as f32,
        _ => 0.0,
    }
}

fn int(c: &Compound, k: &str) -> Option<i32> {
    match get(c, k) {
        Some(Tag::Int(v)) => Some(*v),
        _ => None,
    }
}

fn ivec(c: &Compound, k: &str) -> IVec3 {
    match get(c, k) {
        Some(Tag::IntArray(a)) if a.len() == 3 => IVec3::new(a[0], a[1], a[2]),
        _ => IVec3::ZERO,
    }
}

fn read_pkg(host: &dyn Host, c: &Compound) -> Option<Pkg> {
    let item = match get(c, "Item") {
        Some(Tag::Compound(i)) if !i.is_empty() => ItemStack::from_nbt(host, i)?,
        _ => return None,
    };
    let id = int(c, "NetID").unwrap_or_else(next_id);
    Some(Pkg { pos: float(c, "Position"), item, id, just_flipped: false })
}

fn write_pkg(host: &dyn Host, p: &Pkg) -> Tag {
    let mut c = Compound::new();
    c.insert("Position".into(), Tag::Float(p.pos.to_bits()));
    c.insert("Item".into(), Tag::Compound(p.item.to_nbt(host).unwrap_or_default()));
    c.insert("NetID".into(), Tag::Int(p.id));
    Tag::Compound(c)
}

/// Посылки из данных конвейера: (по кругу, по цепям, номер обновления).
fn read_all(host: &dyn Host, nbt: &Compound) -> (Vec<Pkg>, HashMap<IVec3, Vec<Pkg>>, i32) {
    let Some(Tag::Compound(k)) = get(nbt, chainconv::KEY) else { return Default::default() };
    let Some(Tag::Compound(p)) = get(k, "Packages") else { return Default::default() };
    let mut looping = Vec::new();
    if let Some(Tag::List(l)) = get(p, "LoopingPackages") {
        for t in l.iter() {
            if let Tag::Compound(c) = t
                && let Some(x) = read_pkg(host, c)
            {
                looping.push(x);
            }
        }
    }
    let mut travelling = HashMap::new();
    if let Some(Tag::List(l)) = get(p, "TravellingPackages") {
        for t in l.iter() {
            let Tag::Compound(c) = t else { continue };
            let mut v = Vec::new();
            if let Some(Tag::List(ps)) = get(c, "Packages") {
                for t in ps.iter() {
                    if let Tag::Compound(c) = t
                        && let Some(x) = read_pkg(host, c)
                    {
                        v.push(x);
                    }
                }
            }
            travelling.insert(ivec(c, "Target"), v);
        }
    }
    (looping, travelling, int(p, "Serial").unwrap_or(0))
}

fn write_all(host: &dyn Host, l: &Lift) -> Tag {
    let mut p = Compound::new();
    p.insert("LoopingPackages".into(), Tag::List(l.looping.iter().map(|x| write_pkg(host, x)).collect::<Vec<_>>().into()));
    let mut tr = Vec::new();
    for (t, v) in &l.travelling {
        let mut c = Compound::new();
        c.insert("Target".into(), Tag::IntArray(vec![t.x, t.y, t.z]));
        c.insert("Packages".into(), Tag::List(v.iter().map(|x| write_pkg(host, x)).collect::<Vec<_>>().into()));
        tr.push(Tag::Compound(c));
    }
    p.insert("TravellingPackages".into(), Tag::List(tr.into()));
    p.insert("Serial".into(), Tag::Int(l.serial));
    Tag::Compound(p)
}

/// Загрузить конвейер (из данных блок-сущности), если его ещё нет.
/// Конвейер уже прочитан своим тиком (`tick`): до него его посылки неизвестны, и создавать
/// его пустым нельзя — сохранённые посылки потерялись бы.
fn ensure(host: &dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3) -> bool {
    let _ = (host, level);
    lifts(|m| m.contains_key(&(dim.to_owned(), pos)))
}

fn edit<R>(host: &dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, f: impl FnOnce(&mut Lift) -> R) -> Option<R> {
    if !ensure(host, level, dim, pos) {
        return None;
    }
    lifts(|m| m.get_mut(&(dim.to_owned(), pos)).map(f))
}

/// `canAcceptMorePackages`.
pub(crate) fn can_accept_more(host: &dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3) -> bool {
    edit(host, level, dim, pos, |l| l.count() < (cfg::CHAIN_CONVEYOR_CAPACITY.get() as usize)).unwrap_or(false)
}

/// `canAcceptPackagesFor`.
pub(crate) fn can_accept_for(host: &dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, conn: Option<IVec3>) -> bool {
    match conn {
        None => can_accept_more(host, level, dim, pos),
        Some(c) => can_accept_more(host, level, dim, pos + c),
    }
}

/// `addLoopingPackage` / `addTravellingPackage`.
pub(crate) fn add(host: &dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, conn: Option<IVec3>, p: Pkg, conns: &[IVec3]) -> bool {
    edit(host, level, dim, pos, |l| match conn {
        None => {
            l.looping.push(p);
            l.dirty = true;
            true
        }
        Some(c) => {
            if !conns.contains(&c) {
                return false;
            }
            l.travelling.entry(c).or_default().push(p);
            l.dirty = true;
            true
        }
    })
    .unwrap_or(false)
}

/// Порт у конвейера (`ChainConveyorFrogportTarget.register`): `key` — смещение от конвейера к порту.
pub(crate) fn register_port(host: &dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, key: IVec3, port: Port) {
    let _ = edit(host, level, dim, pos, |l| {
        l.routing.receive_port_info(&port.filter, port.conn.unwrap_or(IVec3::ZERO));
        if port.conn.is_none() {
            l.loop_ports.insert(key, port);
        } else {
            l.travel_ports.insert(key, port);
        }
    });
}

/// `ChainConveyorFrogportTarget.deregister`.
pub(crate) fn deregister_port(host: &dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, key: IVec3, filter: Option<&str>) {
    let _ = edit(host, level, dim, pos, |l| {
        l.loop_ports.remove(&key);
        l.travel_ports.remove(&key);
        let Some(f) = filter else { return };
        l.routing.entries.retain(|e| !(e.end && e.port == f));
        l.routing.changed = true;
    });
}

/// Место посылки в мире (`getPackagePosition`).
pub(crate) fn package_position(pos: IVec3, chain: f32, conn: Option<IVec3>, reversed: bool) -> DVec3 {
    match conn {
        None => pos.as_dvec3() + DVec3::new(0.5, 0.0, 0.5) + rot_y(DVec3::new(0.0, 6.0 / 16.0, 0.875), chain as f64),
        Some(c) => {
            let s = stats(pos, c, reversed);
            let d = (s.end - s.start).normalize_or_zero();
            s.start + d * (s.length.min(chain) as f64)
        }
    }
}

fn rot_y(v: DVec3, deg: f64) -> DVec3 {
    let (s, c) = deg.to_radians().sin_cos();
    DVec3::new(v.x * c + v.z * s, v.y, v.z * c - v.x * s)
}

fn wrap(a: f32) -> f32 {
    let a = a % 360.0;
    if a < 0.0 { a + 360.0 } else { a }
}

fn shortest_diff(current: f32, target: f32) -> f32 {
    let (c, t) = (current % 360.0, target % 360.0);
    (((t - c) % 360.0) + 540.0) % 360.0 - 180.0
}

fn crossed(pos: f32, prev: f32, off: f32, reversed: bool) -> bool {
    let sg = |v: f32| if v > 0.0 { 1 } else if v < 0.0 { -1 } else { 0 };
    let s1 = sg(shortest_diff(off, prev));
    let s2 = sg(shortest_diff(off, pos));
    let not_crossed = (s1 >= s2 && !reversed) || (s1 <= s2 && reversed);
    !not_crossed
}

/// Что сделать после тика конвейера, вне блокировки.
enum After {
    Anticipate(IVec3),
    Export(IVec3, Pkg, Option<IVec3>),
    ToLoop(IVec3, Pkg),
    ToTravel(IVec3, IVec3, Pkg),
    Drop(DVec3, ItemStack),
}

/// Тик посылок конвейера (`ChainConveyorBlockEntity.tick`, серверная часть). Возвращает
/// данные посылок, если их надо сохранить и отправить клиентам.
pub(crate) fn tick(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, conns: &[IVec3], nbt: &Compound) -> Option<Tag> {
    // Первый тик: посылки — из данных, с которыми тикает блок-сущность (`read`).
    if !lifts(|m| m.contains_key(&(dim.to_owned(), pos))) {
        let (looping, travelling, serial) = read_all(&*host, nbt);
        lifts(|m| {
            m.insert((dim.to_owned(), pos), Lift { looping, travelling, serial, reversed: crate::mech::speed_at(dim, pos) < 0.0, ..Lift::default() });
        });
    }
    let rpm = crate::mech::speed_at(dim, pos) as f32;
    let speed = rpm / 360.0;
    let radius = 1.5;
    let dist = speed.abs();
    let deg = (speed / (PI * radius)) * 360.0;
    let key = (dim.to_owned(), pos);
    // Чужие конвейеры: принимают ли с другого (`canAcceptMorePackagesFromOtherConveyor`).
    let mut accepts: HashMap<IVec3, bool> = HashMap::new();
    for c in conns {
        let ok = ensure(&*host, level, dim, pos + *c) && lifts(|m| m.get(&(dim.to_owned(), pos + *c)).is_some_and(|l| l.looping.len() < (cfg::CHAIN_CONVEYOR_CAPACITY.get() as usize)));
        accepts.insert(*c, ok);
    }
    let mut after: Vec<After> = Vec::new();
    lifts(|m| {
        // Маршруты: тик и рассылка соседям.
        let Some(l) = m.get_mut(&key) else { return };
        // Связи, которых больше нет: посылки с них — на землю (`removeConnectionTo`).
        let gone: Vec<IVec3> = l.travelling.keys().filter(|t| !conns.contains(t)).copied().collect();
        for t in gone {
            if let Some(v) = l.travelling.remove(&t) {
                for p in v {
                    after.push(After::Drop(package_position(pos, p.pos, Some(t), l.reversed), p.item));
                }
            }
            l.dirty = true;
        }
        l.routing.tick();
        let advertise = l.routing.should_advertise();
        let table = l.routing.clone();
        if advertise {
            l.routing.changed = false;
            l.routing.last_update = 0;
        }
        if advertise {
            for c in conns {
                if let Some(o) = m.get_mut(&(dim.to_owned(), pos + *c)) {
                    table.advertise_to(*c, &mut o.routing);
                }
            }
        }
        let Some(l) = m.get_mut(&key) else { return };
        let reversed_before = l.reversed;
        if speed != 0.0 && l.reversed != (speed < 0.0) {
            l.reversed = speed < 0.0;
        }
        if speed == 0.0 {
            return;
        }
        let reversed = l.reversed;
        // Смена направления: посылки на цепях — на соседний конвейер, с обратной стороны.
        if reversed_before != reversed {
            for (offset, list) in l.travelling.iter_mut() {
                let length = offset.as_vec3().length() - 22.0 / 16.0;
                for mut b in list.drain(..) {
                    if b.just_flipped {
                        continue;
                    }
                    b.just_flipped = true;
                    b.pos = length - b.pos;
                    after.push(After::ToTravel(pos + *offset, -*offset, b));
                }
            }
            l.dirty = true;
        }
        // По цепям.
        for (target, list) in l.travelling.iter_mut() {
            if !conns.contains(target) {
                continue;
            }
            let s = stats(pos, *target, reversed);
            let mut i = 0;
            'travelling: while i < list.len() {
                let b = &mut list[i];
                b.just_flipped = false;
                let prev = b.pos;
                b.pos = (b.pos + dist).min(s.length);
                let anticipate = (b.pos + dist * 4.0).min(s.length);
                let address = package::address_of(&*host, &b.item);
                for (pk, port) in &l.travel_ports {
                    if prev > port.pos || port.conn != Some(*target) {
                        continue;
                    }
                    let not_yet = b.pos < port.pos;
                    if not_yet && anticipate < port.pos {
                        continue;
                    }
                    if !package::match_address(&address, &port.filter) {
                        continue;
                    }
                    if not_yet {
                        after.push(After::Anticipate(pos + *pk));
                        continue;
                    }
                    after.push(After::Export(pos + *pk, list.remove(i), Some(*target)));
                    l.dirty = true;
                    continue 'travelling;
                }
                if b.pos < s.length {
                    i += 1;
                    continue;
                }
                // На другой конвейер.
                let mut b = list.remove(i);
                b.pos = wrap(s.tangent + 180.0 + 2.0 * 35.0 * if reversed { -1.0 } else { 1.0 });
                after.push(After::ToLoop(pos + *target, b));
                l.dirty = true;
            }
        }
        // По кругу.
        let mut i = 0;
        'looping: while i < l.looping.len() {
            let b = &mut l.looping[i];
            b.just_flipped = false;
            let prev = b.pos;
            b.pos = wrap(b.pos + deg);
            let anticipate = wrap(b.pos + deg * 4.0);
            let address = package::address_of(&*host, &b.item);
            let bpos = b.pos;
            for (pk, port) in &l.loop_ports {
                let not_yet = !crossed(bpos, prev, port.pos, reversed);
                if not_yet && !crossed(anticipate, prev, port.pos, reversed) {
                    continue;
                }
                if !package::match_address(&address, &port.filter) {
                    continue;
                }
                if not_yet {
                    after.push(After::Anticipate(pos + *pk));
                    continue;
                }
                after.push(After::Export(pos + *pk, l.looping.remove(i), None));
                l.dirty = true;
                continue 'looping;
            }
            let exit = l.routing.exit_for(&address);
            for c in conns {
                if !accepts.get(c).copied().unwrap_or(true) {
                    continue;
                }
                let off = stats(pos, *c, reversed).tangent;
                if !crossed(bpos, prev, off, reversed) {
                    continue;
                }
                if exit != *c {
                    continue;
                }
                let mut b = l.looping.remove(i);
                b.pos = 0.0;
                l.travelling.entry(*c).or_default().push(b);
                l.dirty = true;
                continue 'looping;
            }
            i += 1;
        }
    });
    for a in after {
        match a {
            After::Anticipate(at) => crate::frogport::anticipate(host, level, dim, at),
            After::Export(at, b, conn) => {
                if !crate::frogport::catch(host, level, dim, at, b.item.clone()) {
                    // Порт занят: посылка остаётся на цепи (как `exportToPort` → false).
                    let _ = edit(&*host, level, dim, pos, |l| match conn {
                        None => l.looping.push(b),
                        Some(c) => l.travelling.entry(c).or_default().push(b),
                    });
                }
            }
            After::ToLoop(at, b) => {
                if !edit(&*host, level, dim, at, |l| {
                    l.looping.push(b.clone());
                    l.dirty = true;
                })
                .is_some()
                {
                    // Не конвейер: Create оставляет посылку в конце цепи.
                    let _ = edit(&*host, level, dim, pos, |l| {
                        let len = l.travelling.len();
                        let _ = len;
                    });
                }
            }
            After::ToTravel(at, c, b) => {
                let conns_at = crate::chainconv::conns_at(&*host, level, at);
                if !add(&*host, level, dim, at, Some(c), b, &conns_at) {
                    // Не вышло — как Create: посылка пропадает только с конвейером; здесь не теряем.
                }
            }
            After::Drop(at, item) => package::spawn_entity(host, level, at - DVec3::new(0.0, 0.5, 0.0), item, DVec3::ZERO, None),
        }
    }
    let out = lifts(|m| {
        let l = m.get_mut(&key)?;
        if !std::mem::take(&mut l.dirty) {
            return None;
        }
        l.serial = l.serial.wrapping_add(1);
        Some(())
    });
    out.and_then(|_| lifts(|m| m.get(&key).map(|l| write_all(&*host, l))))
}

/// Конвейер сломан (`destroy`): посылки — на землю.
pub(crate) fn destroyed(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3) {
    let Some(l) = lifts(|m| m.remove(&(dim.to_owned(), pos))) else { return };
    for b in l.looping {
        let at = package_position(pos, b.pos, None, l.reversed);
        package::spawn_entity(host, level, at - DVec3::new(0.0, 0.5, 0.0), b.item, DVec3::ZERO, None);
    }
    for (c, v) in l.travelling {
        for b in v {
            let at = package_position(pos, b.pos, Some(c), l.reversed);
            package::spawn_entity(host, level, at - DVec3::new(0.0, 0.5, 0.0), b.item, DVec3::ZERO, None);
        }
    }
}

/// `ChainPackageInteractionPacket.applySettings`: повесить посылку из руки или снять ближайшую.
pub(crate) fn interact(host: &mut dyn ServerHost, p: PlayerRef, level: LevelRef, dim: &str, pos: IVec3, conn: Option<IVec3>, chain: f32, removing: bool) {
    let conns = crate::chainconv::conns_at(&*host, level, pos);
    if removing {
        let best = edit(&*host, level, dim, pos, |l| {
            let list = match conn {
                None => &mut l.looping,
                Some(c) => l.travelling.get_mut(&c)?,
            };
            let mut best: Option<(usize, f32)> = None;
            for (i, b) in list.iter().enumerate() {
                let diff = if conn.is_none() { shortest_diff(b.pos, chain).abs() } else { (b.pos - chain).abs() };
                if best.is_some_and(|(_, d)| diff > d) {
                    continue;
                }
                best = Some((i, diff));
            }
            let (i, _) = best?;
            l.dirty = true;
            Some(list.remove(i))
        })
        .flatten();
        let Some(b) = best else { return };
        let slot = p.selected_slot(&*host).unwrap_or(0) as u32;
        let main_empty = p.inventory_slots(&*host).is_none_or(|v| !v.iter().any(|(i, _)| *i == slot));
        if main_empty {
            let _ = p.set_inventory_slot(host, slot, Some(b.item));
        } else {
            let _ = p.give_stack(host, b.item);
        }
        return;
    }
    let slot = p.selected_slot(&*host).unwrap_or(0) as u32;
    let Some(held) = p.inventory_slots(&*host).and_then(|v| v.into_iter().find(|(i, _)| *i == slot).map(|(_, s)| s)) else { return };
    if !package::is_package(&*host, &held) {
        return;
    }
    if !can_accept_for(&*host, level, dim, pos, conn) {
        return;
    }
    let mut one = held.clone();
    let _ = one.set_count(1);
    if !p.is_creative(&*host).unwrap_or(false) {
        let rest = held.shrink(1);
        let _ = p.set_inventory_slot(host, slot, rest);
    }
    add(&*host, level, dim, pos, conn, Pkg::new(chain, one), &conns);
}

pub(crate) fn looping_items(dim: &str, pos: IVec3) -> Vec<ItemStack> {
    lifts(|m| m.get(&(dim.to_owned(), pos)).into_iter().flat_map(|l| &l.looping).map(|p| p.item.clone()).collect())
}

/// Посылки конвейера на сервере: (по кругу, по цепям). Для отладки и тестов.
#[allow(dead_code)]
pub(crate) fn counts(dim: &str, pos: IVec3) -> Option<(usize, usize)> {
    lifts(|m| m.get(&(dim.to_owned(), pos)).map(|l| (l.looping.len(), l.travelling.values().map(|v| v.len()).sum())))
}

// ───────────────────────── клиент ─────────────────────────

/// `ChainConveyorPackagePhysicsData`.
#[derive(Clone, Copy, Default)]
struct Phys {
    target: Option<DVec3>,
    prev_target: Option<DVec3>,
    pos: Option<DVec3>,
    prev_pos: Option<DVec3>,
    motion: DVec3,
    yaw: f32,
    prev_yaw: f32,
    flipped: bool,
    last_tick: u64,
    lift: IVec3,
}

#[derive(Default)]
struct ClientLift {
    looping: Vec<Pkg>,
    travelling: HashMap<IVec3, Vec<Pkg>>,
    conns: Vec<IVec3>,
    serial: i32,
    seen: u64,
}

#[derive(Default)]
struct Client {
    tick: u64,
    lifts: HashMap<IVec3, ClientLift>,
    phys: HashMap<i32, Phys>,
}

static CLIENT: Mutex<Option<Client>> = Mutex::new(None);

fn client<R>(f: impl FnOnce(&mut Client) -> R) -> R {
    let mut g = CLIENT.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Client::default))
}

pub(crate) fn client_clear() {
    *CLIENT.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Отрисовка увидела данные конвейера: новое обновление сервера — взять его посылки.
fn saw(host: &dyn ClientHost, pos: IVec3, nbt: &Compound, conns: &[IVec3]) {
    let serial = match get(nbt, chainconv::KEY) {
        Some(Tag::Compound(k)) => match get(k, "Packages") {
            Some(Tag::Compound(p)) => int(p, "Serial"),
            _ => None,
        },
        _ => None,
    };
    client(|c| {
        let tick = c.tick;
        let fresh = c.lifts.get(&pos).is_none_or(|l| Some(l.serial) != serial);
        if fresh {
            let (looping, travelling, s) = read_all(host, nbt);
            c.lifts.insert(pos, ClientLift { looping, travelling, conns: conns.to_vec(), serial: serial.unwrap_or(s), seen: tick });
        } else if let Some(l) = c.lifts.get_mut(&pos) {
            l.seen = tick;
            l.conns = conns.to_vec();
        }
    });
}

/// Тик клиента: посылки едут (клиентская часть `tick`) и раскачиваются (`tickBoxVisuals`).
pub(crate) fn client_tick() {
    client(|c| {
        c.tick += 1;
        let tick = c.tick;
        c.lifts.retain(|_, l| tick < l.seen + 60);
        let positions: Vec<IVec3> = c.lifts.keys().copied().collect();
        for pos in positions {
            let speed = kinetics::world_speed(pos) / 360.0;
            let reversed = kinetics::world_speed(pos) < 0.0;
            let dist = speed.abs();
            let deg = (speed / (PI * 1.5)) * 360.0;
            let Some(l) = c.lifts.get_mut(&pos) else { continue };
            let mut boxes: Vec<(i32, DVec3, f32)> = Vec::new();
            for (t, v) in l.travelling.iter_mut() {
                let s = stats(pos, *t, reversed);
                let d = s.end - s.start;
                let yaw = wrap_degrees((d.x.atan2(d.z) as f32).to_degrees() - 90.0);
                for b in v.iter_mut() {
                    if speed != 0.0 {
                        b.pos = (b.pos + dist).min(s.length);
                    }
                    boxes.push((b.id, package_position(pos, b.pos, Some(*t), reversed), yaw));
                }
            }
            for b in l.looping.iter_mut() {
                if speed != 0.0 {
                    b.pos = wrap(b.pos + deg);
                }
                let mut yaw = wrap_degrees(b.pos);
                if reversed {
                    yaw += 180.0;
                }
                boxes.push((b.id, package_position(pos, b.pos, None, reversed), yaw));
            }
            for (id, world, yaw) in boxes {
                let p = c.phys.entry(id).or_default();
                p.lift = pos;
                if p.last_tick == tick {
                    continue;
                }
                p.last_tick = tick;
                p.prev_target = p.target;
                p.prev_pos = p.pos;
                p.prev_yaw = p.yaw;
                p.flipped = reversed;
                if let Some(mut cur) = p.pos {
                    if cur.distance_squared(world) > 1.5 * 1.5 {
                        cur = world + (cur - world).normalize_or_zero() * 1.5;
                    }
                    p.motion = (p.motion + DVec3::new(0.0, -0.25, 0.0)) * 0.75 + (world - cur) * 0.25;
                    p.pos = Some(cur + p.motion);
                }
                p.target = Some(world - DVec3::new(0.0, 9.0 / 16.0, 0.0));
                if p.pos.is_none() {
                    p.pos = p.target;
                    p.prev_pos = p.target;
                    p.prev_target = p.target;
                }
                p.yaw = angle_lerp(0.25, p.yaw, yaw);
            }
        }
        // `physicsDataCache`: 30 тиков без обновления — забыть.
        c.phys.retain(|_, p| tick < p.last_tick + 30);
    });
}

fn wrap_degrees(a: f32) -> f32 {
    let mut a = a % 360.0;
    if a >= 180.0 {
        a -= 360.0;
    }
    if a < -180.0 {
        a += 360.0;
    }
    a
}

/// `AngleHelper.angleLerp`.
fn angle_lerp(pct: f32, current: f32, target: f32) -> f32 {
    current + shortest_diff(current, target) * pct
}

/// Посылки на конвейере (`renderBox`): подвес и коробка, качаются под цепью.
pub(crate) fn submit(host: &dyn ClientHost, draw: &mut dyn mod_api::BlockEntityDrawContext, nbt: &Compound, pos: IVec3, conns: &[IVec3]) {
    saw(host, pos, nbt, conns);
    let pt = draw.partial() as f64;
    let boxes: Vec<(ItemStack, Phys)> = client(|c| {
        let Some(l) = c.lifts.get(&pos) else { return Vec::new() };
        l.looping.iter().chain(l.travelling.values().flatten()).filter_map(|b| c.phys.get(&b.id).map(|p| (b.item.clone(), *p))).collect()
    });
    for (item, p) in boxes {
        let (Some(pos0), Some(pos1), Some(t0), Some(t1)) = (p.prev_pos, p.pos, p.prev_target, p.target) else { continue };
        let position = pos0.lerp(pos1, pt);
        let target = t0.lerp(t1, pt);
        let yaw = angle_lerp(pt as f32, p.prev_yaw, p.yaw);
        let offset = target - pos.as_dvec3();
        let id = crate::filters::id_of(host, &item);
        let Some(style) = package::style_of(&id) else { continue };
        let dangle = rot_y(target + DVec3::new(0.0, 0.5, 0.0) - position, -yaw as f64);
        let z_rot = (wrap_degrees((-dangle.x).atan2(dangle.y).to_degrees() as f32) / 2.0).clamp(-25.0, 25.0);
        let x_rot = (wrap_degrees(dangle.z.atan2(dangle.y).to_degrees() as f32) / 2.0).clamp(-25.0, 25.0);
        let hook = style.rigging / 16.0;
        let models = [(style.rigging_model(), true), (format!("create:item/{}", id.trim_start_matches("create:")), false)];
        for (model, rig) in models {
            let Some(m) = crate::create::model_ref(&model) else { continue };
            draw.push();
            draw.translate(offset.as_vec3().to_array());
            draw.translate([0.0, 10.0 / 16.0, 0.0]);
            draw.rotate_about([0.0, 1.0, 0.0], yaw, [0.0; 3]);
            draw.rotate_about([0.0, 0.0, 1.0], z_rot, [0.0; 3]);
            draw.rotate_about([1.0, 0.0, 0.0], x_rot, [0.0; 3]);
            if p.flipped && rig {
                draw.rotate_about([0.0, 1.0, 0.0], 180.0, [0.0; 3]);
            }
            draw.translate([-0.5, -0.5, -0.5]);
            draw.translate([0.0, -hook + 7.0 / 16.0, 0.0]);
            let _ = crate::create::terrain(draw, m, mod_api::TerrainModelOptions::default().with_material(mod_api::TerrainMaterial::CutoutMipped));
            draw.pop();
        }
    }
}

/// `ChainPackageInteractionHandler.onUse`: луч взгляда попал в посылку — какая и где.
pub(crate) fn pick(host: &dyn ClientHost, from: DVec3, to: DVec3) -> Option<(IVec3, Option<IVec3>, f32)> {
    let _ = host;
    client(|c| {
        for (id, p) in &c.phys {
            let Some(t) = p.target else { continue };
            // AABB(t, t).move(0, -.25, 0).expandTowards(0, .5, 0).inflate(.45)
            let lo = t + DVec3::new(-0.45, -0.25 - 0.45, -0.45);
            let hi = t + DVec3::new(0.45, 0.25 + 0.45, 0.45);
            if clip(lo, hi, from, to).is_none() {
                continue;
            }
            let Some(l) = c.lifts.get(&p.lift) else { continue };
            if let Some(b) = l.looping.iter().find(|b| b.id == *id) {
                return Some((p.lift, None, b.pos));
            }
            for conn in &l.conns {
                if let Some(b) = l.travelling.get(conn).and_then(|v| v.iter().find(|b| b.id == *id)) {
                    return Some((p.lift, Some(*conn), b.pos));
                }
            }
        }
        None
    })
}

fn clip(lo: DVec3, hi: DVec3, from: DVec3, to: DVec3) -> Option<f64> {
    let d = to - from;
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for a in 0..3 {
        if d[a].abs() < 1e-12 {
            if from[a] < lo[a] || from[a] > hi[a] {
                return None;
            }
            continue;
        }
        let (mut a0, mut a1) = ((lo[a] - from[a]) / d[a], (hi[a] - from[a]) / d[a]);
        if a0 > a1 {
            std::mem::swap(&mut a0, &mut a1);
        }
        t0 = t0.max(a0);
        t1 = t1.min(a1);
        if t0 > t1 {
            return None;
        }
    }
    Some(t0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routing_prefers_nearest_port() {
        let mut a = Routing::default();
        a.receive_port_info("Base", IVec3::ZERO);
        let mut b = Routing::default();
        a.advertise_to(IVec3::new(5, 0, 0), &mut b);
        assert_eq!(b.exit_for("Base"), IVec3::new(-5, 0, 0));
        assert_eq!(b.entries[0].distance, 1);
        assert_eq!(b.exit_for("Other"), IVec3::ZERO);
        // Порт «*» дальше всех.
        b.receive_port_info("*", IVec3::ZERO);
        assert_eq!(b.entries.last().map(|e| e.port.as_str()), Some("*"));
    }

    #[test]
    fn routing_entries_expire() {
        let mut a = Routing::default();
        a.receive_port_info("Base", IVec3::ZERO);
        for _ in 0..PORT_ENTRY_TIMEOUT {
            a.tick();
        }
        assert!(a.entries.is_empty());
    }

    #[test]
    fn loop_threshold() {
        assert!(crossed(11.0, 9.0, 10.0, false));
        assert!(!crossed(9.5, 9.0, 10.0, false));
        assert!(crossed(9.0, 11.0, 10.0, true));
    }
}
