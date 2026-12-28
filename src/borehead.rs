//! Create Offroad (MIT) — BoreheadBearingBlock, BoreheadBearingBlockEntity, BoreheadBearingContraption,
//! BearingSlowdownController, MultiMiningServerManager, MultiMiningClientHandler, RockCuttingWheelBlock,
//! RockCuttingWheelActor, RockCuttingWheelRenderer. Сборку и шарнир держит `api::bearings::register`.
//!
//! Вал насквозь меняет сторону вращения, как у коробки передач. У Offroad так только при
//! источнике на положительном конце оси; с другой стороны его блок ломал бы сам себя.
use super::*;
use crate::api::bearings::{self, Cell, Turning};
use crate::api::contraptions::{Actor, ActorContext, BlockRules};
use crate::api::kinetics::{KineticBlock, Shape, attach, client_speed, max_speed, set_stress_impact};
use crate::api::{Axis, State, vec_of};
use crate::{actors, kinetics as net, transport};
use mod_api::{BlockEntityPart, BlockPart, Compound, Direction, InteractionResult, ItemResource, ItemStack, Registrar, ResourceHandler, Tag, Transaction};

pub(crate) const ID: &str = "offroad:borehead_bearing";
pub(crate) const WHEEL: &str = "offroad:rockcutting_wheel";
const WHEEL_MODEL: &str = "offroad:block/rockcutting_wheel/wheel";
/// `OffroadBlockConfigs`
const IMPACT: f64 = 8.0;
pub(crate) const STALLED: &str = "BoreheadStalled";

// ───────────────────────── остановка перед разборкой ─────────────────────────

/// `BearingSlowdownController`: докрутить до угла, где постройка совпадает сама с собой.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Slowdown {
    /// `clampedTime`
    time: f32,
    countdown: f32,
    distance: f32,
    offset: f32,
    scaled: f32,
    stop: f32,
}

/// `getSymmetry`: на 90, 180 или 360 градусов.
fn symmetry(cells: &[Cell], f: IVec3) -> f32 {
    let blocks: HashMap<IVec3, &str> = cells.iter().map(|c| (IVec3::from_array(c.offset), net::block_of(&c.state))).collect();
    let turn = |p: IVec3| {
        let dot = p.x * f.x + p.y * f.y + p.z * f.z;
        IVec3::new(p.y * f.z - p.z * f.y + dot * f.x, p.z * f.x - p.x * f.z + dot * f.y, p.x * f.y - p.y * f.x + dot * f.z)
    };
    let same = |r: &dyn Fn(IVec3) -> IVec3| blocks.iter().all(|(p, b)| blocks.get(&r(*p)) == Some(b));
    if same(&turn) {
        90.0
    } else if same(&|p| turn(turn(p))) {
        180.0
    } else {
        360.0
    }
}

impl Slowdown {
    fn new(time: f32, angle: f32, speed: f32, symmetry: f32) -> Slowdown {
        let full = time.min(30.0) * (symmetry / 90.0).sqrt();
        let mut distance = full * speed;
        let stop = symmetry * ((angle + distance / 2.5) / symmetry + 0.5).floor();
        let offset = angle - stop;
        let scaled = offset * 2.5 + distance;
        // `getMaxVelocity`
        let a = 3.5 * offset + distance;
        let b = 3.5 * (2.5 * offset + distance);
        let at = (a + distance) / b;
        let mut fastest = speed.abs();
        if b.abs() > 0.001 && at > 0.0 && at < 1.0 {
            let turnaround = (-a * (1.5 * a / b).powf(1.5) / full).abs();
            if turnaround.is_finite() {
                fastest = fastest.max(turnaround);
            }
        }
        // `applyVelocityClamping`
        let limit = 120.0 / full;
        let mut clamped = full;
        if fastest < limit {
            clamped = (full * fastest / limit).max(2.0);
            distance = clamped * speed;
        }
        Slowdown { time: clamped, countdown: clamped, distance, offset, scaled, stop }
    }

    /// `stepGoal`: доехал ли.
    fn step(&mut self) -> bool {
        if self.countdown > 0.0 {
            self.countdown -= 1.0;
            if self.countdown <= 0.5 {
                self.countdown = 0.0;
                return true;
            }
        }
        false
    }

    fn at(&self, partial: f32) -> f32 {
        (self.time - self.countdown + partial) / self.time
    }

    fn angle(&self, partial: f32) -> f32 {
        let t = self.at(partial);
        if t >= 1.0 { self.stop } else { self.stop + (self.offset + t * self.scaled) * (1.0 - t).powf(2.5) }
    }

    fn speed(&self, partial: f32) -> f32 {
        let t = self.at(partial);
        if t >= 1.0 { 0.0 } else { (self.distance - 3.5 * t * self.scaled) * (1.0 - t).powf(1.5) / self.time }
    }
}

fn wrap(a: f64) -> f64 {
    (a + 180.0).rem_euclid(360.0) - 180.0
}

