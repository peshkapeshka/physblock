//! Create's fluid particles (`FluidFX`, `FluidStackParticle`, `BasinFluidParticle`): the stream and
//! splash of a spout, liquid pouring out of open pipes, drips on pipe rims, and what moves on a
//! basin. All of it runs on the client; pipes tell it what flows with `PipeMsg`.

use crate::material_potions::Kind as FluidKind;
use crate::fx::rand;
use crate::potato::offset_randomly;
use mod_api::{ClientHost, Compound, LevelRef, ParticleKey, ParticleOptions, ServerHost, Tag};
use rapier3d_f64::glamx::{DVec3, IVec3};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

struct Keys {
    block: ParticleKey,
    water: ParticleKey,
    lava: ParticleKey,
}
static KEYS: OnceLock<Keys> = OnceLock::new();

pub(crate) fn register(r: &mut dyn mod_api::Registrar) {
    let _ = KEYS.set(Keys {
        block: r.particle_key("minecraft:block"),
        water: r.particle_key("minecraft:dripping_water"),
        lava: r.particle_key("minecraft:dripping_lava"),
    });
}

/// `PipeConnection.MAX_PARTICLE_RENDER_DISTANCE`.
const PIPE_RANGE: f64 = 20.0;
/// `PipeConnection.IDLE_PARTICLE_SPAWN_CHANCE`.
const IDLE_CHANCE: f64 = 1.0 / 1000.0;
/// `PipeConnection.RIM_RADIUS`.
const RIM: f64 = 0.25 + 1.0 / 64.0;

const POUR_OUT: i32 = 0;
const POUR_IN: i32 = 1;
const DRIP: i32 = 2;
/// How long a pouring end goes on without news, and how often the server repeats itself.
const POUR_TICKS: i32 = 25;
const REPEAT: i64 = 20;

/// The texture and colour of a fluid on the block atlas.
fn look(id: &str, color: i32) -> Option<(String, u32)> {
    match id {
        "minecraft:water" => Some(("block/water_still".into(), 0x3F76E4)),
        "minecraft:lava" => Some(("block/lava_still".into(), 0xFF_FFFF)),
        crate::material_potions::POTION => Some((crate::material_potions::STILL.into(), color as u32 & 0xFF_FFFF)),
        _ => Some((crate::material_fluids::sprite(id)?.to_owned(), 0xFF_FFFF)),
    }
}

fn color(fluid: &FluidKind) -> i32 {
    if fluid.id() == crate::material_potions::POTION { crate::material_potions::color(fluid) as i32 } else { 0xFF_FFFF }
}

/// `FluidFX.getFluidParticle`: the crumb of a block, with the fluid's texture.
fn options(id: &str, color: i32) -> Option<ParticleOptions> {
    let (sprite, tint) = look(id, color)?;
    Some(ParticleOptions::block(KEYS.get()?.block.clone(), sprite, tint))
}

fn of(fluid: &FluidKind) -> Option<ParticleOptions> {
    options(fluid.id(), color(fluid))
}

// ───────────────────────── spout ─────────────────────────

/// A spout in sight: ticks since it began to pour, the last fluid in it, fillings it finished.
struct Spout {
    age: i32,
    fluid: Option<FluidKind>,
    splash: i32,
}

impl Spout {
    /// One tick with what the server showed last: whether it drips, whether it splashes.
    fn step(&mut self, timer: i32, splash: i32, fluid: Option<FluidKind>) -> (bool, bool) {
        self.age = if timer >= 5 { self.age + 1 } else { 0 };
        // The filling may have taken the last of it (`getRenderedFluid`).
        if fluid.is_some() {
            self.fluid = fluid;
        }
        let done = splash == self.splash.wrapping_add(1);
        self.splash = splash;
        // `processingTicks >= 8` of 20.
        ((1..=12).contains(&self.age), done)
    }
}
static SPOUTS: Mutex<Option<HashMap<IVec3, Spout>>> = Mutex::new(None);

