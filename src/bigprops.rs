//! Create Aeronautics (MIT, The Creators of Aeronautics): propellers built from sails, and the
//! smart propeller. `PropellerBearingBlock(Entity)`, `GyroscopicPropellerBearingBlock(Entity)`,
//! `PropellerActorBehaviour`, `SmartPropellerBlock(Entity)` and their renderers;
//! `BearingSlowdownController` and `SimMathUtils` of Create Simulated (MIT, The Simulated Team).

use super::*;
use crate::api::airflow::{self, Flow, Layer, Look};
use crate::api::kinetics::{KineticBlock, Shape};
use crate::api::{bearings, goggles, values, Axis};
use crate::balloon::{list, numbers};
use crate::transport::state_at;
use kinetics::{block_of, prop};
use mod_api::{BlockEntityPart, BlockEntityTickReply, BlockPart, BlockState, Compound, Direction, InteractionResult};
use rapier3d_f64::glamx::DMat3;
use std::collections::BTreeMap;

const BEARING: &str = "aeronautics:propeller_bearing";
const GYRO: &str = "aeronautics:gyroscopic_propeller_bearing";
const SMART: &str = "aeronautics:smart_propeller";

/// `AeroPhysics`: thrust and airflow of each kind, `AeroStress`: impact of a sail.
const SAIL_IMPACT: [crate::cfg::Stress; 2] = [crate::cfg::Stress::impact("propeller_bearing"), crate::cfg::Stress::impact("gyroscopic_propeller_bearing")];
const SMART_IMPACT: f64 = 4.0;
/// How far a gyroscopic bearing leans, and how much of that per tick.
const LEAN: f64 = 12.0;
const LEAN_STEP: f64 = 0.05;
/// Slower than this (degrees per tick) a propeller stands still.
const STILL: f64 = 0.01;

const RATE: &str = "PbRate";
const SAILS: &str = "PbSails";

// ───────────────────────── stopping at a whole turn ─────────────────────────

/// `BearingSlowdownController`: glides to the nearest angle where the propeller fits the grid.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Slowdown {
    total: f64,
    time: f64,
    left: f64,
    first: f64,
    distance: f64,
    goal: f64,
    offset: f64,
    scaled: f64,
}

impl Slowdown {
    /// `symmetry`: the propeller looks the same after this many degrees.
    fn new(sails: f64, angle: f64, speed: f64, symmetry: f64) -> Slowdown {
        Slowdown::lasting(1.0 + 3.5 * sails.sqrt(), angle, speed, symmetry)
    }
    /// `generate`: about `ticks` long.
    pub(crate) fn lasting(ticks: f64, angle: f64, speed: f64, symmetry: f64) -> Slowdown {
        let total = ticks.min(30.0) * (symmetry / 90.0).sqrt();
        let mut distance = total * speed;
        let goal = symmetry * ((angle + distance / 2.5) / symmetry).round();
        let offset = angle - goal;
        let scaled = offset * 2.5 + distance;
        // `getMaxVelocity`: a short glide would have to swing back too fast.
        let (a, b) = (3.5 * offset + distance, 3.5 * (2.5 * offset + distance));
        let turn = (a + distance) / b;
        let mut fastest = speed.abs();
        if b.abs() > 0.001 && turn > 0.0 && turn < 1.0 {
            fastest = fastest.max((-a * (1.5 * a / b).powf(1.5) / total).abs());
        }
        let limit = 120.0 / total;
        let mut time = total;
        if fastest < limit {
            time = (total * fastest / limit).max(2.0);
            distance = time * speed;
        }
        Slowdown { total, time, left: time, first: speed, distance, goal, offset, scaled }
    }

    /// One tick; `true` when it has stopped.
    pub(crate) fn step(&mut self) -> bool {
        if self.left <= 0.0 {
            return true;
        }
        self.left -= 1.0;
        if self.left <= 0.5 {
            self.left = 0.0;
        }
        self.left == 0.0
    }

    pub(crate) fn angle(&self) -> f64 {
        let t = (self.time - self.left) / self.time;
        if t >= 1.0 {
            return self.goal;
        }
        self.goal + (self.offset + t * self.scaled) * (1.0 - t).powf(2.5)
    }

    pub(crate) fn speed(&self) -> f64 {
        let t = (self.time - self.left) / self.time;
        if t >= 1.0 {
            return 0.0;
        }
        (self.distance - 3.5 * t * self.scaled) * (1.0 - t).powf(1.5) / self.time
    }
}

fn wrap(a: f64) -> f64 {
    (a + 180.0).rem_euclid(360.0) - 180.0
}

/// 90, 180 or 360 degrees: how far to turn for the same blocks in the same places.
fn symmetry(cells: &[bearings::Cell], axis: usize) -> f64 {
    let at: HashMap<[i32; 3], &str> = cells.iter().map(|c| (c.offset, block_of(&c.state))).collect();
    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
    let quarter = |p: [i32; 3]| {
        let mut q = p;
        (q[u], q[v]) = (-p[v], p[u]);
        q
    };
    let same = |turns: usize| at.iter().all(|(p, b)| at.get(&(0..turns).fold(*p, |p, _| quarter(p))) == Some(b));
    match () {
        _ if same(1) => 90.0,
        _ if same(2) => 180.0,
        _ => 360.0,
    }
}