/// `updateSpeed`: градусы за тик, к которым тянется тяжёлая постройка.
pub(crate) fn spin_up(now: f32, shaft: f32, wheels: usize, stalled: bool) -> f32 {
    let wheels = wheels.max(10) as f32;
    let target = shaft * 0.3 / crate::cfg::OFFROAD_BOREHEAD_BEARING_ROTATION_DIVISOR.get();
    let (target, mass) = if stalled {
        (target / 4.0, wheels)
    } else if shaft == 0.0 {
        (0.0, wheels)
    } else {
        (target, wheels * 5.0)
    };
    if now.abs() <= 0.05 && shaft == 0.0 { 0.0 } else { now + (target - now) / mass }
}

// ───────────────────────── собранные подшипники ─────────────────────────

#[derive(Default)]
struct Drill {
    /// Тиков до забвения: подшипник отзывается каждый тик, пока собран.
    alive: u8,
    body: u64,
    shaft: f32,
    speed: f32,
    wheels: usize,
    symmetry: f32,
    slow: Option<Slowdown>,
    /// Довернулся: пора вставать блоками.
    done: bool,
    stalled: bool,
    recovery: u32,
    /// Сколько предметов лежало, когда хранилище переполнилось.
    full: Option<u64>,
    /// Середина разрушаемого места у каждого колеса, в мире.
    points: HashMap<IVec3, DVec3>,
    stores: Vec<IVec3>,
    /// Сколько блоков грызёт сейчас (`visitedPositions`).
    biting: usize,
}

impl Drill {
    fn waits(&self) -> bool {
        self.stalled || self.recovery > 0
    }

    fn active(&self) -> bool {
        self.wheels > 0 && self.shaft != 0.0 && self.slow.is_none() && !self.waits()
    }

    /// `getBreakingSpeed`
    fn power(&self, multiplier: f32) -> f32 {
        let base = f64::from((self.speed * multiplier).abs()) / 100.0;
        let base = base.clamp(0.01, 16.0);
        let load = self.biting as f32 / 50.0;
        let share = (self.shaft / max_speed()).abs();
        (base / f64::from((load * share).max(1.0))) as f32
    }
}

type Key = (String, IVec3);
static DRILLS: Mutex<Option<HashMap<Key, Drill>>> = Mutex::new(None);
static BITES: Mutex<Option<HashMap<Key, Bite>>> = Mutex::new(None);

