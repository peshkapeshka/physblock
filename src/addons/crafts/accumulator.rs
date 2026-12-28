//! Modular Accumulator (`ModularAccumulatorBlockEntity`): blocks that join into one store of energy.
//!
//! The states say where a block sits in its group, as for a fluid tank, and each block keeps its own share. The
//! original keeps all of it in the lowest corner.

use crate::api::goggles::{AQUA, GRAY, WHITE};
use crate::api::{State, vec_of};
use crate::cfg;
use glamx::IVec3;
use mod_api::{
    BlockEntityPart, BlockPart, BlockUpdateFlags, ClientHost, Compound, Direction, ENERGY, EnergyHandler, Host, HostSide, HostTransaction, InteractionResult, ItemPart, LevelRef, Registrar,
    ServerHost, Tag, Transaction, UseOnEvent,
};
use rapier3d_f64::glamx;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

pub(crate) const ACCUMULATOR: &str = "createaddition:modular_accumulator";
/// The Portable Energy Interface: see `pfi.rs`.
pub(crate) const INTERFACE: &str = "createaddition:portable_energy_interface";
pub(crate) const INTERFACE_MODELS: [&str; 3] = [
    "createaddition:block/portable_energy_interface/block_middle",
    "createaddition:block/portable_energy_interface/block_middle_powered",
    "createaddition:block/portable_energy_interface/block_top",
];
const GAUGE: &str = "createaddition:block/modular_accumulator/guage";
const DIAL: &str = "createaddition:block/modular_accumulator/dial";
const ENERGY_KEY: &str = "energy";
/// What the lowest corner tells the players: energy and height of the whole.
const STORED: &str = "stored";
const HEIGHT: &str = "height";
const SIGNAL: &str = "signal";
/// `SYNC_RATE`
const SYNC: i64 = 8;
const MOST_WIDE: i32 = 3;
const SCAN: usize = 512;

type Key = (String, IVec3);

#[derive(Default)]
struct Seen {
    /// Lowest corners that ticked.
    bases: HashSet<Key>,
    signals: HashMap<Key, i32>,
}
static SEEN: Mutex<Option<Seen>> = Mutex::new(None);
static BLOCK: OnceLock<mod_api::BlockKey> = OnceLock::new();

fn seen<R>(f: impl FnOnce(&mut Seen) -> R) -> R {
    f(SEEN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Seen::default))
}

pub(super) fn clear() {
    seen(|s| *s = Seen::default());
}

fn state_at(host: &dyn Host, level: LevelRef, p: IVec3) -> Option<String> {
    level.block_state(host, p.to_array()).and_then(|b| host.block_state_string(b)).filter(|s| crate::kinetics::block_of(s) == ACCUMULATOR)
}

fn num(s: &str, k: &str) -> i32 {
    crate::kinetics::prop(s, k).and_then(|v| v.parse().ok()).unwrap_or(0)
}

fn int(c: &Compound, k: &str) -> Option<i32> {
    match c.get(&k.into()) {
        Some(Tag::Int(v)) => Some(*v),
        _ => None,
    }
}

fn room() -> i64 {
    i64::from(cfg::CRAFTS_ACCUMULATOR_CAPACITY.get())
}

/// Lowest corner and size (width, height) of the group of `p`; None when a part of it is missing.
fn group(read: &dyn Fn(IVec3) -> Option<String>, p: IVec3) -> Option<(IVec3, i32, i32)> {
    let s = read(p)?;
    let w = num(&s, "width").clamp(1, MOST_WIDE);
    let mut base = p - IVec3::new(num(&s, "col"), 0, num(&s, "row"));
    let flag = |s: &str, k: &str| crate::kinetics::prop(s, k) == Some("true");
    // One more than the highest: the setting may have come down since.
    for _ in 0..8 {
        if flag(&read(base)?, "bottom") {
            break;
        }
        base -= IVec3::Y;
    }
    let mut h = 0;
    loop {
        let top = flag(&read(base + IVec3::Y * h)?, "top");
        for (x, z) in (0..w).flat_map(|x| (0..w).map(move |z| (x, z))) {
            let s = read(base + IVec3::new(x, h, z))?;
            if num(&s, "width") != w || num(&s, "col") != x || num(&s, "row") != z || flag(&s, "top") != top || flag(&s, "bottom") != (h == 0) {
                return None;
            }
        }
        h += 1;
        if top {
            return Some((base, w, h));
        }
        if h >= 8 {
            return None;
        }
    }
}