// ───────────────────────── leaning ─────────────────────────

/// `SimMathUtils.clampIntoCone`: bring `v` no further than `angle` from `axis`.
fn into_cone(v: DVec3, axis: DVec3, angle: f64) -> DVec3 {
    let (vv, va, aa) = (v.length_squared(), v.dot(axis), axis.length_squared());
    let t = (-va + (aa * vv * 1.01 - va * va).max(0.0).sqrt() / angle.tan()) / aa;
    if t < 0.0 { v } else { (v + axis * t).normalize_or_zero() }
}

/// `setTilt`: a step from `now` towards `up`, `firm` of the way out of the straight position.
fn lean(now: DVec3, up: DVec3, normal: DVec3, firm: f64) -> DVec3 {
    let goal = into_cone(up, normal, LEAN.to_radians()).lerp(normal, 1.0 - firm);
    let d = goal - now;
    let next = if d.length_squared() > LEAN_STEP * LEAN_STEP { now + d.normalize() * LEAN_STEP } else { goal };
    next.try_normalize().unwrap_or(normal)
}

/// `getHingeAngle`: degrees the smart propeller leans to point straight up.
fn hinge(rotation: Option<DQuat>, x: bool, ceiling: bool) -> f64 {
    let mut a = 0.0;
    if let Some(q) = rotation {
        let q = if x { q } else { q * DQuat::from_rotation_y(std::f64::consts::FRAC_PI_2) };
        let m = DMat3::from_quat(q);
        a = -m.x_axis.y.atan2(m.y_axis.y).to_degrees();
        if x {
            a = -a;
        }
        a = a.clamp(-45.0, 45.0);
    }
    if ceiling { 180.0 - a } else { a }
}

/// The side a smart propeller's hinge turns around: `Direction.get(POSITIVE, axis).getClockWise()`.
fn hinge_axis(x: bool) -> DVec3 {
    if x { DVec3::Z } else { DVec3::NEG_X }
}

fn smart_dir(angle: f64, x: bool) -> DVec3 {
    DQuat::from_axis_angle(hinge_axis(x), -angle.to_radians()) * DVec3::Y
}

fn smart_shape(state: &str) -> (bool, bool, f64) {
    (prop(state, "axis") == Some("x"), prop(state, "ceiling") == Some("true"), if prop(state, "reversed") == Some("true") { -1.0 } else { 1.0 })
}

// ───────────────────────── server ─────────────────────────

#[derive(Clone, Debug, Default)]
struct Spin {
    /// Degrees per tick around the positive end of the axis.
    rate: f64,
    /// The rate thrust is counted from: while stopping it never swings back.
    felt: f64,
    sails: Vec<[i32; 3]>,
    symmetry: f64,
    slow: Option<Slowdown>,
    /// "Up" in the grid the bearing stands in, when it stands on a body.
    up: Option<DVec3>,
    tilt: DVec3,
    powered: bool,
    assembled: bool,
    age: u8,
}

#[derive(Clone, Copy, Debug, Default)]
struct Smart {
    /// Ticks a loaded one may still wait for its shaft to turn again.
    wait: u8,
    rpm: f64,
    age: u8,
}

#[derive(Default)]
struct World {
    spins: BTreeMap<[i32; 3], Spin>,
    /// Bearings met since they were loaded: their saved speed is taken up once.
    met: BTreeMap<[i32; 3], Met>,
    smart: BTreeMap<[i32; 3], Smart>,
}

/// First and last tick a bearing was seen, and whether its propeller has turned up.
#[derive(Clone, Copy, Default)]
struct Met {
    first: i64,
    last: i64,
    spun: bool,
}

/// Ticks in which a loaded bearing may still get its propeller back.
const BACK: i64 = 100;

static WORLDS: Mutex<BTreeMap<String, World>> = Mutex::new(BTreeMap::new());

fn worlds() -> std::sync::MutexGuard<'static, BTreeMap<String, World>> {
    WORLDS.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn clear_server() {
    worlds().clear();
}

fn normal_of(state: &str) -> DVec3 {
    crate::api::State::new(state).facing().map_or(DVec3::Y, |f| crate::api::vec_of(f).as_dvec3())
}

/// `-1`: "Push air when clockwise".
fn handed(state: &str) -> f64 {
    if prop(state, "thrust") == Some("push_when_clockwise") { -1.0 } else { 1.0 }
}

/// One tick of an assembled propeller.
/// `PropellerBearingBlockEntity`: the plain one and the gyroscopic one.
pub(crate) fn is_bearing(block: &str) -> bool {
    matches!(block, BEARING | GYRO)
}

