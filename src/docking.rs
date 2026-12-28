//! Create Simulated (MIT) — DockingConnectorBlock, DockingConnectorBlockEntity, DockingConnectorPair,
//! MagnetPair, PairedDockingConnectorBlock, DockingConnectorRenderer и их хранилища. Два выдвинутых
//! стыка притягиваются, сцепляют тела намертво и передают друг другу предметы и жидкость.
use super::*;
use crate::spring::{facing_of, pack, unpack};
use mod_api::{BlockEntityPart, BlockPart, Compound, FLUIDS, FluidResource, HostTransaction, ITEMS, ItemResource, Registrar, ResourceHandler, Tag, Transaction};
use rapier3d_f64::glamx::DQuat;
use std::sync::{LazyLock, Mutex};

pub(crate) const ID: &str = "simulated:docking_connector";
pub(crate) const PAIRED: &str = "simulated:paired_docking_connector";
const PARTS: &str = "simulated:block/docking_connector/";
/// `SimPhysics`: сила, пределы ускорений, допуски стыковки.
/// `getDampingRatio`
const DAMPING: f64 = 0.8;
/// `DockingConnectorTank`: мБ
const TANK: u32 = 1000;
const MOVING: u32 = 100;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Phase {
    #[default]
    Unpowered,
    Extended,
    Locking,
    Locked,
}

/// Что хранит блок-сущность.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Data {
    powered: bool,
    extension: f32,
    feet: f32,
    other: Option<IVec3>,
}

impl Data {
    fn read(c: &Compound) -> Data {
        let float = |k: &str| match c.get(&k.into()) {
            Some(Tag::Float(v)) => f32::from_bits(*v),
            _ => 0.0,
        };
        Data {
            powered: matches!(c.get(&"IsPowered".into()), Some(Tag::Byte(1))),
            extension: float("Extension"),
            feet: float("Feet"),
            other: match c.get(&"OtherConnector".into()) {
                Some(Tag::Long(v)) => Some(unpack(*v)),
                _ => None,
            },
        }
    }

    fn write(self, c: &mut Compound) {
        c.insert("IsPowered".into(), Tag::Byte(self.powered as i8));
        c.insert("Extension".into(), Tag::Float(self.extension.to_bits()));
        c.insert("Feet".into(), Tag::Float(self.feet.to_bits()));
        match self.other {
            Some(o) => _ = c.insert("OtherConnector".into(), Tag::Long(pack(o))),
            None => _ = c.remove(&"OtherConnector".into()),
        }
    }

    /// `isExtended`
    fn out(self) -> bool {
        self.powered && self.extension >= 1.0
    }
}

/// `LerpedFloat` с линейной погоней.
fn chase(v: f32, goal: f32, step: f32) -> f32 {
    if (goal - v).abs() <= step { goal } else { v + step * (goal - v).signum() }
}

#[derive(Clone, Copy, Debug)]
struct Live {
    data: Data,
    facing: IVec3,
    phase: Phase,
    /// `closestPairDistance`
    near: f64,
    /// Сводит этот стык (`constraintSmoother`): начальный сдвиг и поворот.
    pull: Option<Pull>,
    /// Пара восстановлена из сохранения или после сборки: защёлкнуть сразу.
    fresh: bool,
    missing: u32,
    /// Пары сменились не из блок-сущности — записать.
    save: bool,
}

#[derive(Clone, Copy, Debug)]
struct Pull {
    /// Клетка другого стыка.
    to: IVec3,
    /// Откуда начал свой кончик, в сетке другого тела относительно его кончика.
    shift: DVec3,
    /// Поворот своего тела в сетке другого: начальный и конечный.
    from: DQuat,
    goal: DQuat,
}

#[derive(Default)]
struct Server {
    docks: HashMap<(String, IVec3), Live>,
    moved: HashMap<(String, IVec3), (IVec3, u32)>,
    pairs: HashMap<String, Vec<[IVec3; 2]>>,
    signals: HashMap<(String, IVec3), i32>,
}

static SERVER: LazyLock<Mutex<Server>> = LazyLock::new(Default::default);

fn with<R>(f: impl FnOnce(&mut Server) -> R) -> R {
    f(&mut SERVER.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(crate) fn clear_server() {
    with(|s| *s = Server::default());
}

fn dock(dim: &str, p: IVec3) -> Option<Live> {
    with(|s| s.docks.get(&(dim.to_owned(), p)).copied())
}

fn change(dim: &str, p: IVec3, f: impl FnOnce(&mut Live)) {
    with(|s| {
        if let Some(l) = s.docks.get_mut(&(dim.to_owned(), p)) {
            f(l);
        }
    });
}

/// `Direction.getRotation`: поворот, который ставит +Y по направлению блока.
fn rotation(f: IVec3) -> DQuat {
    use std::f64::consts::{FRAC_PI_2, PI};
    let east = DQuat::from_rotation_x(FRAC_PI_2);
    match (f.x, f.y, f.z) {
        (_, 1, _) => DQuat::IDENTITY,
        (_, -1, _) => DQuat::from_rotation_x(PI),
        (1, ..) => east * DQuat::from_rotation_z(-FRAC_PI_2),
        (-1, ..) => east * DQuat::from_rotation_z(FRAC_PI_2),
        (_, _, 1) => east,
        _ => east * DQuat::from_rotation_z(PI),
    }
}

/// `clampQuaternionToGrid(.., REAL.opposite())`: ближайший из разворотов на 180° по сетке.
fn half_turn(q: DQuat) -> DQuat {
    let mut best = (-1.0, DQuat::from_xyzw(1.0, 0.0, 0.0, 0.0));
    for x in -1..=1 {
        for y in -1..=1 {
            for z in -1..=1 {
                let v = DVec3::new(x as f64, y as f64, z as f64);
                // Углов куба среди них нет: только оси и диагонали граней.
                if !(1.0..=2.0).contains(&v.length_squared()) {
                    continue;
                }
                let v = v.normalize();
                let g = DQuat::from_xyzw(v.x, v.y, v.z, 0.0);
                if g.dot(q) > best.0 {
                    best = (g.dot(q), g);
                }
            }
        }
    }
    best.1
}

/// Стык для физики: тело, его поза, клетка в его сетке и направление.
#[derive(Clone, Copy, Debug)]
struct Seat {
    body: Option<u64>,
    cell: IVec3,
    facing: IVec3,
    origin: DVec3,
    turn: DQuat,
}

impl Seat {
    fn of(world: &LevelWorld, p: IVec3, facing: IVec3) -> Option<Seat> {
        match bearing::parent_of(world, p, 0) {
            Some((id, base)) => {
                let pose = world.scene.pose(id)?;
                Some(Seat { body: Some(id), cell: p - base, facing, origin: pose.to_world(DVec3::ZERO), turn: pose.rotation })
            }
            None if plot::in_area(p.x, p.z) => None,
            None => Some(Seat { body: None, cell: p, facing, origin: DVec3::ZERO, turn: DQuat::IDENTITY }),
        }
    }

    /// Точка на `far` блока впереди середины, в сетке тела.
    fn local(&self, far: f64) -> DVec3 {
        self.cell.as_dvec3() + 0.5 + self.facing.as_dvec3() * far
    }

    fn at(&self, far: f64) -> DVec3 {
        self.origin + self.turn * self.local(far)
    }

    /// `setMagneticMoment`
    fn moment(&self) -> DVec3 {
        self.turn * self.facing.as_dvec3() * crate::cfg::SIM_DOCKING_CONNECTOR_STRENGTH.wide().sqrt()
    }
}

/// `getMagnetPosition`, `getTipPosition`
const MAGNET: f64 = 1.4;
const TIP: f64 = 1.5;

/// Цель поворота и остаток до неё (`getRelativeOrientationDifference`, в осях мира).
fn misturn(a: &Seat, b: &Seat) -> (DQuat, DVec3) {
    let (own, far) = (rotation(a.facing), rotation(b.facing));
    let relative = own * (a.turn.inverse() * b.turn * far).inverse();
    let target = half_turn(relative);
    let mut rest = relative * target.inverse();
    if rest.w < 0.0 {
        rest = -rest;
    }
    // Каким должен быть поворот тела `b` в сетке `a`, чтобы остатка не было.
    let goal = (target.inverse() * own * far.inverse()).normalize();
    (goal, a.turn * DVec3::new(rest.x, rest.y, rest.z) * 2.0)
}

/// `preventPairFightingScale`
fn rival(distance: f64, near: f64) -> f64 {
    if near < distance * 0.9 { (near / (distance + 1e-5)).powi(2) } else { 1.0 }
}

/// Сила на первый стык и закрутки обоих (в осях мира).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Force {
    push: DVec3,
    twist: [DVec3; 2],
}

/// Чем отвечают тела: обратные масса и инерция вдоль направления, относительные скорости (2 − 1).
struct Answer<'a> {
    mass: &'a dyn Fn(DVec3) -> f64,
    inertia: &'a dyn Fn(DVec3) -> f64,
    speed: DVec3,
    spin: DVec3,
}