/// The blocks of a group from the lowest corner up.
fn cells(base: IVec3, w: i32, h: i32) -> Vec<IVec3> {
    (0..h).flat_map(|y| (0..w).flat_map(move |z| (0..w).map(move |x| base + IVec3::new(x, y, z)))).collect()
}

/// `CAConnectivityHandler.formMulti`: from each block in turn the largest group, the wider of two alike.
/// Gives the place of every block: lowest corner, width, height.
fn layout(all: &HashSet<IVec3>, tallest: i32) -> Vec<(IVec3, i32, i32)> {
    let mut order: Vec<IVec3> = all.iter().copied().collect();
    order.sort_by_key(|q| (q.x, q.z, q.y));
    let mut free = all.clone();
    let mut out = Vec::new();
    for o in order {
        if !free.contains(&o) {
            continue;
        }
        let layer = |y: i32, w: i32| (0..w).all(|x| (0..w).all(|z| free.contains(&(o + IVec3::new(x, y, z)))));
        let (mut w, mut h) = (1, 1);
        for wide in 1..=MOST_WIDE {
            let high = (0..tallest).take_while(|&y| layer(y, wide)).count() as i32;
            if high > 0 && wide * wide * high >= w * w * h {
                (w, h) = (wide, high);
            }
        }
        for q in cells(o, w, h) {
            free.remove(&q);
        }
        out.push((o, w, h));
    }
    out
}

fn state_of(at: IVec3, w: i32, h: i32) -> String {
    format!("{ACCUMULATOR}[bottom={},col={},row={},top={},width={w}]", at.y == 0, at.x, at.z, at.y == h - 1)
}

fn reform(level: &mut dyn mod_api::LevelWriteHost, p: IVec3) {
    let at = |level: &dyn mod_api::LevelWriteHost, q: IVec3| {
        level.block_state(q.to_array()).and_then(|b| level.state_string(b)).filter(|s| crate::kinetics::block_of(s) == ACCUMULATOR)
    };
    if at(&*level, p).is_none() {
        return;
    }
    let mut all = HashSet::from([p]);
    let mut queue = VecDeque::from([p]);
    while let Some(q) = queue.pop_front() {
        for d in super::power::SIDES {
            let n = q + vec_of(d);
            if all.len() < SCAN && !all.contains(&n) && at(&*level, n).is_some() {
                all.insert(n);
                queue.push_back(n);
            }
        }
    }
    for (base, w, h) in layout(&all, cfg::CRAFTS_ACCUMULATOR_HEIGHT.get().clamp(1, 8)) {
        for q in cells(base, w, h) {
            let new = state_of(q - base, w, h);
            let Some(old) = at(&*level, q) else { continue };
            if ["width", "col", "row", "top", "bottom"].iter().all(|k| crate::kinetics::prop(&old, k) == crate::kinetics::prop(&new, k)) {
                continue;
            }
            if let Some(id) = level.block_state_id(&new) {
                // Not to the neighbours, or it would start over.
                level.set_block(q.to_array(), id, BlockUpdateFlags::CLIENTS);
            }
        }
    }
}

/// The groups that lie wholly within `all`.
pub(crate) fn mounted(host: &dyn Host, level: LevelRef, all: &HashSet<IVec3>) -> Vec<Store> {
    let mut order: Vec<IVec3> = all.iter().copied().collect();
    order.sort_by_key(|p| (p.x, p.y, p.z));
    order.into_iter().filter_map(|p| Store::at(host, level, p).filter(|s| s.cells[0] == p && s.cells.iter().all(|c| all.contains(c)))).collect()
}

/// The blocks that move together with `p`.
pub(crate) fn group_of(host: &dyn Host, level: LevelRef, p: IVec3) -> Vec<IVec3> {
    group(&|q| state_at(host, level, q), p).map_or(vec![p], |(base, w, h)| cells(base, w, h))
}

/// What each of `n` blocks holds of `total`: one after the other is filled.
fn shares(total: i64, n: usize, room: i64) -> impl Iterator<Item = i32> {
    (0..n as i64).map(move |i| (total - i * room).clamp(0, room) as i32)
}

/// A whole group as other blocks see it.
#[derive(Clone, PartialEq)]
pub(crate) struct Store {
    level: LevelRef,
    cells: Vec<IVec3>,
}