fn turning(t: &mut bearings::Turning<'_>) {
    let mut all = worlds();
    let s = all.entry(t.dimension.to_owned()).or_default().spins.entry(t.pos).or_default();
    let normal = crate::api::vec_of(t.state.facing().unwrap_or(Direction::Up)).as_dvec3();
    if !s.assembled {
        let cells = t.cells();
        let axis = t.state.axis().map_or(1, |a| a.index());
        s.symmetry = symmetry(&cells, axis);
        s.sails = cells.iter().filter(|c| c.sail).map(|c| c.offset).collect();
        s.assembled = true;
        s.slow = None;
    }
    s.age = 0;
    let power = s.sails.len() as f64;
    if !t.stop {
        s.slow = None;
    } else if s.slow.is_none() {
        s.slow = Some(Slowdown::new(power, t.angle, s.rate, s.symmetry));
    }
    if let Some(slow) = &mut s.slow {
        t.release = slow.step();
        s.rate = slow.speed();
        t.turn = wrap(slow.angle() - t.angle);
        s.felt = s.rate.clamp(slow.first.min(0.0), slow.first.max(0.0));
    } else {
        let goal = t.shaft * 0.3;
        s.rate = if power > 0.0 { s.rate + (goal - s.rate) * (0.4 / power.sqrt()).min(1.0) } else { goal };
        if (s.rate - goal).abs() < 1e-3 {
            s.rate = goal;
        }
        s.felt = s.rate;
        t.turn = s.rate;
    }
    if t.state.id() == GYRO {
        // `getLerpDistance`: a slow or stopping propeller stands straight.
        let firm = t.shaft.abs().min(1.0) * s.slow.map_or(1.0, |s| s.left / s.total);
        let up = s.up.filter(|_| !s.powered).unwrap_or(normal);
        let now = if s.tilt == DVec3::ZERO { normal } else { s.tilt };
        s.tilt = lean(now, up, normal, firm);
        t.tilt = DQuat::from_rotation_arc(normal, s.tilt).to_array();
    } else {
        s.tilt = normal;
    }
}

/// `PropellerBearingBlockEntity.findSails`: the ring of sails at each depth.
fn rings(sails: &[[i32; 3]], normal: DVec3) -> Vec<Layer> {
    let n = normal.as_ivec3();
    let mut at: BTreeMap<i32, (i32, i32)> = BTreeMap::new();
    for s in sails {
        let s = IVec3::from_array(*s);
        let depth = s.dot(n);
        let far = (s - n * depth).length_squared();
        let e = at.entry(depth).or_insert((far, far));
        *e = (e.0.min(far), e.1.max(far));
    }
    at.into_iter().map(|(d, (a, b))| Layer { offset: f64::from(d + 1), inner: (f64::from(a).sqrt() - 0.5).max(0.0), outer: f64::from(b).sqrt() + 0.5 }).collect()
}

/// Thrust and airflow of `power` sails at `felt` degrees per tick, along the bearing's face.
fn bearing_output(power: f64, felt: f64, state: &str) -> (f64, f64) {
    let n = normal_of(state);
    let speed = (n.x + n.y + n.z) * felt / 0.3 * handed(state);
    (power.powf(1.5) * speed * crate::cfg::AERO_PROPELLER_BEARING_THRUST.wide(), power.sqrt() * speed * crate::cfg::AERO_PROPELLER_BEARING_AIRFLOW_MULT.wide())
}

fn blow(host: &mut dyn ServerHost, bodies: &mut crate::api::bodies::Bodies<'_>, pos: [i32; 3], dir: DVec3, thrust: f64, flow: f64, layers: &[Layer]) {
    let center = pos.map(|v| f64::from(v) + 0.5);
    if let Some(body) = bodies.at(pos)
        && let (Some(at), Some(d)) = (bodies.to_world(body, center), bodies.direction(body, dir.to_array()))
    {
        let d = DVec3::from_array(d);
        let air = DVec3::from_array(bodies.velocity(body, at)).dot(d);
        // Air that already runs through the propeller cannot be pushed as hard.
        let fall = if flow.abs() > 0.001 { ((flow + air) / flow).clamp(0.0, 1.0) } else { 1.0 };
        let force = -thrust * fall * bodies.air_pressure(at[1]);
        if force != 0.0 {
            bodies.push(body, (d * force * crate::api::bodies::TICK).to_array(), at);
        }
    }
    airflow::push(host, bodies, &Flow { pos, direction: dir.to_array(), airflow: flow, layers });
}