/// `SpoutBlockEntity.tick` on the client. `timer` and `splash` are what the server showed last.
pub(crate) fn spout(host: &mut dyn ClientHost, pos: IVec3, timer: i32, splash: i32, fluid: Option<FluidKind>) {
    let (drips, splashes, fluid) = {
        let mut g = SPOUTS.lock().unwrap_or_else(|e| e.into_inner());
        let s = g.get_or_insert_with(HashMap::new).entry(pos).or_insert(Spout { age: 0, fluid: None, splash });
        let (drips, splashes) = s.step(timer, splash, fluid);
        (drips, splashes, s.fluid.clone())
    };
    if !drips && !splashes {
        return;
    }
    let Some(fluid) = fluid else { return };
    if drips && let Some(o) = of(&fluid) {
        host.add_particle(&o, (pos.as_dvec3() + DVec3::new(0.5, 0.0, 0.5)).to_array(), [0.0, -0.1, 0.0]);
    }
    if !splashes {
        return;
    }
    // `spawnSplash`.
    let Some(o) = of(&fluid) else { return };
    let at = pos.as_dvec3() + DVec3::new(0.5, 0.5 - 2.0 + 5.0 / 16.0, 0.5);
    for _ in 0..20 {
        let m = offset_randomly(DVec3::ZERO, 0.125);
        host.add_particle(&o, at.to_array(), [m.x, m.y.abs(), m.z]);
    }
}

// ───────────────────────── basin ─────────────────────────

/// `BasinFluidParticle`: a flat patch on the liquid.
struct Patch {
    sprite: String,
    tint: u32,
    /// Fades in and out in place (None) or drifts from the middle to here.
    target: Option<(f64, f64)>,
    x: f64,
    z: f64,
    y: f64,
    lift: f64,
    age: i32,
    uv: (f32, f32),
}

impl Patch {
    fn life(&self) -> i32 {
        if self.target.is_some() { 20 } else { 60 }
    }
    /// Place inside the block and half width at `age`.
    fn at(&self, age: f64) -> (f64, f64, f64) {
        let part = age / f64::from(self.life());
        match self.target {
            Some((x, z)) => (0.5 + (x - 0.5) * part, 0.5 + (z - 0.5) * part, (part / 8.0).max(1.0 / 32.0)),
            None => (self.x, self.z, (1.0 - ((age - f64::from(self.life() / 2)).abs() / f64::from(self.life()))) / 8.0),
        }
    }
}

static BASINS: Mutex<Option<HashMap<IVec3, Vec<Patch>>>> = Mutex::new(None);