impl Store {
    fn at(host: &dyn Host, level: LevelRef, p: IVec3) -> Option<Store> {
        let (base, w, h) = group(&|q| state_at(host, level, q), p)?;
        Some(Store { level, cells: cells(base, w, h) })
    }

    fn held(&self, host: &dyn Host) -> i64 {
        self.cells.iter().filter_map(|p| int(&host.block_entity(self.level, p.to_array())?.data(host)?, ENERGY_KEY)).map(i64::from).sum()
    }

    fn room(&self) -> i64 {
        room() * self.cells.len() as i64
    }

    /// Inside a transaction, so that it can be called off.
    fn put(&self, host: &mut dyn ServerHost, total: i64) -> bool {
        for (p, share) in self.cells.iter().zip(shares(total, self.cells.len(), room())) {
            let Some(be) = host.block_entity(self.level, p.to_array()) else { return false };
            let Some(mut nbt) = be.data(&*host) else { return false };
            if int(&nbt, ENERGY_KEY).unwrap_or(0) == share {
                continue;
            }
            nbt.insert(ENERGY_KEY.into(), Tag::Int(share));
            if be.replace_data(host, nbt) != Ok(true) {
                return false;
            }
        }
        true
    }
}

fn whole(n: i64) -> u32 {
    n.clamp(0, i64::from(i32::MAX)) as u32
}

impl EnergyHandler for Store {
    fn amount(&self, host: &mut dyn ServerHost) -> u32 {
        whole(self.held(&*host))
    }
    fn capacity(&self, _host: &mut dyn ServerHost) -> u32 {
        whole(self.room())
    }
    fn insert(&self, host: &mut dyn ServerHost, _tx: &Transaction, amount: u32) -> u32 {
        let held = self.held(&*host);
        let n = i64::from(amount).min(i64::from(cfg::CRAFTS_ACCUMULATOR_IN.get())).min(self.room() - held).max(0);
        if n > 0 && self.put(host, held + n) { n as u32 } else { 0 }
    }
    fn extract(&self, host: &mut dyn ServerHost, _tx: &Transaction, amount: u32) -> u32 {
        let held = self.held(&*host);
        let n = i64::from(amount).min(i64::from(cfg::CRAFTS_ACCUMULATOR_OUT.get())).min(held).max(0);
        if n > 0 && self.put(host, held - n) { n as u32 } else { 0 }
    }
}

/// `ComparatorUtil.fractionToRedstoneLevel`
fn signal(held: i64, room: i64) -> i32 {
    let f = if room > 0 { held as f64 / room as f64 } else { 0.0 };
    (f * 14.0 + if f > 0.0 { 1.0 } else { 0.0 }).floor().clamp(0.0, 15.0) as i32
}

/// After the block entities, as a group cannot be changed while one of its blocks ticks.
pub(super) fn server_tick(host: &mut dyn ServerHost) {
    for (dim, base) in seen(|s| std::mem::take(&mut s.bases)) {
        let Some(level) = crate::level_of(&*host, &dim) else { continue };
        let Some(store) = Store::at(&*host, level, base) else { continue };
        if super::ADDON.on() {
            give(host, &store);
        }
        if (level.game_time(&*host).unwrap_or(0) + i64::from(base.x + base.z)).rem_euclid(SYNC) != 0 {
            continue;
        }
        let held = store.held(&*host);
        let power = signal(held, store.room());
        seen(|s| {
            for p in &store.cells {
                s.signals.insert((dim.clone(), *p), power);
            }
        });
        let Some(be) = host.block_entity(level, base.to_array()) else { continue };
        let Some(mut nbt) = be.data(&*host) else { continue };
        let high = store.cells.last().map_or(1, |p| p.y - base.y + 1);
        let shown = i64::from(int(&nbt, STORED).unwrap_or(-1));
        // `lastEnergy`, and besides exactly when it is empty or full.
        if (shown - held).abs() > 256 || (shown != held && (held == 0 || held == store.room())) || int(&nbt, HEIGHT) != Some(high) {
            nbt.insert(STORED.into(), Tag::Int(whole(held) as i32));
            nbt.insert(HEIGHT.into(), Tag::Int(high));
            if be.replace_data(host, nbt) == Ok(true) {
                host.block_entity_sync(base.to_array());
            }
        }
    }
}

