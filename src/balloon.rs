//! Create Aeronautics (MIT, The Creators of Aeronautics): hot air balloons.
//! `Balloon`, `ServerBalloon`, `BalloonBuilder`, `BalloonMap`, `LiftingGasType`,
//! `BlockEntityLiftingGasProvider`, `HotAirBurnerBlock(Entity)`, `SteamVentBlock(Entity)`,
//! `EnvelopeBlock`, `EnvelopeEncasedShaftBlock`.
//!
//! A burner or vent looks straight up for an airtight ceiling. The air under that ceiling which
//! cannot escape upwards is the balloon: gas gathers there and lifts the body it belongs to.

use super::*;
use crate::api::{goggles, materials, values};
use crate::transport::state_at;
use kinetics::{block_of, prop};
use mod_api::{BlockEntityPart, BlockEntityTickReply, BlockPart, BlockState, ClipBlock, ClipFluid, Compound, InteractionResult, ParticleOptions, SoundPlay, SoundSource, Tag};
use rapier3d_f64::glamx::DMat3;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::OnceLock;

pub(crate) const BURNER: &str = "aeronautics:adjustable_burner";
pub(crate) const VENT: &str = "aeronautics:steam_vent";

/// `AeroBlockConfigs`: how far up an emitter looks and how much it can give, m³.
fn most(vent: bool) -> i32 {
    if vent { crate::cfg::AERO_STEAM_VENT_MAX_HOT_AIR.get() } else { crate::cfg::AERO_HOT_AIR_BURNER_MAX_HOT_AIR.get() }.max(5)
}

fn range(vent: bool) -> i32 {
    if vent { crate::cfg::AERO_STEAM_VENT_MAX_RANGE.get() } else { crate::cfg::AERO_HOT_AIR_BURNER_MAX_RANGE.get() }
}
/// `LiftingGasType`: filling time in ticks, and how much faster small changes go.
const FILLING: f64 = 180.0;
const ADJUST_FACTOR: f64 = 5.0;
const ADJUST_RANGE: f64 = 0.05;
/// A guard the original does not need: a flood this large counts as open air.
const LIMIT: usize = 400_000;

const DIAL: &str = "ScrollValue";
const HELD: &str = "PbHeld";
const INFO: &str = "PbBalloon";

const SIDES: [IVec3; 4] = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z];

// ───────────────────────── the shape of a balloon ─────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cell {
    Air,
    /// Lets gas through but holds none: any block that is not airtight.
    Solid,
    Airtight,
}

fn cell_of(state: &str) -> Cell {
    match block_of(state) {
        "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air" => Cell::Air,
        b if is_airtight(b) => Cell::Airtight,
        _ => Cell::Solid,
    }
}

pub(crate) fn is_envelope(block: &str) -> bool {
    block.strip_prefix("aeronautics:").is_some_and(|b| b.ends_with("_envelope") || b.ends_with("_envelope_encased_shaft"))
}

/// The block tag `aeronautics:airtight`.
pub(crate) fn is_airtight(block: &str) -> bool {
    is_envelope(block) || block.strip_prefix("minecraft:").is_some_and(|b| b.ends_with("_wool"))
}

/// Everything gas from `start` can reach going up and sideways; `None` if it gets out at `top`.
/// Cells of `known` are already proven tight.
fn closure(start: IVec3, top: i32, known: &HashSet<IVec3>, cell: &mut dyn FnMut(IVec3) -> Option<Cell>) -> Option<Vec<IVec3>> {
    let mut seen = HashSet::from([start]);
    let (mut out, mut stack) = (vec![], vec![start]);
    while let Some(p) = stack.pop() {
        if p.y >= top || seen.len() > LIMIT {
            return None;
        }
        out.push(p);
        // Up is taken first: open air is noticed at once.
        for d in SIDES.into_iter().chain([IVec3::Y]) {
            let q = p + d;
            if !known.contains(&q) && !seen.contains(&q) && (q.y >= top || cell(q)? != Cell::Airtight) {
                seen.insert(q);
                stack.push(q);
            }
        }
    }
    Some(out)
}

/// `BalloonBuilder.attemptBuildBalloon`: the tight space around `start`, and every lower cell from
/// which gas still cannot get out.
fn build(start: IVec3, top: i32, cell: &mut dyn FnMut(IVec3) -> Option<Cell>) -> Option<HashSet<IVec3>> {
    if start.y >= top || cell(start)? == Cell::Airtight {
        return None;
    }
    let mut volume: HashSet<IVec3> = closure(start, top, &HashSet::new(), cell)?.into_iter().collect();
    let mut below: Vec<IVec3> = volume.iter().map(|p| p - IVec3::Y).collect();
    let mut open: HashSet<IVec3> = HashSet::new();
    while let Some(p) = below.pop() {
        if volume.contains(&p) || open.contains(&p) || cell(p).is_none_or(|c| c == Cell::Airtight) {
            continue;
        }
        if let Some(more) = closure(p, top, &volume, cell) {
            below.extend(more.iter().map(|p| p - IVec3::Y));
            volume.extend(more);
            if volume.len() > LIMIT {
                return None;
            }
            continue;
        }
        // Whatever lies beside an open cell is open too.
        let mut stack = vec![p];
        while let Some(q) = stack.pop() {
            if open.insert(q) {
                stack.extend(SIDES.iter().map(|d| q + *d).filter(|n| volume.contains(&(n + IVec3::Y)) && !volume.contains(n) && cell(*n).is_some_and(|c| c != Cell::Airtight)));
            }
        }
    }
    Some(volume)
}

/// Sizes of a balloon that its lift depends on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Shape {
    capacity: f64,
    center: DVec3,
    /// Σ (r − center)(r − center)ᵀ.
    spread: DMat3,
}

fn measure(cells: &HashSet<IVec3>, cell: &mut dyn FnMut(IVec3) -> Option<Cell>) -> Shape {
    let n = cells.len().max(1) as f64;
    let center = cells.iter().map(|p| p.as_dvec3() + 0.5).sum::<DVec3>() / n;
    let mut s = Shape { capacity: 0.0, center, spread: DMat3::ZERO };
    for p in cells {
        let r = p.as_dvec3() + 0.5 - center;
        s.spread += DMat3::from_cols(r * r.x, r * r.y, r * r.z);
        s.capacity += f64::from(cell(*p) == Some(Cell::Air));
    }
    s
}

// ───────────────────────── gas ─────────────────────────

/// `LiftingGasData.tick`: how much gas moves this tick to bring `amount` to `goal`.
fn nudge(amount: f64, goal: f64, capacity: f64) -> f64 {
    let d = goal - amount;
    let x = d / (capacity.max(1.0) * ADJUST_RANGE);
    d / FILLING * (1.0 + ADJUST_FACTOR / (1.0 + 3.0 * x * x))
}

#[derive(Clone, Debug, Default)]
struct Balloon {
    /// `controllerPos`: the cell under the ceiling it was built from.
    controller: IVec3,
    cells: HashSet<IVec3>,
    shape: Shape,
    /// The top layer is open: the gas leaves and nothing more is taken.
    leaking: bool,
    amount: [f64; 2],
    goal: [f64; 2],
    change: [f64; 2],
    heaters: BTreeMap<[i32; 3], (usize, f64)>,
    /// Emitters that went out: they still save their share of the gas.
    keepers: BTreeSet<[i32; 3]>,
}

impl Balloon {
    fn tick(&mut self) {
        let mut wanted = [0.0; 2];
        if !self.leaking {
            for (gas, output) in self.heaters.values() {
                wanted[*gas] += output;
            }
        }
        let total: f64 = wanted.iter().sum();
        let scale = if total > 0.0 { (self.shape.capacity / total).min(1.0) } else { 0.0 };
        for gas in 0..2 {
            self.goal[gas] = wanted[gas] * scale;
            self.change[gas] = nudge(self.amount[gas], self.goal[gas], self.shape.capacity);
            self.amount[gas] = (self.amount[gas] + self.change[gas]).max(0.0);
        }
    }

    fn lift(&self) -> f64 {
        let strength = [crate::cfg::AERO_HOT_AIR_STRENGTH.wide(), crate::cfg::AERO_STEAM_STRENGTH.wide()];
        self.amount.iter().zip(strength).map(|(a, s)| a * s).sum()
    }