/// `BasinBlockEntity.createFluidParticles` and the mixer's `spillParticle` for fluids. `out` is
/// what left through the spout in the last ten ticks, `speed` that of the mixer above.
pub(crate) fn basin(host: &mut dyn ClientHost, pos: IVec3, tanks: &[(FluidKind, u32)], moving: bool, out: &[FluidKind], facing: IVec3, speed: f64, ticks: i64) {
    if facing.y == 0 {
        let dir = facing.as_dvec3();
        let at = pos.as_dvec3() + 0.5 + dir * 0.65 - DVec3::Y * 0.25;
        for _ in 0..2 {
            for o in out.iter().filter_map(of) {
                let m = offset_randomly(dir / 16.0 - DVec3::Y / 16.0, 1.0 / 16.0);
                host.add_particle(&o, at.to_array(), m.to_array());
            }
        }
    }
    if moving && speed != 0.0 {
        for o in tanks.iter().filter_map(|t| of(&t.0)) {
            let (offset, motion) = crate::fx::swirl_path(0.25, speed, 0.25);
            host.add_particle(&o, (pos.as_dvec3() + DVec3::new(0.5, 0.75, 0.5) + offset).to_array(), motion.to_array());
        }
    }
    let total: u32 = tanks.iter().map(|t| t.1).sum();
    let level = (f64::from(total) / 2000.0).clamp(0.0, 1.0) * 0.75 + 0.125;
    let mut g = BASINS.lock().unwrap_or_else(|e| e.into_inner());
    let all = g.get_or_insert_with(HashMap::new);
    if let Some(list) = all.get_mut(&pos) {
        for p in list.iter_mut() {
            p.age += 1;
            if p.age % 2 == 0 {
                p.y = level + p.lift;
            }
        }
        list.retain(|p| p.age < p.life());
        if list.is_empty() {
            all.remove(&pos);
        }
    }
    if tanks.len() < 2 || total == 0 || !moving && rand() > 0.125 {
        return;
    }
    let turn = (ticks * 18).rem_euclid(360) as f64;
    for (i, (f, _)) in tanks.iter().enumerate() {
        let Some((sprite, tint)) = look(f.id(), color(f)) else { continue };
        let target = moving.then(|| {
            let a = (360.0 / tanks.len() as f64 * (i + 1) as f64 + turn).to_radians();
            (0.5 + a.cos() * 0.375, 0.5 - a.sin() * 0.375)
        });
        let lift = rand() / 32.0;
        all.entry(pos).or_default().push(Patch {
            sprite,
            tint,
            target,
            x: 0.125 + 0.75 * rand(),
            z: 0.125 + 0.75 * rand(),
            y: level + 1.0 / 32.0 + lift,
            lift,
            age: 0,
            uv: (rand() as f32 * 3.0, rand() as f32 * 3.0),
        });
    }
}

/// The patches of the basin at `pos`, drawn with the basin.
pub(crate) fn draw_basin(draw: &mut dyn mod_api::BlockEntityDrawContext, pos: IVec3) {
    let g = BASINS.lock().unwrap_or_else(|e| e.into_inner());
    let Some(list) = g.as_ref().and_then(|m| m.get(&pos)) else { return };
    let partial = f64::from(draw.partial());
    for p in list {
        let (x, z, half) = p.at(f64::from(p.age) + partial);
        let half = half.max(0.0);
        let shade = |s: u32| ((p.tint >> s & 255) * 4 / 5) << s;
        let uv = [p.uv.0, p.uv.1, p.uv.0 + 1.0, p.uv.1 + 1.0].map(|v| v * 4.0);
        let top = mod_api::CubeFace::new(&p.sprite).with_uv(uv);
        let at = |x: f64, z: f64| [x, p.y, z].map(|v| (v * 16.0) as f32);
        let _ = draw.cube(at(x - half, z - half), at(x + half, z + half), [None, Some(top), None, None, None, None], shade(0) | shade(8) | shade(16));
    }
}

// ───────────────────────── pipes ─────────────────────────

/// An open end that pours (or stopped: `on` false), or a drip on a rim.
#[derive(Clone, Debug, PartialEq, mod_api::PayloadCodec)]
pub struct PipeMsg {
    pub kind: i32,
    pub on: bool,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    /// `Direction` out of the pipe: -y, +y, -z, +z, -x, +x.
    pub side: i32,
    pub fluid: String,
    pub color: i32,
}

pub(crate) static TO_CLIENT: OnceLock<mod_api::ToClient<PipeMsg>> = OnceLock::new();

const SIDES: [IVec3; 6] = [IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X];

/// A pipe side: its cell, the way out, whether the fluid comes in there.
pub(crate) type Pour = (IVec3, IVec3, bool);

#[derive(Default)]
struct Sent {
    pours: HashMap<Pour, FluidKind>,
    wet: HashSet<IVec3>,
}
static SENT: Mutex<Option<HashMap<String, Sent>>> = Mutex::new(None);