/// `MagnetPair.applyForces` с формулами `DockingConnectorPair`.
fn attraction(a: &Seat, b: &Seat, near: f64, r: &Answer<'_>) -> Option<Force> {
    let apart = a.at(MAGNET) - b.at(MAGNET);
    let (m1, m2) = (a.moment(), b.moment());
    // `canConnect`
    if apart.length_squared() >= 16.0 || m1.dot(m2) >= 0.0 {
        return None;
    }
    let d = apart.length();
    let force_scale = 4.0 * rival(d, near) / (1.0 + (d - 0.25).max(0.0)).powi(4);
    let torque_scale = rival(d, near) / (1.0 + (d - 0.5).max(0.0)).powi(2);
    let axis = (m1 - m2) / 2.0;
    let straighten = axis * axis.dot(misturn(a, b).1) * torque_scale;
    let (p1, p2) = (m1.dot(apart), m2.dot(apart));
    let mut push = m2 * (-0.5 * p1) + m1 * (-0.5 * p2) + apart * m1.dot(m2) + apart * (3.0 * p1 * p2 / (apart.length_squared() + 1e-12));
    push *= force_scale / 3.0;
    let swing = m2.cross(m1) * torque_scale;
    let (mut first, mut second) = (swing + straighten, -swing - straighten);
    let mut both = first - second;
    let limit = |v: DVec3, max: f64| if v.length() > max { max / v.length() } else { 1.0 };
    let by_push = limit(push * (r.mass)(push), crate::cfg::SIM_DOCKING_CONNECTOR_LINEAR_ACCELERATION_CLAMPING.wide());
    let by_turn = limit(both * (r.inertia)(both), crate::cfg::SIM_DOCKING_CONNECTOR_ANGULAR_ACCELERATION_CLAMPING.wide());
    let mixed = by_push.min(by_turn);
    push *= mixed;
    first *= mixed;
    second *= mixed;
    both *= mixed;
    // `dampForce`, `dampTorque`
    let s = -m1.dot(m2);
    let drag = |inverse: f64, scale: f64| if inverse > 0.0 && scale > 0.0 { 2.0 * DAMPING * (scale / inverse).sqrt() } else { 0.0 };
    push += r.speed * drag((r.mass)(r.speed), s * by_push * force_scale);
    let along = both * (both.dot(r.spin) / (both.length_squared() + 1e-12));
    let brake = along * drag((r.inertia)(both), s * by_turn * torque_scale);
    Some(Force { push, twist: [first + brake, second - brake] })
}

/// Доли пути сдвига и поворота при выдвинутых на `feet` лапах.
fn progress(feet: f64) -> (f64, f64) {
    let at = (feet * feet).clamp(0.0, 1.0);
    (at, (at * 2.0).clamp(0.0, 1.0))
}

fn joint(p: IVec3) -> u64 {
    bearing::joint_key(p, 7)
}

/// `ConstraintSmoother.step`: жёсткая связь в промежуточном положении.
fn weld(scene: &mut physics::Scene, key: IVec3, own: &Seat, other: &Seat, pull: &Pull, feet: f64) {
    let Some(body) = own.body else { return };
    let (at, turn) = progress(feet);
    let goal = other.local(TIP) + pull.shift * (1.0 - at);
    scene.weld(joint(key), other.body, body, goal, own.local(TIP), pull.from.slerp(pull.goal, turn).normalize());
}