    fn spent(&self) -> bool {
        self.amount.iter().chain(&self.goal).all(|v| *v <= 0.05)
    }
}

/// What an emitter tells its dimension each tick.
#[derive(Clone, Copy, Debug)]
struct Report {
    gas: usize,
    output: f64,
    /// Gas it kept in its own data: from before the world was saved or the body assembled.
    held: [f64; 2],
    age: u32,
    /// Ticks left in which an emitter that is off may give back the gas it kept: only after it was loaded.
    back: u32,
}

const BACK: u32 = 100;

/// What a balloon tells its emitters.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Info {
    held: [f64; 2],
    volume: i32,
    filled: f64,
    goal: f64,
    lift: f64,
}

#[derive(Default)]
struct World {
    balloons: Vec<Balloon>,
    emitters: BTreeMap<[i32; 3], Report>,
    info: BTreeMap<[i32; 3], Info>,
    /// Where a block was replaced, and whether something airtight went away.
    changes: Vec<(IVec3, bool)>,
    gusts: Vec<Gust>,
}

/// `GustEntity`: hot air rushing out of a hole for six ticks and pushing the other way.
struct Gust {
    pos: IVec3,
    way: IVec3,
    age: i32,
}

static POOF: OnceLock<mod_api::ParticleKey> = OnceLock::new();

/// `shouldSpawnGust`: is there gas at this height, which it fills from the top?
fn gas_at(b: &Balloon, y: i32) -> bool {
    let (low, high) = b.cells.iter().fold((i32::MAX, i32::MIN), |(l, h), c| (l.min(c.y), h.max(c.y)));
    let filled = b.amount.iter().sum::<f64>() / b.shape.capacity.max(1.0);
    b.cells.len() > 0 && (f64::from(y - low) + 0.5) / f64::from(high - low + 1) > 1.0 - filled.clamp(0.0, 1.0)
}

/// `ServerBalloon.spawnGust`: every hole costs a share of each gas; without a full share of all of them nothing blows.
fn lose_to_gust(amount: &mut [f64; 2]) -> bool {
    let kinds = amount.iter().filter(|a| **a > 0.0).count();
    if kinds == 0 {
        return false;
    }
    let share = 1.0 / kinds as f64;
    let mut all = true;
    for a in amount.iter_mut().filter(|a| **a > 0.0) {
        all &= *a >= share;
        *a = if *a < share { 0.0 } else { *a - share };
    }
    all
}

fn blow(host: &mut dyn ServerHost, dim: &str, bodies: &mut crate::api::bodies::Bodies<'_>, gusts: &mut Vec<Gust>) {
    for g in gusts.iter_mut() {
        let (at, way) = ((g.pos.as_dvec3() + 0.5).to_array(), g.way.as_dvec3());
        let body = bodies.at_plot(g.pos.to_array());
        let (shown, out) = match body {
            Some(b) => match (bodies.to_world(b, at), bodies.direction(b, way.to_array())) {
                (Some(p), Some(d)) => (p, DVec3::from_array(d)),
                _ => continue,
            },
            None => (at, way),
        };
        if g.age == 0 {
            let _ = bodies.level.play_sound(host, "aeronautics:entity.gust", shown, SoundSource::Blocks, 0.65, 0.35);
            crate::gusts::tell(host, dim, g.pos, g.way, DVec3::from_array(shown));
            if let Some(k) = POOF.get() {
                let r = |n: f64| (rand() + rand() + rand() - 1.5) * 2.0 * n;
                for _ in 0..30 {
                    let from = DVec3::from_array(shown) - out + DVec3::new(rand() - 0.5, rand() - 0.5, rand() - 0.5) * 0.7;
                    let speed = out * (0.07 + rand() * 0.1) + DVec3::new(r(0.01), r(0.01), r(0.01));
                    let _ = bodies.level.send_particles(host, &ParticleOptions::simple(*k), None, from.to_array(), speed.to_array(), 1.0, 0);
                }
            }
        }
        if let Some(b) = body {
            bodies.push(b, (out * -3.0).to_array(), shown);
        }
        g.age += 1;
    }
    gusts.retain(|g| g.age <= 5);
}

static WORLDS: Mutex<BTreeMap<String, World>> = Mutex::new(BTreeMap::new());

fn worlds() -> std::sync::MutexGuard<'static, BTreeMap<String, World>> {
    WORLDS.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn clear_server() {
    worlds().clear();
}

/// A block was replaced: balloons touching it are looked at again on the next tick.
pub(crate) fn changed(dim: &str, pos: IVec3, old: &str, new: &str) {
    if cell_of(old) == cell_of(new) {
        return;
    }
    if let Some(w) = worlds().get_mut(dim)
        && !w.balloons.is_empty()
    {
        w.changes.push((pos, cell_of(old) == Cell::Airtight));
    }
}

fn server_tick(host: &mut dyn ServerHost, bodies: &mut crate::api::bodies::Bodies<'_>) {
    let dim = bodies.dimension.to_owned();
    let Some(mut w) = worlds().remove(&dim) else { return };
    let changes = std::mem::take(&mut w.changes);
    let level = bodies.level;
    let top = bodies.world.top_y as i32;
    {
        let host: &dyn Host = &*host;
        let mut kinds: HashMap<BlockState, Cell> = HashMap::new();
        let mut cell = |p: IVec3| -> Option<Cell> {
            let b = level.block_state(host, p.to_array())?;
            Some(*kinds.entry(b).or_insert_with(|| cell_of(&host.block_state_string(b).unwrap_or_default())))
        };
        w.emitters.retain(|_, r| {
            r.age += 1;
            r.age < 3
        });
        for b in &mut w.balloons {
            if changes.iter().any(|(c, _)| b.cells.contains(c) || SIDES.iter().chain(&[IVec3::Y, IVec3::NEG_Y]).any(|d| b.cells.contains(&(c + *d)))) {
                // `findGustDirections`: from the balloon through the hole, if nothing airtight is behind.
                let mut holes = vec![];
                for (c, _) in changes.iter().filter(|(c, opened)| *opened && gas_at(b, c.y)) {
                    let ways = SIDES.iter().chain(&[IVec3::Y, IVec3::NEG_Y]).copied();
                    holes.extend(ways.filter(|d| b.cells.contains(&(*c - *d)) && cell(*c + *d) != Some(Cell::Airtight)).map(|way| Gust { pos: *c + way, way, age: 0 }));
                }
                let before = b.shape.capacity;
                match build(b.controller, top, &mut cell) {
                    Some(cells) => (b.cells, b.leaking) = (cells, false),
                    None => b.leaking = true,
                }
                b.shape = measure(&b.cells, &mut cell);
                if b.leaking || b.shape.capacity < before {
                    w.gusts.extend(holes.into_iter().filter(|_| lose_to_gust(&mut b.amount)));
                }
            }
        }
        merge(&mut w.balloons);
        for (p, r) in &mut w.emitters {
            let pos = IVec3::from_array(*p);
            let home = w.balloons.iter().position(|b| b.heaters.contains_key(p));
            if r.output <= 0.0 {
                if let Some(b) = home.map(|i| &mut w.balloons[i]) {
                    b.heaters.remove(p);
                    b.keepers.insert(*p);
                }
                if home.is_some() || r.held == [0.0; 2] || w.balloons.iter().any(|b| b.keepers.contains(p)) {
                    r.back = 0;
                }
                if r.back == 0 {
                    continue;
                }
                r.back -= 1;
            } else {
                r.back = 0;
                // Lit again: the balloon still has the gas.
                for b in &mut w.balloons {
                    if b.keepers.remove(p) {
                        r.held = [0.0; 2];
                    }
                }
            }
            if let Some(i) = home {
                w.balloons[i].heaters.insert(*p, (r.gas, r.output));
            }
            // `lazyTick`: the ceiling is looked for every ten ticks.
            if home.is_some() && (level.game_time(host).unwrap_or(0) + i64::from(pos.x + pos.y + pos.z)) % 10 != 0 {
                continue;
            }
            let ceiling = look_up(host, level, pos, range(r.gas == 1));
            if let Some(i) = home {
                if ceiling.is_some_and(|c| w.balloons[i].cells.contains(&c)) || w.balloons[i].leaking {
                    continue;
                }
                w.balloons[i].heaters.remove(p);
                r.held = [0.0; 2];
            }
            let Some(start) = ceiling else { continue };
            let i = match w.balloons.iter().position(|b| b.cells.contains(&start)) {
                Some(i) => i,
                None => {
                    let Some(cells) = build(start, top, &mut cell) else { continue };
                    let shape = measure(&cells, &mut cell);
                    w.balloons.push(Balloon { controller: start, cells, shape, ..Balloon::default() });
                    w.balloons.len() - 1
                }
            };
            let b = &mut w.balloons[i];
            for gas in 0..2 {
                b.amount[gas] += r.held[gas];
            }
            if r.output > 0.0 {
                b.heaters.insert(*p, (r.gas, r.output));
            } else {
                b.keepers.insert(*p);
                r.back = 0;
            }
        }
        merge(&mut w.balloons);
    }
    blow(host, &dim, bodies, &mut w.gusts);
    w.info.clear();
    for b in &mut w.balloons {
        b.heaters.retain(|p, _| w.emitters.contains_key(p));
        b.keepers.retain(|p| w.emitters.contains_key(p));
        b.tick();
        push(b, bodies);
        let share = 1.0 / (b.heaters.len() + b.keepers.len()).max(1) as f64;
        for p in &b.keepers {
            w.info.insert(*p, Info { held: b.amount.map(|a| a * share), ..Info::default() });
        }
        for p in b.heaters.keys() {
            w.info.insert(*p, Info {
                held: b.amount.map(|a| a * share),
                volume: b.shape.capacity as i32,
                filled: b.amount.iter().sum(),
                goal: b.goal.iter().sum(),
                lift: b.lift(),
            });
        }
    }
    w.balloons.retain(|b| !(b.spent() && (b.heaters.is_empty() || b.leaking)));
    // `tickBalloonLogic` gives it every tick; once a second is as good.
    if level.game_time(&*host).unwrap_or(0) % 20 == 0 {
        for p in w.info.iter().filter(|(_, i)| i.filled > 1.0).map(|(p, _)| *p) {
            crate::simulated::awards::nearby(host, level, IVec3::from_array(p), "aeronautics:head_in_the_clouds", 10.0);
        }
    }
    worlds().insert(dim, w);
}