fn server_tick(host: &mut dyn ServerHost, bodies: &mut crate::api::bodies::Bodies<'_>) {
    let (spins, smart) = {
        let mut all = worlds();
        let Some(w) = all.get_mut(bodies.dimension) else { return };
        for (pos, s) in &mut w.spins {
            s.age = s.age.saturating_add(1);
            s.up = bodies.at(*pos).and_then(|b| bodies.rotation(b)).filter(|_| bodies.gravity() != 0.0).map(|q| DQuat::from_array(q).inverse() * DVec3::Y);
        }
        for s in w.smart.values_mut() {
            s.age = s.age.saturating_add(1);
        }
        // Gone or put back into the world as blocks.
        w.spins.retain(|_, s| s.age < 4);
        w.smart.retain(|_, s| s.age < 4);
        let spins: Vec<_> = w.spins.iter().filter(|(_, s)| s.felt.abs() > STILL).map(|(p, s)| (*p, s.clone())).collect();
        (spins, w.smart.iter().filter(|(_, s)| s.rpm.abs() > STILL / 0.3).map(|(p, s)| (*p, *s)).collect::<Vec<_>>())
    };
    for (pos, s) in spins {
        let state = state_at(&*host, bodies.level, IVec3::from_array(pos));
        if !matches!(block_of(&state), BEARING | GYRO) {
            continue;
        }
        let (thrust, flow) = bearing_output(s.sails.len() as f64, s.felt, &state);
        blow(host, bodies, pos, s.tilt, thrust, flow, &rings(&s.sails, normal_of(&state)));
    }
    for (pos, s) in smart {
        let state = state_at(&*host, bodies.level, IVec3::from_array(pos));
        if block_of(&state) != SMART {
            continue;
        }
        let (x, ceiling, way) = smart_shape(&state);
        let rotation = bodies.at(pos).and_then(|b| bodies.rotation(b)).map(DQuat::from_array);
        let dir = smart_dir(hinge(rotation, x, ceiling), x);
        let speed = s.rpm * way;
        blow(host, bodies, pos, dir, speed * crate::cfg::AERO_SMART_PROPELLER_THRUST.wide(), speed * crate::cfg::AERO_SMART_PROPELLER_AIRFLOW.wide(), &[SMART_RING]);
    }
}

const SMART_RING: Layer = Layer { offset: 0.625, inner: 0.0, outer: 1.0 };

/// `BasePropellerBlockEntity`: small propellers spin up by 15 % per tick.
fn ease(now: f64, goal: f64) -> f64 {
    let v = now + (goal - now) * 0.15;
    if (goal - v).abs() < 0.01 { goal } else { v }
}

struct Machine;