pub(crate) fn server_clear() {
    *SENT.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// What flows this tick: `pours` through open ends, `flows` in the pipes; `open` tells whether a
/// pipe opens to a side.
pub(crate) fn server_pipes(
    host: &mut dyn ServerHost,
    dim: &str,
    level: LevelRef,
    pours: HashMap<Pour, FluidKind>,
    flows: &HashMap<IVec3, Vec<FluidKind>>,
    open: &dyn Fn(&dyn mod_api::Host, IVec3, IVec3) -> bool,
) {
    let now = level.game_time(&*host).unwrap_or(0);
    let old = SENT.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).remove(dim).unwrap_or_default();
    let mut out = Vec::new();
    let msg = |kind: i32, on: bool, p: IVec3, side: IVec3, f: &FluidKind| PipeMsg {
        kind,
        on,
        x: p.x,
        y: p.y,
        z: p.z,
        side: SIDES.iter().position(|d| *d == side).unwrap_or(0) as i32,
        fluid: f.id().to_owned(),
        color: color(f),
    };
    let kind = |inbound: bool| if inbound { POUR_IN } else { POUR_OUT };
    for (k, f) in &old.pours {
        if !pours.contains_key(k) {
            out.push(msg(kind(k.2), false, k.0, k.1, f));
        }
    }
    for (k, f) in &pours {
        if now % REPEAT == 0 || old.pours.get(k) != Some(f) {
            out.push(msg(kind(k.2), true, k.0, k.1, f));
        }
    }
    for (p, fluids) in flows {
        let Some(f) = fluids.first() else { continue };
        // `particleSplashNextTick`: the flow has just reached this pipe.
        let fresh = !old.wet.contains(p);
        for side in SIDES {
            if (fresh || rand() < IDLE_CHANCE)
                && !pours.contains_key(&(*p, side, false))
                && !pours.contains_key(&(*p, side, true))
                && open(&*host, *p, side)
            {
                out.push(msg(DRIP, true, *p, side, f));
            }
        }
    }
    let sent = Sent { pours, wet: flows.keys().copied().collect() };
    SENT.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(dim.to_owned(), sent);
    if out.is_empty() {
        return;
    }
    let Some(tok) = TO_CLIENT.get() else { return };
    for p in host.players().server_players() {
        let e = p.entity();
        if !e.level(&*host).and_then(|l| l.dimension().id(&*host)).is_some_and(|d| d == dim) {
            continue;
        }
        let Some(at) = e.position(&*host).map(DVec3::from_array) else { continue };
        for m in &out {
            // A little further than they show, for a player who walks closer.
            if at.distance(DVec3::new(m.x.into(), m.y.into(), m.z.into()) + 0.5) < PIPE_RANGE + 12.0 {
                let _ = tok.send(host, p, m);
            }
        }
    }
}

#[derive(Default)]
struct Pipes {
    pours: HashMap<(IVec3, i32, i32), (PipeMsg, i32)>,
    drips: Vec<PipeMsg>,
}
static PIPES: Mutex<Option<Pipes>> = Mutex::new(None);

pub(crate) fn on_pipe(m: PipeMsg) {
    let mut g = PIPES.lock().unwrap_or_else(|e| e.into_inner());
    let c = g.get_or_insert_with(Pipes::default);
    let key = (IVec3::new(m.x, m.y, m.z), m.side, m.kind);
    if m.kind == DRIP {
        if c.drips.len() < 256 {
            c.drips.push(m);
        }
    } else if m.on {
        c.pours.insert(key, (m, POUR_TICKS));
    } else {
        c.pours.remove(&key);
    }
}