/// Balloons that grew into each other become one.
fn merge(all: &mut Vec<Balloon>) {
    let mut i = 0;
    while i < all.len() {
        let into = (0..all.len()).find(|&j| j != i && !all[j].leaking && !all[i].leaking && all[j].cells.contains(&all[i].controller));
        match into {
            Some(j) => {
                let b = std::mem::take(&mut all[i]);
                for gas in 0..2 {
                    all[j].amount[gas] += b.amount[gas];
                }
                all[j].heaters.extend(b.heaters);
                all[j].keepers.extend(b.keepers);
                all.swap_remove(i);
            }
            None => i += 1,
        }
    }
}

/// `getRaycastedPosition`: the cell under the airtight ceiling above an emitter.
fn look_up(host: &dyn Host, level: LevelRef, pos: IVec3, range: i32) -> Option<IVec3> {
    let from = pos.as_dvec3() + DVec3::new(0.5, 1.0, 0.5);
    let hit = level.clip(host, from.to_array(), (from + DVec3::Y * f64::from(range)).to_array(), ClipBlock::Collider, ClipFluid::None).filter(|h| !h.miss)?;
    is_airtight(block_of(&state_at(host, level, IVec3::from_array(hit.block)))).then(|| IVec3::from_array(hit.block) + crate::worldshaper::dir(hit.face))
}

/// Buoyancy: gas pulls against gravity at the centre of the balloon, a little stronger where the air
/// is denser, so a wide balloon rights itself.
fn push(b: &Balloon, bodies: &mut crate::api::bodies::Bodies<'_>) {
    let lift = b.lift();
    let Some(body) = (lift > 0.0).then(|| bodies.at_plot(b.controller.to_array())).flatten() else { return };
    let Some(center) = bodies.to_world(body, b.shape.center.to_array()) else { return };
    let pressure = bodies.air_pressure(center[1]);
    let gravity = bodies.gravity();
    if pressure < 1e-5 || gravity == 0.0 {
        return;
    }
    let gradient = (bodies.air_pressure(center[1] + 0.5) - bodies.air_pressure(center[1] - 0.5)) * DVec3::Y;
    // The gradient in the grid of the body.
    let axes = [DVec3::X, DVec3::Y, DVec3::Z].map(|a| bodies.direction(body, a.to_array()).map_or(a, DVec3::from_array));
    let local = DVec3::new(axes[0].dot(gradient), axes[1].dot(gradient), axes[2].dot(gradient));
    let shift = b.shape.spread * local / (b.shape.capacity.max(1.0) * pressure);
    let Some(at) = bodies.to_world(body, (b.shape.center + shift).to_array()) else { return };
    bodies.push_named(crate::physics::ForceGroup::BalloonLift, body, [0.0, gravity.abs() * lift * pressure * crate::api::bodies::TICK, 0.0], at);
}

// ───────────────────────── burner and vent ─────────────────────────

fn int(c: &Compound, key: &str) -> i32 {
    match c.get(&key.into()) {
        Some(Tag::Int(v)) => *v,
        _ => 0,
    }
}

pub(crate) fn numbers(c: &Compound, key: &str) -> Vec<f64> {
    match c.get(&key.into()) {
        Some(Tag::List(l)) => l.iter().filter_map(|t| if let Tag::Double(v) = t { Some(f64::from_bits(*v)) } else { None }).collect(),
        _ => vec![],
    }
}

pub(crate) fn list(v: &[f64]) -> Tag {
    Tag::List(v.iter().map(|x| Tag::Double(x.to_bits())).collect::<Vec<_>>().into())
}

fn dial(c: &Compound, max: i32) -> i32 {
    match c.get(&DIAL.into()) {
        Some(Tag::Int(v)) => (*v).clamp(5, max),
        _ => max,
    }
}

/// `HotAirBurnerBlockEntity.getGasOutput`, `SteamVentBlockEntity.getGasOutput`.
fn output(c: &Compound, vent: bool) -> f64 {
    let max = most(vent);
    let share = if vent { numbers(c, "Efficiency").first().copied().unwrap_or(0.0) } else { 1.0 };
    f64::from(dial(c, max)) * share * f64::from(int(c, "SignalStrength")) / 15.0
}

pub(crate) fn set(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, state: &str) {
    if let Some(id) = host.block_state_id(state) {
        let _ = level.set_block(host, pos.to_array(), id, mod_api::BlockUpdateFlags::CLIENTS | mod_api::BlockUpdateFlags::NEIGHBORS);
    }
}

fn rand() -> f64 {
    crate::fx::rand()
}

/// `SteamVentBlockEntity.searchSignalSync`: vents that touch on one tank share the strongest signal.
fn shared_signal(host: &dyn Host, level: LevelRef, pos: IVec3) -> i32 {
    let base = |p: IVec3| fluids::tank_base_at(host, level, p - IVec3::Y);
    let Some(tank) = base(pos) else { return 0 };
    let (mut seen, mut stack, mut best) = (HashSet::from([pos]), vec![pos], 0);
    while let Some(p) = stack.pop() {
        best = best.max(level.best_neighbor_signal(host, p.to_array()).unwrap_or(0));
        for d in SIDES {
            let q = p + d;
            if !seen.contains(&q) && block_of(&state_at(host, level, q)) == VENT && base(q) == Some(tank) {
                seen.insert(q);
                stack.push(q);
            }
        }
    }
    best
}

struct Emitter;

#[mod_api::horizon_part]
impl BlockEntityPart for Emitter {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = level_of(&*host, &dim) else { return };
        let pos = IVec3::from_array(e.pos);
        let state = state_at(&*host, level, pos);
        let vent = match block_of(&state) {
            BURNER => false,
            VENT => true,
            _ => return,
        };
        let nbt = &mut e.entity.nbt;
        let lazy = (level.game_time(&*host).unwrap_or(0) + i64::from(pos.x + pos.y + pos.z)) % 10 == 0;
        let mut dirty = false;