#[mod_api::horizon_part]
impl BlockEntityPart for Machine {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        let dim = host.dimension().to_owned();
        let Some(level) = level_of(&*host, &dim) else { return };
        let state = state_at(&*host, level, IVec3::from_array(e.pos));
        let nbt = &mut e.entity.nbt;
        if block_of(&state) == SMART {
            let goal = f64::from(crate::api::kinetics::speed(&*host, e.pos));
            let mut all = worlds();
            let saved = numbers(nbt, RATE).first().copied().unwrap_or(0.0);
            let s = all.entry(dim).or_default().smart.entry(e.pos).or_insert_with(|| Smart { rpm: saved, wait: 20, ..Smart::default() });
            if goal == 0.0 && s.wait > 0 {
                s.wait -= 1;
            } else {
                s.wait = 0;
                s.rpm = ease(s.rpm, goal);
            }
            s.age = 0;
            let started = saved.abs() < 0.005 && s.rpm.abs() >= 0.005;
            if (s.rpm - saved).abs() >= 0.005 {
                nbt.insert(RATE.into(), list(&[s.rpm]));
                *e.reply = BlockEntityTickReply::Changed;
            }
            drop(all);
            if started {
                crate::simulated::awards::nearby(host, level, IVec3::from_array(e.pos), "aeronautics:for_every_action", 10.0);
            }
            return;
        }
        let powered = level.best_neighbor_signal(&*host, e.pos).unwrap_or(0) > 0;
        let now = level.game_time(&*host).unwrap_or(0);
        let saved = numbers(nbt, RATE);
        let (told, sails, impact) = {
            let mut all = worlds();
            let w = all.entry(dim).or_default();
            let met = w.met.entry(e.pos).or_insert(Met { first: now, last: now, spun: false });
            if (now - met.last).abs() > 20 {
                *met = Met { first: now, last: now, spun: false };
            }
            met.last = now;
            match w.spins.get_mut(&e.pos) {
                Some(s) => {
                    if !std::mem::replace(&mut met.spun, true) && let Some(v) = saved.first().filter(|v| **v != 0.0) {
                        (s.rate, s.felt) = (*v, *v);
                    }
                    s.powered = powered;
                    let flat: Vec<f64> = s.sails.iter().flatten().map(|v| f64::from(*v)).collect();
                    // `calculateStressApplied`: at least two sails, nothing while it stops.
                    let impact = if s.slow.is_some() { 0.0 } else { s.sails.len().max(2) as f64 * SAIL_IMPACT[usize::from(block_of(&state) == GYRO)].get() };
                    ([(s.felt * 100.0).round() / 100.0, 1.0], flat, impact)
                }
                None if !met.spun && now - met.first < BACK && saved.len() == 2 => ([saved[0], saved[1]], numbers(nbt, SAILS), 0.0),
                None => ([0.0; 2], Vec::new(), 0.0),
            }
        };
        crate::api::kinetics::set_stress_impact(&*host, e.pos, impact);
        let known = numbers(nbt, SAILS);
        if numbers(nbt, RATE) != told || known != sails {
            nbt.insert(RATE.into(), list(&told));
            if known != sails {
                nbt.insert(SAILS.into(), list(&sails));
            }
            *e.reply = BlockEntityTickReply::Changed;
            host.block_entity_sync(e.pos);
        }
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        // `IDisplayAssemblyExceptions`: why it refused to assemble.
        let mut c = crate::exception::update_tag(&e.entity.nbt).unwrap_or_default();
        for key in [RATE, SAILS] {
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
        let state = state_at(&*host, level, IVec3::from_array(e.pos));
        if block_of(&state) == SMART {
            let goal = f64::from(crate::api::kinetics::client_speed(e.pos));
            let rpm = blades(|m| {
                let b = m.entry(e.pos).or_default();
                b.rpm = ease(b.rpm, goal);
                b.before = b.angle;
                b.angle += b.rpm * 0.3;
                b.rpm
            });
            if rpm.abs() <= STILL / 0.3 {
                return;
            }
            let (x, ceiling, way) = smart_shape(&state);
            let dir = smart_dir(hinge(shown_rotation(e.pos), x, ceiling), x).to_array();
            let flow = Flow { pos: e.pos, direction: dir, airflow: rpm * way * crate::cfg::AERO_SMART_PROPELLER_AIRFLOW.wide(), layers: &[SMART_RING] };
            airflow::show(host, &flow, Look { amount: 1.0, smoothing: 0.0, max: 1 }, &mut || airflow::ring(&SMART_RING, dir));
            return;
        }
        let felt = numbers(&e.entity.nbt, RATE).first().copied().unwrap_or(0.0);
        let sails = sails_of(&e.entity.nbt);
        let (body, cell) = crate::kinetics::client_key(IVec3::from_array(e.pos));
        if let Some(blades) = crate::kinetics::bearing_child(body, cell) {
            // Degrees per tick; the limit is in RPM.
            crate::client::soften(blades, felt.abs() / 0.3 > 32.0);
        }
        if felt.abs() <= STILL || sails.is_empty() {
            return;
        }
        let normal = normal_of(&state);
        let turn = bearings::client_rotation(e.pos).map_or(DQuat::IDENTITY, DQuat::from_array);
        let dir = turn * normal;
        let (_, air) = bearing_output(sails.len() as f64, felt, &state);
        let layers = rings(&sails, normal);
        // `PropellerBearingSoundInstance`: from the middle of what the sails sweep.
        let (area, far) = layers.iter().fold((0.0, 0.0), |(a, s), l| (a + l.outer * l.outer - l.inner * l.inner, s + l.offset * (l.outer * l.outer - l.inner * l.inner)));
        let radius = layers.iter().map(|l| l.outer).fold(0.0, f64::max);
        let (volume, pitch) = crate::aerosound::propeller(radius, felt);
        let from = IVec3::from_array(e.pos).as_dvec3() + normal * (far / f64::max(area, 1e-9));
        let from = DVec3::from_array(crate::api::bodies::shown(from.to_array()));
        for sound in ["aeronautics:block.propeller_bearing.small_loop", "aeronautics:block.propeller_bearing.large_loop"] {
            crate::aerosound::keep(&*host, (sound, e.pos), from, volume, pitch);
        }
        let look = Look { amount: 0.02 * felt.abs() * sails.len() as f64, smoothing: 10.0, max: 50 };
        let rand = crate::fx::rand;
        airflow::show(host, &Flow { pos: e.pos, direction: dir.to_array(), airflow: air, layers: &layers }, look, &mut || {
            // `getRandomSailPosition`: anywhere on the face of a random sail.
            let s = sails[((rand() * sails.len() as f64) as usize).min(sails.len() - 1)];
            let side = DVec3::new(rand() - 0.5, rand() - 0.5, rand() - 0.5);
            (turn * IVec3::from_array(s).as_dvec3() + side - dir * side.dot(dir) + normal).to_array()
        });
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let Some(level) = host.local_player().and_then(|p| p.entity().level(host)) else { return };
        let state = state_at(host, level, IVec3::from_array(e.pos));
        let draw = &mut *e.draw;
        match block_of(&state) {
            SMART => draw_smart(draw, &state, e.pos),
            b @ (BEARING | GYRO) => draw_bearing(draw, &state, b == GYRO, e.pos),
            _ => {}
        }
    }
}

// ───────────────────────── client ─────────────────────────

#[derive(Clone, Copy, Default)]
struct Blade {
    rpm: f64,
    angle: f64,
    before: f64,
}

static BLADES: Mutex<BTreeMap<[i32; 3], Blade>> = Mutex::new(BTreeMap::new());

