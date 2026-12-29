//! Поток воздуха за винтом: толкает существ и виден частицами. Числа — Create Aeronautics (MIT).
//!
//! На сервере зовите [`push`] каждый тик, пока винт крутится, на клиенте — [`show`]: он же
//! толкает самого игрока, чьё движение ведёт клиент.

use super::bodies::Bodies;
use mod_api::{ClientHost, ClipBlock, ClipFluid, EquipmentSlot, Host, LevelRef, LivingRef, ParticleKey, ParticleOptions, Registrar, ServerHost};
use rapier3d_f64::glamx::DVec3;
use std::sync::{Arc, Mutex, OnceLock};

/// Какую обработку даёт поток вентилятора Create, пройдя сквозь блок.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Processing {
    Blasting,
    Smoking,
    Haunting,
    Splashing,
}

static CATALYSTS: super::Table<Processing> = super::Table::new();
static TRANSPARENT: super::Table<()> = super::Table::new();

/// Блок-катализатор: поток вентилятора проходит сквозь него и обрабатывает предметы дальше.
pub fn catalyst(block: &str, kind: Processing) {
    CATALYSTS.set(block, kind);
    transparent(block);
}

/// Поток вентилятора проходит сквозь блок, хотя он твёрдый (как тег `create:fan_transparent`).
pub fn transparent(block: &str) {
    TRANSPARENT.set(block, ());
}

pub(crate) fn processing(block: &str) -> Option<Processing> {
    CATALYSTS.get(block).copied()
}

pub(crate) fn passes(block: &str) -> bool {
    TRANSPARENT.get(block).is_some()
}

/// Как быстро поток слабеет с расстоянием и сколько тиков живёт его частица.
const FRICTION: f64 = 0.2;
const LIFETIME: i32 = 20;
/// Ускорение, при котором существо висит на краю потока.
const HOLD: f64 = 0.55;
const MAX_ACCELERATION: f64 = 5.0;

/// Кольцо лопастей: насколько оно впереди середины блока и его радиусы.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    pub offset: f64,
    pub inner: f64,
    pub outer: f64,
}

/// Поток винта. Клетка и направление — в сетке, где стоит блок (мир или участок тела).
#[derive(Clone, Copy, Debug)]
pub struct Flow<'a> {
    pub pos: [i32; 3],
    /// Ось потока, единичная.
    pub direction: [f64; 3],
    /// Скорость воздуха, м/с; отрицательная — против `direction`.
    pub airflow: f64,
    pub layers: &'a [Layer],
}

/// Частицы потока.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    /// Сколько частиц за тик просит винт, до сглаживания.
    pub amount: f64,
    pub smoothing: f64,
    pub max: u32,
}

/// Поток в мире.
#[derive(Clone, Debug)]
struct Wind {
    center: DVec3,
    dir: DVec3,
    /// Блоков за тик.
    flow: f64,
    pressure: f64,
    layers: Vec<Layer>,
}

impl Wind {
    fn new(f: &Flow<'_>, center: DVec3, dir: DVec3, pressure: f64) -> Option<Wind> {
        let flow = f.airflow / 20.0;
        let dir = dir.normalize_or_zero();
        (flow.is_finite() && flow != 0.0 && dir != DVec3::ZERO && !f.layers.is_empty()).then(|| Wind { center, dir, flow, pressure, layers: f.layers.to_vec() })
    }

    /// Докуда долетают частицы, со знаком потока.
    fn range(&self) -> f64 {
        self.flow.signum() * (self.flow.abs() * FRICTION * LIFETIME as f64 + 1.0).ln() / FRICTION
    }

    fn radius(&self) -> f64 {
        self.layers.iter().map(|l| l.outer).fold(0.0, f64::max)
    }