/// `tickOutput`: through the lowest and the highest blocks to whatever stands below and above.
fn give(host: &mut dyn ServerHost, store: &Store) {
    let (Some(first), Some(last)) = (store.cells.first(), store.cells.last()) else { return };
    for p in &store.cells {
        for (edge, d, back) in [(last.y, Direction::Up, Direction::Down), (first.y, Direction::Down, Direction::Up)] {
            if p.y != edge {
                continue;
            }
            let Some(cap) = store.level.capability(host, &ENERGY, (*p + vec_of(d)).to_array(), Some(back)) else { continue };
            let n = whole(store.held(&*host)).min(cfg::CRAFTS_ACCUMULATOR_OUT.get().max(0) as u32);
            super::commit(host, |h, tx| {
                let went = cap.insert(h, tx, n);
                if went > 0 { store.extract(h, tx, went) } else { 0 }
            });
        }
    }
}

pub(super) fn register(r: &mut dyn Registrar) {
    let ty = r.block_entity_type(ACCUMULATOR).blocks(&[ACCUMULATOR]).build();
    if let Err(e) = r.block_entity_part(&ty, Part) {
        eprintln!("physblock: accumulator not registered: {e:?}");
    }
    let key = r.block_key(ACCUMULATOR);
    let _ = BLOCK.set(key.clone());
    r.block_capability(&ENERGY, &key, |host, side, _, _| {
        if !super::ADDON.on() {
            return None;
        }
        Some(Box::new(Store::at(&*host, side.level, IVec3::from_array(side.pos))?) as Box<dyn EnergyHandler>)
    });
    let item = r.item_key(ACCUMULATOR);
    r.item_part(item, Item);
    for m in [GAUGE, DIAL] {
        crate::api::draw::load_model(m);
    }
    // `onWrenched` does nothing, but a block can still be picked up.
    crate::api::wrench::allow(ACCUMULATOR);
    crate::api::goggles::info(ACCUMULATOR, |host, t, tip| {
        let Some(level) = host.local_player().and_then(|p| p.entity().level(host)) else { return };
        let Some((base, w, h)) = t.pos.and_then(|p| group(&|q| state_at(host, level, q), IVec3::from_array(p))) else { return };
        let held = host.block_entity(level, base.to_array()).and_then(|b| b.data(host)).and_then(|c| int(&c, STORED)).unwrap_or(0);
        let tr = |k: &str| host.translate(&format!("createaddition.tooltip.{k}")).unwrap_or_default();
        tip.spans(0, vec![(tr("accumulator.info"), WHITE)]);
        for (what, n) in [("energy.stored", held), ("energy.capacity", whole(room() * i64::from(w * w * h)) as i32)] {
            tip.spans(0, vec![(tr(what), GRAY)]);
            tip.spans(0, vec![(format!(" {}⚡", super::short(n)), AQUA)]);
        }
    });
    crate::api::display::choice(
        ACCUMULATOR,
        "createaddition.display_source.accumulator.display",
        "Mode",
        &[
            "createaddition.display_source.accumulator.percent",
            "createaddition.display_source.accumulator.current",
            "createaddition.display_source.accumulator.max",
            "createaddition.display_source.accumulator.remaining",
        ],
        |host, level, pos, i| {
            let store = Store::at(&*host, level, IVec3::from_array(pos))?;
            let (held, room) = (store.held(&*host), store.room());
            Some(match i {
                0 => format!("{}%", held * 100 / room.max(1)),
                1 => format!("{}fe", super::short(whole(held) as i32)),
                2 => format!("{}fe", super::short(whole(room) as i32)),
                _ => format!("{}fe", super::short(whole(room - held) as i32)),
            })
        },
    );
}

struct Part;

#[mod_api::horizon_part]
impl BlockPart for Part {
    fn update_shape(&self, level: &mut dyn mod_api::LevelTicksHost, e: &mut mod_api::UpdateShapeEvent) -> Option<mod_api::BlockState> {
        let s = level.state_string(e.state)?;
        let other = level.state_string(e.neighbour).unwrap_or_default();
        let joined = num(&s, "width") > 1 || ["top", "bottom"].iter().any(|k| crate::kinetics::prop(&s, k) == Some("false"));
        if (joined || crate::kinetics::block_of(&other) == ACCUMULATOR)
            && let Some(key) = BLOCK.get()
        {
            level.schedule_block_tick([e.pos.x, e.pos.y, e.pos.z], key.clone(), 1);
        }
        None
    }

    fn tick_block(&self, level: &mut dyn mod_api::LevelWriteHost, e: &mut mod_api::TickBlockEvent) -> mod_api::Flow {
        reform(level, IVec3::new(e.pos.x, e.pos.y, e.pos.z));
        mod_api::Flow::Cancel
    }