/// Магниты и сведение — в каждом подшаге.
pub(crate) fn physics_substep(scene: &mut physics::Scene, dim: &str, dt: f64) {
    let list = with(|s| s.pairs.get(dim).cloned()).unwrap_or_default();
    let seats = SEATS.lock().unwrap_or_else(|e| e.into_inner()).get(dim).cloned().unwrap_or_default();
    // Позы с начала тика сдвинулись — взять свежие.
    let seat = |scene: &physics::Scene, p: IVec3| {
        let mut s = *seats.get(&p)?;
        if let Some(id) = s.body {
            let pose = scene.pose(id)?;
            (s.origin, s.turn) = (pose.to_world(DVec3::ZERO), pose.rotation);
        }
        Some(s)
    };
    let step = dt * 20.0;
    for [p, q] in list {
        let (Some(a), Some(b)) = (dock(dim, p), dock(dim, q)) else { continue };
        let (Some(x), Some(y)) = (seat(scene, p), seat(scene, q)) else { continue };
        if x.body == y.body {
            continue;
        }
        if let Some((own, other, key, live)) = [(x, y, p, a), (y, x, q, b)].into_iter().find(|v| v.3.pull.is_some()) {
            let feet = CLOCK.lock().unwrap_or_else(|e| e.into_inner()).entry((dim.to_owned(), key)).and_modify(|v| *v += 0.15 * step).or_insert(f64::from(live.data.feet)).min(1.0);
            weld(scene, key, &own, &other, &live.pull.unwrap(), feet);
            continue;
        }
        if a.phase == Phase::Locked || b.phase == Phase::Locked || !a.data.out() || !b.data.out() {
            continue;
        }
        let (at, to) = (x.at(MAGNET), y.at(MAGNET));
        let sum = |f: &dyn Fn(u64, DVec3) -> f64, d: DVec3| (x.body.map_or(0.0, |id| f(id, at)) + y.body.map_or(0.0, |id| f(id, to))) * if d == DVec3::ZERO { 0.0 } else { physics::SABLE_MASS };
        let mass = |d: DVec3| sum(&|id, point| scene.inverse_normal_mass(id, point, d), d);
        let inertia = |d: DVec3| sum(&|id, _| scene.inverse_inertia(id, d), d);
        let speed = |id: Option<u64>, at: DVec3| id.map_or(DVec3::ZERO, |id| scene.point_velocity(id, at));
        let spin = |id: Option<u64>| id.map_or(DVec3::ZERO, |id| scene.angvel(id));
        let answer = Answer { mass: &mass, inertia: &inertia, speed: speed(y.body, to) - speed(x.body, at), spin: spin(y.body) - spin(x.body) };
        let Some(f) = attraction(&x, &y, a.near.min(b.near), &answer) else { continue };
        for (id, point, sign, twist) in [(x.body, at, 1.0, f.twist[0]), (y.body, to, -1.0, f.twist[1])] {
            if let Some(id) = id {
                scene.apply_impulse(id, f.push * sign * dt * physics::SABLE_MASS, point);
                scene.apply_angular_impulse(id, twist * dt * physics::SABLE_MASS);
            }
        }
    }
}

/// Места стыков на начало тика — чтобы подшаг не искал их по блокам тел.
static SEATS: LazyLock<Mutex<HashMap<String, HashMap<IVec3, Seat>>>> = LazyLock::new(Default::default);
/// `feet` с частью тика (`getPartialPhysicsTick`).
static CLOCK: LazyLock<Mutex<HashMap<(String, IVec3), f64>>> = LazyLock::new(Default::default);

/// Пары одного измерения: поиск, сцепка и расцепка (`searchForPairs`, `DockingConnectorPair.dock`).
fn tick(host: &mut dyn ServerHost, b: &mut crate::api::bodies::Bodies<'_>) {
    let (dim, level) = (b.dimension.to_owned(), b.level);
    let list: Vec<(IVec3, Live)> = with(|s| {
        s.moved.retain(|(d, _), (_, left)| *d != dim || { *left = left.saturating_sub(1); *left > 0 });
        s.docks.iter().filter(|((d, _), _)| *d == dim).map(|((_, p), l)| (*p, *l)).collect()
    });
    CLOCK.lock().unwrap_or_else(|e| e.into_inner()).retain(|(d, _), _| *d != dim);
    if list.is_empty() {
        with(|s| s.pairs.remove(&dim));
        SEATS.lock().unwrap_or_else(|e| e.into_inner()).remove(&dim);
        return;
    }
    let seats: HashMap<IVec3, Seat> = list.iter().filter_map(|(p, l)| Some((*p, Seat::of(b.world, *p, l.facing)?))).collect();
    let mut pairs: Vec<[IVec3; 2]> = Vec::new();
    let mut add = |a: IVec3, b: IVec3| {
        let pair = if a.to_array() < b.to_array() { [a, b] } else { [b, a] };
        if !pairs.contains(&pair) {
            pairs.push(pair);
        }
    };
    for (p, l) in &list {
        let Some(own) = seats.get(p).filter(|_| l.data.out()) else { continue };
        if let Some(o) = l.data.other {
            if seats.contains_key(&o) {
                add(*p, o);
            }
            continue;
        }
        let mut near = f64::MAX;
        for (q, o) in &list {
            let Some(far) = seats.get(q).filter(|_| q != p && o.data.other.is_none() && o.data.out()) else { continue };
            let apart = own.at(MAGNET).distance(far.at(MAGNET));
            if far.body != own.body && apart < 16.0 {
                near = near.min(apart);
                add(*p, *q);
            } else if far.body == own.body && *q == *p + l.facing * 3 && o.facing == -l.facing {
                add(*p, *q);
            }
        }
        change(&dim, *p, |l| l.near = near);
    }
    for [p, q] in &pairs {
        if let (Some(a), Some(b2)) = (seats.get(p), seats.get(q)) {
            pair_up(host, b.world, level, &dim, (*p, a), (*q, b2));
        }
    }
    with(|s| s.pairs.insert(dim.clone(), pairs));
    SEATS.lock().unwrap_or_else(|e| e.into_inner()).insert(dim, seats);
}