    /// Коробка мира вокруг всего потока.
    fn bounds(&self) -> (DVec3, DVec3) {
        let (mut lo, mut hi) = (DVec3::INFINITY, DVec3::NEG_INFINITY);
        for l in &self.layers {
            for end in [l.offset, l.offset + self.range()] {
                let p = self.center + self.dir * end;
                (lo, hi) = (lo.min(p), hi.max(p));
            }
        }
        let side = (DVec3::ONE - self.dir * self.dir).max(DVec3::ZERO).map(f64::sqrt) * self.radius();
        (lo - side, hi + side)
    }

    /// Сила потока в точке (0–1) и расстояние до ближайшего кольца позади неё.
    fn strength(&self, at: DVec3) -> Option<(f64, f64)> {
        let rel = at - self.center;
        let along = rel.dot(self.dir);
        let side = (rel - self.dir * along).length_squared();
        let mut best: Option<(f64, f64)> = None;
        for l in &self.layers {
            let ahead = (along - l.offset) * self.flow.signum();
            if ahead <= 0.0 || side >= l.outer * l.outer {
                continue;
            }
            // В дыре кольца поток быстро слабеет к середине.
            let hole = if l.inner > 0.0 && side < l.inner * l.inner { ((l.inner * l.inner - side) / (l.inner * l.outer)).powi(2) * 12.0 } else { 0.0 };
            let s = (-ahead * FRICTION - hole).exp();
            best = Some(best.map_or((s, ahead), |(a, b)| (a.max(s), b.min(ahead))));
        }
        best
    }

    /// Луч, на котором потоку до точки ничего не должно мешать.
    fn ray(&self, at: DVec3) -> Option<(DVec3, DVec3)> {
        self.strength(at).map(|(_, ahead)| (at - self.dir * self.flow.signum() * ahead, at))
    }

    fn push(&self, v: DVec3, at: DVec3, sneaking: bool) -> Option<DVec3> {
        let (strength, _) = self.strength(at)?;
        let modifier = if sneaking { 0.125 } else { 1.0 };
        let want = FRICTION * LIFETIME as f64 * HOLD * self.flow * modifier * strength * self.pressure.min(1.0);
        let limit = DVec3::splat(MAX_ACCELERATION);
        Some(v + (self.dir * want - v).clamp(-limit, limit) / 8.0)
    }
}

fn clear(host: &dyn Host, level: LevelRef, (from, to): (DVec3, DVec3)) -> bool {
    level.clip(host, from.to_array(), to.to_array(), ClipBlock::Collider, ClipFluid::Any).is_none_or(|h| h.miss)
}

/// Тяжёлые ботинки держат на месте.
fn heavy(host: &dyn Host, ent: mod_api::EntityRef) -> bool {
    LivingRef::new(ent).equipment(host, EquipmentSlot::Feet).is_some_and(|s| crate::diving::is_boots(&s.item().id(host).to_string()))
}

/// Сервер: толкнуть существ в потоке. Игроков двигает их клиент ([`show`]).
pub fn push(host: &mut dyn ServerHost, bodies: &Bodies<'_>, flow: &Flow<'_>) {
    let middle = flow.pos.map(|v| v as f64 + 0.5);
    let body = bodies.at(flow.pos);
    let center = body.and_then(|b| bodies.to_world(b, middle)).unwrap_or(middle);
    let dir = body.and_then(|b| bodies.direction(b, flow.direction)).unwrap_or(flow.direction);
    let Some(wind) = Wind::new(flow, DVec3::from_array(center), DVec3::from_array(dir), bodies.air_pressure(center[1])) else { return };
    push_in(host, bodies.level, &wind);
}