        let raw = level.best_neighbor_signal(&*host, e.pos).unwrap_or(0);
        let signal = if vent { shared_signal(&*host, level, pos) } else { raw };
        let before = int(nbt, "SignalStrength");
        if signal != before {
            nbt.insert("SignalStrength".into(), Tag::Int(signal));
            dirty = true;
            let r = rand() as f32;
            let sound = match (vent, before == 0, signal == 0) {
                (false, true, _) => Some(("minecraft:item.firecharge.use", 0.125 + r * 0.125, 0.75 - rand() as f32 * 0.25)),
                (false, _, true) => Some(("minecraft:block.fire.extinguish", 0.125 + r * 0.125, 1.1 - rand() as f32 * 0.2)),
                (true, true, _) => Some(("aeronautics:block.steam_vent.open", 0.25, 1.1 - r * 0.2)),
                (true, _, true) => Some(("aeronautics:block.steam_vent.close", 0.5, 0.7 - r * 0.2)),
                _ => None,
            };
            if let Some((id, volume, pitch)) = sound {
                crate::sounds::play(host, level, id, (pos.as_dvec3() + 0.5).to_array(), SoundSource::Blocks, volume, pitch);
            }
        }
        let on = if raw > 0 { "true" } else { "false" };
        if prop(&state, "powered").is_some_and(|p| p != on) {
            set(host, level, pos, &plotsrv::with_prop(&state, "powered", on));
        }
        if vent {
            let now = crate::api::heat::boiler_efficiency(&*host, level, (pos - IVec3::Y).to_array());
            if numbers(nbt, "Efficiency") != [now] {
                nbt.insert("Efficiency".into(), list(&[now]));
                dirty = true;
            }
        }
        let info = {
            let mut all = worlds();
            let w = all.entry(dim).or_default();
            let held = numbers(nbt, HELD);
            let held = [held.first().copied().unwrap_or(0.0), held.get(1).copied().unwrap_or(0.0)];
            let back = w.emitters.get(&e.pos).map_or(BACK, |r| r.back);
            w.emitters.insert(e.pos, Report { gas: usize::from(vent), output: output(nbt, vent), held, age: 0, back });
            // One that waits for its balloon to load keeps what it has saved.
            w.info.get(&e.pos).copied().unwrap_or(Info { held: if back > 0 { held } else { [0.0; 2] }, ..Info::default() })
        };
        if lazy || dirty {
            let told = [f64::from(info.volume), info.filled, info.goal, info.lift];
            if numbers(nbt, INFO) != told || numbers(nbt, HELD) != info.held {
                // Gas is forgotten only when the emitter is off: one that has not joined yet still holds it.
                if info.volume > 0 || signal == 0 {
                    nbt.insert(HELD.into(), list(&info.held));
                }
                nbt.insert(INFO.into(), list(&told));
                dirty = true;
            }
        }
        if !vent && signal > 0 {
            burn(host, level, pos, signal);
        }
        if dirty {
            *e.reply = BlockEntityTickReply::Changed;
            host.block_entity_sync(e.pos);
        }
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut c = Compound::new();
        for key in [DIAL, "SignalStrength", "Efficiency", INFO] {
            if let Some(t) = e.entity.nbt.get(&key.into()) {
                c.insert(key.into(), t.clone());
            }
        }
        Some(c)
    }

    fn block_entity_client_ticks(&self, _: &dyn ClientHost, e: &mut mod_api::BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_client_tick(&self, host: &mut dyn ClientHost, e: &mut mod_api::BlockEntityClientTickEvent<'_>) {
        let Some(level) = host.local_player().and_then(|p| p.entity().level(&*host)) else { return };
        let pos = IVec3::from_array(e.pos);
        let vent = block_of(&state_at(&*host, level, pos)) == VENT;
        let given = output(&e.entity.nbt, vent);
        let signal = int(&e.entity.nbt, "SignalStrength") as f32 / 15.0;
        looks(|m| m.entry(e.pos).or_default().tick(if vent && given <= 0.0 { 0.0 } else { signal }));
        show(&*host, level, pos, &numbers(&e.entity.nbt, INFO));
        let strength = looks(|m| m.get(&e.pos).map_or(0.0, |l| l.intensity.now));
        if given > 0.0 {
            let at = DVec3::from_array(crate::api::bodies::shown((pos.as_dvec3() + 0.5).to_array()));
            crate::aerosound::burns(if vent { "aeronautics:block.steam_vent.head" } else { "aeronautics:block.hot_air_burner.head" }, at, f64::from(strength));
        }
        if !vent {
            sparks(host, pos, signal, given);
            let soul = prop(&state_at(&*host, level, pos), "variant") == Some("soulful");
            if rand() < f64::from(strength) * 0.5 && let Some(k) = EMBERS.get() {
                let at = pos.as_dvec3() + DVec3::new(0.5 + (rand() - 0.5) * 0.5, 0.6, 0.5 + (rand() - 0.5) * 0.5);
                host.add_particle(&ParticleOptions::simple(k[usize::from(soul)]), crate::api::bodies::shown(at.to_array()), [f64::from(strength); 3]);
            }
        }
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let Some(level) = host.local_player().and_then(|p| p.entity().level(host)) else { return };
        let pos = IVec3::from_array(e.pos);
        let state = state_at(host, level, pos);
        let signal = int(&e.entity.nbt, "SignalStrength") as f32 / 15.0;
        let look = match crate::ponder::show::at(e.pos) {
            Some((f, p)) => {
                let eased = |i: usize| f.stage.cells.get(&p).map_or_else(Eased::default, |c| Eased { old: c.looks[i].0, now: c.looks[i].1 });
                Look { intensity: eased(0), time: eased(1), position: eased(2), fade: eased(3) }
            }
            None => looks(|m| m.get(&e.pos).copied()).unwrap_or_default(),
        };
        let draw = &mut *e.draw;
        let partial = draw.partial();
        let lamp = 0xFF00_0000 | crate::nixie::mix(0x560101, 0xCD0000, signal);
        if block_of(&state) == VENT {
            crate::api::draw::tinted(draw, "aeronautics:block/steam_vent/redstone", lamp);
            let alpha = (look.fade.at(partial) * 255.0) as u32;
            if alpha > 2 {
                let white = alpha.min(255) << 24 | 0xFF_FFFF;
                let light = draw.light();
                draw.set_light(0xF0F0);
                crate::api::draw::flat(draw, "aeronautics:block/steam_vent/steam_base", white);
                draw.push();
                draw.translate([0.0, (look.position.at(partial) - 1.0) / 3.0, 0.0]);
                crate::api::draw::flat(draw, "aeronautics:block/steam_vent/steam_jet", white);
                draw.pop();
                draw.set_light(light);
            }
        } else {
            crate::api::draw::tinted(draw, "aeronautics:block/adjustable_burner/redstone_indicator", lamp);
            if signal > 0.0 {
                let offset = ((pos.y + pos.z * 31) * 31 + pos.x) % 10;
                let time = look.time.at(partial) + offset as f32;
                flame(host, draw, pos, time, look.intensity.at(partial), prop(&state, "variant") == Some("soulful"));
            }
        }
        values::render(draw, e.pos);
    }
}

/// `HotAirBurnerBlockEntity.tick`: the flame hurts what stands in it.
fn burn(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, signal: i32) {
    let c = bodies_shown(&*host, pos);
    let (lo, hi) = (c + DVec3::new(-0.3125, -0.0625, -0.3125), c + DVec3::new(0.3125, 0.5625, 0.3125));
    for e in level.entities_in(&*host, lo.to_array(), hi.to_array()).unwrap_or_default() {
        if host.living(e).is_some() {
            let _ = crate::fx::hurt_typed(host, e, "minecraft:in_fire", "minecraft:generic", signal as f32 / 7.5, None, None);
        }
    }
}