fn drills<R>(f: impl FnOnce(&mut HashMap<Key, Drill>) -> R) -> R {
    f(DRILLS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
}

/// Ход подшипника из сохранения (`read`: RotationSpeed, DisassemblySlowdown): ждёт, пока найдётся
/// постройка. Второе — сколько тиков ждёт.
static SAVED: Mutex<Option<HashMap<Key, (Vec<f32>, u32)>>> = Mutex::new(None);
/// Скорость, затем поля `Slowdown`, если докручивается.
const RUN: &str = "Run";
/// Постройки уже нет: ждать больше нечего.
const RUN_WAIT: u32 = 200;

fn saved<R>(f: impl FnOnce(&mut HashMap<Key, (Vec<f32>, u32)>) -> R) -> R {
    f(SAVED.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
}

impl Drill {
    fn run(&self) -> Vec<f32> {
        if self.done || self.speed == 0.0 && self.slow.is_none() {
            return Vec::new();
        }
        let mut v = vec![self.speed];
        if let Some(s) = self.slow {
            v.extend([s.time, s.countdown, s.distance, s.offset, s.scaled, s.stop]);
        }
        v
    }

    /// Продолжить с места, если это та же постройка: новая стоит под нулевым углом.
    fn resume(&mut self, run: &[f32], angle: f64) {
        match *run {
            [speed, time, countdown, distance, offset, scaled, stop] => {
                let s = Slowdown { time, countdown, distance, offset, scaled, stop };
                if wrap(f64::from(s.angle(0.0)) - angle).abs() < 5.0 {
                    self.speed = speed;
                    self.slow = Some(s);
                }
            }
            [speed] if angle.abs() > 0.01 => self.speed = speed,
            _ => {}
        }
    }
}

fn run_of(nbt: &Compound) -> Vec<f32> {
    match nbt.get(&RUN.into()) {
        Some(Tag::List(l)) => l.iter().filter_map(|t| if let Tag::Float(v) = t { Some(f32::from_bits(*v)) } else { None }).collect(),
        _ => Vec::new(),
    }
}

pub(crate) fn clear_server() {
    *SAVED.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *DRILLS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *BITES.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// В хранилища этой постройки кладёт только сам подшипник (`setInsertAllowed`).
pub(crate) fn owns(dim: &str, body: u64) -> bool {
    drills(|d| d.iter().any(|((w, _), d)| w == dim && d.body == body))
}

fn turning(t: &mut Turning<'_>) {
    let f = vec_of(t.state.facing().unwrap_or(Direction::North));
    let key = (t.dimension.to_owned(), IVec3::from_array(t.pos));
    let fresh = drills(|d| d.get(&key).is_none_or(|d| d.wheels == 0 || d.body != t.body));
    let cells = if fresh { t.cells() } else { Vec::new() };
    let run = saved(|s| s.remove(&key));
    drills(|all| {
        let d = all.entry(key).or_default();
        if d.body != t.body {
            *d = Drill { body: t.body, ..Drill::default() };
            if let Some((run, _)) = run {
                d.resume(&run, t.angle);
            }
        }
        d.alive = 3;
        if fresh {
            d.wheels = cells.iter().filter(|c| net::block_of(&c.state) == WHEEL).count();
            d.symmetry = symmetry(&cells, f);
        }
        d.shaft = t.shaft as f32;
        if t.stop && d.slow.is_none() {
            let n = d.wheels.max(12) as f32;
            d.slow = Some(Slowdown::new(1.0 + 3.5 * (n * n), t.angle as f32, d.speed, d.symmetry));
        }
        match &mut d.slow {
            Some(s) => {
                d.done |= s.step();
                d.speed = s.speed(0.0);
                if d.done {
                    t.reset = true;
                    t.release = true;
                } else {
                    t.turn = wrap(f64::from(s.angle(1.0)) - t.angle);
                }
            }
            None => {
                d.speed = spin_up(d.speed, d.shaft, d.wheels, d.stalled || d.recovery > 0);
                t.turn = f64::from(d.speed);
            }
        }
    });
}

/// `BoreheadBearingContraption.assemble`
fn suits(states: &[String]) -> Result<(), &'static str> {
    if !states.iter().any(|s| net::block_of(s) == WHEEL) {
        Err("offroad.exceptions.borehead_bearing.insuffecient_rockcutting_wheels")
    } else if !states.iter().any(|s| transport::mountable(net::block_of(s))) {
        Err("offroad.exceptions.borehead_bearing.insuffecient_inventory_blocks")
    } else {
        Ok(())
    }
}

/// Колесо на постройке: говорит подшипнику, где оно сейчас.
struct Wheel;

impl Actor for Wheel {
    /// `SEARCH_ORIGIN_OFFSET`
    fn reach(&self, _: &State<'_>) -> f64 {
        1.0
    }

    fn tick(&self, host: &mut dyn ServerHost, a: &mut ActorContext<'_>) {
        let (Some(b), Some(dim)) = (a.bearing, a.level.dimension().id(&*host)) else { return };
        drills(|all| {
            let Some(d) = all.get_mut(&(dim, IVec3::from_array(b))) else { return };
            if d.shaft.abs() > 0.1 && !d.waits() {
                d.points.insert(IVec3::from_array(a.pos), DVec3::from_array(a.point));
                d.stores = a.cells.to_vec();
            }
        });
    }
}

// ───────────────────────── разрушение ─────────────────────────

/// `MultiMiningServerManager.BlockBreakingData`: один блок, сколько бы подшипников его ни грызло.
struct Bite {
    by: Vec<IVec3>,
    idle: u32,
    progress: f32,
    id: i32,
}

static NEXT: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(1);

/// Скруглённый куб вокруг `at`: попадает ли в него середина клетки.
fn in_reach(at: DVec3, cell: IVec3) -> bool {
    let p = (cell.as_dvec3() + 0.5 - at).abs() - crate::cfg::OFFROAD_BOREHEAD_BEARING_SEARCH_RADIUS.wide() + 1.0;
    p.max(DVec3::ZERO).length() + p.max_element().min(0.0) <= 1.0
}

fn items_in(host: &mut dyn ServerHost, level: LevelRef, cells: &[IVec3]) -> u64 {
    let mut n = 0;
    for c in cells {
        if let Some(cap) = level.capability(host, &mod_api::ITEMS, c.to_array(), None) {
            n += (0..cap.size(host)).map(|i| u64::from(cap.amount(host, i))).sum::<u64>();
        }
    }
    n
}

/// `itemCallback`: в хранилища постройки. Ничего не влезло — подшипник встаёт.
fn deposit(host: &mut dyn ServerHost, level: LevelRef, key: &Key, stack: ItemStack) -> Option<ItemStack> {
    let stores = drills(|d| d.get(key).map(|d| d.stores.clone()))?;
    let want = stack.count();
    let mut rest = Some(stack);
    for c in &stores {
        let Some(s) = rest.take() else { break };
        rest = transport::insert_at(host, level, *c, None, s);
    }
    if crate::cfg::OFFROAD_BOREHEAD_BEARING_STALLING_ENABLED.get() && rest.as_ref().is_some_and(|s| s.count() == want) {
        let have = items_in(host, level, &stores);
        drills(|d| {
            if let Some(d) = d.get_mut(key) {
                d.stalled = true;
                d.full = Some(have);
            }
        });
    }
    rest
}

pub(crate) fn server_tick(host: &mut dyn ServerHost, dim: &str, level: LevelRef) {
    // Переполненные ждут, пока из хранилища что-нибудь не заберут (`startUnstalling`).
    let full: Vec<(Key, Vec<IVec3>, u64)> =
        drills(|d| d.iter().filter(|(k, d)| k.0 == dim && d.stalled).map(|(k, d)| (k.clone(), d.stores.clone(), d.full.unwrap_or(0))).collect());
    for (key, stores, had) in full {
        let have = items_in(host, level, &stores);
        drills(|d| {
            let Some(d) = d.get_mut(&key) else { return };
            if have < had {
                d.stalled = false;
                d.full = None;
                d.recovery = (crate::cfg::OFFROAD_BOREHEAD_BEARING_STALL_RECOVERY_TICKS.get() as u32) + 1;
            } else {
                d.full = Some(have);
            }
        });
    }
    let running: Vec<(IVec3, Vec<DVec3>)> = drills(|all| {
        all.retain(|k, d| {
            if k.0 != dim {
                return true;
            }
            d.alive = d.alive.saturating_sub(1);
            d.recovery = d.recovery.saturating_sub(1);
            d.biting = 0;
            d.alive > 0
        });
        all.iter().filter(|(k, d)| k.0 == dim && d.active() && d.shaft.abs() > 0.1).map(|(k, d)| (k.1, d.points.values().copied().collect())).collect()
    });
    let mut bites = BITES.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default();
    for (at, points) in running {
        let mut seen = HashSet::new();
        let mut biting = 0;
        for p in points {
            let (lo, hi) = ((p - crate::cfg::OFFROAD_BOREHEAD_BEARING_SEARCH_RADIUS.wide()).floor().as_ivec3(), (p + crate::cfg::OFFROAD_BOREHEAD_BEARING_SEARCH_RADIUS.wide()).floor().as_ivec3());
            for x in lo.x..=hi.x {
                for y in lo.y..=hi.y {
                    for z in lo.z..=hi.z {
                        let c = IVec3::new(x, y, z);
                        if !in_reach(p, c) || !seen.insert(c) {
                            continue;
                        }
                        let Some(b) = level.block_state(&*host, c.to_array()) else { continue };
                        let Some(s) = host.block_state_string(b) else { continue };
                        if actors::breakable(&*host, b, &s).is_none() || block_boxes(&*host, level, c).is_empty() {
                            continue;
                        }
                        biting += 1;
                        let bite = bites.entry((dim.to_owned(), c)).or_insert_with(|| Bite {
                            by: Vec::new(),
                            idle: 0,
                            progress: 0.0,
                            id: -(3_000_000 + NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)),
                        });
                        bite.idle = 0;
                        if !bite.by.contains(&at) {
                            bite.by.push(at);
                        }
                    }
                }
            }
        }
        drills(|d| {
            if let Some(d) = d.get_mut(&(dim.to_owned(), at)) {
                d.biting = biting;
            }
        });
    }
    let mut cells: Vec<IVec3> = bites.keys().filter(|k| k.0 == dim).map(|k| k.1).collect();
    cells.sort_by_key(|c| (c.y, c.x, c.z));
    let count = cells.len();
    let mut sounds = 0;
    for c in cells {
        let key = (dim.to_owned(), c);
        let Some(mut bite) = bites.remove(&key) else { continue };
        let before = bite.progress as i32;
        match gnaw(host, level, dim, c, &mut bite) {
            Gnawed::Broken => {}
            Gnawed::Stopped => {
                let _ = level.set_break_progress(host, bite.id, c.to_array(), -1);
            }
            Gnawed::Going => {
                let now = bite.progress as i32;
                if now != before {
                    let _ = level.set_break_progress(host, bite.id, c.to_array(), now);
                }
                if now > 0 {
                    crumbs(host, level, c, count, &mut sounds);
                }
                bites.insert(key, bite);
            }
        }
    }
    *BITES.lock().unwrap_or_else(|e| e.into_inner()) = Some(bites);
}

enum Gnawed {
    Going,
    Stopped,
    Broken,
}

fn gnaw(host: &mut dyn ServerHost, level: LevelRef, dim: &str, c: IVec3, bite: &mut Bite) -> Gnawed {
    let idle = bite.idle;
    bite.idle += 1;
    if idle > 20 {
        return Gnawed::Stopped;
    }
    drills(|d| bite.by.retain(|p| d.get(&(dim.to_owned(), *p)).is_some_and(Drill::active)));
    if bite.by.is_empty() {
        return Gnawed::Stopped;
    }
    let state = level.block_state(&*host, c.to_array());
    let Some((b, hard)) = state.and_then(|b| Some((b, actors::breakable(&*host, b, &host.block_state_string(b)?)?))) else { return Gnawed::Stopped };
    if bite.idle >= 5 {
        return Gnawed::Going;
    }
    let tagged = |t: &str| host.block_in_tag(b.block(), t) == Some(true);
    let multiplier = if tagged("offroad:borehead_super_effective") { 100.0 } else if tagged("offroad:borehead_effective") { 10.0 } else { 5.0 };
    let power = drills(|d| bite.by.iter().filter_map(|p| d.get(&(dim.to_owned(), *p))).map(|d| d.power(multiplier)).sum::<f32>()) / bite.by.len() as f32;
    bite.progress += if hard > 0.0 { power / hard } else { 10.0 };
    if bite.progress < 10.0 {
        return Gnawed::Going;
    }
    let _ = level.set_break_progress(host, bite.id, c.to_array(), -1);
    let first = (crate::fx::rand() * bite.by.len() as f64) as usize % bite.by.len();
    bite.by.rotate_left(first);
    if let Ok(Some(drops)) = level.destroy_block(host, c.to_array(), true, None, true) {
        for stack in drops {
            let mut rest = Some(stack);
            for p in &bite.by {
                let Some(s) = rest.take() else { break };
                let back = s.clone();
                let key = (dim.to_owned(), *p);
                rest = if drills(|d| d.contains_key(&key)) { deposit(host, level, &key, s) } else { Some(back) };
            }
            if let Some(s) = rest {
                let _ = level.pop_resource(host, c.to_array(), s);
            }
        }
    }
    Gnawed::Broken
}

/// `ClientBlockBreakingData.tick`: крошки снизу, искры сверху и редкие удары.
fn crumbs(host: &mut dyn ServerHost, level: LevelRef, c: IVec3, count: usize, sounds: &mut u32) {
    let air = |host: &dyn ServerHost, p: IVec3| transport::state_at(host, level, p) == "minecraft:air";
    let side = |v: f64| v + 0.5 + crate::fx::rand() - 0.5;
    if air(&*host, c + IVec3::NEG_Y) {
        if crate::fx::rand() > 0.8 {
            let s = transport::state_at(&*host, level, c);
            crate::fx::block_dust(host, level, DVec3::new(side(c.x as f64), c.y as f64, side(c.z as f64)), &s, 0.0, 0.0, 1);
        }
    } else if air(&*host, c + IVec3::Y)
        && crate::fx::rand() > 0.95
        && let Some(k) = CRIT.get()
    {
        let at = [side(c.x as f64), c.y as f64 + 1.2, side(c.z as f64)];
        let _ = level.send_particles(host, &mod_api::ParticleOptions::simple(k.clone()), None, at, [0.0; 3], 0.0, 1);
    }
    if *sounds < 4
        && crate::fx::rand() > 1.0 - 0.4 / count.max(1) as f64
        && let Some(s) = level.block_state(&*host, c.to_array()).and_then(|b| host.block_states().sound(b))
    {
        *sounds += 1;
        crate::sounds::play(host, level, &s.hit, (c.as_dvec3() + 0.5).to_array(), mod_api::SoundSource::Blocks, 0.4, 0.1);
    }
}

static CRIT: std::sync::OnceLock<mod_api::ParticleKey> = std::sync::OnceLock::new();

// ───────────────────────── хранилище через подшипник ─────────────────────────

/// Из подшипника предметы постройки можно только забирать.
struct Hold {
    dim: String,
    at: IVec3,
}

impl Hold {
    fn find(&self, host: &mut dyn ServerHost, index: usize) -> Option<(mod_api::Capability<dyn ResourceHandler<ItemResource>>, usize)> {
        let level = level_of(&*host, &self.dim)?;
        let mut i = index;
        for c in drills(|d| d.get(&(self.dim.clone(), self.at)).map(|d| d.stores.clone()))? {
            let Some(cap) = level.capability(host, &mod_api::ITEMS, c.to_array(), None) else { continue };
            let n = cap.size(host);
            if i < n {
                return Some((cap, i));
            }
            i -= n;
        }
        None
    }
}

impl ResourceHandler<ItemResource> for Hold {
    fn size(&self, host: &mut dyn ServerHost) -> usize {
        let Some(level) = level_of(&*host, &self.dim) else { return 0 };
        let stores = drills(|d| d.get(&(self.dim.clone(), self.at)).map(|d| d.stores.clone())).unwrap_or_default();
        stores.iter().filter_map(|c| level.capability(host, &mod_api::ITEMS, c.to_array(), None)).collect::<Vec<_>>().iter().map(|c| c.size(host)).sum()
    }
    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<ItemResource> {
        let (cap, i) = self.find(host, index)?;
        cap.resource(host, i)
    }
    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        self.find(host, index).map_or(0, |(cap, i)| cap.amount(host, i))
    }
    fn capacity(&self, host: &mut dyn ServerHost, index: usize, resource: &ItemResource) -> u32 {
        self.find(host, index).map_or(0, |(cap, i)| cap.capacity(host, i, resource))
    }
    fn insert(&self, _: &mut dyn ServerHost, _: &Transaction, _: usize, _: &ItemResource, _: u32) -> u32 {
        0
    }
    fn extract(&self, host: &mut dyn ServerHost, tx: &Transaction, index: usize, resource: &ItemResource, amount: u32) -> u32 {
        self.find(host, index).map_or(0, |(cap, i)| cap.extract(host, tx, i, resource, amount))
    }
}