fn push_in(host: &mut dyn ServerHost, level: LevelRef, wind: &Wind) {
    let (lo, hi) = wind.bounds();
    for ent in level.entities_in(&*host, lo.to_array(), hi.to_array()).unwrap_or_default() {
        if crate::mech::is_player(&*host, ent) || heavy(&*host, ent) {
            continue;
        }
        let (Some([a, b]), Some(v)) = (ent.bounding_box(&*host), ent.velocity(&*host)) else { continue };
        let at = (DVec3::from_array(a) + DVec3::from_array(b)) / 2.0;
        let sneaking = ent.is_shift_key_down(&*host).unwrap_or(false);
        let Some(v) = wind.push(DVec3::from_array(v), at, sneaking) else { continue };
        if wind.ray(at).is_some_and(|r| clear(&*host, level, r)) {
            let _ = ent.set_velocity(host, v.to_array());
            let _ = ent.set_fall_distance(host, 0.0);
        }
    }
}

// ───────────────────────── клиент ─────────────────────────

/// Потоки вокруг игрока: действующие и собранные за этот тик.
static AROUND: Mutex<[Vec<Wind>; 2]> = Mutex::new([Vec::new(), Vec::new()]);

struct Keys {
    air: ParticleKey,
    dust: ParticleKey,
    splash: ParticleKey,
    smoke: ParticleKey,
}

static KEYS: OnceLock<Keys> = OnceLock::new();

pub(crate) fn register(r: &mut dyn Registrar) {
    let _ = KEYS.set(Keys {
        air: r.particle_key("physblock:air_propeller"),
        dust: r.particle_key("minecraft:dust_plume"),
        splash: r.particle_key("minecraft:splash"),
        smoke: r.particle_key("minecraft:smoke"),
    });
}

/// Конец тика клиента: собранное действует до конца следующего.
pub(crate) fn client_end() {
    let mut all = AROUND.lock().unwrap_or_else(|e| e.into_inner());
    all[0] = std::mem::take(&mut all[1]);
}

/// Скорость игрока с потоками вокруг него.
pub(crate) fn player_push(at: DVec3, v: DVec3, sneaking: bool) -> Option<DVec3> {
    let all = AROUND.lock().unwrap_or_else(|e| e.into_inner());
    all[0].iter().fold(None, |now: Option<DVec3>, w| w.push(now.unwrap_or(v), at, sneaking).or(now))
}

fn rand() -> f64 {
    crate::fx::rand()
}