/// `DockingConnectorPair.dock`
fn pair_up(host: &mut dyn ServerHost, world: &mut LevelWorld, level: LevelRef, dim: &str, (p, a): (IVec3, &Seat), (q, b): (IVec3, &Seat)) {
    let (Some(x), Some(y)) = (dock(dim, p), dock(dim, q)) else { return };
    if !x.data.out() || !y.data.out() || x.data.other.is_some_and(|o| o != q) || y.data.other.is_some_and(|o| o != p) {
        return;
    }
    let paired = x.data.other == Some(q) && y.data.other == Some(p);
    let force = paired && (x.fresh || y.fresh);
    let (_, rest) = misturn(a, b);
    let apart = a.at(TIP) - b.at(TIP);
    let near = x.near.min(y.near);
    if !force && near < 1e6 && apart.length_squared() > near * near * 2.0 {
        return;
    }
    let fits = rest.length() < crate::cfg::SIM_DOCKING_CONNECTOR_ANGLE_TOLERANCE.wide().to_radians() && apart.length() < crate::cfg::SIM_DOCKING_CONNECTOR_DISTANCE_TOLERANCE.wide();
    if !force && !fits {
        if x.phase == Phase::Locking && y.phase == Phase::Locking {
            undock(world, dim, p);
            undock(world, dim, q);
        }
        return;
    }
    let locked = force || (paired && x.data.feet >= 1.0 && y.data.feet >= 1.0);
    let was = x.phase == Phase::Locked && y.phase == Phase::Locked;
    if !force && was != locked {
        clack(host, level, (a.at(TIP) + b.at(TIP)) / 2.0, locked);
        for r in [p, q].into_iter().filter(|_| locked) {
            crate::simulated::awards::nearby(host, level, r, "a_calculated_connection", 16.0);
        }
    }
    // Связь считает стык на теле; между двумя телами — первый.
    let (key, own, other) = if a.body.is_some() { (p, a, b) } else { (q, b, a) };
    let to = if key == p { q } else { p };
    let current = if key == p { x.pull } else { y.pull };
    let apart_bodies = own.body != other.body;
    let pull = current.unwrap_or_else(|| {
        // Поворот своего тела в сетке другого — обратный к повороту другого в своей.
        let goal = misturn(own, other).0.inverse();
        Pull { to, shift: other.turn.inverse() * (own.at(TIP) - other.at(TIP)), from: (other.turn.inverse() * own.turn).normalize(), goal }
    });
    if locked && apart_bodies && (!was || !world.scene.hinge_alive(joint(key))) {
        weld(&mut world.scene, key, own, other, &pull, 1.0);
    }
    for (r, o) in [(p, q), (q, p)] {
        change(dim, r, |l| {
            l.save |= l.data.other != Some(o) || l.fresh;
            l.data.other = Some(o);
            l.fresh = false;
            l.phase = if locked { Phase::Locked } else { Phase::Locking };
            l.pull = (r == key && apart_bodies && !locked).then_some(pull);
        });
    }
    if locked && !was {
        for r in [p, q] {
            notify(host, level, r);
        }
    }
}

/// `toggleLock`
fn clack(host: &mut dyn ServerHost, level: LevelRef, at: DVec3, locked: bool) {
    let (id, volume, pitch) = if locked { ("simulated:block.docking_connector.dock", 1.0, 0.9 + crate::fx::rand() as f32 * 0.3) } else { ("minecraft:block.netherite_block.fall", 0.25, 0.75) };
    crate::sounds::play(host, level, id, at.to_array(), mod_api::SoundSource::Blocks, volume, pitch);
}

fn notify(host: &mut dyn ServerHost, level: LevelRef, p: IVec3) {
    if let Some(s) = level.block_state(&*host, p.to_array()) {
        let _ = level.update_neighbors(host, p.to_array(), s, mod_api::NeighbourUpdate::Neighbours);
    }
}

/// `DockingConnectorBlockEntity.unDock`
fn undock(world: &mut LevelWorld, dim: &str, p: IVec3) {
    world.scene.remove_hinge(joint(p));
    release(dim, p);
}

fn release(dim: &str, p: IVec3) {
    change(dim, p, |l| {
        l.near = f64::MAX;
        l.data.other = None;
        l.phase = if l.data.out() { Phase::Extended } else { Phase::Unpowered };
        (l.pull, l.fresh, l.save) = (None, false, true);
    });
}

/// Сила на компаратор.
fn signal(l: &Live) -> i32 {
    if !l.data.out() {
        0
    } else if l.data.other.is_some() {
        15
    } else {
        (14 - (14.0 * l.near.min(1e6) / 4.0) as i32).clamp(0, 14)
    }
}

// ───────────────────────── блок ─────────────────────────

struct Connector;
struct Plate;

#[mod_api::horizon_part]
impl BlockPart for Connector {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        let s = level.state_string(e.state).filter(|s| kinetics::block_of(s) == ID)?;
        let c = e.context;
        let look = mech::nearest_dir(mech::look_vec(c.yaw, c.pitch));
        let (axis, sign) = kinetics::axis_sign(if c.sneaking { look } else { -look });
        let powered = level.try_has_neighbor_signal([c.pos.x, c.pos.y, c.pos.z]).unwrap_or(false);
        let s = plotsrv::with_prop(&s, "facing", mech::facing_name(axis, sign));
        level.block_state_id(&plotsrv::with_prop(&s, "powered", if powered { "true" } else { "false" })).map(Some)
    }

    fn has_analog_output(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::HasAnalogOutputEvent) {
        if level.state_string(e.state).is_some_and(|s| kinetics::block_of(&s) == ID) {
            e.output = true;
        }
    }

    fn analog_output(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::AnalogOutputEvent) {
        if level.state_string(e.state).is_some_and(|s| kinetics::block_of(&s) == ID) {
            let key = (e.dimension.key().id().to_owned(), IVec3::new(e.pos.x, e.pos.y, e.pos.z));
            e.output = with(|s| s.signals.get(&key).copied()).unwrap_or(0);
        }
    }
}

/// Держит ли стык перед собой эту пластину.
fn holds_plate(state: &str, plate: IVec3) -> bool {
    kinetics::block_of(state) == ID && facing_of(state) == -plate
}

#[mod_api::horizon_part]
impl BlockPart for Plate {
    fn can_survive(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::CanSurviveEvent) -> Option<bool> {
        let f = facing_of(&level.state_string(e.state).filter(|s| kinetics::block_of(s) == PAIRED)?);
        let at = IVec3::new(e.pos.x, e.pos.y, e.pos.z) + f;
        let s = level.block_state(at.to_array()).and_then(|b| level.state_string(b))?;
        Some(holds_plate(&s, f) && kinetics::prop(&s, "powered") == Some("true"))
    }

    fn update_shape(&self, level: &mut dyn mod_api::LevelTicksHost, e: &mut mod_api::UpdateShapeEvent) -> Option<mod_api::BlockState> {
        let f = facing_of(&level.state_string(e.state).filter(|s| kinetics::block_of(s) == PAIRED)?);
        if crate::api::vec_of(e.direction) != f {
            return None;
        }
        let at = IVec3::new(e.pos.x, e.pos.y, e.pos.z) + f;
        let s = level.block_state(at.to_array()).and_then(|b| level.state_string(b))?;
        if holds_plate(&s, f) { None } else { level.block_state_id("minecraft:air") }
    }