/// The centre of a cell where it is in the world: a block of a body stands on a hidden plot.
fn bodies_shown(host: &dyn ServerHost, pos: IVec3) -> DVec3 {
    let c = pos.as_dvec3() + 0.5;
    if !plot::in_area(pos.x, pos.z) {
        return c;
    }
    let st = state();
    let found = st.worlds.get(host.dimension()).and_then(|w| {
        w.subs.iter().find_map(|(id, s)| {
            let base = s.plot.filter(|b| plot::slot_of(*b) == plot::slot_of(pos))?;
            Some(w.scene.pose(*id)?.to_world(c - base.as_dvec3()))
        })
    });
    found.unwrap_or(c)
}

#[mod_api::horizon_part]
impl BlockPart for Emitter {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let c = e.context;
        let pos = IVec3::new(c.pos.x, c.pos.y, c.pos.z);
        let mut s = level.state_string(e.state)?;
        if block_of(&s) == VENT {
            if !on_tank(level, pos) {
                return Some(None);
            }
            // Away from the player, towards them with Shift.
            let d = crate::nixie::horizontal_of(c.yaw) * if c.sneaking { -1 } else { 1 };
            s = plotsrv::with_prop(&s, "facing", crate::nixie::name_of(d));
            s = plotsrv::with_prop(&s, "waterlogged", if fluids::placed_in_water(level, pos) { "true" } else { "false" });
        }
        Some(level.block_state_id(&s))
    }

    /// `SteamVentBlock.canSurvive`: only on a fluid tank.
    fn can_survive(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::CanSurviveEvent) -> Option<bool> {
        (block_of(&level.state_string(e.state)?) == VENT).then(|| on_tank(level, IVec3::new(e.pos.x, e.pos.y, e.pos.z)))
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let c = e.click;
        let level = host.player(c.player)?.entity().level(&*host)?;
        let pos = IVec3::from_array(c.pos);
        let state = state_at(&*host, level, pos);
        let stack = c.stack?;
        let (variant, sound) = variant_of(&*host, block_of(&state), stack)?;
        if prop(&state, "variant") == Some(variant) {
            return None;
        }
        set(host, level, pos, &plotsrv::with_prop(&state, "variant", variant));
        crate::sounds::play(host, level, sound, (pos.as_dvec3() + 0.5).to_array(), SoundSource::Blocks, 1.0, 1.0);
        Some(InteractionResult::Success)
    }
}

fn on_tank(level: &dyn mod_api::LevelHost, pos: IVec3) -> bool {
    level.block_state((pos - IVec3::Y).to_array()).and_then(|b| level.state_string(b)).is_some_and(|s| fluids::is_tank(block_of(&s)))
}

/// `Variant.getConversionFromItem`.
fn variant_of(host: &dyn Host, block: &str, stack: &mod_api::ItemStack) -> Option<(&'static str, &'static str)> {
    let tagged = |t: &str| {
        let id = mod_api::Identifier::parse(t).ok();
        id.and_then(|id| host.tags().key(&id)).and_then(|t| host.tags().is_in_tag(stack.item(), t)).unwrap_or(false)
    };
    let id = stack.item().id(host).to_string();
    match block {
        BURNER if tagged("aeronautics:burner_fire") => Some(("fire", "minecraft:block.netherrack.place")),
        BURNER if matches!(&*id, "minecraft:soul_sand" | "minecraft:soul_soil") => Some(("soulful", "minecraft:block.soul_sand.place")),
        VENT if tagged("c:plates/gold") => Some(("gold", "minecraft:block.copper.place")),
        VENT if tagged("c:plates/iron") => Some(("iron", "minecraft:block.copper.place")),
        _ => None,
    }
}

/// Client: the click changes the metal or the fire, so nothing is placed.
pub(crate) fn takes_click(host: &dyn Host, state: &str, stack: &mod_api::ItemStack) -> bool {
    let block = block_of(state);
    if is_envelope(block) {
        return dye_of(&stack.item().id(host).to_string()).is_some_and(|c| recolored(state, c).is_some());
    }
    variant_of(host, block, stack).is_some_and(|(v, _)| prop(state, "variant") != Some(v))
}

// ───────────────────────── look ─────────────────────────

#[derive(Clone, Copy, Default)]
struct Eased {
    old: f32,
    now: f32,
}

impl Eased {
    fn chase(&mut self, goal: f32, speed: f32) {
        self.old = self.now;
        self.now += (goal - self.now) * speed;
        if (goal - self.now).abs() < 1.0 / 512.0 {
            self.now = goal;
        }
    }

    fn at(&self, partial: f32) -> f32 {
        self.old + (self.now - self.old) * partial
    }
}

/// `GasEmitterRenderHandler` with the burner's own clock.
#[derive(Clone, Copy, Default)]
struct Look {
    intensity: Eased,
    time: Eased,
    position: Eased,
    fade: Eased,
}

impl Look {
    fn tick(&mut self, signal: f32) {
        self.intensity.chase(signal, 0.1);
        self.time.old = self.time.now;
        self.time.now += 0.05 * (1.0 + self.intensity.now * self.intensity.now * 1.8);
        self.position.chase(signal, 0.2);
        self.fade.chase(if signal > 0.0 || self.position.now > 0.5 { 1.0 } else { 0.0 }, 0.2);
    }
}

/// `ClientBalloon`: the balloon over an emitter, worked out again when its size changes, and now and then.
fn show(host: &dyn Host, level: LevelRef, pos: IVec3, told: &[f64]) {
    let (capacity, filled) = (told.first().copied().unwrap_or(0.0), told.get(1).copied().unwrap_or(0.0));
    let known = crate::hotair::regions(|m| {
        if capacity <= 0.0 || filled <= 0.05 {
            m.remove(&pos.to_array());
            return true;
        }
        let Some(r) = m.get_mut(&pos.to_array()) else { return false };
        r.age += 1;
        r.silent = 0;
        // `getClientPredictedVolume`: what the server says every half second, reached smoothly.
        r.filled += (filled - r.filled) * 0.1;
        r.capacity == capacity && r.age < 200
    });
    if known || !crate::hotair::search_now() {
        return;
    }
    let reach = range(block_of(&state_at(host, level, pos)) == VENT);
    let Some(start) = look_up(host, level, pos, reach) else { return };
    let mut cell = |p: IVec3| Some(cell_of(&host.block_state_string(level.block_state(host, p.to_array())?)?));
    let Some(cells) = build(start, start.y + reach, &mut cell) else { return };
    let mut r = crate::hotair::Region::new(cells, capacity, &mut |p| cell(p) == Some(Cell::Airtight));
    crate::hotair::regions(|m| {
        r.filled = m.get(&pos.to_array()).map_or(filled, |o| o.filled);
        m.insert(pos.to_array(), r);
    });
}

static LOOKS: Mutex<BTreeMap<[i32; 3], Look>> = Mutex::new(BTreeMap::new());

