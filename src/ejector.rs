//! Метатель Create (`create:weighted_ejector`). Порт `EjectorBlock`, `EjectorBlockEntity`,
//! `EntityLauncher`, `EjectorTargetHandler` и `EjectorRenderer` из Create (MIT, см.
//! THIRD_PARTY_NOTICES.md).
//!
//! Цель: держа метатель, Shift + ПКМ по блоку — запомнить цель, потом поставить метатель
//! (в линию с целью по X или Z, до 32 блоков). Без цели бросает на блок вперёд. Крышку
//! взводит вращение (чем быстрее и ближе цель, тем быстрее); взведённый бросает лежащие на
//! нём предметы (стопкой) и стоящих на нём существ. Предмет летит по дуге Create; упав на
//! ремень/депо/воронку/метатель — попадает в них, иначе падает предметом. Сигнал редстоуна
//! запрещает бросок.
//!
//! EjectorBlockEntity.EjectorSlot и DepotBehaviour (Create, MIT): 0 = *, иначе 1..64.

use crate::cfg;
use super::*;
use mod_api::{
    BlockEntityDrawContext, ClientHost, Compound, Direction, HostSide, Identifier, InteractionResult, ItemPart, ItemResource, ItemStack, ResourceHandler, Tag,
    Transaction, UseOnEvent, ITEMS,
};

pub(crate) const EJECTOR: &str = "create:weighted_ejector";
const SAVE_KEY: &str = "PbEjector";
const SHOW_KEY: &str = "PbEjectorShow";
pub(crate) const LID: &str = "create:block/weighted_ejector/top";

// ───────────────────────── траектория ─────────────────────────

/// `EntityLauncher`: дуга броска на `h` вперёд и `v` вверх.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Launcher {
    pub(crate) h: i32,
    pub(crate) v: i32,
    y_motion: f64,
    x_motion: f64,
    pub(crate) total: f64,
}

impl Launcher {
    pub(crate) fn new(h: i32, v: i32) -> Self {
        let (xt, yt) = (h as f64, v as f64);
        let x_error = (-0.0007 * (xt + 0.5).powi(2) + 0.484) - (yt.min(5.0) / 5.0) * (0.076 * xt - 0.0014 * xt * xt).min(1.0);
        let y_peak = (yt + (xt + 0.5) / 8.0).max(0.0) + if xt <= 1.0 { 1.0 } else { 4.0 };
        let y_motion = (2.0 * y_peak / 13.0).sqrt() + 0.015 * y_peak;
        let t_peak = (98.0 / (25.0 * y_motion + 98.0)).ln() / (2.0 * 7f64.ln() - 2.0 * 5f64.ln() - 2f64.ln());
        let total = (y_peak - y_motion).max(0.0).sqrt() * 4.87 + 0.115 * (y_peak - y_motion) + t_peak;
        let x_motion = (xt - x_error + 0.5) / (-10.6033 * (-1.0 + 0.91f64.powf(total)));
        Launcher { h, v, y_motion, x_motion, total }
    }
    fn x(&self, t: f64) -> f64 {
        self.x_motion * -10.6033 * (-1.0 + 0.91f64.powf(t))
    }
    fn y(&self, t: f64) -> f64 {
        let f = 0.98f64.powf(t);
        self.y_motion * -49.4983 * f + 49.4983 * self.y_motion - 194.033 * f - 3.92 * t + 194.033
    }
    /// `getGlobalPos`: где предмет через `t` тиков; к концу дуга подтягивается к цели.
    pub(crate) fn pos(&self, t: f64, facing: IVec3, at: IVec3) -> DVec3 {
        let corr = (t / self.total).clamp(0.0, 1.0).powi(3);
        let (x, y) = (self.x(t), self.y(t));
        let ly = y + (self.v as f64 - y) * corr * 0.5;
        let lz = x + (self.h as f64 - x) * corr;
        at.as_dvec3() + 0.5 + facing.as_dvec3() * lz + DVec3::Y * ly
    }
    fn velocity(&self, t: f64, facing: IVec3) -> DVec3 {
        let f = 0.98f64.powf(t);
        let dy = self.y_motion * f + ((f - 1.0) / (0.98 - 1.0)) * -0.0784;
        facing.as_dvec3() * self.x_motion * 0.91f64.powf(t) + DVec3::Y * dy
    }
    fn maxed(self) -> bool {
        let h = i64::from(self.h);
        let v = i64::from(self.v);
        (h * h).saturating_add(v * v) >= 25 * 25
    }
    /// `applyMotion`: скорость брошенного существа.
    fn launch(&self, facing: IVec3) -> DVec3 {
        facing.as_dvec3() * self.x_motion * 0.91 + DVec3::Y * self.y_motion * 0.98
    }
}

fn facing_of(s: &str) -> IVec3 {
    kinetics::prop(s, "facing").and_then(plotsrv::direction_named).filter(|d| d.y == 0).unwrap_or(IVec3::NEG_Z)
}

// ───────────────────────── сервер ─────────────────────────

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum St {
    Charged,
    Launching,
    #[default]
    Retracting,
}

#[derive(Clone)]
struct Flying {
    ticks: i32,
    stack: ItemStack,
    /// Игровое время броска (клиенту).
    t0: i64,
    /// Во что врезался: точка, блок, когда.
    early: Option<(DVec3, IVec3, f64)>,
}

#[derive(Clone, Default)]
struct Ej {
    batch: u32,
    loaded: bool,
    held: Option<ItemStack>,
    out: Vec<Option<ItemStack>>,
    flying: Vec<Flying>,
    h: i32,
    v: i32,
    st: St,
    lid: f32,
    launch: bool,
    powered: bool,
    /// `earlyTarget`: препятствие, в которое врезался последний бросок, — теперь цель оно.
    early: Option<(DVec3, IVec3, f64)>,
    /// Когда сменилось состояние (клиенту — анимация крышки).
    since: i64,
    save: bool,
    sync: bool,
}

impl Ej {
    fn batch_ready(&self) -> bool {
        let count = self.present();
        count > 0 && count >= self.batch
    }
    fn capacity(&self) -> u32 {
        if self.batch == 0 { 64 } else { self.batch }
    }

    fn present(&self) -> u32 {
        self.held.iter().chain(self.out.iter().flatten()).map(|s| s.count()).sum()
    }
}

static EJECTORS: Mutex<Option<HashMap<(String, IVec3), Ej>>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut HashMap<(String, IVec3), Ej>) -> R) -> R {
    let mut g = EJECTORS.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new))
}

/// Предмет на метателе (`heldItem`).
pub(crate) fn held_item(dim: &str, p: IVec3) -> Option<ItemStack> {
    with_ej(dim, p, |e| e.held.clone()).flatten()
}

fn with_ej<R>(dim: &str, p: IVec3, f: impl FnOnce(&mut Ej) -> R) -> Option<R> {
    with(|m| m.get_mut(&(dim.to_owned(), p)).map(f))
}

/// Выбранные цели: игрок → (измерение, блок).
static TARGETS: Mutex<Option<HashMap<u128, (String, IVec3, usize)>>> = Mutex::new(None);