fn blades<T>(f: impl FnOnce(&mut BTreeMap<[i32; 3], Blade>) -> T) -> T {
    f(&mut BLADES.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(crate) fn clear_client() {
    blades(|m| m.clear());
}

fn sails_of(nbt: &Compound) -> Vec<[i32; 3]> {
    numbers(nbt, SAILS).chunks_exact(3).map(|c| [c[0] as i32, c[1] as i32, c[2] as i32]).collect()
}

/// How the body the block stands on is turned; `None` in the world.
fn shown_rotation(pos: [i32; 3]) -> Option<DQuat> {
    let (body, _) = kinetics::client_key(IVec3::from_array(pos));
    if body == 0 { None } else { client::body_pose(body).map(|p| p.rotation) }
}

// `rotate_about` counts in degrees.
pub(crate) fn turn(draw: &mut dyn mod_api::BlockEntityDrawContext, q: DQuat, center: DVec3) {
    let (axis, angle) = q.to_axis_angle();
    if angle.abs() > 1e-6 {
        draw.rotate_about(axis.as_vec3().to_array(), angle.to_degrees() as f32, center.as_vec3().to_array());
    }
}

/// `SimMathUtils.getBlockStateOrientation`: from "up" to the face.
fn orientation(n: DVec3) -> DQuat {
    use std::f64::consts::{FRAC_PI_2, PI};
    match () {
        _ if n.y > 0.5 => DQuat::IDENTITY,
        _ if n.y < -0.5 => DQuat::from_rotation_x(-PI),
        _ => DQuat::from_rotation_y((-n.x).atan2(-n.z)) * DQuat::from_rotation_x(-FRAC_PI_2),
    }
}

/// The turn and lean of a bearing in a Ponder scene.
fn scene_rotation(pos: [i32; 3], n: DVec3) -> Option<DQuat> {
    let (f, p) = crate::ponder::show::at(pos)?;
    let angle = crate::ponder::show::anim(pos, crate::ponder::script::Anim::Bearing)?;
    let spin = DQuat::from_axis_angle(n.abs(), f64::from(angle).to_radians());
    let lean = f.stage.cells.get(&p)?.lean.map(|l| {
        let to = l.0.map(f64::from);
        let next = l.1.map(f64::from);
        let t = f64::from(f.partial);
        let up = DVec3::from_array(std::array::from_fn(|i| to[i] + (next[i] - to[i]) * t));
        DQuat::from_rotation_arc(DVec3::Y, up.normalize_or(DVec3::Y))
    });
    Some(lean.unwrap_or(DQuat::IDENTITY) * spin)
}

fn draw_bearing(draw: &mut dyn mod_api::BlockEntityDrawContext, state: &str, gyro: bool, pos: [i32; 3]) {
    let n = normal_of(state);
    let facing = crate::api::State::new(state).facing().unwrap_or(Direction::Up);
    let q = scene_rotation(pos, n).or_else(|| bearings::client_rotation(pos).map(DQuat::from_array)).unwrap_or(DQuat::IDENTITY);
    let middle = DVec3::splat(0.5);
    draw.push();
    turn(draw, q, middle + if gyro { n * 0.25 } else { DVec3::ZERO });
    crate::api::draw::model_up(draw, if gyro { "aeronautics:block/gyroscopic_propeller_bearing/metal_bearing_plate" } else { "aeronautics:block/propeller_bearing/bearing_plate" }, facing);
    draw.pop();
    if !gyro {
        return;
    }
    let tilt = q * n;
    let base = orientation(n);
    let lean = base.inverse() * DQuat::from_rotation_arc(n, tilt) * base;
    for i in 0..4 {
        let quarter = DQuat::from_rotation_y(-std::f64::consts::FRAC_PI_2 * f64::from(i));
        let p = quarter * DVec3::new(0.375, 0.0, 0.0);
        let high = -(base * p).dot(tilt) / n.dot(tilt);
        let p = p + DVec3::Y * (high + 0.1875);
        for (part, by, shift) in [("piston_pole", quarter, [-0.0125, 0.03125, 0.0]), ("piston_head", lean * quarter, [0.0; 3])] {
            draw.push();
            draw.translate([0.5; 3]);
            turn(draw, base, DVec3::ZERO);
            draw.translate(p.as_vec3().to_array());
            turn(draw, by, DVec3::ZERO);
            draw.translate(shift);
            crate::api::draw::model(draw, &format!("aeronautics:block/gyroscopic_propeller_bearing/{part}"));
            draw.pop();
        }
    }
}

fn draw_smart(draw: &mut dyn mod_api::BlockEntityDrawContext, state: &str, pos: [i32; 3]) {
    let (x, ceiling, way) = smart_shape(state);
    let shown = if crate::ponder::show::at(pos).is_some() { None } else { shown_rotation(pos) };
    let angle = hinge(shown, x, ceiling).to_radians();
    let blade = blades(|m| m.get(&pos).copied()).unwrap_or_default();
    let spun = crate::ponder::show::look(pos, 0).map_or_else(|| blade.before + (blade.angle - blade.before) * f64::from(draw.partial()), f64::from);
    let middle = DVec3::splat(0.5);
    draw.push();
    turn(draw, DQuat::from_axis_angle(hinge_axis(x), -angle), middle);
    turn(draw, DQuat::from_rotation_y(if x { -std::f64::consts::FRAC_PI_2 } else { std::f64::consts::PI }), middle);
    crate::api::draw::model(draw, "aeronautics:block/smart_propeller/hinge");
    turn(draw, DQuat::from_rotation_y(spun.to_radians()), middle);
    let quarter = DQuat::from_rotation_x(std::f64::consts::FRAC_PI_2);
    draw.translate([0.0, 0.625, 0.0]);
    turn(draw, quarter, middle);
    draw.translate([0.0, -0.0625, 0.0]);
    turn(draw, quarter, middle);
    crate::api::draw::model(draw, if way < 0.0 { "aeronautics:block/smart_propeller/propeller_reversed" } else { "aeronautics:block/smart_propeller/propeller" });
    draw.pop();
}

/// `PropellerActorBehaviour.addToGoggleTooltip`, and what a gyroscopic one can lift.
fn tooltip(host: &dyn ClientHost, target: &goggles::Target<'_>, tip: &mut goggles::Tooltip<'_>) {
    let Some(pos) = target.pos else { return };
    let state = target.state.as_str();
    let block = target.state.id();
    let (thrust, flow) = if block == SMART {
        let rpm = blades(|m| m.get(&pos).map_or(0.0, |b| b.rpm)) * smart_shape(state).2;
        (rpm * crate::cfg::AERO_SMART_PROPELLER_THRUST.wide(), rpm * crate::cfg::AERO_SMART_PROPELLER_AIRFLOW.wide())
    } else {
        let Some(nbt) = target.data(host) else { return };
        bearing_output((numbers(&nbt, SAILS).len() / 3) as f64, numbers(&nbt, RATE).first().copied().unwrap_or(0.0), state)
    };
    if flow.abs() < 1e-6 {
        return;
    }
    let y = crate::api::bodies::shown(pos.map(|v| f64::from(v) + 0.5))[1];
    let top = host.local_player().and_then(|p| p.entity().level(host)).map_or(320.0, |l| airflow::world_top(host, l));
    let thrust = thrust * air_pressure(y, top);
    airflow::lines(host, tip, &block.replacen(':', ".", 1), thrust, flow);
    if block == GYRO {
        let tr = |key: &str| host.translate(key).unwrap_or_else(|| key.to_owned());
        let text = tr("aeronautics.propeller.can_lift");
        let (a, b) = text.split_once("%s").unwrap_or((&text, ""));
        let gravity = physics::SABLE_GRAVITY.abs();
        let value = tr("aeronautics.unit.kpg").replacen("%s", &format!("{:.2}", thrust.abs() / gravity), 1);
        tip.spans(1, vec![(a.to_owned(), goggles::GRAY), (value, goggles::AQUA), (b.to_owned(), goggles::GRAY)]);
    }
}

// ───────────────────────── blocks ─────────────────────────

#[mod_api::horizon_part]
impl BlockPart for Machine {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let c = e.context;
        let pos = [c.pos.x, c.pos.y, c.pos.z];
        let state = level.state_string(e.state)?;
        if block_of(&state) != SMART {
            return crate::api::kinetics::directional_placement(level, e).map(Some);
        }
        // `SmartPropellerBlock.getStateForPlacement`: across the axis other horizontal blocks take.
        let axis = match crate::api::kinetics::preferred_axis(level, pos) {
            Some(Axis::X) => "z",
            Some(Axis::Z) => "x",
            // `getHorizontalDirection().getClockWise()`, and across that.
            _ if crate::nixie::horizontal_of(c.yaw).x == 0 => "z",
            _ => "x",
        };
        let state = plotsrv::with_prop(&plotsrv::with_prop(&state, "axis", axis), "ceiling", if c.face == Direction::Down { "true" } else { "false" });
        Some(level.block_state_id(&state))
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let c = e.click;
        let player = host.player(c.player)?;
        let level = player.entity().level(&*host)?;
        let state = state_at(&*host, level, IVec3::from_array(c.pos));
        // A click the client could not foresee comes for the other hand too.
        if c.hand != Hand::Main || !matches!(block_of(&state), BEARING | GYRO) || c.stack.is_some_and(|s| s.count() > 0) {
            return None;
        }
        if player.entity().is_shift_key_down(&*host).unwrap_or(false) || !player.may_build(&*host).unwrap_or(true) {
            return Some(InteractionResult::Fail);
        }
        bearings::toggle(&*host, c.pos, c.player);
        Some(InteractionResult::Success)
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    for m in [
        "propeller_bearing/bearing_plate",
        "gyroscopic_propeller_bearing/metal_bearing_plate",
        "gyroscopic_propeller_bearing/piston_head",
        "gyroscopic_propeller_bearing/piston_pole",
        "smart_propeller/hinge",
        "smart_propeller/propeller",
        "smart_propeller/propeller_reversed",
    ] {
        crate::api::draw::load_model(&format!("aeronautics:block/{m}"));
    }
    for id in [BEARING, GYRO, SMART] {
        let block = KineticBlock::new(id);
        let block = if id == SMART {
            block.shape(|s| Shape::one(if s.get("ceiling") == Some("true") { Direction::Up } else { Direction::Down })).stress_impact(SMART_IMPACT)
        } else {
            values::Modes::icons("thrust", "aeronautics.scroll_option.thrust_direction")
                .mode("pull_when_clockwise", "aeronautics.generic.pull_when_clockwise", [3, 1])
                .mode("push_when_clockwise", "aeronautics.generic.push_when_clockwise", [4, 5])
                .register(id);
            bearings::register(id, 2, turning);
            block.back_shaft()
        };
        let ty = block.register(r);
        if let Err(e) = r.block_entity_part(&ty, Machine) {
            eprintln!("physblock: {id}: {e:?}");
        }
        goggles::info(id, tooltip);
    }
    crate::api::wrench::on_use(SMART, |host, w| {
        let s = w.state.as_str();
        let (_, ceiling, way) = smart_shape(s);
        if w.face != if ceiling { Direction::Down } else { Direction::Up } {
            return false;
        }
        let next = plotsrv::with_prop(s, "reversed", if way < 0.0 { "false" } else { "true" });
        crate::balloon::set(host, w.level, IVec3::from_array(w.pos), &next);
        true
    });
    crate::api::bodies::on_tick(server_tick);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(offset: [i32; 3], sail: bool) -> bearings::Cell {
        bearings::Cell { offset, state: if sail { "create:white_sail[facing=up]" } else { "minecraft:oak_planks" }.into(), sail }
    }

    #[test]
    fn symmetry_of_blades() {
        let mut c = vec![cell([0, 0, 0], false), cell([1, 0, 0], true), cell([-1, 0, 0], true)];
        assert_eq!(symmetry(&c, 1), 180.0);
        c.extend([cell([0, 0, 1], true), cell([0, 0, -1], true)]);
        assert_eq!(symmetry(&c, 1), 90.0);
        c.push(cell([3, 0, 0], true));
        assert_eq!(symmetry(&c, 1), 360.0);
    }

    #[test]
    fn stops_on_the_grid_without_a_jump() {
        for (angle, speed) in [(13.0, 19.2), (-170.0, -4.8), (100.0, 0.1), (44.0, 0.0)] {
            let mut s = Slowdown::new(4.0, angle, speed, 90.0);
            let (mut last, mut ticks) = (angle, 0);
            assert!((s.angle() - angle).abs() < 1e-6);
            while !s.step() {
                assert!((s.angle() - last).abs() < 60.0, "{angle} {speed}: {last} -> {}", s.angle());
                last = s.angle();
                ticks += 1;
                assert!(ticks < 100);
            }
            assert!((s.angle() / 90.0 - (s.angle() / 90.0).round()).abs() < 1e-9);
        }
    }

    #[test]
    fn leans_no_further_than_the_cone_and_works_upside_down() {
        let side = DVec3::new(0.7, 0.7, 0.0).normalize();
        let mut t = DVec3::Y;
        for _ in 0..40 {
            t = lean(t, side, DVec3::Y, 1.0);
        }
        assert!((t.angle_between(DVec3::Y).to_degrees() - LEAN).abs() < 1.5, "{}", t.angle_between(DVec3::Y).to_degrees());
        // Facing down on a body leaning to one side: the thrust line still points at the sky.
        let up = DVec3::new(0.1, 1.0, 0.0).normalize();
        let mut t = DVec3::NEG_Y;
        for _ in 0..40 {
            t = lean(t, up, DVec3::NEG_Y, 1.0);
        }
        assert!(t.y < -0.9);
        assert_eq!(lean(DVec3::Y, side, DVec3::Y, 0.0), DVec3::Y);
    }

    #[test]
    fn smart_propeller_points_at_the_sky() {
        for x in [true, false] {
            assert!((smart_dir(hinge(None, x, true), x) - DVec3::NEG_Y).length() < 1e-9);
            for tilt in [20.0f64, -30.0] {
                let q = DQuat::from_axis_angle(hinge_axis(x), tilt.to_radians());
                let up = q * smart_dir(hinge(Some(q), x, false), x);
                assert!(up.y > 0.999, "{x} {tilt} {up}");
                // The original's own formula under a ceiling, `180 - angle`: straight down at rest.
                assert_eq!(hinge(Some(q), x, true), 180.0 - hinge(Some(q), x, false));
            }
        }
    }

    #[test]
    fn four_blades_of_two_sails() {
        let sails: Vec<[i32; 3]> = [[1, 0, 0], [2, 0, 0], [-1, 0, 0], [-2, 0, 0], [0, 0, 1], [0, 0, 2], [0, 0, -1], [0, 0, -2]].into();
        assert_eq!(rings(&sails, DVec3::Y), [Layer { offset: 1.0, inner: 0.5, outer: 2.5 }]);
        let (t, a) = bearing_output(8.0, 64.0 * 0.3, "aeronautics:propeller_bearing[facing=up,thrust=pull_when_clockwise]");
        assert!((t - 8f64.powf(1.5) * 64.0 * 0.2).abs() < 1e-4 && (a - 8f64.sqrt() * 3.2).abs() < 1e-4);
        assert!(bearing_output(8.0, 1.0, "aeronautics:propeller_bearing[facing=down,thrust=pull_when_clockwise]").0 < 0.0);
        for n in [DVec3::X, DVec3::NEG_X, DVec3::Y, DVec3::NEG_Y, DVec3::Z, DVec3::NEG_Z] {
            assert!((orientation(n) * DVec3::Y - n).length() < 1e-9, "{n}");
        }
    }
}