pub(crate) fn client_clear() {
    *PIPES.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *SPOUTS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *BASINS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub(crate) fn client_tick(host: &mut dyn ClientHost) {
    let work: Vec<PipeMsg> = {
        let mut g = PIPES.lock().unwrap_or_else(|e| e.into_inner());
        let Some(c) = g.as_mut() else { return };
        c.pours.retain(|_, v| {
            v.1 -= 1;
            v.1 > 0
        });
        c.pours.values().map(|v| v.0.clone()).chain(c.drips.drain(..)).collect()
    };
    if work.is_empty() {
        return;
    }
    let Some(eye) = host.local_player().and_then(|p| p.entity().position(&*host)).map(DVec3::from_array) else { return };
    let Some(keys) = KEYS.get() else { return };
    for m in work {
        let center = DVec3::new(m.x.into(), m.y.into(), m.z.into()) + 0.5;
        let Some(side) = usize::try_from(m.side).ok().and_then(|i| SIDES.get(i)) else { continue };
        if eye.distance(center) > PIPE_RANGE {
            continue;
        }
        let dir = side.as_dvec3();
        // `VecHelper.axisAlingedPlaneOf`.
        let plane = DVec3::ONE - dir.abs();
        let (at, motion) = if m.kind == DRIP {
            // `FluidFX.spawnRimParticles`.
            let v = offset_randomly(DVec3::ZERO, 1.0).normalize_or_zero();
            let v = v.clamp(DVec3::splat(-RIM), DVec3::splat(RIM)) * plane + dir * (0.45 + rand() / 16.0);
            (v + center, v * 0.05)
        } else {
            // `FluidFX.spawnPouringLiquid`.
            let v = offset_randomly(DVec3::ZERO, RIM * 0.75) * plane + dir * (0.5 + rand() / 4.0);
            let motion = v / 4.0;
            let at = v + center;
            if m.kind == POUR_IN {
                let at = at + motion;
                (at, (center + dir * 0.5 - at) / 16.0)
            } else {
                (at, motion)
            }
        };
        let o = match m.fluid.as_str() {
            "minecraft:water" if m.kind == DRIP => Some(ParticleOptions::simple(keys.water.clone())),
            "minecraft:lava" if m.kind == DRIP => Some(ParticleOptions::simple(keys.lava.clone())),
            id => options(id, m.color),
        };
        if let Some(o) = o {
            host.add_particle(&o, [at.x, at.y - 1.0 / 16.0, at.z], motion.to_array());
        }
    }
}

/// What a basin or spout showed: a number of its tag.
pub(crate) fn int(c: &Compound, key: &str) -> i32 {
    match c.get(&key.into()) {
        Some(Tag::Int(v)) => *v,
        _ => -1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn patch(target: Option<(f64, f64)>) -> Patch {
        Patch { sprite: String::new(), tint: 0, target, x: 0.3, z: 0.7, y: 0.5, lift: 0.0, age: 0, uv: (0.0, 0.0) }
    }

    #[test]
    fn a_spout_splashes_once_for_every_filling_and_not_for_one_called_off() {
        let water = || Some(FluidKind::plain("minecraft:water"));
        let mut s = Spout { age: 0, fluid: None, splash: 3 };
        let drips = (0..16).filter(|_| s.step(20, 3, water()).0).count();
        assert_eq!(drips, 12);
        // The item changed at once, so the timer is already reset; the tank is empty.
        assert_eq!(s.step(-1, 4, None), (false, true));
        assert!(s.fluid.is_some());
        assert_eq!(s.step(-1, 4, None), (false, false));
        s.step(20, 4, water());
        assert_eq!(s.step(-1, 4, water()), (false, false));
        // Loaded anew by the server.
        assert_eq!(s.step(-1, 0, water()), (false, false));
    }

    #[test]
    fn a_patch_grows_as_it_drifts_out_or_fades_in_place() {
        let p = patch(Some((0.875, 0.5)));
        assert_eq!(p.at(0.0), (0.5, 0.5, 1.0 / 32.0));
        assert_eq!(p.at(20.0), (0.875, 0.5, 0.125));
        let p = patch(None);
        assert_eq!(p.at(30.0), (0.3, 0.7, 0.125));
        assert_eq!(p.at(60.0).2, 0.0625);
    }
}