// ───────────────────────── блоки ─────────────────────────

/// `DirectionalAxisKineticBlock.getRotationAxis`
fn shaft_axis(s: &State<'_>) -> Axis {
    let first = s.is("axis_along_first");
    match Axis::of(s.facing().unwrap_or(Direction::North)) {
        Axis::X => if first { Axis::Y } else { Axis::Z },
        Axis::Y => if first { Axis::X } else { Axis::Z },
        Axis::Z => if first { Axis::X } else { Axis::Y },
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let _ = CRIT.set(r.particle_key("minecraft:crit"));
    KineticBlock::new(ID).shape(|s| Shape::split(shaft_axis(s), -1.0)).stress_impact(IMPACT).define();
    let ty = r.block_entity_type(ID).blocks(&[ID]).build();
    attach(r, &ty);
    if let Err(e) = r.block_entity_part(&ty, Borehead) {
        eprintln!("physblock: borehead bearing not registered: {e:?}");
    }
    let key = r.block_key(ID);
    r.block_capability_before_game(&mod_api::ITEMS, &key, |host, side, _, _| {
        let hold = Hold { dim: side.level.dimension().id(&*host)?, at: IVec3::from_array(side.pos) };
        drills(|d| d.contains_key(&(hold.dim.clone(), hold.at))).then_some(Box::new(hold) as Box<dyn ResourceHandler<ItemResource>>)
    });
    bearings::register(ID, 0, turning);
    bearings::requires(ID, suits);
    bearings::idle_actors(ID);

    let ty = r.block_entity_type(WHEEL).blocks(&[WHEEL]).build();
    if let Err(e) = r.block_entity_part(&ty, WheelBlock) {
        eprintln!("physblock: rockcutting wheel not registered: {e:?}");
    }
    BlockRules::new().attached_to(|s, d| s.facing() != Some(d)).register(WHEEL);
    crate::api::contraptions::actor(WHEEL, Wheel);
    crate::api::wrench::allow(WHEEL);
    // `TireLike.ROCKCUTTING_WHEEL`
    crate::api::wheels::tire(WHEEL, 0.8, WHEEL_MODEL);
}

struct Borehead;

#[mod_api::horizon_part]
impl BlockPart for Borehead {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        mech::directional_axis(level, e).map(Some)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let c = e.click;
        if c.hand != Hand::Main || c.stack.is_some_and(|s| s.count() > 0) {
            return None;
        }
        let level = level_of(&*host, c.dimension.key().id())?;
        if net::block_of(&transport::state_at(&*host, level, IVec3::from_array(c.pos))) != ID {
            return None;
        }
        let player = host.player(c.player)?;
        if player.may_build(&*host) != Some(true) || player.entity().is_shift_key_down(&*host) == Some(true) {
            return None;
        }
        let who = player.uuid();
        bearings::toggle(&*host, c.pos, who);
        Some(InteractionResult::Success)
    }
}