    /// `splitMulti`: the energy stays with the blocks that are left, as far as it fits.
    fn on_destroyed_by_player(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnDestroyedByPlayerEvent<'_>) -> Option<bool> {
        let level = host.player(e.player)?.entity().level(&*host)?;
        let pos = IVec3::from_array(e.pos);
        let mut store = Store::at(&*host, level, pos)?;
        let held = store.held(&*host);
        store.cells.retain(|p| *p != pos);
        let _ = host.transaction(|h, _| if store.put(h, held.min(store.room())) { Ok(()) } else { Err(()) });
        None
    }

    fn has_analog_output(&self, _level: &dyn mod_api::LevelHost, e: &mut mod_api::HasAnalogOutputEvent) {
        e.output = true;
    }

    fn analog_output(&self, _level: &dyn mod_api::LevelHost, e: &mut mod_api::AnalogOutputEvent) {
        let key = (e.dimension.key().id().to_string(), IVec3::new(e.pos.x, e.pos.y, e.pos.z));
        e.output = seen(|s| s.signals.get(&key).copied()).unwrap_or(0);
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Part {
    fn block_entity_ticks(&self, _host: &dyn Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some([STORED, HEIGHT].into_iter().filter_map(|k| Some((k.into(), e.entity.nbt.get(&k.into())?.clone()))).collect())
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = crate::level_of(&*host, &dim) else { return };
        let pos = IVec3::from_array(e.pos);
        let Some(s) = state_at(&*host, level, pos) else { return };
        let key = (dim, pos);
        let power = seen(|m| {
            if num(&s, "col") == 0 && num(&s, "row") == 0 && crate::kinetics::prop(&s, "bottom") == Some("true") {
                m.bases.insert(key.clone());
            }
            m.signals.get(&key).copied()
        });
        // A change makes the game ask the comparators again.
        if let Some(power) = power.filter(|p| int(&e.entity.nbt, SIGNAL) != Some(*p)) {
            e.entity.nbt.insert(SIGNAL.into(), Tag::Int(power));
            *e.reply = mod_api::BlockEntityTickReply::Changed;
        }
    }

    fn block_entity_render_bounding_box(&self, _host: &dyn ClientHost, e: &mut mod_api::BlockEntityRenderBoundingBoxEvent<'_>) {
        for i in 0..3 {
            e.bounds[i] = e.bounds[i].min(-0.1);
            e.bounds[i + 3] = e.bounds[i + 3].max(if i == 1 { 8.0 } else { 3.1 });
        }
    }

    /// `ModularAccumulatorRenderer`: a gauge on each side of the highest layer.
    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let Some(s) = host.block_state_string(e.state) else { return };
        if num(&s, "col") != 0 || num(&s, "row") != 0 || crate::kinetics::prop(&s, "bottom") != Some("true") {
            return;
        }
        let w = num(&s, "width").clamp(1, MOST_WIDE);
        let h = int(&e.entity.nbt, HEIGHT).unwrap_or(1).max(1);
        let full = room() * i64::from(w * w * h);
        let want = (f64::from(int(&e.entity.nbt, STORED).unwrap_or(0)) / full.max(1) as f64).clamp(0.0, 1.0) as f32;
        let share = gauge(IVec3::from_array(e.pos), want);
        let out = w as f32 / 2.0 - 6.0 / 16.0;
        let draw = &mut *e.draw;
        for side in 0..4 {
            draw.push();
            draw.translate([w as f32 / 2.0 - 0.5, h as f32 - 1.0, w as f32 / 2.0 - 0.5].map(Into::into));
            draw.rotate_about([0.0, 1.0, 0.0], (side as f32 * 90.0).into(), [0.5; 3]);
            draw.translate([out, 0.0, 0.0].map(Into::into));
            crate::api::draw::model(draw, GAUGE);
            draw.rotate_about([1.0, 0.0, 0.0], (-180.0 * share).into(), [0.0, 6.0 / 16.0, 0.5]);
            crate::api::draw::model(draw, DIAL);
            draw.pop();
        }
    }
}

/// `gauge`: an eighth of the way in each tick.
fn gauge(pos: IVec3, want: f32) -> f32 {
    static SHOWN: Mutex<Option<HashMap<IVec3, (f32, Instant)>>> = Mutex::new(None);
    let mut all = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    let all = all.get_or_insert_with(HashMap::new);
    if all.len() > 256 {
        all.retain(|_, (_, at)| now.duration_since(*at).as_secs() < 10);
    }
    let (value, at) = all.entry(pos).or_insert((0.0, now));
    *value = eased(*value, want, now.duration_since(*at).as_secs_f32() * 20.0);
    *at = now;
    *value
}

fn eased(from: f32, to: f32, ticks: f32) -> f32 {
    to + (from - to) * 0.875f32.powf(ticks)
}

/// A whole layer at once on top of or below a wider group (`ModularAccumulatorBlockItem.tryMultiPlace`).
struct Item;

#[mod_api::horizon_part]
impl ItemPart for Item {
    fn use_on(&self, host: HostSide, e: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = host else { return None };
        let player = host.player(e.player)?;
        let ent = player.entity();
        let level = ent.level(host)?;
        let (pos, face) = (IVec3::from_array(e.pos), IVec3::from_array(e.face));
        if face.y == 0 || crate::create::sneaking(host, e.player_entity_id) || player.may_build(host) == Some(false) {
            return None;
        }
        let (base, w, h) = group(&|q| state_at(host, level, q), pos)?;
        let layer = if face.y < 0 { base - IVec3::Y } else { base + IVec3::Y * h };
        if w == 1 || layer.y != pos.y + face.y {
            return None;
        }
        let mut todo = Vec::new();
        for q in cells(layer, w, 1) {
            let s = level.block_state(host, q.to_array()).and_then(|b| host.block_state_string(b))?;
            if crate::kinetics::block_of(&s) == ACCUMULATOR {
                continue;
            }
            if !crate::vault::replaceable(&s) {
                return None;
            }
            todo.push(q);
        }
        let creative = player.is_creative(host) == Some(true);
        if todo.is_empty() || (!creative && e.stack.count() < todo.len() as u32) {
            return None;
        }
        let id = host.block_state_id(&state_of(IVec3::ZERO, 1, 1))?;
        let mut placed = 0;
        for q in todo {
            if matches!(level.set_block(host, q.to_array(), id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS), Ok(true)) {
                placed += 1;
            }
        }
        if placed == 0 {
            return None;
        }
        if !creative {
            let _ = mod_api::LivingRef::new(ent).set_hand_item(host, e.hand, e.stack.clone().shrink(placed));
        }
        let at = ((pos + face).as_dvec3() + 0.5).to_array();
        let _ = level.play_sound(host, "minecraft:block.metal.place", at, mod_api::SoundSource::Blocks, 1.0, 1.2);
        Some(InteractionResult::SuccessServer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(size: IVec3) -> HashSet<IVec3> {
        (0..size.x).flat_map(|x| (0..size.y).flat_map(move |y| (0..size.z).map(move |z| IVec3::new(x, y, z)))).collect()
    }

    #[test]
    fn blocks_join_into_the_largest_group() {
        assert_eq!(layout(&block(IVec3::new(3, 5, 3)), 5), [(IVec3::ZERO, 3, 5)]);
        // At most five high.
        assert_eq!(layout(&block(IVec3::new(1, 7, 1)), 5), [(IVec3::ZERO, 1, 5), (IVec3::Y * 5, 1, 2)]);
        // A row does not join along itself.
        assert_eq!(layout(&block(IVec3::new(2, 1, 1)), 5).len(), 2);
        assert_eq!(layout(&block(IVec3::new(2, 2, 2)), 5), [(IVec3::ZERO, 2, 2)]);
    }

    #[test]
    fn a_group_is_found_from_any_block_and_not_when_a_block_is_missing() {
        let base = IVec3::new(-7, 4, 9);
        let mut world: HashMap<IVec3, String> = cells(base, 3, 4).into_iter().map(|q| (q, state_of(q - base, 3, 4))).collect();
        for q in cells(base, 3, 4) {
            assert_eq!(group(&|p| world.get(&p).cloned(), q), Some((base, 3, 4)));
        }
        world.remove(&(base + IVec3::ONE));
        assert_eq!(group(&|p| world.get(&p).cloned(), base), None);
    }

    #[test]
    fn energy_is_shared_out_and_measured_like_the_original() {
        assert_eq!(shares(25, 4, 10).collect::<Vec<_>>(), [10, 10, 5, 0]);
        assert_eq!([0, 1, 50, 100].map(|n| signal(n, 100)), [0, 1, 8, 15]);
        assert!((eased(0.0, 1.0, 1.0) - 0.125).abs() < 1e-6);
    }
}
