//! `RedstoneMagnetBlock`, its block entity, `MagnetPair` and the particles along its field.

use super::*;
use mod_api::{ModParticle, ParticleKey, ParticleOptions, ParticleProvider};
use std::sync::Arc;

pub(super) const STRENGTH: &str = "SignalStrength";
const FIELD: &str = "simulated:magnet_field";

/// `SimPhysics`: strength, linear and angular acceleration limits.

/// The moment of a magnet facing `facing`, in its own axes.
fn moment(facing: Direction, signal: i32) -> DVec3 {
    vec(facing).as_dvec3() * (f64::from(signal) / 15.0 * crate::cfg::SIM_REDSTONE_MAGNET_STRENGTH.wide().sqrt())
}

// ───────────────────────── server ─────────────────────────

/// Powered magnets: the moment, and body ticks since the block entity last said so.
static MAGNETS: LazyLock<Mutex<HashMap<Cell, (DVec3, u32)>>> = LazyLock::new(Default::default);

fn magnets<R>(f: impl FnOnce(&mut HashMap<Cell, (DVec3, u32)>) -> R) -> R {
    f(&mut MAGNETS.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(super) fn clear_server() {
    magnets(HashMap::clear);
}

pub(super) fn tick(t: &mut Ticked<'_>) {
    let s = State::new(t.state);
    let best = SIDES.into_iter().map(|d| t.signal(d)).max().unwrap_or(0);
    t.put(STRENGTH, Tag::Int(best), true);
    t.put("IsPowered", Tag::Byte(i8::from(best > 0)), false);
    if s.is("powered") != (best > 0) {
        let new = s.with("powered", if best > 0 { "true" } else { "false" });
        set_state(t.host, t.level, t.pos, &new, BlockUpdateFlags::CLIENTS);
        if best > 0 {
            awards::nearby(t.host, t.level, t.pos, "opposite_attract", 10.0);
        }
    }
    let key = (t.dim.to_owned(), t.pos);
    if best > 0 {
        magnets(|m| m.insert(key, (moment(s.facing().unwrap_or(Direction::North), best), 0)));
    } else {
        magnets(|m| m.remove(&key));
    }
}

struct Magnet {
    body: Option<u64>,
    at: DVec3,
    moment: DVec3,
}

/// Force on the first magnet, and the torques on both; `r` goes from the second to the first.
fn pull(r: DVec3, m1: DVec3, m2: DVec3) -> (DVec3, DVec3, DVec3) {
    let d2 = r.length_squared().max(1e-6);
    let d = d2.sqrt();
    let (near, far) = if d < 1.0 { (1.0, 1.0) } else { (1.0 / (d2 * d2), 1.0 / d2) };
    let (a, b) = (m1.dot(r), m2.dot(r));
    let force = (m2 * a + m1 * b + r * m1.dot(m2) - r * (5.0 * a * b / d2)) * (near / 2.0);
    let torque = |m1: DVec3, m2: DVec3| m1.cross(r * (3.0 * m2.dot(r) / d2) - m2) * (far / 6.0);
    (force, torque(m1, m2), torque(m2, m1))
}

/// `MagnetPair.applyForces` for every pair with a body between them.
pub(super) fn bodies_tick(b: &mut Bodies<'_>) {
    let found: Vec<(IVec3, DVec3)> = magnets(|m| {
        m.retain(|(d, _), v| d != b.dimension || {
            v.1 += 1;
            v.1 < 5
        });
        m.iter().filter(|((d, _), _)| d == b.dimension).map(|((_, p), v)| (*p, v.0)).collect()
    });
    if found.len() < 2 {
        return;
    }
    let all: Vec<Magnet> = found
        .into_iter()
        .map(|(p, m)| {
            let body = b.at(p.to_array());
            let at = p.as_dvec3() + 0.5;
            let world = |v: DVec3| body.and_then(|id| b.to_world(id, v.to_array())).map_or(v, DVec3::from_array);
            let turned = body.and_then(|id| b.direction(id, m.to_array())).map_or(m, DVec3::from_array);
            Magnet { body, at: world(at), moment: turned }
        })
        .collect();
    for (i, one) in all.iter().enumerate() {
        for two in &all[i + 1..] {
            let r = one.at - two.at;
            if one.body == two.body || r.length_squared() >= 64.0 {
                continue;
            }
            let (force, t1, t2) = pull(r, one.moment, two.moment);
            let twist = t1 - t2;
            let mass: f64 = [one, two].iter().filter_map(|m| Some(b.inverse_mass(m.body?, m.at.to_array(), force.to_array()))).sum();
            let inertia: f64 = [one, two].iter().filter_map(|m| Some(b.inverse_inertia(m.body?, twist.to_array()))).sum();
            let limit = |v: f64, max: f64| if v > max { max / v } else { 1.0 };
            let k = limit(force.length() * mass, crate::cfg::SIM_REDSTONE_MAGNET_LINEAR_ACCELERATION_CLAMPING.wide()).min(limit(twist.length() * inertia, crate::cfg::SIM_REDSTONE_MAGNET_ANGULAR_ACCELERATION_CLAMPING.wide())) * bodies::TICK;
            if !k.is_finite() {
                continue;
            }
            for (m, f, t) in [(one, force * k, t1 * k), (two, force * -k, t2 * k)] {
                if let Some(id) = m.body {
                    b.push_named(crate::physics::ForceGroup::Magnetic, id, f.to_array(), m.at.to_array());
                    b.twist(id, t.to_array());
                }
            }
        }
    }
}

// ───────────────────────── client ─────────────────────────

pub(in crate::simulated) struct Seen {
    facing: Direction,
    signal: i32,
    seen: u64,
}

/// `MagnetParticleEmitter`: a point carried along the field lines.
pub(in crate::simulated) struct Emitter {
    near: Vec<(DVec3, DVec3)>,
    at: DVec3,
    nudge: DVec3,
    left: i32,
    negative: bool,
}

impl Emitter {
    /// The direction of the field at `p`; none next to a magnet, where the line ends.
    fn field(&self, p: DVec3) -> Option<DVec3> {
        let mut sum = DVec3::ZERO;
        for (at, m) in self.near.iter().filter(|(_, m)| *m != DVec3::ZERO) {
            let (r, m) = (p - *at, *m * if self.negative { -1.0 } else { 1.0 });
            let d2 = r.length_squared();
            if d2 < 0.2 {
                return None;
            }
            sum += (r * (3.0 * m.dot(r) / d2) - m) / d2;
        }
        Some(sum.normalize_or_zero())
    }

    fn step(&mut self) -> Option<()> {
        let k1 = self.field(self.at)?;
        let k2 = self.field(self.at + k1 * 0.1)?;
        let k3 = self.field(self.at + k2 * 0.1)?;
        let k4 = self.field(self.at + k3 * 0.2)?;
        self.nudge = (k1 + k2 * 2.0 + k3 * 2.0 + k4) / 30.0;
        Some(())
    }
}

pub(super) fn seen(pos: IVec3, s: &State<'_>, data: &Compound) {
    client(|c| {
        let seen = c.ticks;
        c.magnets.insert(pos, Seen { facing: s.facing().unwrap_or(Direction::North), signal: int(data, STRENGTH, 0), seen });
    });
}

/// `spawnParticles` and the emitters. The original runs them on the server and sends each particle.
pub(super) fn client_tick(host: &mut dyn ClientHost) {
    let Some(key) = KEY.get() else { return };
    let r = crate::fx::rand;
    let (all, mut emitters) = client(|c| {
        let now = c.ticks;
        c.magnets.retain(|_, m| now <= m.seen + KEPT);
        let all: Vec<(IVec3, Direction, i32)> = c.magnets.iter().filter(|(_, m)| m.signal > 0).map(|(p, m)| (*p, m.facing, m.signal)).collect();
        (all, std::mem::take(&mut c.emitters))
    });
    let level = host.local_player().and_then(|p| p.entity().level(&*host));
    let solid = |host: &dyn ClientHost, p: IVec3| level.and_then(|l| l.block_state(host, p.to_array())).and_then(|b| host.block_states().is_solid_render(b)) == Some(true);
    for (pos, facing, signal) in &all {
        let share = f64::from(*signal) / 15.0;
        if r() >= 0.1 * share {
            continue;
        }
        let negative = r() < 0.5;
        let dir = vec(*facing) * if negative { -1 } else { 1 };
        if solid(&*host, *pos + dir) {
            continue;
        }
        let dir = dir.as_dvec3();
        let mut offset = crate::potato::offset_randomly(DVec3::ZERO, 0.35);
        offset -= dir * dir.dot(offset);
        let (at, axes) = seen_pose(*pos);
        let near = all
            .iter()
            .filter(|(p, ..)| p == pos || p.as_dvec3().distance_squared(pos.as_dvec3()) < 64.0 || seen_pose(*p).0.distance_squared(at) < 64.0)
            .map(|(p, f, n)| {
                let (o, a) = seen_pose(*p);
                (o, a * moment(*f, *n))
            })
            .collect();
        let mut e = Emitter { near, at: at + axes * (dir * 0.55 + offset), nudge: DVec3::ZERO, left: 4 + (20.0 * share * r()) as i32, negative };
        if e.step().is_some() {
            emitters.push(e);
        }
    }
    emitters.retain_mut(|e| {
        e.left -= 1;
        if e.left < 0 || !matches!(level.and_then(|l| l.block_state(&*host, e.at.floor().as_ivec3().to_array())).and_then(|b| host.block_states().is_air(b)), Some(true)) {
            return false;
        }
        e.at += e.nudge;
        let alive = e.step().is_some();
        let at = crate::potato::offset_randomly(e.at, 0.01);
        let _ = host.add_particle(&ParticleOptions::simple(key.clone()), at.to_array(), [f64::from(u8::from(e.negative)), 0.0, 0.0]);
        alive
    });
    client(|c| c.emitters = emitters);
}

static KEY: OnceLock<ParticleKey> = OnceLock::new();

/// `MagnetFieldParticle`; the velocity says which end it left.
struct Field;

impl ParticleProvider for Field {
    fn tick(&self, p: &mut ModParticle) {
        if p.age <= 1 {
            p.lifetime = 5;
            p.size = (0.1 * (crate::fx::rand() * 0.5 + 0.5) * 2.0 * 0.75) as f32;
            p.rgba = if p.velocity[0] > 0.5 { [0.7, 0.7, 1.0, 0.4] } else { [1.0, 0.7, 0.7, 0.4] };
        }
        p.previous = p.position;
        // `sprites.get(age, 8)` of five.
        p.frame = (p.age * 4 / 8).clamp(0, 4) as u32;
    }
}

pub(super) fn register_particles(e: &mut mod_api::RegisterParticleProvidersEvent<'_>) {
    e.providers.register(FIELD.into(), Arc::new(Field));
}

pub(super) fn register(r: &mut dyn Registrar) {
    let _ = KEY.set(r.particle_key(FIELD));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opposite_poles_attract() {
        let m = |x: f64| DVec3::new(x, 0.0, 0.0);
        // In a row, both facing the same way: north pole to south pole.
        let (f, t1, t2) = pull(DVec3::new(3.0, 0.0, 0.0), m(30.0), m(30.0));
        assert!(f.x < 0.0 && t1.length() < 1e-9 && t2.length() < 1e-9, "{f}");
        assert!(pull(DVec3::new(3.0, 0.0, 0.0), m(30.0), m(-30.0)).0.x > 0.0);
        // At the side of each other a magnet is turned the other way about.
        let (_, t1, _) = pull(DVec3::new(0.0, 2.0, 0.0), m(30.0), DVec3::new(0.0, 0.0, 30.0));
        assert!(t1.y.abs() > 0.0);
    }

    #[test]
    fn field_line_leaves_the_pole() {
        let mut e = Emitter { near: vec![(DVec3::ZERO, DVec3::X * 30.0)], at: DVec3::X * 0.55, nudge: DVec3::ZERO, left: 5, negative: false };
        assert!(e.step().is_some() && (e.nudge - DVec3::X * 0.2).length() < 1e-6);
        e.at = DVec3::X * 0.4;
        assert!(e.step().is_none());
    }
}