    /// `playerWillDestroy`: в творческом режиме вместе с пластиной уходит и стык.
    fn on_destroyed_by_player(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnDestroyedByPlayerEvent<'_>) -> Option<bool> {
        let s = host.block_state_string(e.state).filter(|s| kinetics::block_of(s) == PAIRED)?;
        if host.player(e.player).and_then(|p| p.is_creative(&*host)) == Some(true) {
            let dim = host.dimension().to_owned();
            let level = level_of(&*host, &dim)?;
            let at = IVec3::from_array(e.pos) + facing_of(&s);
            if holds_plate(&crate::transport::state_at(&*host, level, at), facing_of(&s)) {
                let air = host.block_state_id("minecraft:air")?;
                let _ = level.set_block(host, at.to_array(), air, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
            }
        }
        None
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Connector {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = level_of(&*host, &dim) else { return };
        let pos = IVec3::from_array(e.pos);
        let state = crate::transport::state_at(&*host, level, pos);
        if kinetics::block_of(&state) != ID {
            return;
        }
        let facing = facing_of(&state);
        let old = Data::read(&e.entity.nbt);
        let mut l = dock(&dim, pos).unwrap_or(Live { data: old, facing, phase: Phase::Unpowered, near: f64::MAX, pull: None, fresh: old.other.is_some(), missing: 0, save: false });
        l.facing = facing;
        let signal_now = level.has_neighbor_signal(&*host, e.pos);
        let front = pos + facing;
        let ahead = crate::transport::state_at(&*host, level, front);
        let plate = kinetics::block_of(&ahead) == PAIRED;
        let blocked = !is_air(kinetics::block_of(&ahead)) && !(plate && facing_of(&ahead) == -facing);
        let was = l.data.powered;
        l.data.powered = signal_now && !blocked;
        let mut state = plotsrv::with_prop(&state, "powered", if signal_now { "true" } else { "false" });
        if l.data.out() && !plate {
            let (axis, sign) = kinetics::axis_sign(-facing);
            if let Some(s) = host.block_state_id(&format!("{PAIRED}[facing={}]", mech::facing_name(axis, sign))) {
                let _ = level.set_block(host, front.to_array(), s, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
            }
        }
        // Другой стык на месте и держит именно нас?
        if let Some(o) = l.data.other {
            let moved = with(|s| s.moved.get(&(dim.clone(), o)).map(|m| m.0));
            let answers = |q: IVec3| dock(&dim, q).is_some_and(|d| d.data.other.is_some_and(|g| g == pos || with(|s| s.moved.get(&(dim.clone(), g)).is_some_and(|m| m.0 == pos))));
            if let Some(new) = moved.filter(|n| answers(*n)) {
                (l.data.other, l.fresh, l.missing) = (Some(new), true, 0);
            } else if answers(o) || moved.is_some() || !level.is_loaded(&*host, o.to_array()) {
                l.missing = 0;
            } else {
                l.missing += 1;
            }
            // После загрузки мира второй стык просыпается не в тот же тик.
            if l.missing > if l.fresh { 20 } else { 1 } {
                (l.data.other, l.pull, l.fresh, l.missing, l.near) = (None, None, false, 0, f64::MAX);
                l.phase = Phase::Extended;
                notify(host, level, pos);
            }
        }
        if was && !l.data.powered && plate
            && let Some(air) = host.block_state_id("minecraft:air")
        {
            let _ = level.set_block(host, front.to_array(), air, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
        }
        l.data.extension = chase(l.data.extension, if l.data.powered { 1.0 } else { 0.0 }, 0.1);
        l.data.feet = chase(l.data.feet, if l.data.other.is_some() { 1.0 } else { 0.0 }, 0.15);
        state = plotsrv::with_prop(&state, "extended", if l.data.extension >= 1.0 { "true" } else { "false" });
        // `updateState`
        let mut freed = None;
        if !l.data.powered {
            if let Some(o) = l.data.other.take() {
                freed = Some(o);
                (l.pull, l.fresh, l.near) = (None, false, f64::MAX);
            }
            l.phase = Phase::Unpowered;
        } else if l.phase != Phase::Locked && l.data.out() {
            l.phase = if l.data.other.is_some() { Phase::Locking } else { Phase::Extended };
        }
        l.save = false;
        with(|s| s.docks.insert((dim.clone(), pos), l));
        if let Some(o) = freed {
            release(&dim, o);
            UNLOCK.lock().unwrap_or_else(|e| e.into_inner()).push((dim.clone(), pos, o));
            clack(host, level, pos.as_dvec3() + 0.5 + facing.as_dvec3() * TIP, false);
            notify(host, level, pos);
            notify(host, level, o);
        }
        if state != crate::transport::state_at(&*host, level, pos)
            && let Some(s) = host.block_state_id(&state)
        {
            let _ = level.set_block(host, e.pos, s, BlockUpdateFlags::CLIENTS);
        }
        let power = signal(&l);
        if with(|s| s.signals.insert((dim, pos), power)) != Some(power)
            && let Some(s) = host.block_state_id(&state)
        {
            let _ = level.update_neighbors(host, e.pos, s, mod_api::NeighbourUpdate::OutputSignal);
        }
        if l.data != old {
            l.data.write(&mut e.entity.nbt);
            *e.reply = mod_api::BlockEntityTickReply::Changed;
            // Выдвижение клиент считает сам.
            if l.data.powered != old.powered || l.data.other != old.other {
                host.block_entity_sync(e.pos);
            }
        }
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut c = Compound::new();
        let data = Data::read(&e.entity.nbt);
        data.write(&mut c);
        // Клиент сливает данные со старыми: без пары старую надо затереть.
        if data.other.is_none() {
            c.insert("OtherConnector".into(), Tag::Byte(0));
        }
        Some(c)
    }

    fn block_entity_client_ticks(&self, _: &dyn mod_api::ClientHost, e: &mut mod_api::BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_client_tick(&self, host: &mut dyn mod_api::ClientHost, e: &mut mod_api::BlockEntityClientTickEvent<'_>) {
        client::tick(host, IVec3::from_array(e.pos), Data::read(&e.entity.nbt));
    }

    fn block_entity_render_bounding_box(&self, _: &dyn mod_api::ClientHost, e: &mut mod_api::BlockEntityRenderBoundingBoxEvent<'_>) {
        *e.bounds = [-1.0, -1.0, -1.0, 2.0, 2.0, 2.0];
    }

    fn block_entity_submit(&self, host: &dyn mod_api::ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        if let Some(s) = host.block_state_string(e.state) {
            client::draw(e.draw, IVec3::from_array(e.pos), facing_of(&s), Data::read(&e.entity.nbt));
        }
    }
}

/// Расцепленные блок-сущностью пары: связь тел снимает ближайший тик тел.
static UNLOCK: Mutex<Vec<(String, IVec3, IVec3)>> = Mutex::new(Vec::new());

fn drop_joints(b: &mut crate::api::bodies::Bodies<'_>) {
    let dim = b.dimension.to_owned();
    let list: Vec<_> = {
        let mut all = UNLOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mine = all.iter().filter(|(d, ..)| *d == dim).cloned().collect();
        all.retain(|(d, ..)| *d != dim);
        mine
    };
    for (_, p, q) in list {
        b.world.scene.remove_hinge(joint(p));
        b.world.scene.remove_hinge(joint(q));
    }
    // Сломанный стык блок-сущностью уже не тикает.
    let gone: Vec<IVec3> = with(|s| s.docks.keys().filter(|(d, _)| *d == dim).map(|(_, p)| *p).collect::<Vec<_>>());
    for p in gone {
        if dock(&dim, p).is_some_and(|l| l.data.other.is_none()) && b.world.scene.hinge_alive(joint(p)) {
            b.world.scene.remove_hinge(joint(p));
        }
    }
}

/// Забыть сломанные стыки: их клетка больше не стык.
fn forget_broken(host: &mut dyn ServerHost, b: &mut crate::api::bodies::Bodies<'_>) {
    let dim = b.dimension.to_owned();
    let all: Vec<IVec3> = with(|s| s.docks.keys().filter(|(d, _)| *d == dim).map(|(_, p)| *p).collect());
    for p in all {
        if b.level.is_loaded(&*host, p.to_array()) && kinetics::block_of(&crate::transport::state_at(&*host, b.level, p)) != ID {
            with(|s| {
                s.docks.remove(&(dim.clone(), p));
                s.signals.remove(&(dim.clone(), p));
            });
            b.world.scene.remove_hinge(joint(p));
        }
    }
}

// ───────────────────────── предметы и жидкость ─────────────────────────

/// Ячейка другого стыка, если пара есть.
fn partner(host: &dyn Host, level: LevelRef, own: mod_api::BlockEntityRef) -> Option<(IVec3, mod_api::BlockEntityRef)> {
    let o = Data::read(&own.data(host)?).other?;
    (kinetics::block_of(&crate::transport::state_at(host, level, o)) == ID).then(|| Some((o, host.block_entity(level, o.to_array())?)))?
}

/// `DockingConnectorDuoInventory`: 0 — кладут другому, 1 — берут своё; без пары — только своё.
struct Slots {
    own: mod_api::BlockEntityRef,
    level: LevelRef,
}

impl Slots {
    fn slot(&self, host: &dyn Host, i: usize) -> Option<(mod_api::BlockEntityRef, bool)> {
        match (partner(host, self.level, self.own), i) {
            (Some((_, o)), 0) => Some((o, true)),
            (Some(_), 1) | (None, 0) => Some((self.own, false)),
            _ => None,
        }
    }
}

fn held(host: &dyn Host, be: mod_api::BlockEntityRef) -> Option<mod_api::ItemStack> {
    be.item_slot(host, 0).ok().flatten().filter(|s| s.count() > 0)
}

impl ResourceHandler<ItemResource> for Slots {
    fn size(&self, host: &mut dyn ServerHost) -> usize {
        if partner(&*host, self.level, self.own).is_some() { 2 } else { 1 }
    }
    fn resource(&self, host: &mut dyn ServerHost, i: usize) -> Option<ItemResource> {
        held(&*host, self.slot(&*host, i)?.0).map(|s| ItemResource::of(&s))
    }
    fn amount(&self, host: &mut dyn ServerHost, i: usize) -> u32 {
        self.slot(&*host, i).and_then(|(be, _)| held(&*host, be)).map_or(0, |s| s.count())
    }
    fn capacity(&self, host: &mut dyn ServerHost, _: usize, r: &ItemResource) -> u32 {
        host.max_stack_size(r.item()).unwrap_or(64).min(64)
    }
    fn insert(&self, host: &mut dyn ServerHost, tx: &Transaction, i: usize, r: &ItemResource, amount: u32) -> u32 {
        let Some((be, true)) = self.slot(&*host, i) else { return 0 };
        let have = held(&*host, be);
        if have.as_ref().is_some_and(|s| !r.matches(s)) {
            return 0;
        }
        let have = have.map_or(0, |s| s.count());
        let n = amount.min(host.max_stack_size(r.item()).unwrap_or(64).min(64).saturating_sub(have));
        let mut stack = r.as_stack().clone();
        if n == 0 || stack.set_count(have + n).is_err() {
            return 0;
        }
        if be.set_item_slot(host, tx, 0, Some(stack)) == Ok(true) { n } else { 0 }
    }
    fn extract(&self, host: &mut dyn ServerHost, tx: &Transaction, i: usize, r: &ItemResource, amount: u32) -> u32 {
        let Some((be, false)) = self.slot(&*host, i) else { return 0 };
        let Some(have) = held(&*host, be).filter(|s| r.matches(s)) else { return 0 };
        let n = amount.min(have.count());
        if n > 0 && be.set_item_slot(host, tx, 0, have.shrink(n)) == Ok(true) { n } else { 0 }
    }
}

/// `DockingConnectorTank`: налитое уходит в бак защёлкнутого стыка, берут из своего.
struct Tank {
    own: mod_api::BlockEntityRef,
    pos: IVec3,
    level: LevelRef,
}

impl Tank {
    fn stored(&self, host: &dyn Host, p: IVec3) -> Option<(crate::material_potions::Kind, u32)> {
        crate::fluids::tank_total(host, self.level, &[p])?
    }

    /// Бак, куда льют: только у защёлкнутой пары.
    fn far(&self, host: &dyn Host) -> Option<IVec3> {
        let dim = self.level.dimension().id(host)?;
        let (p, _) = partner(host, self.level, self.own)?;
        dock(&dim, self.pos).filter(|l| l.phase == Phase::Locked)?;
        Some(p)
    }
}

impl ResourceHandler<FluidResource> for Tank {
    fn size(&self, _: &mut dyn ServerHost) -> usize {
        1
    }
    fn resource(&self, host: &mut dyn ServerHost, _: usize) -> Option<FluidResource> {
        self.stored(&*host, self.pos)?.0.resource(&*host)
    }
    fn amount(&self, host: &mut dyn ServerHost, _: usize) -> u32 {
        self.stored(&*host, self.pos).map_or(0, |(_, n)| n)
    }
    fn capacity(&self, _: &mut dyn ServerHost, _: usize, _: &FluidResource) -> u32 {
        TANK
    }
    fn insert(&self, host: &mut dyn ServerHost, tx: &Transaction, i: usize, r: &FluidResource, n: u32) -> u32 {
        if i != 0 || host.transaction_current().as_ref() != Some(tx) {
            return 0;
        }
        let Some(to) = self.far(&*host) else { return 0 };
        let Some(want) = crate::material_potions::Kind::from_resource(&*host, r).filter(|f| f.id() != "minecraft:empty") else { return 0 };
        let (kind, have) = match self.stored(&*host, to) {
            Some((f, a)) if f.compatible(&*host, &want) => (f, a),
            Some(_) => return 0,
            None => (want, 0),
        };
        let n = n.min(TANK.saturating_sub(have));
        if n > 0 && crate::fluids::tank_set(host, self.level, &[to], Some((&kind, have + n))) { n } else { 0 }
    }
    fn extract(&self, host: &mut dyn ServerHost, tx: &Transaction, i: usize, r: &FluidResource, n: u32) -> u32 {
        if i != 0 || host.transaction_current().as_ref() != Some(tx) {
            return 0;
        }
        let Some(want) = crate::material_potions::Kind::from_resource(&*host, r) else { return 0 };
        let Some((kind, have)) = self.stored(&*host, self.pos).filter(|(f, _)| f.compatible(&*host, &want)) else { return 0 };
        let n = n.min(have);
        if n > 0 && crate::fluids::tank_set(host, self.level, &[self.pos], Some((&kind, have - n))) { n } else { 0 }
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    for part in ["main_piston_1", "main_piston_2", "side_piston_1", "side_piston_2", "foot"] {
        crate::api::draw::load_model(&format!("{PARTS}{part}"));
    }
    // `DockingConnectorDisplaySource`: the name of the docked contraption.
    crate::api::display::source(ID, "simulated.display_source.sublevel_name", |host, level, pos| {
        let other = host.block_entity(level, pos).and_then(|b| b.data(&*host)).and_then(|d| Data::read(&d).other);
        Some(other.and_then(|o| crate::simulated::names::at(level, o)).map_or_else(String::new, |n| crate::displaylink::literal_json(&n)))
    });
    let key = r.block_key(ID);
    r.block_container(&key, mod_api::ModContainer { slots: 1, faces: std::array::from_fn(|_| vec![0]), inputs: vec![], outputs: vec![0], menu: None });
    r.block_capability_before_game(&ITEMS, &key, |_, side, _, be| Some(Box::new(Slots { own: be?, level: side.level }) as Box<dyn ResourceHandler<ItemResource>>));
    r.block_capability_before_game(&FLUIDS, &key, |_, side, _, be| Some(Box::new(Tank { own: be?, pos: IVec3::from_array(side.pos), level: side.level }) as Box<dyn ResourceHandler<FluidResource>>));
    let ty = r.block_entity_type(ID).blocks(&[ID]).build();
    if let Err(e) = r.block_entity_part(&ty, Connector) {
        eprintln!("physblock: docking connector not registered: {e:?}");
    }
    let plate = r.block_key(PAIRED);
    r.block_part(plate, Plate);
    for id in [ID, PAIRED] {
        crate::api::contraptions::BlockRules::new().immovable().register(id);
    }
    crate::api::bodies::on_tick(|host, b| {
        drop_joints(b);
        forget_broken(host, b);
        tick(host, b);
    });
    crate::api::bodies::on_moved(|dim, map| {
        with(|s| {
            for (a, b) in map {
                let old = (dim.to_owned(), IVec3::from_array(*a));
                if s.docks.remove(&old).is_some() {
                    s.moved.insert(old, (IVec3::from_array(*b), MOVING));
                }
            }
        });
    });
}

// ───────────────────────── клиент ─────────────────────────

pub(crate) mod client {
    use super::*;

    /// Выдвижение и лапы: прошлый и нынешний тик.
    #[derive(Clone, Copy, Debug)]
    struct Look {
        out: (f32, f32),
        feet: (f32, f32),
        powered: bool,
        docked: bool,
    }

    static LOOKS: LazyLock<Mutex<HashMap<IVec3, Look>>> = LazyLock::new(Default::default);

    pub(crate) fn clear() {
        LOOKS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    fn start(d: Data) -> Look {
        Look { out: (d.extension, d.extension), feet: (d.feet, d.feet), powered: d.powered, docked: d.other.is_some() }
    }

    pub(super) fn tick(host: &mut dyn mod_api::ClientHost, pos: IVec3, d: Data) {
        let mut all = LOOKS.lock().unwrap_or_else(|e| e.into_inner());
        if all.len() > 4096 {
            all.clear();
        }
        let l = all.entry(pos).or_insert_with(|| start(d));
        let turned = l.powered != d.powered;
        (l.powered, l.docked) = (d.powered, d.other.is_some());
        l.out = (l.out.1, chase(l.out.1, if d.powered { 1.0 } else { 0.0 }, 0.1));
        l.feet = (l.feet.1, chase(l.feet.1, if l.docked { 1.0 } else { 0.0 }, 0.15));
        drop(all);
        if turned {
            let id = if d.powered { "simulated:block.docking_connector.extend" } else { "simulated:block.docking_connector.retract" };
            let s = mod_api::SoundPlay::at(id, mod_api::SoundSource::Blocks, crate::client::seen_center(pos).to_array()).with_volume(0.75).with_pitch(1.0);
            let _ = host.play_local_sound(&s, 0);
        }
    }

    /// `rotateVector2f`: (z, y) вместе с лапой.
    fn turned(v: [f32; 2], degrees: f32) -> [f32; 2] {
        let (s, c) = degrees.to_radians().sin_cos();
        [v[0] * c + v[1] * s, v[1] * c - v[0] * s]
    }

    /// Крепления лапы: ось лапы, верх и низ бокового поршня — (z, y) от оси блока.
    pub(super) fn anchors(extension: f32, degrees: f32) -> [[f32; 2]; 3] {
        let foot = [-7.5 / 16.0, 15.5 / 16.0 + extension];
        let top = turned([1.5 / 16.0, -2.5 / 16.0], degrees);
        [foot, [top[0] + foot[0], top[1] + foot[1]], [-6.0 / 16.0, 2.0 / 16.0 + extension / 2.0]]
    }

    pub(super) fn draw(draw: &mut dyn mod_api::BlockEntityDrawContext, pos: IVec3, facing: IVec3, d: Data) {
        let l = LOOKS.lock().unwrap_or_else(|e| e.into_inner()).get(&pos).copied().unwrap_or_else(|| start(d));
        let l = match (crate::ponder::show::look(pos.to_array(), 0), crate::ponder::show::look(pos.to_array(), 1)) {
            (Some(a), Some(b)) => Look { out: (a, a), feet: (b, b), ..l },
            _ => l,
        };
        let pt = draw.partial();
        let mix = |(a, b): (f32, f32)| a + (b - a) * pt;
        let t = mix(l.out);
        let extension = t * t * (3.0 - 2.0 * t);
        let feet = mix(l.feet);
        let degrees = if l.docked { feet * feet } else { feet } * 90.0;
        let model = |d: &mut dyn mod_api::BlockEntityDrawContext, name: &str| create::draw_model(d, &format!("{PARTS}{name}"), &[], None);
        // `rotateToFaceCentered`
        let (yaw, pitch) = match (facing.x, facing.y, facing.z) {
            (1, ..) => (90.0, 90.0),
            (-1, ..) => (-90.0, 90.0),
            (_, 1, _) => (0.0, 0.0),
            (_, -1, _) => (0.0, 180.0),
            (_, _, -1) => (180.0, 90.0),
            _ => (0.0, 90.0),
        };
        draw.push();
        draw.rotate_about([0.0, 1.0, 0.0], yaw, [0.5; 3]);
        draw.rotate_about([1.0, 0.0, 0.0], pitch, [0.5; 3]);
        for (name, up) in [("main_piston_1", extension * 0.5), ("main_piston_2", extension)] {
            draw.push();
            draw.translate([0.0, up, 0.0]);
            model(draw, name);
            draw.pop();
        }
        let [foot, top, bottom] = anchors(extension, degrees);
        // Наклон поршня от нижнего крепления к верхнему.
        let lean = (top[0] - bottom[0]).atan2(top[1] - bottom[1]).to_degrees();
        for i in 0..4 {
            draw.push();
            draw.translate([0.5, 0.0, 0.5]);
            draw.rotate_about([0.0, 1.0, 0.0], i as f32 * 90.0, [0.0; 3]);
            for (name, at, turn) in [("side_piston_1", bottom, lean), ("side_piston_2", top, lean), ("foot", foot, degrees)] {
                draw.push();
                draw.translate([0.0, at[1], at[0]]);
                draw.rotate_about([1.0, 0.0, 0.0], turn, [0.0; 3]);
                model(draw, name);
                draw.pop();
            }
            draw.pop();
        }
        draw.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seat(facing: IVec3, origin: DVec3, turn: DQuat) -> Seat {
        Seat { body: Some(1), cell: IVec3::ZERO, facing, origin, turn }
    }

    /// Второй стык напротив первого на расстоянии `gap` между кончиками.
    fn facing_pair(f: IVec3, gap: f64) -> (Seat, Seat) {
        (seat(f, DVec3::ZERO, DQuat::IDENTITY), seat(-f, f.as_dvec3() * (3.0 + gap), DQuat::IDENTITY))
    }

    const SIDES: [IVec3; 6] = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];

    #[test]
    fn rotation_points_up_along_the_facing() {
        for f in SIDES {
            assert!((rotation(f) * DVec3::Y).distance(f.as_dvec3()) < 1e-9, "{f}");
        }
    }

    #[test]
    fn opposite_connectors_are_already_straight() {
        for f in SIDES {
            let (a, b) = facing_pair(f, 0.0);
            let (goal, rest) = misturn(&a, &b);
            assert!(rest.length() < 1e-9 && goal.dot(DQuat::IDENTITY).abs() > 1.0 - 1e-9, "{f} {rest} {goal}");
            assert!(a.at(TIP).distance(b.at(TIP)) < 1e-9);
        }
    }

    #[test]
    fn small_tilt_is_measured_and_undone() {
        let (a, mut b) = facing_pair(IVec3::X, 0.0);
        let tilt = DQuat::from_axis_angle(DVec3::Z, 0.1);
        b.turn = tilt;
        let (goal, rest) = misturn(&a, &b);
        assert!((rest.length() - 0.1).abs() < 1e-3, "{rest}");
        assert!(goal.dot(DQuat::IDENTITY).abs() > 1.0 - 1e-9);
    }

    #[test]
    fn quarter_turns_about_the_joint_are_kept() {
        let (a, mut b) = facing_pair(IVec3::Y, 0.0);
        b.turn = DQuat::from_rotation_y(1.62);
        let (goal, rest) = misturn(&a, &b);
        assert!(goal.dot(DQuat::from_rotation_y(std::f64::consts::FRAC_PI_2)).abs() > 1.0 - 1e-9, "{goal}");
        assert!(rest.length() < 0.06);
    }

    #[test]
    fn magnets_pull_together_and_not_back_to_back() {
        let r = Answer { mass: &|_| 1.0, inertia: &|_| 1.0, speed: DVec3::ZERO, spin: DVec3::ZERO };
        let (a, b) = facing_pair(IVec3::X, 1.0);
        let f = attraction(&a, &b, f64::MAX, &r).unwrap();
        assert!(f.push.x > 1.0 && f.push.y.abs() < 1e-9, "{f:?}");
        assert!(f.push.length() <= crate::cfg::SIM_DOCKING_CONNECTOR_LINEAR_ACCELERATION_CLAMPING.wide() + 1e-6);
        let mut back = b;
        back.facing = IVec3::X;
        assert!(attraction(&a, &back, f64::MAX, &r).is_none());
        let (a, b) = facing_pair(IVec3::X, 5.0);
        assert!(attraction(&a, &b, f64::MAX, &r).is_none());
    }

    #[test]
    fn twist_straightens_a_tilted_partner() {
        let r = Answer { mass: &|_| 1.0, inertia: &|_| 1.0, speed: DVec3::ZERO, spin: DVec3::ZERO };
        let (a, mut b) = facing_pair(IVec3::X, 0.3);
        b.turn = DQuat::from_axis_angle(DVec3::Z, 0.2);
        let f = attraction(&a, &b, f64::MAX, &r).unwrap();
        // Второе тело наклонено вокруг +Z: его крутит обратно.
        assert!(f.twist[1].z < 0.0 && f.twist[0].z > 0.0, "{f:?}");
    }

    #[test]
    fn extension_and_feet_take_their_time() {
        let run = |step: f32| (1..).scan(0.0, |v, _| { *v = chase(*v, 1.0, step); Some(*v) }).take_while(|v| *v < 1.0).count() + 1;
        assert!((10..=11).contains(&run(0.1)));
        assert_eq!(run(0.15), 7);
    }

    #[test]
    fn comparator_grows_with_nearness() {
        let mut l = Live { data: Data { powered: true, extension: 1.0, ..Data::default() }, facing: IVec3::X, phase: Phase::Extended, near: f64::MAX, pull: None, fresh: false, missing: 0, save: false };
        assert_eq!(signal(&l), 0);
        l.near = 2.0;
        assert_eq!(signal(&l), 7);
        l.near = 0.1;
        assert_eq!(signal(&l), 14);
        l.data.other = Some(IVec3::ZERO);
        assert_eq!(signal(&l), 15);
        l.data.powered = false;
        assert_eq!(signal(&l), 0);
    }

    #[test]
    fn folded_feet_lie_against_the_block() {
        let [foot, top, bottom] = client::anchors(0.0, 0.0);
        assert!(top[1] < foot[1] && bottom[1] < top[1]);
        let [foot, top, _] = client::anchors(1.0, 90.0);
        assert!((foot[1] - 1.96875).abs() < 1e-6 && top[0] < foot[0]);
    }
}