pub(crate) fn clear_server() {
    *EJECTORS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *TARGETS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *PLACED.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Скорость взвода (`getWindUpSpeed`): доля хода крышки за тик.
fn wind_up(speed: f64, h: i32, v: i32) -> f32 {
    let dist = if h == 0 && v == 0 { 1.0 } else { ((h * h + v * v) as f64).sqrt() };
    (speed.abs() / 256.0 / dist) as f32
}

fn stack_limit(host: &dyn Host, s: &ItemStack) -> u32 {
    host.max_stack_size(s.item()).unwrap_or(64).clamp(1, 99)
}

/// `DepotBehaviour.insert` (слияние): только во взведённый, до предела стопки.
fn accept(host: &dyn Host, e: &mut Ej, s: ItemStack) -> Option<ItemStack> {
    if e.st != St::Charged {
        return Some(s);
    }
    let room = stack_limit(host, &s).min(e.capacity()).saturating_sub(e.present());
    if room == 0 || e.held.as_ref().is_some_and(|h| !h.is_stackable_with(&s)) {
        return Some(s);
    }
    let n = room.min(s.count());
    match e.held.as_mut() {
        Some(h) => {
            if h.set_count(h.count() + n).is_err() {
                return Some(s);
            }
        }
        None => {
            let mut x = s.clone();
            if x.set_count(n).is_err() {
                return Some(s);
            }
            e.held = Some(x);
        }
    }
    e.save = true;
    e.sync = true;
    if n == s.count() {
        return None;
    }
    let mut rest = s;
    rest.set_count(rest.count() - n).ok()?;
    Some(rest)
}

fn state_at(host: &dyn Host, level: LevelRef, p: IVec3) -> String {
    level.block_state(host, p.to_array()).and_then(|b| host.block_state_string(b)).unwrap_or_default()
}

fn encode_early(c: &mut Compound, early: Option<(DVec3, IVec3, f64)>) {
    let Some((at, block, time)) = early else { return };
    c.insert("EarlyTarget".into(), Tag::List(at.to_array().into_iter().map(|v| Tag::Double(v.to_bits())).collect()));
    c.insert("EarlyTargetPos".into(), Tag::IntArray(block.to_array().to_vec()));
    c.insert("EarlyTargetTime".into(), Tag::Double(time.to_bits()));
}

fn decode_early(tag: &Tag) -> Option<(DVec3, IVec3, f64)> {
    let Tag::List(coords) = tag.get("EarlyTarget")? else { return None };
    let [Tag::Double(x), Tag::Double(y), Tag::Double(z)] = coords.as_slice() else { return None };
    let at = DVec3::new(f64::from_bits(*x), f64::from_bits(*y), f64::from_bits(*z));
    let Tag::IntArray(pos) = tag.get("EarlyTargetPos")? else { return None };
    let block = IVec3::from_array(pos.as_slice().try_into().ok()?);
    let Tag::Double(bits) = tag.get("EarlyTargetTime")? else { return None };
    let time = f64::from_bits(*bits);
    (at.is_finite() && time.is_finite() && time >= 0.0).then_some((at, block, time))
}

impl Flying {
    fn encode(&self, host: &dyn Host) -> Tag {
        let mut c = Compound::new();
        c.insert("Ticks".into(), Tag::Int(self.ticks));
        c.insert("Stack".into(), Tag::Compound(self.stack.to_nbt(host).unwrap_or_default()));
        encode_early(&mut c, self.early);
        Tag::Compound(c)
    }

    fn decode(host: &dyn Host, tag: &Tag) -> Option<Self> {
        let Tag::Int(ticks) = tag.get("Ticks")? else { return None };
        let Tag::Compound(data) = tag.get("Stack")? else { return None };
        let stack = ItemStack::from_nbt(host, data)?;
        Some(Self { ticks: (*ticks).max(0), stack, t0: 0, early: decode_early(tag) })
    }
}

fn load(host: &dyn Host, nbt: &Compound, e: &mut Ej) {
    e.out = vec![None; 8];
    e.h = 1;
    let Some(Tag::Compound(c)) = nbt.get(&SAVE_KEY.into()) else { return };
    let int = |k: &str| match c.get(&k.into()) {
        Some(Tag::Int(v)) => Some(*v),
        _ => None,
    };
    e.batch = int("Batch").unwrap_or(0).clamp(0, crate::createui::BATCH_MAX) as u32;
    e.h = int("H").unwrap_or(1);
    e.v = int("V").unwrap_or(0);
    e.st = match int("St") {
        Some(0) => St::Charged,
        Some(1) => St::Launching,
        _ => St::Retracting,
    };
    if let Some(Tag::Float(b)) = c.get(&"Lid".into()) {
        e.lid = f32::from_bits(*b);
    }
    e.early = nbt.get(&SAVE_KEY.into()).and_then(decode_early);
    if let Some(Tag::List(items)) = c.get(&"LaunchedItems".into()) {
        e.flying = items.iter().filter_map(|tag| Flying::decode(host, tag)).collect();
    }
    if let Some(Tag::List(l)) = c.get(&"Items".into()) {
        for (i, t) in l.iter().enumerate().take(9) {
            if let Tag::Compound(x) = t {
                let s = ItemStack::from_nbt(host, x);
                if i == 0 {
                    e.held = s;
                } else {
                    e.out[i - 1] = s;
                }
            }
        }
    }
}

fn save(host: &dyn Host, e: &Ej) -> Compound {
    let mut c = Compound::new();
    c.insert("Batch".into(), Tag::Int(e.batch as i32));
    c.insert("H".into(), Tag::Int(e.h));
    c.insert("V".into(), Tag::Int(e.v));
    c.insert("St".into(), Tag::Int(e.st as i32));
    c.insert("Lid".into(), Tag::Float(e.lid.to_bits()));
    encode_early(&mut c, e.early);
    let items = std::iter::once(&e.held).chain(e.out.iter()).map(|x| Tag::Compound(x.as_ref().and_then(|s| s.to_nbt(host)).unwrap_or_default())).collect();
    c.insert("Items".into(), Tag::List(items));
    if !e.flying.is_empty() {
        c.insert("LaunchedItems".into(), Tag::List(e.flying.iter().map(|f| f.encode(host)).collect()));
    }
    c
}

/// Что видят клиенты: цель, состояние крышки, лежащее и летящее.
fn show(host: &dyn Host, e: &Ej, speed: f64) -> Compound {
    let mut c = Compound::new();
    c.insert("Batch".into(), Tag::Int(e.batch as i32));
    c.insert("H".into(), Tag::Int(e.h));
    c.insert("V".into(), Tag::Int(e.v));
    c.insert("St".into(), Tag::Int(e.st as i32));
    c.insert("Since".into(), Tag::Long(e.since));
    c.insert("Lid".into(), Tag::Float(e.lid.to_bits()));
    c.insert("Wind".into(), Tag::Float(wind_up(speed, e.h, e.v).to_bits()));
    let plate: Vec<Tag> = std::iter::once(&e.held)
        .chain(e.out.iter())
        .flatten()
        .map(|s| Tag::compound(vec![("Id", Tag::String(s.item().id(host).as_str().into())), ("Count", Tag::Int(s.count() as i32))]))
        .collect();
    c.insert("Plate".into(), Tag::List(plate));
    let fly: Vec<Tag> = e
        .flying
        .iter()
        .map(|f| {
            let end = f.early.map_or(-1.0, |x| x.2) as f32;
            Tag::compound(vec![("Id", Tag::String(f.stack.item().id(host).as_str().into())), ("T0", Tag::Long(f.t0)), ("End", Tag::Float(end.to_bits()))])
        })
        .collect();
    c.insert("Fly".into(), Tag::List(fly));
    c
}

/// Тик метателя в кинетической блок-сущности. Истина — данные изменились.
pub(crate) fn be_tick(host: &mut dyn ServerHost, dim: &str, level: LevelRef, p: IVec3, state: &str, nbt: &mut Compound) -> bool {
    tx_settle(host, dim, p);
    let key = (dim.to_owned(), p);
    let mut e = with(|m| m.remove(&key)).unwrap_or_default();
    let now = level.game_time(&*host).unwrap_or(0);
    // Новый блок (данных ещё нет); запись от прошлого блока на этом месте — забыть.
    let fresh = nbt.get(&SAVE_KEY.into()).is_none();
    if fresh && e.loaded {
        e = Ej::default();
    }
    if !e.loaded {
        load(&*host, nbt, &mut e);
        for f in &mut e.flying {
            f.t0 = now.saturating_sub(i64::from(f.ticks));
        }
        e.loaded = true;
        e.since = now;
        e.sync = true;
        e.save = true;
    }
    let mut facing = facing_of(state);
    // Только что поставлен: цель, выбранная игроком рядом (`EjectorPlacementPacket`).
    if fresh && let Some((h, v, f)) = pending_target(dim, p) {
        e.h = h;
        e.v = v;
        if f != facing {
            facing = f;
            let new = plotsrv::with_prop(state, "facing", plotsrv::direction_name(f));
            if let Some(id) = host.block_state_id(&new) {
                let _ = level.set_block(host, p.to_array(), id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
            }
        }
        e.save = true;
        e.sync = true;
    }
    let speed = mech::speed_at(dim, p);
    let powered = level.has_neighbor_signal(&*host, p.to_array());
    if powered != e.powered {
        e.powered = powered;
    }
    let l = Launcher::new(e.h.max(1), e.v);
    let total = l.total.max(3.0);
    let prev = e.st;
    let old_lid = e.lid;
    let had_flights = !e.flying.is_empty();
    let mut early = e.early;
    if std::mem::take(&mut e.launch) {
        activate(host, level, p, facing, &l, now, &mut e);
    }
    // Летящие: врезались — раньше, долетели — в цель (`placeItemAtTarget`).
    let mut landed = Vec::new();
    for (i, f) in e.flying.iter_mut().enumerate() {
        if f.early.is_none() && f.ticks > 2 {
            let (a, b) = (l.pos(f.ticks as f64, facing, p), l.pos(f.ticks as f64 + 1.0, facing, p));
            if let Some(hit) = level.clip(&*host, a.to_array(), b.to_array(), mod_api::ClipBlock::Collider, mod_api::ClipFluid::None)
                && !hit.miss
                && !extracting_funnel(&state_at(&*host, level, IVec3::from_array(hit.block)))
            {
                let at = DVec3::from_array(hit.location);
                let frac = a.distance(at) / a.distance(b).max(1e-6);
                f.early = Some((at - (b - a).normalize_or_zero() * 0.25, IVec3::from_array(hit.block), f.ticks as f64 + frac));
                early = f.early;
                e.sync = true;
            } else if early.is_some_and(|x| x.2 < f.ticks as f64 + 1.0) {
                // Препятствия на этом месте больше нет.
                early = None;
            }
        }
        let max_time = f.early.map_or(total, |x| x.2.min(total));
        if f.ticks as f64 >= max_time.floor() {
            landed.push(i);
        } else {
            f.ticks += 1;
        }
    }
    e.early = early;
    for i in landed.into_iter().rev() {
        let mut f = e.flying.remove(i);
        if let Some(rest) = place(host, level, p, facing, &l, total, &f) {
            f.stack = rest;
            e.flying.insert(i, f);
            continue;
        }
        e.sync = true;
    }
    match e.st {
        St::Launching => {
            e.lid += (1.0 - e.lid) * 0.8;
            if e.lid > 1.0 - 1.0 / 16.0 {
                e.st = St::Retracting;
                e.lid = 1.0;
            }
        }
        St::Charged => {
            e.lid = 0.0;
            if !e.powered {
                trigger(host, level, p, facing, &mut e);
            }
        }
        St::Retracting => {
            let w = wind_up(speed, e.h, e.v);
            if e.lid <= 0.0 {
                e.st = St::Charged;
                e.lid = 0.0;
            } else if w > 0.0 {
                e.lid = (e.lid - w).clamp(0.0, 1.0);
                let rate = (1.0 / (w * 5.0)) as i64 + 1;
                if now % rate.max(1) == 0 {
                    let at = (p.as_dvec3() + 0.5).to_array();
                    let _ = level.play_sound(host, "minecraft:block.wooden_button.click_off", at, mod_api::SoundSource::Blocks, 0.125, 1.5 - e.lid);
                }
            }
        }
    }
    // Persist motion independently of client animation updates, including the last landing.
    e.save |= had_flights || !e.flying.is_empty() || old_lid != e.lid;
    if e.st != prev {
        e.since = now;
        e.save = true;
        e.sync = true;
    }
    let mut changed = false;
    if e.save {
        e.save = false;
        nbt.insert(SAVE_KEY.into(), Tag::Compound(save(&*host, &e)));
        changed = true;
    }
    if e.sync {
        e.sync = false;
        nbt.insert(SHOW_KEY.into(), Tag::Compound(show(&*host, &e, speed)));
        host.block_entity_sync(p.to_array());
        changed = true;
    }
    with(|m| m.insert(key, e));
    changed
}

/// Взведённый: лежащее — бросить, стоящий — бросить (`ejectIfTriggered`,
/// `updateEntityAfterFallOn`).
fn trigger(host: &mut dyn ServerHost, level: LevelRef, p: IVec3, facing: IVec3, e: &mut Ej) {
    // Упавшие на плиту предметы — на неё.
    let lo = p.as_dvec3() + DVec3::new(0.0, 0.7, 0.0);
    let grid = crate::plotent::Grid::at(&*host, level, p);
    for ent in grid.entities(&*host, level, lo, lo + DVec3::new(1.0, 0.7, 1.0)) {
        let Some(item) = host.item_entity(ent) else { continue };
        if grid.velocity(&*host, ent).is_some_and(|v| v.y > 0.05) {
            continue;
        }
        let Some(s) = item.stack(&*host) else { continue };
        let before = e.held.clone();
        let accepted = match accept(&*host, e, s.clone()) {
            None => ent.discard(host),
            Some(r) if r.count() < s.count() => item.set_stack(host, r) == Ok(true),
            Some(_) => continue,
        };
        if !accepted { e.held = before; }
    }
    if e.batch_ready() && can_deliver(host, level, p, facing, e) {
        e.launch = true;
        return;
    }
    // Стоящие на плите существа.
    let lo = p.as_dvec3() + DVec3::new(1.0 / 16.0, 0.75, 1.0 / 16.0);
    let hi = p.as_dvec3() + DVec3::new(15.0 / 16.0, 1.3, 15.0 / 16.0);
    for ent in grid.entities(&*host, level, lo, hi) {
        // `isSuppressingBounce`: присевшего плита не бросает.
        if !launchable(&*host, ent) || ent.is_shift_key_down(&*host) == Some(true) {
            continue;
        }
        if grid.velocity(&*host, ent).is_some_and(|v| v.y > 0.1) {
            continue;
        }
        e.launch = true;
        return;
    }
}

/// `activateDeferred`: бросить предметы и существ, крышка вверх.
fn activate(host: &mut dyn ServerHost, level: LevelRef, p: IVec3, facing: IVec3, l: &Launcher, now: i64, e: &mut Ej) {
    if e.st != St::Charged {
        return;
    }
    launch_items(host, level, p, facing, now, e);
    let lo = p.as_dvec3() + DVec3::new(1.0 / 16.0, 0.0, 1.0 / 16.0);
    let hi = p.as_dvec3() + DVec3::new(15.0 / 16.0, 1.3, 15.0 / 16.0);
    let v = l.launch(facing);
    let grid = crate::plotent::Grid::at(&*host, level, p);
    for ent in grid.entities(&*host, level, lo, hi) {
        if !launchable(&*host, ent) {
            continue;
        }
        let player = ent.uuid(host).and_then(|uuid| host.player(uuid));
        // Крылья на груди раскрываются сразу (`EjectorElytraPacket`).
        let wings = player.is_some()
            && host.living(ent).and_then(|x| x.equipment(&*host, mod_api::EquipmentSlot::Chest)).is_some_and(|s| s.item().id(&*host) == "minecraft:elytra");
        let at = p.as_dvec3() + DVec3::new(0.5, 1.0, 0.5);
        let turn = wings.then(|| [yaw_of(crate::mech::nearest_dir(grid.world_dir(facing.as_dvec3()))), -35.0]);
        let repositioned = grid.teleport(host, ent, at, turn);
        let launched = fx::set_velocity(host, ent, (grid.world_dir(v) * if wings { 0.75 } else { 1.0 }).to_array());
        if let Some(p) = player.filter(|_| repositioned && launched) {
            if wings && let Some(packet) = ELYTRA.get() {
                let _ = packet.send(host, p, &Elytra { on: true });
            }
            if l.maxed() {
                crate::advancements::event_for_owner(&*host, level, Some(p.uuid()), crate::advancements::Builtin::EjectorMaxed);
            }
        }
    }
    e.st = St::Launching;
    e.save = true;
    e.sync = true;
    let at = (p.as_dvec3() + 0.5).to_array();
    let _ = level.play_sound(host, "minecraft:block.wooden_trapdoor.close", at, mod_api::SoundSource::Blocks, 0.35, 1.0);
    let _ = level.play_sound(host, "minecraft:block.chest.open", at, mod_api::SoundSource::Blocks, 0.1, 1.4);
}

/// `Direction.toYRot`.
fn yaw_of(d: IVec3) -> f32 {
    match (d.x, d.z) {
        (0, 1) => 0.0,
        (-1, 0) => 90.0,
        (0, -1) => 180.0,
        _ => -90.0,
    }
}

/// Выдающий шлюз: брошенное пролетает сквозь него (`FunnelBlock.EXTRACTING`).
fn extracting_funnel(state: &str) -> bool {
    crate::transport::is_funnel(kinetics::block_of(state)) && kinetics::prop(state, "extracting") == Some("true")
}

/// Кого бросает плита: всё, кроме предметов, посылок и тех, кого не двигает поршень
/// (`PushReaction.IGNORE`).
fn launchable(host: &dyn Host, ent: mod_api::EntityRef) -> bool {
    let id = ent.kind(host).map(|k| k.id(host).to_string()).unwrap_or_default();
    !id.is_empty() && !never_launched(&id) && host.living(ent).is_none_or(|x| x.health(host).is_none_or(|h| h > 0.0))
}

fn never_launched(id: &str) -> bool {
    matches!(
        id,
        "minecraft:item" | "create:package" | "minecraft:area_effect_cloud" | "minecraft:marker" | "minecraft:interaction" | "minecraft:ominous_item_spawner"
            | "minecraft:block_display" | "minecraft:item_display" | "minecraft:text_display"
            // Не ходят сами (`Entity.move`) и на плиту не падают.
            | "minecraft:item_frame" | "minecraft:glow_item_frame" | "minecraft:painting" | "minecraft:leash_knot" | "minecraft:lightning_bolt" | "create:crafting_blueprint" | crate::simulated::diagram::ID
    )
}

/// Куда попадёт брошенное (`getTargetOpenInv`): None — приёмника там нет.
fn target_inv(host: &dyn Host, level: LevelRef, p: IVec3, facing: IVec3, e: &Ej) -> Option<IVec3> {
    let target = e.early.map_or(p + IVec3::Y * e.v + facing * e.h.max(1), |x| x.1);
    receives(kinetics::block_of(&state_at(host, level, target))).then_some(target)
}

/// Блоки с `DirectBeltInputBehaviour`.
fn receives(block: &str) -> bool {
    sawing::direct_input(block)
        || matches!(block, crate::processing::BASIN | crate::fluids::DRAIN | crate::railway::station::ID | "create:millstone" | "create:crushing_wheel_controller")
}

/// Есть ли над плитой шлюз, смотрящий назад: тогда лежащее уходит в него, а не летит.
fn back_funnel(host: &dyn Host, level: LevelRef, p: IVec3, facing: IVec3) -> bool {
    let s = state_at(host, level, p + IVec3::Y);
    crate::transport::is_funnel(kinetics::block_of(&s)) && crate::transport::facing_vec(&s) == Some(-facing)
}

/// Вторая половина `ejectIfTriggered`: возьмут ли лежащее шлюз над плитой и приёмник у цели.
fn can_deliver(host: &mut dyn ServerHost, level: LevelRef, p: IVec3, facing: IVec3, e: &Ej) -> bool {
    let Some(held) = &e.held else { return true };
    if back_funnel(&*host, level, p, facing)
        && crate::transport::export_to_belt_funnel(host, level, p + IVec3::Y, -facing, held, true).is_none_or(|n| n < held.count())
    {
        return false;
    }
    match target_inv(&*host, level, p, facing, e) {
        Some(t) => crate::transport::accepts(host, level, t, Some(Direction::Up), held) > 0,
        None => true,
    }
}

/// `launchItems`: лежащее — в шлюз над плитой, иначе в полёт.
fn launch_items(host: &mut dyn ServerHost, level: LevelRef, p: IVec3, facing: IVec3, now: i64, e: &mut Ej) {
    if back_funnel(&*host, level, p, facing) {
        for slot in std::iter::once(&mut e.held).chain(e.out.iter_mut()) {
            let Some(s) = slot.take() else { continue };
            let n = crate::transport::export_to_belt_funnel(host, level, p + IVec3::Y, -facing, &s, false).unwrap_or(0);
            *slot = if n == 0 { Some(s) } else { s.shrink(n) };
        }
        return;
    }
    // Наблюдатели, смотрящие на метатель, видят бросок.
    if let Some(own) = level.block_state(&*host, p.to_array()) {
        for d in [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
            let s = state_at(&*host, level, p + d);
            if kinetics::block_of(&s) == "minecraft:observer"
                && kinetics::prop(&s, "facing").and_then(plotsrv::direction_named) == Some(-d)
                && let Some(side) = crate::transport::dir_of(-d)
            {
                let _ = level.update_shape(host, (p + d).to_array(), side, own);
            }
        }
    }
    for s in e.held.take().into_iter().chain(e.out.iter_mut().filter_map(|x| x.take())) {
        e.flying.push(Flying { ticks: 0, stack: s, t0: now, early: None });
    }
}

/// `EjectorElytraPacket` наоборот: полёт ведёт клиент игрока, поэтому сервер просит его
/// раскрыть крылья.
#[derive(Clone, Debug, PartialEq, mod_api::PayloadCodec)]
pub(crate) struct Elytra {
    on: bool,
}
pub(crate) static ELYTRA: OnceLock<mod_api::ToClient<Elytra>> = OnceLock::new();
/// Сколько тиков ввода осталось до раскрытия: ваниль раскрывает крылья по нажатию прыжка в
/// воздухе, перед которым прыжок был отпущен.
static OPEN_WINGS: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub(crate) fn deploy_elytra() {
    OPEN_WINGS.store(3, std::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn movement_input(e: &mut mod_api::MovementInputEvent) {
    let left = OPEN_WINGS.load(std::sync::atomic::Ordering::Relaxed);
    if left > 0 {
        e.jump = left == 1;
        OPEN_WINGS.store(left - 1, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Долетел: в приёмник у цели или предметом на землю.
fn place(host: &mut dyn ServerHost, level: LevelRef, p: IVec3, facing: IVec3, l: &Launcher, total: f64, f: &Flying) -> Option<ItemStack> {
    let target = f.early.map_or(p + IVec3::Y * l.v + facing * l.h.max(1), |x| x.1);
    let id = kinetics::block_of(&state_at(&*host, level, target)).to_owned();
    let mut rest = Some(f.stack.clone());
    if receives(&id)
        && let Some(s) = rest.take()
    {
        rest = crate::transport::insert_at(host, level, target, Some(Direction::Up), s);
    }
    let s = rest?;
    let t = f.early.map_or(total, |x| x.2.min(total));
    let at = f.early.map_or_else(|| l.pos(t, facing, p), |x| x.0);
    let v = l.velocity(t, facing) * 0.5;
    // A join veto (Ok(None)) is intentional. Retry only a failed stack write,
    // and only the part that was not already accepted by the receiver.
    level.spawn_item_with_motion(host, at.x, at.y, at.z, s.clone(), v.to_array(), 10).err().map(|_| s)
}

/// Сломан игроком: лежащее и летящее — выпадает.
pub(crate) fn on_destroyed(host: &mut dyn ServerHost, dim: &str, level: LevelRef, p: IVec3) {
    let Some(e) = with(|m| m.remove(&(dim.to_owned(), p))) else { return };
    let at = p.as_dvec3() + 0.5;
    for s in e.held.into_iter().chain(e.out.into_iter().flatten()).chain(e.flying.into_iter().map(|f| f.stack)) {
        let _ = level.spawn_item_with_motion(host, at.x, at.y, at.z, s, [0.0, 0.1, 0.0], 10);
    }
}

pub(crate) fn sweep(host: &dyn Host, dim: &str, level: LevelRef) {
    with(|m| m.retain(|(d, p), _| d != dim || kinetics::block_of(&state_at(host, level, *p)) == EJECTOR));
}

/// Клик по плите сверху (`SharedDepotBlockMethods.onUse`): забрать лежащее, положить из руки.
pub(crate) fn click(host: &mut dyn ServerHost, click: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    if click.hit.face != [0, 1, 0] {
        return None;
    }
    if click.stack.is_some_and(|s| s.item().id(&*host) == "create:wrench") {
        return None;
    }
    let dim = click.dimension.key().id().to_owned();
    let level = level_of(&*host, &dim)?;
    let pos = IVec3::from_array(click.pos);
    let player = host.player(click.player)?;
    let hand = click.stack.cloned();
    let taken = with_ej(&dim, pos, |e| {
        if e.st != St::Charged {
            return None;
        }
        let v: Vec<ItemStack> = e.held.take().into_iter().chain(e.out.iter_mut().filter_map(|x| x.take())).collect();
        let put = hand.clone().map(|h| {
            e.held = Some(h);
        });
        e.save = true;
        e.sync = true;
        Some((v, put.is_some()))
    })??;
    let (items, put) = taken;
    let at = (pos.as_dvec3() + 0.5).to_array();
    if !items.is_empty() {
        for s in items {
            if player.give_stack(host, s.clone()).is_err() {
                let _ = level.spawn_item_with_motion(host, at[0], at[1] + 0.5, at[2], s, [0.0, 0.1, 0.0], 10);
            }
        }
        let _ = level.play_sound(host, "minecraft:entity.item.pickup", at, mod_api::SoundSource::Players, 0.2, 1.0 + fx::rand() as f32);
    }
    if put {
        if let Some(ent) = host.entity(click.player_entity_id as u32) {
            let _ = mod_api::LivingRef::new(ent).set_hand_item(host, click.hand, None);
        }
        crate::sounds::play(host, level, "create:depot_slide", at, mod_api::SoundSource::Blocks, 1.0, 1.0);
    }
    Some(InteractionResult::Success)
}

/// Журнал отката хранилища (`txundo`): сверить, затем снять содержимое до изменения.
fn tx_settle(host: &mut dyn ServerHost, dim: &str, pos: IVec3) {
    crate::txundo::settle(host, dim, pos.to_array());
}

fn tx_record(host: &mut dyn ServerHost, dim: &str, pos: IVec3) {
    tx_settle(host, dim, pos);
    let d = dim.to_owned();
    crate::txundo::record(host, dim, pos.to_array(), || {
        let old: Ej = with_ej(&d, pos, |x| x.clone())?;
        Some(move || {
            with_ej(&d, pos, |x| {
                *x = old;
                x.save = true;
                x.sync = true;
            });
        })
    });
}

/// Инвентарь плиты (`DepotItemHandler`): 0 — лежащее, 1..9 — выход.
struct Items {
    dim: String,
    pos: IVec3,
}

impl Items {
    fn get(&self, index: usize) -> Option<ItemStack> {
        with_ej(&self.dim, self.pos, |e| if index == 0 { e.held.clone() } else { e.out.get(index - 1).cloned().flatten() }).flatten()
    }
}

impl ResourceHandler<ItemResource> for Items {
    fn size(&self, _host: &mut dyn ServerHost) -> usize {
        9
    }
    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<ItemResource> {
        tx_settle(host, &self.dim, self.pos);
        self.get(index).map(|s| ItemResource::of(&s))
    }
    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        tx_settle(host, &self.dim, self.pos);
        self.get(index).map_or(0, |s| s.count())
    }
    fn capacity(&self, host: &mut dyn ServerHost, _index: usize, resource: &ItemResource) -> u32 {
        tx_settle(host, &self.dim, self.pos);
        let max = host.max_stack_size(resource.item()).unwrap_or(64);
        with_ej(&self.dim, self.pos, |e| max.min(e.capacity())).unwrap_or(0)
    }
    fn insert(&self, host: &mut dyn ServerHost, _tx: &Transaction, index: usize, resource: &ItemResource, amount: u32) -> u32 {
        if index != 0 || amount == 0 {
            return 0;
        }
        let mut s = resource.as_stack().clone();
        if s.set_count(amount).is_err() {
            return 0;
        }
        tx_record(host, &self.dim, self.pos);
        let h: &dyn ServerHost = host;
        with_ej(&self.dim, self.pos, |e| amount - accept(h, e, s).map_or(0, |r| r.count())).unwrap_or(0)
    }
    fn extract(&self, host: &mut dyn ServerHost, _tx: &Transaction, index: usize, resource: &ItemResource, amount: u32) -> u32 {
        tx_record(host, &self.dim, self.pos);
        with_ej(&self.dim, self.pos, |e| {
            let slot = if index == 0 { Some(&mut e.held) } else { e.out.get_mut(index - 1) };
            let Some(slot) = slot else { return 0 };
            let Some(st) = slot.as_mut() else { return 0 };
            if ItemResource::of(st) != *resource {
                return 0;
            }
            let n = amount.min(st.count());
            let left = st.count() - n;
            if left == 0 {
                *slot = None;
            } else if st.set_count(left).is_err() {
                return 0;
            }
            e.save = true;
            e.sync = true;
            n
        })
        .unwrap_or(0)
    }
}

// ───────────────────────── цель ─────────────────────────

/// `getValidTargetDirection`: цель в линию по X или Z, не дальше 32; (h, v, сторона).
fn target_for(pos: IVec3, sel: IVec3) -> Option<(i32, i32, IVec3)> {
    let d = sel - pos;
    if (d.x == 0 && d.z == 0) || d.x.abs() > cfg::MAX_EJECTOR_DISTANCE.get() || d.z.abs() > cfg::MAX_EJECTOR_DISTANCE.get() {
        return None;
    }
    let dir = if d.x == 0 {
        IVec3::new(0, 0, d.z.signum())
    } else if d.z == 0 {
        IVec3::new(d.x.signum(), 0, 0)
    } else {
        return None;
    };
    Some(((d.x + d.z).abs().max(1), d.y.clamp(-cfg::MAX_EJECTOR_DISTANCE.get(), cfg::MAX_EJECTOR_DISTANCE.get()), dir))
}

/// `EjectorTargetHandler.flushSettings`: цель только что поставленного метателя.
fn pending_target(dim: &str, p: IVec3) -> Option<(i32, i32, IVec3)> {
    PLACED.lock().unwrap_or_else(|e| e.into_inner()).as_mut()?.remove(&(dim.to_owned(), p))
}

type Cell = (String, IVec3);
/// Цели, выбранные при установке, до первого тика метателя.
static PLACED: Mutex<Option<HashMap<Cell, (i32, i32, IVec3)>>> = Mutex::new(None);

/// `EjectorTargetHandler.tick`: выбор живёт, пока в руке та же пачка метателей.
pub(crate) fn server_tick(host: &mut dyn ServerHost) {
    let picked: Vec<(u128, usize)> = {
        let g = TARGETS.lock().unwrap_or_else(|e| e.into_inner());
        g.iter().flatten().map(|(u, t)| (*u, t.2)).collect()
    };
    for (uuid, slot) in picked {
        let same = host.player(uuid).is_some_and(|p| {
            p.selected_slot(&*host) == Some(slot)
                && mod_api::LivingRef::new(p.entity()).hand_item(&*host, mod_api::Hand::Main).is_some_and(|s| s.item().id(&*host) == EJECTOR)
        });
        if !same && let Some(m) = TARGETS.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            m.remove(&uuid);
        }
    }
}

/// ЛКМ с Shift по выбранной клетке снимает выбор (сообщение клиента).
pub(crate) fn deselect(player: u128) {
    if let Some(m) = TARGETS.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        m.remove(&player);
    }
}

/// `EjectorItem`, `EjectorTargetHandler`: Shift + ПКМ — выбрать цель.
struct EjectorItem;

#[mod_api::horizon_part]
impl ItemPart for EjectorItem {
    fn use_on(&self, host: HostSide, e: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        if e.hand != mod_api::Hand::Main {
            return None;
        }
        match host {
            HostSide::Client(h) => {
                let shift = h.local_player().and_then(|p| p.entity().is_shift_key_down(&*h)).unwrap_or(false);
                shift.then(|| {
                    *CLIENT_SEL.lock().unwrap_or_else(|e| e.into_inner()) = Some(IVec3::from_array(e.pos));
                    InteractionResult::Success
                })
            }
            HostSide::Server(h) => {
                if !create::sneaking(&*h, e.player_entity_id) {
                    return None;
                }
                let player = h.player(e.player)?;
                let dim = player.entity().level(&*h).and_then(|l| l.dimension().id(&*h))?;
                let slot = player.selected_slot(&*h).unwrap_or(0);
                TARGETS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(e.player, (dim, IVec3::from_array(e.pos), slot));
                create::status(h, e.player, "weighted_ejector.target_set", vec![], Some("gold"));
                Some(InteractionResult::SuccessServer)
            }
        }
    }

    fn on_block_placed_by(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnBlockPlacedByEvent<'_>) {
        let Some(p) = e.placer else { return };
        let uuid = p.uuid();
        let dim = host.dimension().to_owned();
        let pos = IVec3::from_array(e.pos);
        let sel = TARGETS.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|m| m.remove(&uuid)).filter(|t| t.0 == dim).map(|t| t.1);
        let Some(sel) = sel else {
            create::status(host, uuid, "weighted_ejector.no_target", vec![], Some("white"));
            return;
        };
        let Some(t) = target_for(pos, sel) else {
            create::status(host, uuid, "weighted_ejector.target_not_valid", vec![], Some("white"));
            return;
        };
        PLACED.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert((dim, pos), t);
        let args = sel.to_array().map(|n| mod_api::Text::literal(n.to_string())).to_vec();
        create::status(host, uuid, "weighted_ejector.targeting", args, Some("green"));
    }
}

// ───────────────────────── клиент ─────────────────────────

/// Выбранная игроком цель (`EjectorTargetHandler.currentSelection`).
static CLIENT_SEL: Mutex<Option<IVec3>> = Mutex::new(None);
/// Нарисованные метатели мира: клетка → (h, v, сторона, когда нарисован).
static CLIENT_SEEN: Mutex<Option<HashMap<IVec3, (i32, i32, IVec3, i64, i32, bool)>>> = Mutex::new(None);

pub(crate) fn client_clear() {
    *CLIENT_SEL.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *CLIENT_SEEN.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub(crate) fn client_selection() -> Option<IVec3> {
    *CLIENT_SEL.lock().unwrap_or_else(|e| e.into_inner())
}

/// Цель метателя в клетке `p`, если он недавно рисовался: (h, v, сторона).
pub(crate) fn client_target_of(p: IVec3, now: i64) -> Option<(i32, i32, IVec3)> {
    let g = CLIENT_SEEN.lock().unwrap_or_else(|e| e.into_inner());
    g.as_ref()?.get(&p).filter(|x| now - x.3 < 40).map(|x| (x.0, x.1, x.2))
}

/// Что держит обработчик цели между тиками (`currentItem`, `lastHoveredBlockPos`).
#[derive(Clone, Copy, PartialEq)]
struct Hold {
    slot: Option<usize>,
    hovered: Option<IVec3>,
}
static HOLD: Mutex<Hold> = Mutex::new(Hold { slot: None, hovered: None });
/// Квадрат «valid» под метателем: клетка и цвет.
static VALID: Mutex<Option<(IVec3, u32)>> = Mutex::new(None);
static DUST: std::sync::OnceLock<mod_api::ParticleKey> = std::sync::OnceLock::new();

/// Обводка цели и квадрат места (`drawOutline`, `chaseAABB("valid")`).
pub(crate) fn client_boxes() -> (Option<IVec3>, Option<(IVec3, u32)>) {
    (client_selection(), *VALID.lock().unwrap_or_else(|e| e.into_inner()))
}

/// `drawArc`: ближайшая к цели ось; (по X, по Z).
fn arc_axes(d: IVec3) -> (i32, i32) {
    (if d.z.abs() > d.x.abs() { 0 } else { d.x }, if d.z.abs() < d.x.abs() { 0 } else { d.z })
}

/// `EjectorTargetHandler.tick`: выбор, ключ и дуга из частиц.
pub(crate) fn client_tick(host: &mut dyn mod_api::ClientHost, aim: Option<(IVec3, IVec3)>, now: i64) {
    *VALID.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let Some(p) = host.local_player() else { return };
    let held = mod_api::LivingRef::new(p.entity()).hand_item(&*host, mod_api::Hand::Main).map(|s| s.item().id(&*host)).unwrap_or_default();
    let wrench = held == "create:wrench";
    let holding = held == EJECTOR;
    let slot = holding.then(|| p.selected_slot(&*host).unwrap_or(0));
    let mut sel = CLIENT_SEL.lock().unwrap_or_else(|e| e.into_inner());
    let mut hold = HOLD.lock().unwrap_or_else(|e| e.into_inner());
    if holding && hold.slot != slot {
        *sel = None;
    }
    hold.slot = slot;
    if wrench && let Some((pos, _)) = aim {
        match client_target_of(pos, now) {
            None => {
                hold.hovered = None;
                *sel = None;
            }
            Some((h, v, f)) if hold.hovered != Some(pos) => {
                let to = target_cell(pos, h, v, f);
                if to != pos {
                    *sel = Some(to);
                }
                hold.hovered = Some(pos);
            }
            Some(_) => {}
        }
    }
    if !holding && !wrench {
        *sel = None;
        hold.hovered = None;
    }
    let (Some(to), Some((aimed, face))) = (*sel, aim) else { return };
    drop(sel);
    drop(hold);
    let at = if wrench { aimed } else { aimed + face };
    let d = to - at;
    let (vx, vz) = arc_axes(d);
    // `getValidTargetDirection(currentSelection + (validX, yDiff, validZ))`: сторона — от этой
    // клетки к цели, дальше её разворачивает `getGlobalPos` от самой клетки `pos`.
    let Some((_, _, back)) = target_for(to + IVec3::new(vx, d.y, vz), to) else { return };
    let dir = -back;
    let valid = d.x == vx && d.z == vz;
    let color: u32 = if valid { 0x9ede73 } else { 0xff7171 };
    *VALID.lock().unwrap_or_else(|e| e.into_inner()) = Some((to - IVec3::new(vx, d.y, vz), color));
    let Some(key) = DUST.get() else { return };
    let l = Launcher::new((vx + vz).abs().max(1), d.y);
    let total = l.total + 3.0;
    let segments = (total as i32) / 3 + 1;
    let step = total / f64::from(segments);
    let rgb = [16, 8, 0].map(|s| ((color >> s) & 0xFF) as f32 / 255.0);
    let shift = IVec3::new(d.x - vx, 0, d.z - vz).as_dvec3();
    for i in 0..segments {
        let t = (now as f64 / 3.0) % step + f64::from(i) * step;
        let v = l.pos(t, dir, at) + shift;
        host.add_particle(&mod_api::ParticleOptions::dust(key.clone(), rgb, 1.0), v.to_array(), [0.0; 3]);
    }
}

/// `leftClickingBlocksDeselectsThem` и `canAttackBlock`: с Shift метатель в руке ничего не
/// ломает, а клик по цели снимает выбор.
pub(crate) fn client_attack(host: &mut dyn mod_api::ClientHost, e: &mod_api::InteractionKeyMappingTriggeredEvent) -> bool {
    if e.key != mod_api::InteractionKey::Attack || e.hand != mod_api::Hand::Main {
        return false;
    }
    let Some(p) = host.local_player() else { return false };
    if p.entity().is_shift_key_down(&*host) != Some(true)
        || !mod_api::LivingRef::new(p.entity()).hand_item(&*host, mod_api::Hand::Main).is_some_and(|s| s.item().id(&*host) == EJECTOR)
    {
        return false;
    }
    let Some(mod_api::CrosshairTarget::Block { pos, .. }) = host.crosshair_target() else { return false };
    let pos = IVec3::new(pos.x, pos.y, pos.z);
    if e.attempt == mod_api::InteractionAttempt::Press && client_selection() == Some(pos) {
        *CLIENT_SEL.lock().unwrap_or_else(|e| e.into_inner()) = None;
        if let Some(tx) = crate::createui::TO_SERVER_UI.get() {
            let _ = tx.send(host, &crate::createui::UiMsg::at(crate::createui::UI_EJECTOR_DESELECT, pos));
        }
    }
    true
}

/// Клетка, куда долетит брошенное из `at`.
pub(crate) fn target_cell(at: IVec3, h: i32, v: i32, facing: IVec3) -> IVec3 {
    at + IVec3::Y * v + facing * h.max(1)
}

pub(crate) fn update_tag(nbt: &Compound) -> Option<(String, Tag)> {
    nbt.get(&SHOW_KEY.into()).map(|t| (SHOW_KEY.to_owned(), t.clone()))
}

/// Подъём крышки (0 — взведена, 1 — открыта) по состоянию и времени.
fn lid_at(c: &Compound, now: f64) -> f32 {
    let int = |k: &str| match c.get(&k.into()) {
        Some(Tag::Int(v)) => *v,
        _ => 0,
    };
    let float = |k: &str| match c.get(&k.into()) {
        Some(Tag::Float(b)) => f32::from_bits(*b),
        _ => 0.0,
    };
    let since = match c.get(&"Since".into()) {
        Some(Tag::Long(v)) => *v as f64,
        _ => now,
    };
    let dt = (now - since).max(0.0) as f32;
    match int("St") {
        0 => 0.0,
        1 => 1.0 - 0.2f32.powf(dt),
        _ => (float("Lid") - float("Wind") * dt).clamp(0.0, 1.0),
    }
}

/// `EjectorRenderer`: вал, крышка, лежащее на ней и летящее.
pub(crate) fn render(host: &dyn ClientHost, draw: &mut dyn BlockEntityDrawContext, nbt: &Compound, state: &str, pos: IVec3) {
    let facing = facing_of(state);
    let turn = kinetics::horizontal_turn(if facing.x != 0 { 0 } else { 2 }, facing.x + facing.z);
    {
        let (h, v) = match nbt.get(&SHOW_KEY.into()) {
            Some(Tag::Compound(c)) => (
                match c.get(&"H".into()) {
                    Some(Tag::Int(h)) => *h,
                    _ => 1,
                },
                match c.get(&"V".into()) {
                    Some(Tag::Int(v)) => *v,
                    _ => 0,
                },
            ),
            _ => (1, 0),
        };
        let mut g = CLIENT_SEEN.lock().unwrap_or_else(|e| e.into_inner());
        let m = g.get_or_insert_with(HashMap::new);
        let (batch, charged) = match nbt.get(&SHOW_KEY.into()) {
            Some(Tag::Compound(c)) => (
                match c.get(&"Batch".into()) { Some(Tag::Int(n)) => *n, _ => 0 },
                matches!(c.get(&"St".into()), Some(Tag::Int(0))),
            ),
            _ => (0, false),
        };
        m.insert(pos, (h, v, facing, crate::create::game_time(&*draw), batch, charged));
        if m.len() > 512 {
            let now = crate::create::game_time(&*draw);
            m.retain(|_, x| now - x.3 < 40);
        }
    }
    let Some(Tag::Compound(c)) = nbt.get(&SHOW_KEY.into()) else {
        lid(host, draw, pos.to_array(), turn, 0.0, &[]);
        return;
    };
    let now = crate::create::game_time(&*draw) as f64 + draw.partial() as f64;
    let angle = lid_at(c, now) * 70.0;
    let item = |t: &Tag| -> Option<(ItemStack, String, u32)> {
        let Some(Tag::String(id)) = t.get("Id") else { return None };
        let id = id.to_string_lossy();
        let n = match t.get("Count") {
            Some(Tag::Int(n)) => (*n).max(1) as u32,
            _ => 1,
        };
        let key = Identifier::parse(&id).ok().and_then(|i| host.item_key(&i))?;
        Some((ItemStack::new(key, 1)?, id, n))
    };
    let plate: Vec<(ItemStack, String, u32)> = match c.get(&"Plate".into()) {
        Some(Tag::List(l)) => l.iter().filter_map(item).collect(),
        _ => Vec::new(),
    };
    lid(host, draw, pos.to_array(), turn, angle, &plate);
    // Летящие (`getLaunchedItemLocation`).
    let int = |k: &str| match c.get(&k.into()) {
        Some(Tag::Int(v)) => *v,
        _ => 0,
    };
    let l = Launcher::new(int("H").max(1), int("V"));
    let Some(Tag::List(fly)) = c.get(&"Fly".into()) else { return };
    for t in fly {
        let Some((stack, _, _)) = item(t) else { continue };
        let t0 = match t.get("T0") {
            Some(Tag::Long(v)) => *v as f64,
            _ => continue,
        };
        let end = match t.get("End") {
            Some(Tag::Float(b)) => f32::from_bits(*b) as f64,
            _ => -1.0,
        };
        let time = now - t0;
        let max = if end >= 0.0 { end } else { l.total };
        if time < 0.0 || time > max {
            continue;
        }
        let at = l.pos(time, facing, pos) - pos.as_dvec3();
        draw.push();
        draw.translate([at.x as f32, at.y as f32, at.z as f32]);
        draw.scale([0.5; 3]);
        draw.rotate_about([0.0, 1.0, 0.0], -(turn as f32), [0.0; 3]);
        draw.rotate_about([1.0, 0.0, 0.0], (time * 40.0) as f32, [0.0, 2.0 / 16.0, -1.0 / 16.0]);
        draw.item(&stack, mod_api::ItemDisplayContext::Fixed, None, 0);
        draw.pop();
    }
}

/// Крышка на петле (`applyLidAngle`) и лежащее на ней.
fn lid(host: &dyn ClientHost, draw: &mut dyn BlockEntityDrawContext, pos: [i32; 3], turn: i32, angle: f32, plate: &[(ItemStack, String, u32)]) {
    draw.push();
    draw.rotate_about([0.0, 1.0, 0.0], -(turn as f32), [0.5; 3]);
    draw.rotate_about([1.0, 0.0, 0.0], -angle, [0.0, 11.25 / 16.0, 0.75 / 16.0]);
    create::draw_model(draw, LID, &[], None);
    draw.rotate_about([0.0, 1.0, 0.0], turn as f32, [0.5; 3]);
    for (i, (stack, id, n)) in plate.iter().enumerate() {
        let block = crate::beltinv::item_is_3d(host, id, stack.item());
        draw.push();
        draw.translate([0.5, 13.0 / 16.0, 0.5]);
        let upright = crate::beltinv::is_upright(host, stack);
        let (angle, random) = if i > 0 {
            let round = 45.0 * (i - 1) as f32;
            draw.rotate_about([0.0, 1.0, 0.0], round, [0.0; 3]);
            draw.translate([0.35, 0.0, 0.0]);
            if upright {
                draw.rotate_about([0.0, 1.0, 0.0], -round, [0.0; 3]);
            }
            crate::beltinv::depot_angle(host, stack, i as i32 - 1)
        } else {
            (if upright { 180 } else { 0 }, crate::beltinv::JavaRandom::new(0))
        };
        let at = crate::client::drawn_center(IVec3::from_array(pos));
        crate::beltinv::draw_stack(host, draw, stack, block, *n, angle, at, crate::beltinv::Surface::Depot(random));
        draw.pop();
    }
    draw.pop();
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let key = r.block_key(EJECTOR);
    r.block_capability(&ITEMS, &key, |host, side, _state, _be| {
        let dim = side.level.dimension().id(&*host)?;
        let pos = IVec3::from_array(side.pos);
        with_ej(&dim, pos, |_| ())?;
        Some(Box::new(Items { dim, pos }) as Box<dyn ResourceHandler<ItemResource>>)
    });
    let _ = DUST.set(r.particle_key("minecraft:dust"));
    let item = r.item_key(EJECTOR);
    r.item_part(item, EjectorItem);
}

#[cfg(test)]
#[test]
fn maxed_original_radius_checks_both_components() {
    assert!(!Launcher::new(24, 0).maxed());
    assert!(Launcher::new(25, 0).maxed());
    assert!(Launcher::new(15, 20).maxed());
    assert!(Launcher::new(15, -20).maxed());
    assert!(!Launcher::new(15, 19).maxed());
}

#[cfg(test)]
#[test]
fn aborted_transfer_restores_ejector() {
    use mod_api::__private::{ModPhase, PhaseOwner};
    use mod_api::prelude::ItemsHost;
    use mod_api::{HostTransaction, Identifier, testing::FakeHost};
    mod_api::__private::part_tests::game_thread();
    let _scope = PhaseOwner::scope(ModPhase::World);
    let mut h = FakeHost::new();
    let id = Identifier::parse("create:wheat_flour").unwrap();
    h.registries.resolve_items([id.clone()]).unwrap();
    let s = mod_api::ItemStack::new(h.item_key(&id).unwrap(), 4).unwrap();
    let res = ItemResource::of(&s);
    let dim = String::from("qa:txundo");
    let pos = IVec3::new(88, 0, 40);
    let mut v = Ej::default();
    v.loaded = true;
    v.st = St::Charged;
    v.out = vec![None; 8];
    with(|m| m.insert((dim.clone(), pos), v));
    let items = Items { dim, pos };
    let r: Result<(), ()> = h.transaction(|h, tx| {
        assert_eq!(items.insert(h, tx, 0, &res, 1), 1);
        Err(())
    });
    assert!(r.is_err());
    assert_eq!(items.amount(&mut h, 0), 0, "метатель после отмены вставки");
    let mut v = Ej::default();
    v.loaded = true;
    v.held = Some(s.clone());
    v.out = vec![None; 8];
    with(|m| m.insert((items.dim.clone(), pos), v));
    let r: Result<(), ()> = h.transaction(|h, tx| {
        assert_eq!(items.extract(h, tx, 0, &res, 1), 1);
        Err(())
    });
    assert!(r.is_err());
    assert_eq!(items.amount(&mut h, 0), 4, "метатель после отмены изъятия");
}

pub(crate) fn batch_of(dim: &str, pos: IVec3) -> Option<i32> {
    with_ej(dim, pos, |e| e.batch as i32)
}

/// Размер бросаемой стопки; true — изменился.
pub(crate) fn set_batch(host: &mut dyn ServerHost, dim: &str, pos: IVec3, value: i32) -> bool {
    if !(0..=crate::createui::BATCH_MAX).contains(&value) { return false; }
    tx_settle(host, dim, pos);
    with_ej(dim, pos, |e| {
        let changed = e.batch != value as u32;
        e.batch = value as u32;
        e.save = true;
        e.sync = true;
        changed
    })
    .unwrap_or(false)
}

// EjectorSlot: front and back, plus the raised lid while rewinding.
pub(crate) fn batch_box(state: &str, pos: IVec3, face: IVec3, point: [f64; 3]) -> Option<([f64; 3], i32)> {
    let (_, _, _, _, value, charged) = *CLIENT_SEEN.lock().ok()?.as_ref()?.get(&pos)?;
    let dir = facing_of(state);
    let offset = if face == dir || face == -dir {
        DVec3::new(0.5, 6./16., 0.5) + face.as_dvec3() * (7.5/16.)
    } else if face == IVec3::Y && !charged {
        DVec3::new(0.5, 10.5/16., 0.5) - dir.as_dvec3() * (5./16.)
    } else { return None };
    let center = pos.as_dvec3() + offset;
    crate::createui::near(center.distance(DVec3::from_array(point)), 0.25).then_some((center.to_array(), value))
}

#[test]
fn charged_ejector_waits_for_batch_and_preserves_surplus() {
    use mod_api::{testing::FakeHost, Identifier, prelude::ItemsHost};
    mod_api::__private::part_tests::game_thread();
    let _scope = mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
    let mut h = FakeHost::new();
    let id = Identifier::parse("minecraft:stone").unwrap();
    h.registries.resolve_items([id.clone()]).unwrap();
    let stack = ItemStack::new(h.item_key(&id).unwrap(), 3).unwrap();
    let mut e = Ej { st: St::Charged, batch: 4, ..Ej::default() };
    assert!(accept(&h, &mut e, stack.clone()).is_none());
    assert!(!e.batch_ready());
    let mut nbt = Compound::new();
    nbt.insert(SAVE_KEY.into(), Tag::Compound(save(&h, &e)));
    let mut loaded = Ej::default();
    load(&h, &nbt, &mut loaded);
    assert_eq!(loaded.batch, 4);
    assert_eq!(accept(&h, &mut loaded, stack).unwrap().count(), 2);
    assert_eq!(loaded.present(), 4);
    assert!(loaded.batch_ready());
    e.batch = 0;
    assert!(e.batch_ready());
}

#[cfg(test)]
#[test]
fn airborne_cargo_survives_cold_load_with_impact_and_components() {
    use mod_api::{testing::FakeHost, prelude::ItemsHost};
    mod_api::__private::part_tests::game_thread();
    let _scope = mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
    let mut h = FakeHost::new();
    let id = Identifier::parse("minecraft:diamond").unwrap();
    h.registries.resolve_items([id.clone()]).unwrap();
    let mut stack = ItemStack::new(h.item_key(&id).unwrap(), 13).unwrap();
    crate::package::set_component(&mut stack, "minecraft:custom_name", Some(Tag::String("cargo".into())));
    let mut e = Ej { h: 16, batch:13, loaded:true, lid:0.625, ..Default::default() };
    let impact=Some((DVec3::new(-2.25, 183.5, 4.75), IVec3::new(-3,183,4), 5.25));
    for early in [None, impact] {
        e.flying.push(Flying {ticks:5, t0:901, stack:stack.clone(), early});
    }
    let mut data=Compound::new();
    data.insert(SAVE_KEY.into(),Tag::Compound(save(&h,&e)));
    let mut restored=Ej::default();
    load(&h,&data,&mut restored);
    assert_eq!(restored.flying.len(),2);
    for (a,b) in restored.flying.iter().zip(&e.flying) {
        assert_eq!(a.ticks,b.ticks);
        assert_eq!(a.early,b.early);
        assert_eq!(a.stack.to_nbt(&h),b.stack.to_nbt(&h));
    }
    assert_eq!(restored.lid,0.625);
    restored.flying.clear();
    data.insert(SAVE_KEY.into(),Tag::Compound(save(&h,&restored)));
    let mut done=Ej::default();
    load(&h,&data,&mut done);
    assert!(done.flying.is_empty());
}

#[cfg(test)]
#[test]
fn early_target_survives_reload_and_funnels_let_throws_through() {
    use mod_api::testing::FakeHost;
    let h = FakeHost::new();
    let mut e = Ej { h: 9, early: Some((DVec3::new(1.5, 2.0, -3.25), IVec3::new(1, 2, -4), 6.5)), ..Ej::default() };
    let mut nbt = Compound::new();
    nbt.insert(SAVE_KEY.into(), Tag::Compound(save(&h, &e)));
    let mut back = Ej::default();
    load(&h, &nbt, &mut back);
    assert_eq!(back.early, e.early);
    e.early = None;
    nbt.insert(SAVE_KEY.into(), Tag::Compound(save(&h, &e)));
    load(&h, &nbt, &mut back);
    assert_eq!(back.early, None);
    assert!(extracting_funnel("create:brass_funnel[extracting=true,facing=north,powered=false,waterlogged=false]"));
    assert!(!extracting_funnel("create:brass_funnel[extracting=false,facing=north,powered=false,waterlogged=false]"));
    assert!(!extracting_funnel("create:andesite_belt_funnel[facing=north,powered=false,shape=pushing,waterlogged=false]"));
    assert!(never_launched("minecraft:item") && !never_launched("minecraft:oak_boat"));
}