fn int(c: &Compound, key: &str) -> i32 {
    match c.get(&key.into()) {
        Some(Tag::Int(v)) => *v,
        Some(Tag::Byte(v)) => i32::from(*v),
        _ => 0,
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Borehead {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        let key = (host.dimension().to_owned(), IVec3::from_array(e.pos));
        let (wheels, waits, slows) = drills(|d| d.get(&key).map_or((0, false, false), |d| (d.wheels, d.waits(), d.slow.is_some())));
        // `calculateStressApplied`: за каждое колесо.
        set_stress_impact(&*host, e.pos, const { crate::cfg::Stress::impact("borehead_bearing") }.get() * wheels.max(1) as f64);
        let nbt = &mut e.entity.nbt;
        let (old, live) = (run_of(nbt), drills(|d| d.get(&key).map(Drill::run)));
        let run = live.unwrap_or_else(|| {
            if old.is_empty() {
                return Vec::new();
            }
            saved(|s| {
                let w = s.entry(key.clone()).or_insert_with(|| (old.clone(), 0));
                w.1 += 1;
                if w.1 <= RUN_WAIT {
                    return old.clone();
                }
                s.remove(&key);
                Vec::new()
            })
        });
        if run != old {
            nbt.insert(RUN.into(), Tag::List(run.into_iter().map(|v| Tag::Float(v.to_bits())).collect()));
            *e.reply = mod_api::BlockEntityTickReply::Changed;
        }
        let now = [("Wheels", wheels as i32), (STALLED, i32::from(waits)), ("Slowing", i32::from(slows))];
        if now.iter().any(|(k, v)| int(nbt, k) != *v) {
            for (k, v) in now {
                nbt.insert(k.into(), Tag::Int(v));
            }
            *e.reply = mod_api::BlockEntityTickReply::Changed;
            host.block_entity_sync(e.pos);
        }
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut c = crate::exception::update_tag(&e.entity.nbt).unwrap_or_default();
        for k in ["Wheels", STALLED, "Slowing"] {
            c.insert(k.into(), Tag::Int(int(&e.entity.nbt, k)));
        }
        Some(c)
    }

    fn block_entity_client_ticks(&self, _: &dyn mod_api::ClientHost, e: &mut mod_api::BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_client_tick(&self, _: &mut dyn mod_api::ClientHost, e: &mut mod_api::BlockEntityClientTickEvent<'_>) {
        let key = net::client_key(IVec3::from_array(e.pos));
        let mut all = SPINS.lock().unwrap_or_else(|e| e.into_inner());
        if !net::bearing_running(key.0, key.1) {
            all.remove(&key);
            return;
        }
        let nbt = &e.entity.nbt;
        let (shaft, waits) = (client_speed(e.pos), int(nbt, STALLED) != 0);
        all.entry(key).or_default().tick(shaft, int(nbt, "Wheels") as usize, waits, int(nbt, "Slowing") != 0);
    }

    /// `BoreheadBearingRenderer`: верх подшипника поворачивается вместе с постройкой.
    fn block_entity_submit(&self, host: &dyn mod_api::ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let Some(f) = host.block_state_string(e.state).and_then(|s| State::new(&s).facing()) else { return };
        let (axis, dir) = net::axis_sign(vec_of(f));
        let mut around = [0.0; 3];
        around[axis] = 1.0;
        e.draw.push();
        e.draw.rotate_about(around, net::bearing_angle(0, IVec3::from_array(e.pos), axis, dir), [0.5; 3]);
        crate::api::draw::model_up(&mut *e.draw, net::BEARING_TOP, f);
        e.draw.pop();
    }
}

struct WheelBlock;

#[mod_api::horizon_part]
impl BlockPart for WheelBlock {
    /// `AbstractDirectionalAxisBlock.getStateForPlacement`
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        let c = &e.context;
        let look = mech::look_vec(c.yaw, 0.0);
        let along = match Axis::of(c.face) {
            Axis::X => false,
            Axis::Z => true,
            Axis::Y => look.z.abs() > look.x.abs(),
        };
        let (axis, sign) = net::axis_sign(vec_of(c.face));
        let s = plotsrv::with_prop(&level.state_string(e.state)?, "facing", mech::facing_name(axis, sign));
        level.block_state_id(&plotsrv::with_prop(&s, "axis_along_first", if along != c.sneaking { "true" } else { "false" })).map(Some)
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for WheelBlock {
    fn block_entity_render_bounding_box(&self, _: &dyn mod_api::ClientHost, e: &mut mod_api::BlockEntityRenderBoundingBoxEvent<'_>) {
        for i in 0..3 {
            e.bounds[i] = e.bounds[i].min(-1.0);
            e.bounds[i + 3] = e.bounds[i + 3].max(2.0);
        }
    }

    fn block_entity_submit(&self, host: &dyn mod_api::ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let Some(s) = host.block_state_string(e.state) else { return };
        let view = State::new(&s);
        let Some(f) = view.facing() else { return };
        let first = view.is("axis_along_first");
        let angle = wheel_angle(IVec3::from_array(e.pos), f, first, e.draw.partial());
        let half = [0.5; 3];
        e.draw.push();
        for (axis, deg) in facing_rotation(f) {
            e.draw.rotate_about(axis, deg, half);
        }
        if matches!(Axis::of(f), Axis::Y | Axis::Z) != first {
            e.draw.rotate_about([0.0, 0.0, 1.0], 90.0, half);
            e.draw.translate([0.625, 0.5, 0.0]);
        } else {
            e.draw.rotate_about([1.0, 0.0, 0.0], 90.0, half);
            e.draw.translate([0.0, 0.5, -0.625]);
        }
        e.draw.rotate_about([0.0, 1.0, 0.0], angle, half);
        crate::api::draw::model(&mut *e.draw, WHEEL_MODEL);
        e.draw.pop();
    }
}

/// `Direction.getRotation`: верх смотрит в сторону `f`.
fn facing_rotation(f: Direction) -> [([f32; 3], f32); 2] {
    let (x, z) = match f {
        Direction::Up => (0.0, 0.0),
        Direction::Down => (180.0, 0.0),
        Direction::North => (90.0, 180.0),
        Direction::South => (90.0, 0.0),
        Direction::West => (90.0, 90.0),
        Direction::East => (90.0, -90.0),
    };
    [([1.0, 0.0, 0.0], x), ([0.0, 0.0, 1.0], z)]
}

// ───────────────────────── вращение колёс на клиенте ─────────────────────────

/// Угол колёс одного подшипника: у одних сторона меняется вместе с его вращением, у других нет.
#[derive(Clone, Copy, Default)]
struct Spin {
    speed: f32,
    signed: [f32; 2],
    plain: [f32; 2],
}

impl Spin {
    fn tick(&mut self, shaft: f32, wheels: usize, waits: bool, slows: bool) {
        self.speed = spin_up(self.speed, shaft, wheels, waits);
        self.signed[0] = self.signed[1];
        self.plain[0] = self.plain[1];
        if shaft.abs() > 0.1 && !waits && !slows {
            // `chase(value + rotationSpeed * 8, 0.3, EXP)`
            let step = self.speed * 8.0 * 0.3;
            self.signed[1] += step;
            self.plain[1] += step.abs();
        }
        for a in [&mut self.signed, &mut self.plain] {
            if a[0].abs() > 3600.0 {
                let turns = (a[0] / 360.0).trunc() * 360.0;
                a[0] -= turns;
                a[1] -= turns;
            }
        }
    }
}

static SPINS: LazyLock<Mutex<HashMap<(u64, IVec3), Spin>>> = LazyLock::new(Default::default);

pub(crate) fn client_clear() {
    SPINS.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// `RockCuttingWheelActor.reverseRotation`
fn reversed(bearing: Axis, forward: bool, f: Direction, first: bool, p: IVec3) -> bool {
    let d = vec_of(f);
    if Axis::of(f) != bearing {
        return false;
    }
    let around = match Axis::of(f) {
        Axis::Y => if first { Axis::Z } else { Axis::X },
        _ if first == (d.x == 0) => Axis::Y,
        Axis::X => Axis::Z,
        Axis::Z => Axis::X,
    };
    match around {
        Axis::Z if p.z == 0 => if Axis::of(f) == Axis::X { (p.y > 0) == forward } else { (p.x > 0) != forward },
        Axis::Z => p.z <= 0,
        Axis::Y if p.y == 0 => if Axis::of(f) == Axis::Z { ((d.z > 0) == (p.x > 0)) != forward } else { ((d.x > 0) == (p.z > 0)) == forward },
        Axis::Y => (p.y > 0) != (d.x < 0 || d.z < 0),
        Axis::X if p.x == 0 => if Axis::of(f) == Axis::Y { ((d.y > 0) == (p.z > 0)) != forward } else { (p.y > 0) == forward },
        Axis::X => (p.x > 0) != (f == Direction::Down),
    }
}

fn wheel_angle(pos: IVec3, f: Direction, first: bool, partial: f32) -> f32 {
    if let Some((frame, p)) = crate::ponder::show::at(pos.to_array()) {
        let Some((at, facing)) = crate::ponder::looks::drill(&frame.stage).and_then(|(at, c)| Some((IVec3::from_array(at), vec_of(State::new(&c.state).facing()?)))) else { return 0.0 };
        let look = |i| crate::ponder::show::look(pos.to_array(), i).unwrap_or(0.0);
        let axis = [Axis::X, Axis::Y, Axis::Z][net::axis_sign(facing).0];
        let cell = IVec3::from_array(p) - at - facing;
        let (ahead, back) = (reversed(axis, true, f, first, cell), reversed(axis, false, f, first, cell));
        let angle = look(usize::from(ahead != back));
        return if ahead { -angle } else { angle };
    }
    let (body, cell) = net::client_key(pos);
    if body == 0 {
        return 0.0;
    }
    let Some((key, anchor, bearing)) = net::bearing_of(body) else { return 0.0 };
    let Some(spin) = SPINS.lock().unwrap_or_else(|e| e.into_inner()).get(&key).copied() else { return 0.0 };
    let axis = [Axis::X, Axis::Y, Axis::Z][net::axis_sign(bearing).0];
    let (ahead, back) = (reversed(axis, true, f, first, cell - anchor), reversed(axis, false, f, first, cell - anchor));
    let a = if ahead == back { spin.signed } else { spin.plain };
    let angle = a[0] + (a[1] - a[0]) * partial;
    if ahead { -angle } else { angle }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(x: i32, y: i32, z: i32, block: &str) -> Cell {
        Cell { offset: [x, y, z], state: block.to_owned(), sail: false }
    }

    #[test]
    fn symmetry_like_offroad() {
        let up = IVec3::Y;
        assert_eq!(symmetry(&[cell(0, 0, 0, "minecraft:chest")], up), 90.0);
        let pair = [cell(0, 0, 0, "a:a"), cell(1, 0, 0, "a:b"), cell(-1, 0, 0, "a:b")];
        assert_eq!(symmetry(&pair, up), 180.0);
        assert_eq!(symmetry(&pair[..2], up), 360.0);
    }

    #[test]
    fn a_saved_rundown_goes_on_where_it_was() {
        let mut slow = Slowdown::new(505.0, 30.0, 6.0, 180.0);
        for _ in 0..10 {
            slow.step();
        }
        let d = Drill { speed: 5.0, slow: Some(slow), ..Drill::default() };
        let (run, angle) = (d.run(), f64::from(slow.angle(0.0)));
        let mut again = Drill::default();
        again.resume(&run, angle);
        assert_eq!((again.speed, again.slow), (5.0, Some(slow)));
        let mut other = Drill::default();
        other.resume(&run, angle + 90.0);
        assert_eq!((other.speed, other.slow), (0.0, None));
        assert!(Drill { done: true, ..d }.run().is_empty());
    }

    #[test]
    fn slowdown_ends_at_symmetric_angle() {
        for (angle, speed, sym) in [(10.0, 4.8, 90.0), (-70.0, -4.8, 180.0), (123.0, 0.0, 360.0), (5.0, 1.2, 90.0)] {
            let mut s = Slowdown::new(1.0 + 3.5 * 144.0, angle, speed, sym);
            assert!((s.angle(0.0) - angle).abs() < 1e-3);
            let mut last = angle;
            let mut n = 0;
            while !s.step() {
                assert!((s.angle(0.0) - last).abs() < 40.0, "{angle} {speed} {sym}: рывок");
                last = s.angle(0.0);
                n += 1;
                assert!(n < 100);
            }
            assert_eq!(s.angle(0.0), s.stop);
            assert!((s.stop / sym).fract() == 0.0);
        }
    }

    #[test]
    fn heavy_heads_spin_up_slowly_to_a_quarter() {
        let mut v = 0.0;
        for _ in 0..2000 {
            v = spin_up(v, 64.0, 4, false);
        }
        assert!((v - 4.8).abs() < 1e-3);
        assert!(spin_up(0.0, 64.0, 40, false) < spin_up(0.0, 64.0, 4, false));
        assert_eq!(spin_up(0.04, 0.0, 4, false), 0.0);
    }

    #[test]
    fn reach_is_a_rounded_cube() {
        let at = DVec3::splat(0.5);
        assert!(in_reach(at, IVec3::X) && in_reach(at, IVec3::new(1, 1, 0)));
        assert!(in_reach(at, IVec3::ONE) && !in_reach(at, IVec3::X * 2));
    }

    #[test]
    fn assembly_needs_wheel_then_storage() {
        let s = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(suits(&s(&["minecraft:chest[facing=north]"])).unwrap_err().ends_with("wheels"));
        assert!(suits(&s(&["offroad:rockcutting_wheel[facing=up]"])).unwrap_err().ends_with("blocks"));
        assert_eq!(suits(&s(&["offroad:rockcutting_wheel[facing=up]", "minecraft:barrel[facing=up]"])), Ok(()));
    }
}
