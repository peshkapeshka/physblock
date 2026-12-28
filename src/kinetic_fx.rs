//! `KineticEffectHandler`: the sparks that circle a kinetic block when it is placed or a generator
//! reaches another speed level (seen with goggles on), and the smoke or puff of cloud when a
//! network becomes overstressed or recovers.

use crate::fx::rand;
use crate::kinetics::{self, Kind, Node};
use mod_api::{ClientHost, LevelRef, ModParticle, ParticleKey, ParticleOptions, ParticleProvider, ServerHost};
use rapier3d_f64::glamx::{DVec3, IVec3};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

const ID: &str = "physblock:rotation_indicator";

struct Keys {
    spark: ParticleKey,
    smoke: ParticleKey,
    cloud: ParticleKey,
}
static KEYS: OnceLock<Keys> = OnceLock::new();

pub(crate) fn register(r: &mut dyn mod_api::Registrar) {
    let _ = KEYS.set(Keys { spark: r.particle_key(ID), smoke: r.particle_key("minecraft:smoke"), cloud: r.particle_key("minecraft:cloud") });
}

pub(crate) fn register_provider(e: &mut mod_api::RegisterParticleProvidersEvent<'_>) {
    e.providers.register(ID.into(), Arc::new(Spark));
}

/// `SpeedLevel.of`, as `getParticleSpeed`: 0, 10, 20 or 30.
fn level_of(rpm: f64) -> i32 {
    match rpm.abs() {
        v if v >= crate::cfg::FAST_SPEED.get().into() => 30,
        v if v >= crate::cfg::MEDIUM_SPEED.get().into() => 20,
        v if v >= 1.0 => 10,
        _ => 0,
    }
}

/// `getParticleInitialRadius` and `getParticleTargetRadius`.
const RADII: [(f64, f64); 9] =
    [(0.75, 0.65), (0.125, 0.35), (1.0, 1.125), (0.75, 0.85), (1.75, 2.0), (0.25, 0.35), (2.25, 2.5), (1.0, 1.125), (1.0, 1.125)];

fn radii(kind: &Kind) -> usize {
    match kind {
        Kind::Shaft => 1,
        Kind::LargeCog => 2,
        Kind::Crafter { .. } | Kind::Mixer | Kind::Board { .. } => 3,
        Kind::Flywheel => 4,
        Kind::GantryShaft => 5,
        Kind::WaterWheel { large: true } => 6,
        Kind::WaterWheel { large: false } => 7,
        Kind::CrushingWheel => 8,
        _ => 0,
    }
}

// ───────────────────────── server ─────────────────────────

#[derive(Default)]
struct Dim {
    /// Generators and their speed level.
    levels: HashMap<IVec3, i32>,
    /// `particleSpawnCountdown`.
    queue: HashMap<IVec3, u8>,
}
static SERVER: Mutex<Option<HashMap<String, Dim>>> = Mutex::new(None);

fn server<R>(dim: &str, f: impl FnOnce(&mut Dim) -> R) -> R {
    let mut g = SERVER.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new).entry(dim.to_owned()).or_default())
}