fn looks<T>(f: impl FnOnce(&mut BTreeMap<[i32; 3], Look>) -> T) -> T {
    f(&mut LOOKS.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(crate) fn clear_client() {
    looks(BTreeMap::clear);
    crate::hotair::regions(BTreeMap::clear);
    crate::gusts::clear();
    *PALETTE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

static KEYS: OnceLock<[mod_api::ParticleKey; 2]> = OnceLock::new();
static EMBERS: OnceLock<[mod_api::ParticleKey; 2]> = OnceLock::new();

/// Smoke, crackle and lava sparks of `HotAirBurnerBlockEntity.tick`.
fn sparks(host: &mut dyn ClientHost, pos: IVec3, signal: f32, given: f64) {
    let Some([smoke, lava]) = KEYS.get() else { return };
    let chance = 0.4 * (given / f64::from(most(false))).sqrt();
    let shown = |p: DVec3| crate::api::bodies::shown(p.to_array());
    let side = || if rand() < 0.5 { 1.0 } else { -1.0 };
    let base = pos.as_dvec3();
    if chance > rand() {
        let at = base + DVec3::new(0.5 + rand() / 5.0 * side(), (rand() + rand()) * 0.5 + 0.56, 0.5 + rand() / 5.0 * side());
        host.add_particle(&ParticleOptions::simple(*smoke), shown(at), [0.0, f64::from(signal * signal) * 0.3, 0.0]);
    }
    if signal > 0.0 && rand() < 0.05 {
        let play = SoundPlay::at("minecraft:block.campfire.crackle", SoundSource::Blocks, shown(base + 0.5))
            .with_volume(0.25 + rand() as f32 * 0.25)
            .with_pitch(rand() as f32 * 0.7 + 0.6);
        let _ = host.play_local_sound(&play, 0);
    }
    if chance / 5.0 > rand() {
        host.add_particle(&ParticleOptions::simple(*lava), shown(base + 0.5), [rand() / 2.0, 5.0e-5, rand() / 2.0]);
    }
}

/// `fire_palette.png`: rows of colours, read from the original file when first needed.
static PALETTE: Mutex<Option<Vec<Vec<[f32; 3]>>>> = Mutex::new(None);

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let (x, y, z) = (i32::from(a), i32::from(b), i32::from(c));
    let p = x + y - z;
    let (pa, pb, pc) = ((p - x).abs(), (p - y).abs(), (p - z).abs());
    if pa <= pb && pa <= pc { a } else if pb <= pc { b } else { c }
}

/// Rows of colours of a small picture.
fn pixels(png: &[u8]) -> Option<Vec<Vec<[f32; 3]>>> {
    let (w, _, rgba) = rgba(png)?;
    Some(rgba.chunks_exact(w * 4).map(|row| row.chunks_exact(4).map(|p| [p[0], p[1], p[2]].map(|v| f32::from(v) / 255.0)).collect()).collect())
}

/// Width, height and RGBA bytes of a small PNG: 8 bits a channel, or a palette.
pub(crate) fn rgba(png: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    use std::io::Read;
    let (mut at, mut data, mut head) = (8, vec![], None);
    let (mut palette, mut clear) = (vec![], vec![]);
    while let Some(size) = png.get(at..at + 4) {
        let n = u32::from_be_bytes(size.try_into().ok()?) as usize;
        let body = png.get(at + 8..at + 8 + n)?;
        match png.get(at + 4..at + 8)? {
            b"IHDR" => {
                let size = |i: usize| u32::from_be_bytes([body[i], body[i + 1], body[i + 2], body[i + 3]]) as usize;
                if body[12] != 0 {
                    return None;
                }
                let (bits, kind) = (usize::from(body[8]), body[9]);
                let channels = match (bits, kind) {
                    (8, 0) => 1,
                    (8, 2) => 3,
                    (1 | 2 | 4 | 8, 3) => 1,
                    (8, 4) => 2,
                    (8, 6) => 4,
                    _ => return None,
                };
                head = Some((size(0), size(4), channels, bits, kind));
            }
            b"IDAT" => data.extend_from_slice(body),
            b"PLTE" => palette = body.to_vec(),
            b"tRNS" => clear = body.to_vec(),
            _ => {}
        }
        at += 12 + n;
    }
    let (w, h, step, bits, kind) = head.filter(|(w, h, ..)| (1..=512).contains(w) && (1..=512).contains(h))?;
    let wide = (w * step * bits).div_ceil(8);
    let mut raw = vec![];
    flate2::read::ZlibDecoder::new(&*data).take(((wide + 1) * h) as u64).read_to_end(&mut raw).ok()?;
    let mut last = vec![0u8; wide];
    let mut out = vec![];
    for line in raw.chunks_exact(wide + 1) {
        let mut row = line[1..].to_vec();
        for i in 0..row.len() {
            let left = if i >= step { row[i - step] } else { 0 };
            let corner = if i >= step { last[i - step] } else { 0 };
            row[i] = row[i].wrapping_add(match line[0] {
                1 => left,
                2 => last[i],
                3 => ((u16::from(left) + u16::from(last[i])) / 2) as u8,
                4 => paeth(left, last[i], corner),
                _ => 0,
            });
        }
        for x in 0..w {
            let p = &row[(x * step * bits / 8)..];
            out.extend(match kind {
                0 => [p[0], p[0], p[0], 255],
                2 => [p[0], p[1], p[2], 255],
                3 => {
                    let i = usize::from(p[0] >> (8 - bits - x * bits % 8) & (0xFF_u8 >> (8 - bits)));
                    let c = palette.get(i * 3..i * 3 + 3)?;
                    [c[0], c[1], c[2], clear.get(i).copied().unwrap_or(255)]
                }
                4 => [p[0], p[0], p[0], p[1]],
                _ => [p[0], p[1], p[2], p[3]],
            });
        }
        last = row;
    }
    (out.len() == w * h * 4).then_some((w, h, out))
}

/// A colour of the palette, blended between texels.
fn sample(row: &[[f32; 3]], x: f32) -> u32 {
    let t = (x * row.len() as f32 - 0.5).clamp(0.0, row.len() as f32 - 1.0);
    let (i, f) = (t.floor() as usize, t.fract());
    let (a, b) = (row[i], row[(i + 1).min(row.len() - 1)]);
    (0..3).fold(0, |c, k| c << 8 | ((a[k] + (b[k] - a[k]) * f) * 255.0).round() as u32)
}

/// Smooth noise from 0 to 1 over a grid of random corners.
fn noise(x: f32, y: f32) -> f32 {
    let corner = |x: i32, y: i32| {
        let mut n = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
        n = (n ^ n >> 15).wrapping_mul(0x2C1B_3C6D);
        ((n ^ n >> 13) & 0xFFFF) as f32 / 65535.0
    };
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let (u, v) = (ease(x - x.floor()), ease(y - y.floor()));
    let row = |j: i32| corner(ix, j) + (corner(ix + 1, j) - corner(ix, j)) * u;
    row(iy) + (row(iy + 1) - row(iy)) * v
}

/// Our own flame, a picture of 32 by 32 pixels (x from the left, y from below): a drop that sways, with
/// noise rising through it that eats into it towards the tip. How deep inside the pixel lies, from 0 at
/// the rim to 1; `None` where there is no flame.
fn heat_at(px: i32, py: i32, time: f32, intensity: f32) -> Option<f32> {
    let tall = 0.6 + 0.35 * intensity;
    let (x, y) = ((px as f32 - 16.0) / 16.0, (py as f32 + 0.5) / 32.0 / tall);
    if y >= 1.0 {
        return None;
    }
    let sway = (time * 2.3 + y * 4.0).sin() * 0.09 * y;
    let half = 0.46 * (y * 7.0).min(1.0).sqrt() * (1.0 - y).powf(0.65);
    let body = 1.0 - (x - sway).abs() / half.max(0.01);
    let rising = noise(x * 5.0 + 40.0, y * 4.5 - time * 2.8) * 0.65 + noise(x * 11.0, y * 9.0 - time * 4.1) * 0.35;
    let deep = body - rising * y * (1.9 - 0.6 * intensity);
    (deep > 0.0).then(|| (deep * (1.15 - 0.5 * y)).min(1.0))
}

/// `HotAirBurnerRenderer.renderFlame`: a picture two blocks wide that turns to the viewer.
fn flame(host: &dyn ClientHost, draw: &mut dyn mod_api::BlockEntityDrawContext, pos: IVec3, time: f32, intensity: f32, soul: bool) {
    let mut palette = PALETTE.lock().unwrap_or_else(|e| e.into_inner());
    if palette.is_none() {
        let id = mod_api::Identifier::parse("aeronautics:textures/effects/fire_palette.png").ok();
        *palette = Some(id.and_then(|id| host.resource(mod_api::PackType::ClientResources, &id)).and_then(|b| pixels(&b)).unwrap_or_default());
    }
    let Some(row) = palette.as_ref().and_then(|p| p.get(if soul { p.len() * 3 / 4 } else { p.len() / 4 })).filter(|r| !r.is_empty()) else { return };
    let shown = |p: DVec3| DVec3::from_array(crate::api::bodies::shown(p.to_array()));
    let middle = pos.as_dvec3() + 0.5;
    let at = shown(middle);
    let away = crate::ponder::show::frame().map_or_else(|| DVec3::from_array(crate::look::camera().0) - at, |f| DVec3::from_array(f.toward()));
    let (dx, dz) = (away.dot(shown(middle + DVec3::X) - at), away.dot(shown(middle + DVec3::Z) - at));
    let far = (dx * dx + dz * dz).sqrt().max(1e-6);
    // The way to the right as the viewer sees it.
    let (rx, rz) = ((dz / far) as f32, (-dx / far) as f32);
    draw.unlit(true);
    let corner = |px: f32, py: f32| {
        let x = (px / 16.0 - 1.0).clamp(-1.0, 1.0);
        [0.5 + rx * x, 0.35 + py / 16.0, 0.5 + rz * x]
    };
    for py in 0..32 {
        let color = |px: i32| heat_at(px, py, time, intensity).map(|h| sample(row, h.sqrt() * (0.3 + 0.55 * intensity)));
        let mut px = 0;
        while px <= 32 {
            let c = color(px);
            let from = px;
            px += 1;
            while px <= 32 && color(px) == c {
                px += 1;
            }
            if let Some(c) = c {
                let (a, b) = (from as f32 - 0.5, px as f32 - 0.5);
                let (low, high) = (py as f32, py as f32 + 1.0);
                draw.quad("physblock:ponder/outline_white", [corner(a, high), corner(a, low), corner(b, low), corner(b, high)], [4.0, 4.0, 12.0, 12.0], c);
            }
        }
    }
    draw.unlit(false);
}

// ───────────────────────── goggles ─────────────────────────

fn text(host: &dyn ClientHost, key: &str, args: &[&str]) -> String {
    let mut s = host.translate(&format!("aeronautics.{key}")).unwrap_or_else(|| key.to_owned());
    for a in args {
        s = s.replacen("%s", a, 1);
    }
    s
}

/// `barComponent`: what is filled, where it is heading (gold) and the rest.
fn bar(now: i32, goal: i32, size: i32) -> Vec<(String, u32)> {
    const FULL: u32 = 0xFF00_AAAA;
    let bars = |n: i32, c: u32| ("|".repeat(n.max(0) as usize), c);
    let first = now.min(goal - 1);
    let over = (now - goal).max(0);
    vec![
        bars(first, FULL),
        bars(goal - first - 1, goggles::DARK_GRAY),
        bars(i32::from(goal != 0), goggles::GOLD),
        bars(over, FULL),
        bars(size - goal - over, goggles::DARK_GRAY),
    ]
}

fn tooltip(host: &dyn ClientHost, target: &goggles::Target<'_>, tip: &mut goggles::Tooltip<'_>) {
    use goggles::{AQUA, GRAY, RED};
    let Some(nbt) = target.data(host) else { return };
    let vent = target.state.id() == VENT;
    let given = output(&nbt, vent);
    if given <= 0.0 {
        return;
    }
    let name = host.translate(if vent { "block.aeronautics.steam_vent" } else { "block.aeronautics.adjustable_burner" }).unwrap_or_default();
    tip.title(format!("{name}:"));
    let told = numbers(&nbt, INFO);
    let [volume, filled, goal, lift] = told[..] else { return };
    if volume <= 0.0 {
        tip.value(text(host, "lifting_gas.no_suitable_balloon", &[]), RED);
        return;
    }
    // A line whose `%s` is written in another colour.
    let split = |key: &str, first: &[&str], value: Vec<(String, u32)>| {
        let line = text(host, key, first);
        let (a, b) = line.split_once("%s").map(|(a, b)| (a.to_owned(), b.to_owned())).unwrap_or((line, String::new()));
        let mut out = vec![(a, GRAY)];
        out.extend(value);
        out.push((b, GRAY));
        out
    };
    let cubic = |v: String| vec![(text(host, "unit.meter_cubed", &[&v]), AQUA)];
    let gas = text(host, if vent { "lifting_gas.steam" } else { "generic.hot_air" }, &[]);
    tip.spans(2, split("lifting_gas.gas_output", &[&gas], cubic(format!("{given:.2}"))));
    tip.blank();
    tip.spans(1, vec![(text(host, "lifting_gas.balloon", &[]), goggles::WHITE)]);
    let part = |v: f64| (30.0 * v / volume).ceil() as i32;
    tip.spans(2, split("lifting_gas.fill", &[], bar(part(filled).clamp(0, 30), part(goal), 30)));
    let pressure = target.pos.map_or(1.0, |p| crate::api::bodies::air_pressure(crate::api::bodies::shown(p.map(f64::from))[1], 320.0));
    tip.spans(2, split("lifting_gas.total_lift", &[], vec![(text(host, "unit.kpg", &[&format!("{:.2}", lift * pressure)]), AQUA)]));
    tip.spans(2, split("lifting_gas.balloon_volume", &[], cubic(format!("{volume:.0}"))));
}

/// `GasDisplaySource.barComponent`.
fn display_bar(filled: i32, goal: i32) -> String {
    let full = filled.min(goal - 1);
    let part = |n: i32, c: &str, color: &str| format!("{{\"text\":\"{}\",\"color\":\"{color}\"}}", c.repeat(n.max(0) as usize));
    format!("{{\"text\":\"\",\"extra\":[{},{}]}}", part(full, "█", "dark_aqua"), part(goal - full - 1, "▒", "dark_gray"))
}

/// `GasDisplaySource`.
fn display_source() {
    const SHOWN: &[&str] = &["aeronautics.display_source.lifting_gas.volume", "aeronautics.display_source.lifting_gas.total_lift"];
    for id in [BURNER, VENT] {
        crate::api::display::choice(id, "aeronautics.display_source.lifting_gas.data", "GasDataSelection", SHOWN, |host, level, pos, i| {
            let told = numbers(&host.block_entity(level, pos)?.data(&*host)?, INFO);
            let [volume, filled, goal, lift] = told[..] else { return Some("No Balloon above".into()) };
            if volume <= 0.0 {
                return Some("No Balloon above".into());
            }
            let part = |v: f64| (15.0 * v / volume).ceil() as i32;
            Some(if i == 0 { display_bar(part(filled).clamp(0, 15), part(goal)) } else { crate::simulated::sensors::number(lift) })
        });
    }
}

// ───────────────────────── envelope ─────────────────────────

const COLORS: [&str; 16] = [
    "white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black",
];

fn dye_of(item: &str) -> Option<&str> {
    item.strip_prefix("minecraft:")?.strip_suffix("_dye").filter(|c| COLORS.contains(c))
}

/// The same block in another colour; `None` if it is no envelope or already has it.
fn recolored(state: &str, color: &str) -> Option<String> {
    let block = block_of(state);
    let kind = if block.ends_with("_encased_shaft") { "_envelope_encased_shaft" } else { "_envelope" };
    let old = block.strip_prefix("aeronautics:")?.strip_suffix(kind)?;
    (old != color).then(|| format!("aeronautics:{color}{kind}{}", &state[block.len()..]))
}

/// `EnvelopeBlock`: blocks a colour spreads to, by faces and edges.
fn around() -> impl Iterator<Item = IVec3> {
    (0..27).map(|i| IVec3::new(i % 3 - 1, i / 3 % 3 - 1, i / 9 - 1)).filter(|d| (1..=2).contains(&d.abs().element_sum()))
}

struct Envelope;

#[mod_api::horizon_part]
impl BlockPart for Envelope {
    /// A dye colours the block; used again on the same colour it spreads to its neighbours.
    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let c = e.click;
        let id = c.stack?.item().id(&*host).to_string();
        let color = dye_of(&id)?;
        let level = host.player(c.player)?.entity().level(&*host)?;
        let pos = IVec3::from_array(c.pos);
        let mut painted = vec![];
        if let Some(new) = recolored(&state_at(&*host, level, pos), color) {
            painted.push((pos, new));
        } else {
            let mut seen = HashSet::from([pos]);
            let mut queue = std::collections::VecDeque::from([pos]);
            while let Some(p) = queue.pop_front() {
                for q in around().map(|d| p + d) {
                    if painted.len() >= 125 || !seen.insert(q) {
                        continue;
                    }
                    if let Some(new) = recolored(&state_at(&*host, level, q), color) {
                        painted.push((q, new));
                        queue.push_back(q);
                    }
                }
            }
        }
        if painted.is_empty() {
            return None;
        }
        for (p, s) in painted {
            set(host, level, p, &s);
        }
        let _ = level.play_sound(host, "minecraft:item.dye.use", (pos.as_dvec3() + 0.5).to_array(), SoundSource::Blocks, 1.0, 1.1 - rand() as f32 * 0.2);
        Some(InteractionResult::Success)
    }

    fn fall_on(&self, _: &mut dyn mod_api::LevelRandomHost, e: &mut mod_api::FallOnEvent<'_>) {
        e.damage = 0.0;
    }

    fn bounce_restitution(&self, _: mod_api::LevelSide, e: &mut mod_api::BounceRestitutionEvent<'_>) {
        e.factor = 0.65;
    }

    fn sound_type(&self, _: &dyn mod_api::LoopContext, e: &mut mod_api::SoundTypeEvent<'_>) {
        *e.sound = mod_api::BlockSoundType {
            volume: 1.0,
            pitch: 1.0,
            break_sound: "aeronautics:block.envelope.break".into(),
            step: "minecraft:block.wool.step".into(),
            place: "aeronautics:block.envelope.place".into(),
            hit: "aeronautics:block.envelope.hit".into(),
            fall: "minecraft:block.wool.fall".into(),
        };
    }
}

// ───────────────────────── registration ─────────────────────────

/// `ValueBoxTransform.Sided`: a box on each of the four sides.
fn side_slot(face: [i32; 3], out: f64, down: f64) -> Option<([i32; 3], [f64; 3])> {
    (face[1] == 0).then(|| {
        let f = DVec3::new(face[0] as f64, 0.0, face[2] as f64);
        (face, (DVec3::new(0.5, 0.5 - down, 0.5) + f * out).to_array())
    })
}

pub(crate) fn register(r: &mut dyn Registrar) {
    display_source();
    let _ = POOF.set(r.particle_key("physblock:air_poof"));
    let _ = EMBERS.set(["physblock:ember", "physblock:soul_ember"].map(|k| r.particle_key(k)));
    let _ = KEYS.set(["minecraft:large_smoke", "minecraft:lava"].map(|k| r.particle_key(k)));
    for m in ["adjustable_burner/redstone_indicator", "steam_vent/redstone", "steam_vent/steam_base", "steam_vent/steam_jet"] {
        crate::api::draw::load_model(&format!("aeronautics:block/{m}"));
    }
    for (id, max, step) in [(BURNER, crate::cfg::AERO_HOT_AIR_BURNER_MAX_HOT_AIR, 5), (VENT, crate::cfg::AERO_STEAM_VENT_MAX_HOT_AIR, 50)] {
        let ty = r.block_entity_type(id).blocks(&[id]).build();
        if let Err(e) = r.block_entity_part(&ty, Emitter) {
            eprintln!("physblock: {id}: {e:?}");
        }
        let vent = id == VENT;
        values::Amount {
            key: DIAL,
            side_key: None,
            title: "aeronautics.scroll_option.hot_air_amount",
            row: "aeronautics.generic.hot_air",
            above: None,
            format: "aeronautics.unit.meter_cubed",
            min: 5,
            max: values::Limit::Set(max),
            step,
            default: i32::MAX,
            clipboard: "Hot Air",
            slot: if vent { |_, face, _| side_slot(face, 5.75 / 16.0, 3.0 / 16.0) } else { |_, face, _| side_slot(face, 7.75 / 16.0, 3.0 / 16.0) },
        }
        .register(id);
        goggles::info(id, tooltip);
        crate::api::wrench::allow(id);
    }
    crate::api::heat::steam_consumer(VENT);

    let floats = materials::Material::weight(0.25).air_drag(0.33);
    for c in COLORS {
        let (plain, shaft) = (format!("aeronautics:{c}_envelope"), format!("aeronautics:{c}_envelope_encased_shaft"));
        for id in [&plain, &shaft] {
            materials::set(id, floats.restitution(0.5));
            let key = r.block_key(id);
            r.block_part(key, Envelope);
        }
        materials::set(&format!("minecraft:{c}_wool"), floats);
        crate::api::encasing::shaft(&plain, &shaft, Some(&plain));
        crate::api::kinetics::KineticBlock::new(&shaft).register(r);
    }
    crate::api::bodies::on_tick(server_tick);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bell of envelope: a roof of 5 × 5 at y = 10 with walls down to `low`, air inside.
    fn bell(low: i32) -> impl FnMut(IVec3) -> Option<Cell> {
        move |p: IVec3| {
            let r = p.x.abs().max(p.z.abs());
            let tight = (p.y == 10 && r <= 2) || (p.y >= low && p.y < 10 && r == 2);
            Some(if tight { Cell::Airtight } else if p == IVec3::new(0, 7, 0) { Cell::Solid } else { Cell::Air })
        }
    }

    #[test]
    fn a_display_bar_leaves_out_the_goal_mark() {
        let count = |f, g| { let b = display_bar(f, g); (b.matches('█').count(), b.matches('▒').count()) };
        assert_eq!([count(8, 15), count(15, 15), count(3, 0), count(0, 0)], [(8, 6), (14, 0), (0, 0), (0, 0)]);
    }

    #[test]
    fn bell_holds_gas_down_to_its_rim() {
        let v = build(IVec3::new(0, 9, 0), 320, &mut bell(6)).unwrap();
        // Four layers of nine cells: gas under the rim runs away sideways and up.
        assert_eq!(v.len(), 36);
        assert!(v.iter().all(|p| (6..=9).contains(&p.y) && p.x.abs() <= 1 && p.z.abs() <= 1));
        let s = measure(&v, &mut bell(6));
        assert_eq!((s.capacity, s.center), (35.0, DVec3::new(0.5, 8.0, 0.5)));
    }

    #[test]
    fn hole_in_the_side_empties_only_what_is_below_it() {
        let mut holed = |p: IVec3| if p == IVec3::new(2, 7, 0) { Some(Cell::Air) } else { bell(6)(p) };
        let v = build(IVec3::new(0, 9, 0), 320, &mut holed).unwrap();
        assert!(v.iter().all(|p| p.y >= 8) && v.len() == 18);
        let mut open = |p: IVec3| if p == IVec3::new(0, 10, 0) { Some(Cell::Air) } else { bell(6)(p) };
        assert!(build(IVec3::new(0, 9, 0), 320, &mut open).is_none());
    }

    #[test]
    fn gas_settles_at_the_scaled_output_and_drains() {
        let mut b = Balloon { shape: Shape { capacity: 100.0, ..Shape::default() }, ..Balloon::default() };
        b.heaters.insert([0; 3], (0, 300.0));
        b.heaters.insert([1; 3], (1, 100.0));
        for _ in 0..3000 {
            b.tick();
        }
        assert!((b.amount[0] - 75.0).abs() < 0.1 && (b.amount[1] - 25.0).abs() < 0.1);
        assert!((b.lift() - 150.0).abs() < 0.2);
        b.leaking = true;
        for _ in 0..3000 {
            b.tick();
        }
        assert!(b.spent());
    }

    #[test]
    fn colours_and_spreading() {
        assert_eq!(recolored("aeronautics:white_envelope", "red").as_deref(), Some("aeronautics:red_envelope"));
        assert_eq!(recolored("aeronautics:light_gray_envelope_encased_shaft[axis=x]", "gray").as_deref(), Some("aeronautics:gray_envelope_encased_shaft[axis=x]"));
        assert_eq!(recolored("aeronautics:red_envelope", "red"), None);
        assert_eq!(recolored("minecraft:red_wool", "blue"), None);
        assert_eq!(around().count(), 18);
    }

    #[test]
    fn flame_is_a_flame() {
        let lit = |i: f32| (0..33).flat_map(|x| (0..32).map(move |y| (x, y))).filter(|&(x, y)| heat_at(x, y, 3.3, i).is_some()).count();
        assert!(lit(1.0) > 60 && lit(1.0) < 700, "{}", lit(1.0));
        assert!(heat_at(0, 31, 3.3, 1.0).is_none());
    }

    #[test]
    fn fill_bar_is_always_thirty_long() {
        for (now, goal) in [(0, 0), (0, 12), (12, 12), (30, 30), (20, 5)] {
            assert_eq!(bar(now, goal, 30).iter().map(|s| s.0.len()).sum::<usize>(), 30, "{now} {goal}");
        }
    }
}