/// Клиент, каждый тик: частицы потока и его действие на игрока. `points` даёт случайную точку
/// лопастей относительно середины блока, в его сетке.
pub fn show(host: &mut dyn ClientHost, flow: &Flow<'_>, look: Look, points: &mut dyn FnMut() -> [f64; 3]) {
    let Some(player) = host.local_player().map(|p| p.entity()) else { return };
    let (Some(level), Some([a, b])) = (player.level(&*host), player.bounding_box(&*host)) else { return };
    let middle = DVec3::from_array(flow.pos.map(|v| v as f64 + 0.5));
    let shown = |p: DVec3| DVec3::from_array(super::bodies::shown(p.to_array()));
    let center = shown(middle);
    let turn = |d: DVec3| shown(middle + d) - center;
    let me = (DVec3::from_array(a) + DVec3::from_array(b)) / 2.0;
    if center.distance(me) > 96.0 {
        return;
    }
    let pressure = crate::air_pressure(center.y, world_top(&*host, level));
    let Some(wind) = Wind::new(flow, center, turn(DVec3::from_array(flow.direction)), pressure) else { return };
    if wind.ray(me).is_some_and(|r| clear(&*host, level, r)) && !crate::diving::heavy_boots() {
        AROUND.lock().unwrap_or_else(|e| e.into_inner())[1].push(wind.clone());
    }
    let Some(keys) = KEYS.get() else { return };
    let speed = wind.flow.clamp(-5.0, 5.0);
    let mut count = look.amount * pressure;
    if look.smoothing > 0.0 {
        count = (count / look.smoothing + 1.0).ln() * look.smoothing;
    }
    let count = ((count + rand()) as u32).min(look.max);
    for _ in 0..count {
        let from = center + turn(DVec3::from_array(points()));
        let nudge = speed * rand();
        let v = wind.dir * speed * (-FRICTION * nudge.abs()).exp();
        let at = from + wind.dir * nudge;
        // Докуда лететь: частица провайдера мир не видит, поэтому стена меряется заранее.
        let end = at + wind.dir * wind.range() * 1.5;
        let free = level.clip(&*host, at.to_array(), end.to_array(), ClipBlock::Collider, ClipFluid::None).filter(|h| !h.miss).map_or(1.0e4, |h| DVec3::from_array(h.location).distance(at));
        host.add_particle_data(&ParticleOptions::simple(keys.air), [free as f32, 0.0, 0.0, 0.0], at.to_array(), v.to_array());
    }
    for _ in 0..count / 4 + 1 {
        let from = center + turn(DVec3::from_array(points()));
        let to = from + wind.dir * 1.3 * wind.range() * rand().sqrt();
        let Some(hit) = level.clip(&*host, from.to_array(), to.to_array(), ClipBlock::Collider, ClipFluid::Any).filter(|h| !h.miss) else { continue };
        let at = DVec3::from_array(hit.location);
        if at.distance_squared(from) <= 1.0 {
            continue;
        }
        let normal = face(hit.face);
        let drop = |x: DVec3, axis: DVec3, k: f64| x - axis * (k * x.dot(axis));
        // Воздух растекается по поверхности от середины струи.
        let out = drop(drop((from - center) / wind.radius().max(0.1), wind.dir, 1.0), normal, 1.0) * -wind.flow.signum();
        let v = (drop(wind.dir, normal, 1.2) - out) * wind.flow * 0.8;
        host.add_particle(&ParticleOptions::simple(keys.dust), at.to_array(), v.to_array());
        let state = level.block_state(&*host, hit.block).and_then(|s| host.block_state_string(s)).unwrap_or_default();
        match crate::kinetics::block_of(&state) {
            "minecraft:water" => _ = host.add_particle(&ParticleOptions::simple(keys.splash), at.to_array(), [0.0; 3]),
            "minecraft:lava" => _ = host.add_particle(&ParticleOptions::simple(keys.smoke), at.to_array(), [0.0; 3]),
            _ => {}
        }
    }
}

pub(crate) fn world_top(host: &dyn Host, level: LevelRef) -> f64 {
    level.dimension_shape(host).map_or(320.0, |s| s.min_y as f64 + s.height as f64)
}

fn face(f: mod_api::BlockFace) -> DVec3 {
    use mod_api::BlockFace as F;
    match f {
        F::Down => DVec3::NEG_Y,
        F::Up => DVec3::Y,
        F::North => DVec3::NEG_Z,
        F::South => DVec3::Z,
        F::West => DVec3::NEG_X,
        F::East => DVec3::X,
        _ => DVec3::ZERO,
    }
}

/// Строки очков винта: имя, тяга (пН) и скорость воздуха (м/с). `name` — ключ перевода без
/// `block.`: `aeronautics.wooden_propeller`.
pub fn lines(host: &dyn ClientHost, tip: &mut super::goggles::Tooltip<'_>, name: &str, thrust: f64, airflow: f64) {
    use super::goggles::{AQUA, GRAY};
    let tr = |key: &str| host.translate(key).unwrap_or_else(|| key.to_owned());
    tip.blank();
    tip.title(format!("{}:", tr(&format!("block.{name}"))));
    for (key, unit, v) in [("thrust", "pn", thrust), ("airflow", "meters_per_second", airflow)] {
        let text = tr(&format!("aeronautics.propeller.{key}"));
        let (a, b) = text.split_once("%s").unwrap_or((&text, ""));
        let value = tr(&format!("aeronautics.unit.{unit}")).replacen("%s", &format!("{:.2}", v.abs()), 1);
        tip.spans(1, vec![(a.to_owned(), GRAY), (value, AQUA), (b.to_owned(), GRAY)]);
    }
}