pub(crate) fn server_clear() {
    *SERVER.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// `KineticBlock.setPlacedBy`.
pub(crate) fn placed(dim: &str, pos: IVec3) {
    server(dim, |d| d.queue.insert(pos, 3));
}

/// `speeds` of the blocks that turn; a generator's `rpm` is what it gives, overstressed or not.
pub(crate) fn server_tick(
    host: &mut dyn ServerHost,
    dim: &str,
    level: LevelRef,
    nodes: &HashMap<IVec3, Node>,
    speeds: &HashMap<IVec3, f64>,
    on_body: &HashMap<IVec3, (u64, IVec3)>,
) {
    let due = server(dim, |d| {
        let old = std::mem::take(&mut d.levels);
        for (p, n) in nodes.iter().filter(|(p, n)| kinetics::capacity(n.kind) > 0.0 && !on_body.contains_key(p)) {
            let now = level_of(f64::from(n.rpm));
            // One seen for the first time was loaded or placed; `placed` tells of the latter.
            if old.get(p).is_some_and(|before| *before != now) {
                d.queue.insert(*p, 2);
            }
            d.levels.insert(*p, now);
        }
        let mut due = Vec::new();
        d.queue.retain(|p, left| {
            *left -= 1;
            if *left == 0 {
                due.push(*p);
            }
            *left > 0
        });
        due
    });
    let Some(keys) = KEYS.get() else { return };
    for p in due {
        let (Some(n), Some(&speed)) = (nodes.get(&p), speeds.get(&p)) else { continue };
        let rate = level_of(speed) * if speed < 0.0 { -1 } else { 1 };
        if rate == 0 {
            continue;
        }
        let seek = if on_body.contains_key(&p) { SEEK } else { 0 };
        let o = ParticleOptions::simple(keys.spark.clone());
        for _ in 0..20 {
            // The provider reads the velocity as axis, speed and size.
            let what = [n.axis as f64, f64::from(rate), f64::from(radii(&n.kind) as i32 + seek)];
            let _ = level.send_particles(host, &o, None, crate::plot::seen_center(p).to_array(), what, 1.0, 0);
        }
    }
}

// ───────────────────────── client ─────────────────────────

/// Whether the player wears goggles.
static GOGGLES: AtomicBool = AtomicBool::new(false);
/// Blocks whose network changed: ticks left, overstressed now.
static STRESS: Mutex<Vec<(IVec3, u8, bool)>> = Mutex::new(Vec::new());

/// `triggerOverStressedEffect`.
pub(crate) fn stressed(cells: impl Iterator<Item = (IVec3, bool)>) {
    let mut g = STRESS.lock().unwrap_or_else(|e| e.into_inner());
    for (p, over) in cells {
        match g.iter().position(|s| s.0 == p) {
            Some(i) => _ = g.swap_remove(i),
            None => g.push((p, 2, over)),
        }
    }
}

/// Augers looked at through goggles: ticks until the next rings, seen this tick, axis, speed.
static FLOWS: Mutex<Vec<(IVec3, i32, bool, usize, f64)>> = Mutex::new(Vec::new());

/// `AugerShaftBlockEntity.observed`.
pub(crate) fn flow(pos: IVec3, axis: usize, speed: f64) {
    let mut g = FLOWS.lock().unwrap_or_else(|e| e.into_inner());
    match g.iter_mut().find(|f| f.0 == pos) {
        Some(f) => (f.2, f.3, f.4) = (true, axis, speed),
        None => g.push((pos, 0, true, axis, speed)),
    }
}

/// `AugerKineticEffectHandler.spawnRotationIndicators`: three rings of 20 along the flow.
fn flows(host: &mut dyn ClientHost) {
    let due: Vec<(IVec3, usize, f64)> = {
        let mut g = FLOWS.lock().unwrap_or_else(|e| e.into_inner());
        let mut due = Vec::new();
        g.retain_mut(|f| {
            f.1 -= 1;
            if f.1 < 0 && f.2 {
                f.1 = 100;
                due.push((f.0, f.3, f.4));
            }
            f.2 = false;
            f.1 >= 0
        });
        due
    };
    let Some(keys) = KEYS.get() else { return };
    for (p, axis, speed) in due {
        let rate = level_of(speed) * if speed < 0.0 { -1 } else { 1 };
        if rate == 0 {
            continue;
        }
        let o = ParticleOptions::simple(keys.spark.clone());
        let ride = ride(p);
        let at = crate::api::bodies::shown((p.as_dvec3() + 0.5).to_array());
        for ring in 0..3 {
            for _ in 0..20 {
                host.add_particle(&o, at, [(axis + FLOW) as f64, f64::from(rate), f64::from(ring * RING + ride * RIDE)]);
            }
        }
    }
}

/// Added to the axis of a spark that travels along it, and the step of the ring number.
const FLOW: usize = 3;
const RING: i32 = 10;
/// Step of the number of the block on a moving body that a spark goes along with; 0 is none.
const RIDE: i32 = 100;
const RIDES: usize = 64;
/// Added by the server: the block is on a moving body, the client finds out which one.
const SEEK: i32 = 100_000;
static RIDING: Mutex<(usize, [IVec3; RIDES])> = Mutex::new((0, [IVec3::ZERO; RIDES]));

/// A number for a block on a moving body, 0 for one of the world. Sparks live two seconds, so the
/// numbers can go round.
fn ride(pos: IVec3) -> i32 {
    if kinetics::client_key(pos).0 == 0 {
        return 0;
    }
    let mut g = RIDING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(n) = g.1.iter().position(|p| *p == pos) {
        return n as i32 + 1;
    }
    let n = g.0 % RIDES;
    g.1[n] = pos;
    g.0 = n + 1;
    n as i32 + 1
}

pub(crate) fn client_clear() {
    FLOWS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    STRESS.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

pub(crate) fn client_tick(host: &mut dyn ClientHost) {
    GOGGLES.store(crate::createui::wears_goggles(&*host), Ordering::Relaxed);
    flows(host);
    let due: Vec<(IVec3, bool)> = {
        let mut g = STRESS.lock().unwrap_or_else(|e| e.into_inner());
        let mut due = Vec::new();
        g.retain_mut(|s| {
            s.1 -= 1;
            if s.1 == 0 {
                due.push((s.0, s.2));
            }
            s.1 > 0
        });
        due
    };
    if due.is_empty() {
        return;
    }
    let Some(keys) = KEYS.get() else { return };
    let Some(eye) = host.local_player().and_then(|p| p.entity().position(&*host)).map(DVec3::from_array) else { return };
    for (p, over) in due {
        let at = DVec3::from_array(crate::api::bodies::shown((p.as_dvec3() + 0.5).to_array()));
        // The game itself drops particles farther than 32 blocks.
        if eye.distance_squared(at) > 1024.0 {
            continue;
        }
        let (key, reach, amount) = if over { (&keys.smoke, 0.2, 5) } else { (&keys.cloud, 0.075, 2) };
        for _ in 0..amount {
            let m = crate::potato::offset_randomly(DVec3::ZERO, reach);
            host.add_particle(&ParticleOptions::simple(key.clone()), at.to_array(), m.to_array());
        }
    }
}

/// `RotationIndicatorParticle`.
struct Spark;

/// Where it is around the middle of the block.
fn orbit(axis: usize, speed: f64, age: i32, lifetime: i32, radii: (f64, f64)) -> DVec3 {
    let radius = radii.1 + (radii.0 - radii.1) * 0.9f64.powi((age - 1).max(0));
    let t = f64::from(age);
    let mut angle = (t * speed) % 360.0 - speed / 2.0 * t * t / f64::from(lifetime);
    if speed < 0.0 && axis == 1 {
        angle += 180.0;
    }
    let base = if axis == 1 { DVec3::X } else { DVec3::Y };
    crate::factory::rotate(base * radius, angle, axis)
}

impl ParticleProvider for Spark {
    fn tick(&self, p: &mut ModParticle) {
        if p.velocity[2] >= f64::from(SEEK) {
            let cell = kinetics::client_nearest(DVec3::from_array(p.position));
            p.velocity[2] += f64::from(cell.map_or(0, ride) * RIDE - SEEK);
        }
        let [axis, speed, size] = p.velocity;
        let (code, flows) = (size.max(0.0) as usize, axis >= FLOW as f64);
        let axis = if flows { axis - FLOW as f64 } else { axis };
        let (Some(radii), true) = (RADII.get(code % RING as usize), (0.0..=2.0).contains(&axis)) else {
            p.removed = true;
            return;
        };
        if p.age <= 1 {
            // Seen or not is settled when it appears.
            if !GOGGLES.load(Ordering::Relaxed) {
                p.removed = true;
                p.size = 0.0;
                return;
            }
            p.state = [p.position[0], p.position[1], p.position[2], 0.0];
            p.lifetime = 10 + (rand() * 32.0) as i32;
            p.size = (0.1 * (rand() * 0.5 + 0.5) * 2.0 * 0.75) as f32;
        }
        let mut off = orbit(axis as usize, speed, p.age, p.lifetime, *radii);
        if flows {
            // `AugerIndicatorParticle`: a third of a turn between the rings, from one end to the other.
            off = crate::factory::rotate(off, (code / RING as usize % 10) as f64 * 120.0, axis as usize);
            off += kinetics::unit(axis as usize).as_dvec3() * speed.signum() * (f64::from(p.age) / f64::from(p.lifetime) - 0.5);
        }
        p.position = match (code / RIDE as usize).checked_sub(1) {
            Some(n) => {
                let cell = RIDING.lock().unwrap_or_else(|e| e.into_inner()).1[n % RIDES];
                crate::api::bodies::shown_on(cell, (cell.as_dvec3() + 0.5 + off).to_array(), 1.0)
            }
            None => (DVec3::new(p.state[0], p.state[1], p.state[2]) + off).to_array(),
        };
        if p.age <= 1 {
            p.previous = p.position;
        }
        let color: u32 = match speed.abs() as i32 {
            30 => 0xFF_55FF,
            20 => 0x00_84FF,
            _ => 0x22_FF22,
        };
        // `SimpleAnimatedParticle`: from half its life it turns into the full colour and fades.
        let tail = (p.age - p.lifetime / 2).max(0);
        let white = 0.5 * 0.8f32.powi(tail);
        let part = |shift: u32| {
            let c = (color >> shift & 255) as f32 / 255.0;
            c + (1.0 - c) * white
        };
        p.rgba = [part(16), part(8), part(0), 1.0 - tail as f32 / p.lifetime as f32];
        p.frame = (p.age * 7 / p.lifetime).clamp(0, 7) as u32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparks_move_from_the_first_radius_to_the_second() {
        let r = |age| orbit(0, 10.0, age, 40, RADII[1]).length();
        assert!((r(1) - 0.125).abs() < 1e-9);
        assert!(r(5) > r(2) && r(200) < 0.35 + 1e-6);
        assert!(orbit(0, 10.0, 3, 40, RADII[0]).x.abs() < 1e-9);
    }
}