/// Случайная точка кольца лопастей, что смотрят вдоль `axis`.
pub fn ring(layer: &Layer, axis: [f64; 3]) -> [f64; 3] {
    let n = DVec3::from_array(axis);
    let (a, b) = n.any_orthonormal_pair();
    let r = (layer.inner * layer.inner + (layer.outer * layer.outer - layer.inner * layer.inner) * rand()).sqrt();
    let (s, c) = (rand() * std::f64::consts::TAU).sin_cos();
    (n * layer.offset + (a * c + b * s) * r).to_array()
}

/// Клуб воздуха: летит по инерции, тормозит и бледнеет кадрами; в `state` — сколько до стены.
struct Air;

impl mod_api::ParticleProvider for Air {
    fn tick(&self, p: &mut mod_api::ModParticle) {
        if p.age <= 1 {
            p.lifetime = LIFETIME;
            p.size = (0.1 * (rand() * 0.5 + 0.5) * 2.0 * 0.75) as f32;
            p.rgba = [1.0, 1.0, 1.0, 0.25];
        }
        p.frame = (p.age.max(0) as u32 * 8 / LIFETIME as u32).min(7);
        let v = DVec3::from_array(p.velocity);
        let step = v.length().min(p.state[0].max(0.0));
        p.state[0] -= step;
        p.position = (DVec3::from_array(p.position) + v.normalize_or_zero() * step).to_array();
        p.velocity = (v * (1.0 - (FRICTION * v.length()).min(0.5))).to_array();
    }
}

pub(crate) fn register_particles(e: &mut mod_api::RegisterParticleProvidersEvent<'_>) {
    e.providers.register("physblock:air_propeller".into(), Arc::new(Air));
}

// ───────────────────────── обычные винты physblock ─────────────────────────

/// Кольцо обычного винта.
pub(crate) fn simple(andesite: bool) -> Layer {
    Layer { offset: 3.0 / 16.0, inner: 0.0, outer: if andesite { 1.0 } else { 1.5 } }
}

/// Частицы обычного винта на скорости `rpm`.
pub(crate) fn simple_look(rpm: f64) -> Look {
    Look { amount: 0.12 * 0.3 * rpm.abs(), smoothing: 2.0, max: 5 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wind(airflow: f64, layers: &[Layer]) -> Wind {
        Wind::new(&Flow { pos: [0; 3], direction: [0.0, 1.0, 0.0], airflow, layers }, DVec3::ZERO, DVec3::Y, 1.0).unwrap()
    }

    #[test]
    fn wind_lifts_what_is_in_front_and_fades() {
        let w = wind(20.0, &[Layer { offset: 0.0, inner: 0.0, outer: 1.0 }]);
        let v = |y: f64| w.push(DVec3::ZERO, DVec3::new(0.5, y, 0.0), false).map(|v| v.y);
        assert!(v(1.0).unwrap() > v(4.0).unwrap() && v(4.0).unwrap() > 0.0);
        assert_eq!(v(-1.0), None);
        assert_eq!(w.push(DVec3::ZERO, DVec3::new(1.5, 1.0, 0.0), false), None);
        // Обратный поток действует с другой стороны и толкает туда же.
        let back = wind(-20.0, &[Layer { offset: 0.0, inner: 0.0, outer: 1.0 }]);
        assert!(back.push(DVec3::ZERO, DVec3::new(0.0, -1.0, 0.0), false).unwrap().y < 0.0);
        assert!((w.range() - 5.0f64.ln() / 0.2).abs() < 1e-9 && (back.range() + w.range()).abs() < 1e-9);
    }

    #[test]
    fn the_hole_of_a_ring_is_calm() {
        let w = wind(20.0, &[Layer { offset: 1.0, inner: 3.0, outer: 5.0 }]);
        let s = |x: f64| w.strength(DVec3::new(x, 2.0, 0.0)).unwrap().0;
        assert!(s(4.0) > 0.8 && s(0.0) < 0.05);
        let (lo, hi) = w.bounds();
        assert!(lo.x == -5.0 && hi.z == 5.0 && lo.y == 1.0);
    }
}
