//! Create 6.0.10 (MIT): Train, Carriage, CarriageBogey, CarriageContraption,
//! CarriageContraptionEntity, StationBlockEntity. Train progress is stored at the
//! level. The existing physics plots store the actual carriage blocks and cargo,
//! not a second set of saved inventories or a vanilla minecart.
use super::{
    network::{self, EdgePosition, Network},
    station,
    travel::{self, Nodes, Route},
    *,
};
use mod_api::{AttachmentCodec, AttachmentType, Holder};
use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex, OnceLock};
#[cfg(test)]
mod rail_contact_tests;
mod arrival;
pub(crate) mod commands;
pub(super) mod assemble;
pub(crate) mod controls;
pub(crate) mod cells;
pub(crate) mod hud;
pub(crate) mod horn;
pub(crate) mod noise;
pub(crate) mod crash;
pub(crate) mod doors;
pub(crate) mod journal;
pub(crate) use journal::{register_assembly_award, register_schedule_return};
mod loading;
mod persist;
pub(crate) use loading::{only_for_trains, validate as validate_loading};
pub(crate) mod relocate;
pub(crate) mod roadkill;
pub(crate) mod status;
mod riders;
mod crossing;
pub(crate) mod halves;
pub(crate) mod transfer;
pub(crate) use riders::{plain_seat, register_conductor_click, seat_binding};
pub(crate) mod visual;
const MAX_TRAIN_BLOCKS: usize = 2048;
const MAX_TRAINS: usize = 128;
/// `Train.acceleration`, `maxSpeed`, `maxTurnSpeed` (`CTrains`; `fuel` — есть топливо), блоков за тик.
fn accel(fuel: bool) -> f64 {
    f64::from(if fuel { cfg::POWERED_TRAIN_ACCELERATION.get() } else { cfg::TRAIN_ACCELERATION.get() }) / 400.
}
fn top_speed(fuel: bool) -> f64 {
    f64::from(if fuel { cfg::POWERED_TRAIN_TOP_SPEED.get() } else { cfg::TRAIN_TOP_SPEED.get() }) / 20.
}
fn turn_speed(fuel: bool) -> f64 {
    f64::from(if fuel { cfg::POWERED_TRAIN_TURNING_TOP_SPEED.get() } else { cfg::TRAIN_TURNING_TOP_SPEED.get() }) / 20.
}
/// Быстрее поезд не разогнать ничем.
fn speed_cap() -> f64 {
    top_speed(true).max(top_speed(false)).max(2.)
}
fn manual() -> f64 {
    f64::from(cfg::MANUAL_TRAIN_SPEED_MODIFIER.get())
}
const STOP: f64 = 1e-7;
#[derive(Clone)]
struct Axle {
    pos: EdgePosition,
    contact: DVec3,
    tangent: DVec3,
}
#[derive(Clone)]
struct Carriage {
    plot: IVec3,
    cells: Vec<IVec3>,
    /// Exact subset placed on a live plot after assembly (not original cells).
    added: Vec<IVec3>,
    /// Non-shrinking extent of all chunk tickets leased by carriage growth.
    leased: Option<(IVec3, IVec3)>,
    bogeys: Vec<IVec3>,
    axles: Vec<Axle>,
    origin: DVec3,
    rotation: DQuat,
    body: Option<u64>,
    glue: Vec<[IVec3; 2]>,
    travel: f64,
    /// Вагон стоит во втором измерении; `plot`, `origin`, `rotation` — в его координатах.
    away: Option<transfer::Away>,
    transit: Option<transfer::Transit>,
    /// Сколько раз вагон менял измерение.
    hop: u32,
}
#[derive(Clone, Copy)]
struct Driver {
    player: u128,
    lease: i64,
    received: bool,
    entity: u32,
    /// Вагон с пультом.
    car: usize,
    control: IVec3,
    /// Машинист стоит не в домашнем измерении поезда.
    away: bool,
    reverse: bool,
    input: u8,
    /// Тиков без вестей от клиента.
    age: u64,
}
#[derive(Clone, Copy)]
struct ManualDock {
    lease: i64,
    target: u128,
    backwards: bool,
    distance: f64,
    initial: f64,
}
impl ManualDock {
    fn held(self, active: Option<Driver>, target: Option<u128>) -> bool {
        target == Some(self.target)
            && active.is_some_and(|d| d.received && d.lease == self.lease && d.input & controls::SPACE != 0)
    }
}
#[derive(Clone)]
struct Train {
    id: u128,
    owner: u128,
    name: String,
    front: IVec3,
    cars: Vec<Carriage>,
    speed: f64,
    speed_before_stall: Option<f64>,
    throttle: f64,
    station: Option<u128>,
    destination: Option<u128>,
    progress: Option<(u128, RouteProgress)>,
    manual_dock: Option<ManualDock>,
    look_ahead: Option<u128>,
    route: Vec<Nodes>,
    trail: Vec<Nodes>,
    gaps: Vec<f64>,
    backwards: bool,
    derailed: bool,
    crashed: bool,
    double_ended: bool,
    driver: Option<Driver>,
    horn: Option<horn::ServerVoice>,
    arrival: arrival::Arrival,
    conductor: bool,
    conductor_sides: [bool; 2],
    seated: Vec<u32>,
    fuel: i32,
    passengers: usize,
    cargo: Vec<IVec3>,
    guest: transfer::Guest,
    /// Растёт при смене домашнего измерения: из двух записей верна новая.
    epoch: u32,
}
/// SlidingDoorMovementBehaviour.shouldOpen: a stopped train behind a signal
/// is not a docked train. Only the actual berth supplies platform settings.
pub(crate) fn door_station(station: Option<u128>, speed: f64, derailed: bool) -> Option<u128> {
    station.filter(|_| speed.abs() < 1. / 128. && !derailed)
}
/// The real directed distance sampled from Navigation's chosen rail route,
/// not a line to the station or the braking horizon of an occupied signal.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RouteProgress {
    pub remaining: f64,
    pub started: f64,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ProjectedTravel {
    pub distance: RouteProgress,
    pub speed: f64,
}

#[derive(Clone, Debug)]
pub(crate) struct TrainSnapshot {
    pub id: u128,
    pub name: String,
    pub speed: f64,
    pub derailed: bool,
    pub wheels: Vec<EdgePosition>,
    pub station: Option<u128>,
    pub destination: Option<u128>,
    pub navigation: Option<ProjectedTravel>,
    pub manually_controlled: bool,
    pub conductor: bool,
    pub conductor_sides: [bool; 2],
    pub route: Vec<Nodes>,
    pub trail: Vec<Nodes>,
    pub gaps: Vec<f64>,
    pub cargo: Vec<IVec3>,
    pub passengers: usize,
    /// Поезд записан в этом измерении, а не виден из второго.
    pub home: bool,
}
#[derive(Default)]
struct LevelTrains {
    trains: BTreeMap<u128, Train>,
    /// Отданы второму измерению; лежат в записи, пока оно не сохранится.
    handed: BTreeMap<u128, Train>,
    /// Прочитанные с диска `handed`: ждут загрузки второго измерения.
    recovered: BTreeMap<u128, Train>,
    /// Здесь стоят вагоны поездов второго измерения.
    visited: bool,
    loaded: bool,
    failed: bool,
    saved_dirty: bool,
    /// Записи о переездах между измерениями применены.
    recalled: bool,
}
static LEVELS: LazyLock<Mutex<HashMap<String, LevelTrains>>> = LazyLock::new(Default::default);
fn db() -> std::sync::MutexGuard<'static, HashMap<String, LevelTrains>> {
    LEVELS.lock().unwrap_or_else(|e| e.into_inner())
}
/// Copy one authoritative carriage origin; never infer a bogey from a nearby rail.
pub(super) fn roller_origin(dim: &str, id: u128, body: u64) -> Option<(EdgePosition, IVec3, IVec3)> {
    let trains = db();
    let (train, home) = transfer::find(&trains, dim, id)?;
    if train.derailed || train.crashed || journal::frozen(dim, id) { return None; }
    let car = train.cars.iter().find(|c| c.body_in(home) == Some(body))?;
    let mut pos = car.axles.get(1)?.pos;
    if !home { pos = network::convert_edge(pos, super::portal::linked(dim)?, dim)?; }
    Some((pos, *car.bogeys.first()?, train.front))
}
pub(crate) fn snapshots(dim: &str) -> Vec<TrainSnapshot> {
    let all = db();
    let mut out: Vec<_> = all.get(dim)
        .into_iter()
        .flat_map(|l| l.trains.values())
        .filter(|t| !journal::frozen(dim, t.id))
        .map(snapshot)
        .collect();
    if let Some(other) = super::portal::linked(dim) {
        out.extend(all.get(other).into_iter().flat_map(|l| l.trains.values())
            .filter(|t| !journal::frozen(other, t.id))
            .filter_map(|t| transfer::mirror_snapshot(t, other, dim)));
    }
    out
}
fn snapshot(t: &Train) -> TrainSnapshot {
        TrainSnapshot {
            home: true,
            id: t.id,
            name: t.name.clone(),
            speed: t.speed,
            derailed: t.derailed,
            wheels: t
                .cars
                .iter()
                .flat_map(|c| c.axles.iter().map(|a| a.pos))
                .collect(),
            station: t.station,
            destination: t.destination,
            navigation: projected_travel(t),
            manually_controlled: t.driver.is_some(),
            conductor: t.conductor,
            conductor_sides: t.conductor_sides,
            route: t.route.clone(),
            trail: t.trail.clone(),
            gaps: t.gaps.clone(),
            cargo: t.cargo.clone(),
            passengers: t.passengers,
        }
}
/// Movement context normalizes per-actor motion to the train's physical
/// speed (including the pre-stall value), as in Create's shouldActorTrigger.
pub(crate) fn portable_at_speed(dim:&str,id:u128)->bool {
    transfer::find(&db(),dim,id).is_some_and(|(t,_)|
        !t.crashed && !journal::frozen(dim,id)
            && portable_speed(t.speed_before_stall.unwrap_or(t.speed)))
}
fn projected_travel(t: &Train) -> Option<ProjectedTravel> {
    let (id,distance)=t.progress?;
    if t.derailed || t.crashed || Some(id)!=t.destination
        || !(distance.remaining.is_finite() && distance.remaining>=0.)
        || !(distance.started.is_finite() && distance.started>=0.)
    {return None}
    Some(ProjectedTravel {distance,speed:forecast_speed(t.fuel,t.throttle)})
}
fn remaining_after_move(before: f64, moved: f64, backwards: bool) -> f64 {
    (before-if backwards{-moved}else{moved}).max(0.)
}
fn forecast_speed(fuel: i32, throttle: f64) -> f64 {
    let (top, curve)=(top_speed(fuel>0) as f32,turn_speed(fuel>0) as f32);
    f64::from(((throttle as f32)*top).min((top+curve)/2.))
}
fn portable_speed(speed:f64)->bool {speed.is_finite() && speed.abs() <= 0.25}
pub(crate) fn conductor_train(dim: &str, e: mod_api::EntityRef) -> Option<u128> {
    if let Some(t) = db().get(dim)?.trains.values().find(|t| t.seated.contains(&e.id())) {
        return Some(t.id);
    }
    let id = db().get(super::portal::linked(dim)?)?.trains.values()
        .find(|t| t.guest.seated.contains(&e.id()))?.id;
    transfer::claim(dim, id);
    Some(id)
}
pub(crate) fn set_throttle(dim: &str, id: u128, throttle: f64) {
    let mut table = db();
    let Some(l) = table.get_mut(dim) else { return };
    if let Some(t) = l.trains.get_mut(&id)
        && throttle.is_finite()
    {
        t.throttle = throttle.clamp(0.05, 1.);
        l.saved_dirty = true;
    }
}
pub(crate) fn cancel_navigation(dim: &str, id: u128) {
    let mut table = db();
    let Some(l) = table.get_mut(dim) else { return };
    if let Some(t) = l.trains.get_mut(&id) {
        t.destination = None;
        t.progress = None;
        t.route.clear();
        l.saved_dirty = true;
    }
}
pub(crate) fn route_cost(dim: &str, id: u128, station: u128) -> Option<f64> {
    let t = db().get(dim)?.trains.get(&id)?.clone();
    if t.derailed {
        return None;
    }
    Some(routes_in(dim, &t, network::station_position(dim, station)?, None)?.distance)
}
fn planned(dim:&str,g:&Network,from:EdgePosition,to:EdgePosition,backwards:bool)->Option<Route>{
    travel::route_via(g,from,to,backwards,|from,to|ROUTE_DIRECTION.get().is_none_or(|f|f(dim,from,to)))
}
/// `Navigation.findPathTo`: назад едет только двусторонний поезд, и в каждую сторону — только при
/// машинисте, который туда смотрит. `going` — уже начатая поездка: на ходу поезд не разворачивается.
fn routes_in(dim: &str, t: &Train, to: EdgePosition, going: Option<bool>) -> Option<Route> {
    let a = t.cars.first()?.axles.first()?.pos;
    let b = t.cars.last()?.axles.last()?.pos;
    let g = network::graph(dim, a.graph)?;
    let can = |backwards: bool| match going {
        Some(g) => g == backwards,
        None => t.conductor_sides[usize::from(backwards)] && (!backwards || t.double_ended),
    };
    let f = if can(false) { planned(dim, &g, a, to, false) } else { None };
    let r = if can(true) { planned(dim, &g, b, to, true) } else { None };
    match (f, r) {
        (Some(f), Some(r)) => Some(if r.distance < f.distance { r } else { f }),
        (f, r) => f.or(r),
    }
}
pub(crate) fn navigate(dim: &str, id: u128, station: u128) -> bool {
    let Some(t) = db().get(dim).and_then(|l| l.trains.get(&id)).cloned() else {
        return false;
    };
    if t.derailed {
        return false;
    }
    let Some(route) = network::station_position(dim, station).and_then(|p| routes_in(dim, &t, p, None))
    else {
        return false;
    };
    let mut table = db();
    let Some(l) = table.get_mut(dim) else {
        return false;
    };
    let Some(t) = l.trains.get_mut(&id) else {
        return false;
    };
    let distance=route.distance;
    t.progress=Some((station, RouteProgress {remaining:distance, started:distance}));
    t.route = route.spans;
    t.backwards = route.backwards;
    t.destination = Some(station);
    l.saved_dirty = true;
    true
}
type Gate = fn(&str, u128, EdgePosition, EdgePosition) -> bool;
type Pass = fn(&str, u128, EdgePosition, EdgePosition, Traversal) -> bool;
static OPERATIONS: OnceLock<(Gate, Pass)> = OnceLock::new();
pub(crate) fn register_operations(can_enter: Gate, record_pass: Pass) {
    let _ = OPERATIONS.set((can_enter, record_pass));
}

type RouteDirection=fn(&str,EdgePosition,EdgePosition)->bool;
static ROUTE_DIRECTION:OnceLock<RouteDirection>=OnceLock::new();
pub(crate) fn register_route_direction(f:RouteDirection){
    let _=ROUTE_DIRECTION.set(f);
}
/// Only a locally validated, acknowledged physical pult may use direct
/// driving. Held Space is navigation, like a conductor's schedule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Traversal { Signalled, DirectDriver }
impl Traversal {
    fn current(driver: Option<Driver>, destination: Option<u128>) -> Self {
        if destination.is_none() && driver.is_some_and(|d| d.received && d.input & controls::SPACE == 0) {
            Self::DirectDriver
        } else {
            Self::Signalled
        }
    }
}
type RouteGate = fn(&str, u128, EdgePosition, EdgePosition, &[Nodes], Option<EdgePosition>, Traversal) -> bool;
type Scout = fn(&str, u128, EdgePosition, bool, &[Nodes], f64, Option<EdgePosition>) -> Option<f64>;
static ROUTE_GATE: OnceLock<RouteGate> = OnceLock::new();
static SCOUT: OnceLock<Scout> = OnceLock::new();
pub(crate) fn register_route_gate(f: RouteGate) {
    let _ = ROUTE_GATE.set(f);
}
pub(crate) fn register_signal_scout(f: Scout) {
    let _ = SCOUT.set(f);
}

fn axle(g: &Network, pos: EdgePosition) -> Option<Axle> {
    let (contact, tangent, _) = travel::sample(g, pos)?;
    Some(Axle {
        pos,
        contact,
        tangent,
    })
}
fn origin(g: &Network, c: &Carriage, front: IVec3) -> Option<(DVec3, DQuat)> {
    let pts: Vec<_> = c
        .axles
        .iter()
        .map(|a| travel::sample(g, a.pos))
        .collect::<Option<_>>()?;
    pose_from(&pts, c, front)
}
fn pose_from(pts: &[(DVec3, DVec3, DVec3)], c: &Carriage, front: IVec3) -> Option<(DVec3, DQuat)> {
    let dir = (pts.first()?.0 - pts.last()?.0).normalize_or_zero();
    if dir.length_squared() < 0.9 {
        return None;
    }
    let up = pts.iter().map(|p| p.2).sum::<DVec3>().normalize_or_zero();
    let right = up.cross(dir).normalize_or_zero();
    let up = dir.cross(right).normalize_or_zero();
    let orient = DQuat::from_mat3(&rapier3d_f64::glamx::DMat3::from_cols(right, up, dir));
    let original = DQuat::from_rotation_y((-front.x as f64).atan2(-front.z as f64));
    let q = (orient * original.inverse()).normalize();
    let first = c.bogeys.first()?.as_dvec3();
    let last = c.bogeys.last()?.as_dvec3();
    let local = (first + last) * 0.5 + DVec3::new(0.5, -1., 0.5);
    let center = (pts.first()?.0 + pts.last()?.0) * 0.5;
    Some((center - q * local, q))
}

/// Re-identify each wheel's actual occurrence in the recent directed
/// rail history. An edge can occur multiple times on loops. The stored
/// physical gaps, not oldest/nearest matching incidence, disambiguate it.
fn wheel_cursors(
    g: &Network,
    positions: &[EdgePosition],
    order: &[usize],
    gaps: &[f64],
    history: &[Nodes],
    delta: f64,
) -> Option<Vec<(usize, EdgePosition)>> {
    let mut cursor = history.len().checked_sub(1)?;
    let mut point = positions[*order.first()?];
    let mut out = vec![(cursor, point)];
    for pair in order.windows(2) {
        let spacing = *gaps.get(pair[0].min(pair[1]))?;
        let reverse: Vec<_> = history[..=cursor]
            .iter()
            .rev()
            .copied()
            .map(travel::reverse)
            .collect();
        let probe = travel::walk_authorized(g, point, -delta.signum() * spacing, &reverse)?;
        if (probe.moved.abs() - spacing).abs() > 1e-5 {
            return None;
        }
        let old = positions[pair[1]];
        let expected = probe.end;
        if old.graph != expected.graph {
            return None;
        }
        let (a, an, _) = travel::sample(g, old)?;
        let (b, bn, _) = travel::sample(g, expected)?;
        // At a shared vertex both adjacent incidences can encode the same
        // contact. Match physical tangent as well as world position so a
        // crossing's other leg cannot be silently substituted.
        if a.distance_squared(b) > 1e-8 || an.dot(bn) < 7. / 8. {
            return None;
        }
        point = expected;
        cursor = cursor.checked_sub(probe.branches.len())?;
        out.push((cursor, point));
    }
    Some(out)
}

/// Поезд стоит в двух измерениях: машинист в одном, а чанки под вагонами другого никто не держит.
/// Как в Create, это его не останавливает; участки вагонов и готовность портала проверяет `transfer`.
fn in_portal(t: &Train) -> bool {
    t.cars.iter().any(|c| c.away.is_some())
}

/// Check the chunks touched by real arc samples, not the remote ends of a
/// compressed edge. These extra boundaries apply to the manual override only.
fn direct_span_loaded(
    g: &Network, a: EdgePosition, b: EdgePosition, loaded: &mut impl FnMut([i32; 3]) -> bool,
) -> bool {
    let length = (b.distance - a.distance).abs();
    if !length.is_finite() || length > 4. {
        return false;
    }
    let n = ((length * 4.).ceil() as i32).max(1);
    (0..=n).all(|i| {
        let d = a.distance + (b.distance - a.distance) * f64::from(i) / f64::from(n);
        travel::sample(g, EdgePosition { distance: d, ..a })
            .is_some_and(|(p, _, _)| p.is_finite() && loaded(p.floor().as_ivec3().to_array()))
    })
}

#[derive(Debug, PartialEq)]
struct Movement {
    distance: f64,
    crossed_occupied: bool,
    /// `TravellingPoint.blocked`: дальше рельсов нет.
    blocked: bool,
}
impl Movement {
    const STOPPED: Self = Self { distance: 0., crossed_occupied: false, blocked: false };
}

fn move_train(
    dim: &str, t: &mut Train, g: &Network, delta: f64, steer: i8,
    traversal: Traversal, mut loaded: impl FnMut([i32; 3]) -> bool,
) -> Option<Movement> {
    travel_consist(dim, t, g, delta, steer, traversal, &mut loaded, true)
}

fn travel_consist(
    dim: &str, t: &mut Train, g: &Network, delta: f64, steer: i8,
    traversal: Traversal, mut loaded: impl FnMut([i32; 3]) -> bool, commit: bool,
) -> Option<Movement> {
    if delta.abs() < STOP {
        return Some(Movement::STOPPED);
    }
    let offsets: Vec<_> = t
        .cars
        .iter()
        .flat_map(|c| c.axles.iter().map(|a| a.pos))
        .collect();
    let idx: Vec<_> = if delta > 0. {
        (0..offsets.len()).collect()
    } else {
        (0..offsets.len()).rev().collect()
    };
    let mut actual = delta;
    let head = offsets[*idx.first()?];
    let dir = if delta > 0. {
        head.nodes
    } else {
        travel::reverse(head.nodes)
    };
    let route = t.route.clone();
    let nav = t.destination.is_some() && t.backwards == (delta < 0.);
    let mut history = if delta > 0. {
        t.trail.clone()
    } else {
        t.trail.iter().rev().map(|&n| travel::reverse(n)).collect()
    };
    if let Some(i) = history.iter().rposition(|n| *n == dir) {
        history.truncate(i + 1);
    } else {
        history.push(dir);
    }
    let head_cursor = history.len() - 1;
    let exact = wheel_cursors(g, &offsets, &idx, &t.gaps, &history, delta);
    if exact.is_none()
        && (t.gaps.len() + 1 == offsets.len()
            || history.iter().copied().collect::<HashSet<_>>().len() != history.len())
    {
        // Known gaps without a proven physical route: stop rather than send
        // later wheels down an arbitrary turnout. A full graph edit can
        // require the driver's wrench relocation to resolve lost history.
        return Some(Movement::STOPPED);
    }
    let cursors: Vec<_> = exact.unwrap_or_else(|| {
        // Older saves without trustworthy gaps do not get loop traversal.
        // For a simple history require a unique directed occurrence per axle.
        idx.iter()
            .map(|&j| {
                let p = offsets[j];
                let n = if delta > 0. {
                    p.nodes
                } else {
                    travel::reverse(p.nodes)
                };
                (
                    history.iter().position(|&x| x == n).unwrap_or(head_cursor),
                    p,
                )
            })
            .collect()
    });
    let trial = if nav {
        travel::walk_authorized(g, head, actual, &route)?
    } else {
        travel::walk(g, head, actual, steer, &[])?
    };
    actual = trial.moved;
    let mut blocked = actual.abs() < delta.abs() - 1e-7;
    let (route_for_gate, destination) = if nav {
        (
            &route[..],
            t.destination
                .and_then(|id| network::station_position(dim, id)),
        )
    } else {
        (&[][..], None)
    };
    let mut passed = 0.;
    for &(a, b) in &trial.spans {
        let permitted = if let Some(g) = ROUTE_GATE.get() {
            g(dim, t.id, a, b, route_for_gate, destination, traversal)
        } else {
            OPERATIONS.get().is_none_or(|(g, _)| g(dim, t.id, a, b))
        };
        if !permitted {
            actual = passed * delta.signum();
            blocked = false;
            break;
        }
        passed += (b.distance - a.distance).abs();
    }
    history.extend(trial.branches);
    for &(c, p) in cursors.iter().skip(1) {
        let m = travel::walk_authorized(g, p, actual, &history[c..])?;
        if m.moved.abs() < actual.abs() {
            actual = m.moved;
            blocked = true;
        }
    }
    if actual.abs() < STOP {
        return Some(Movement { blocked, ..Movement::STOPPED });
    }
    let mut done: Vec<_> = t
        .cars
        .iter()
        .flat_map(|c| c.axles.iter().cloned())
        .collect();
    let mut head_spans = vec![];
    let mut new_head = head_cursor;
    let mut new_tail = 0;
    let mut cursor_of = vec![0; offsets.len()];
    for (i, (&j, &(c, p))) in idx.iter().zip(&cursors).enumerate() {
        let m = travel::walk_authorized(g, p, actual, &history[c..])?;
        if (m.moved - actual).abs() > 1e-7 {
            return Some(Movement::STOPPED);
        }
        if traversal == Traversal::DirectDriver
            && (!loaded(done[j].contact.floor().as_ivec3().to_array())
                || !m.spans.iter().all(|&(a, b)| direct_span_loaded(g, a, b, &mut loaded)))
        {
            return Some(Movement::STOPPED);
        }
        if i == 0 {
            new_head = c + m.branches.len();
            head_spans = m.spans;
        }
        new_tail = c + m.branches.len();
        cursor_of[j] = new_tail;
        done[j] = axle(g, m.end)?;
    }
    if new_head < new_tail || new_head - new_tail >= 256 {
        return Some(Movement::STOPPED);
    }
    let mut first = 0;
    let portals: Vec<_> = t.cars.iter().map(|c| {
        let at = &cursor_of[first..first + c.axles.len()];
        first += c.axles.len();
        let (a, b) = (at.iter().min().copied().unwrap_or(0), at.iter().max().copied().unwrap_or(0));
        history[a..=b].iter().filter(|&&n| travel::edge(g, n).is_some_and(|e| e.portal)).count()
    }).collect();
    if !transfer::permits(dim, t, &done, &portals) {
        return Some(Movement::STOPPED);
    }
    // Publish only the actual path still occupied, cut at both live ends;
    // after reversing, the new leading wheel begins on the latest occurrence.
    t.trail = if delta > 0. {
        history[new_tail..=new_head].to_vec()
    } else {
        history[new_tail..=new_head]
            .iter()
            .rev()
            .copied()
            .map(travel::reverse)
            .collect()
    };
    for (a, b) in t.cars.iter_mut().flat_map(|c| &mut c.axles).zip(done) {
        *a = b;
    }
    let mut crossed_occupied = false;
    if commit && let Some((_, report)) = OPERATIONS.get() {
        for (a, b) in head_spans {
            // Only committed motion can turn a predicted boundary into an
            // occupied section or trigger the driver advancement.
            crossed_occupied |= report(dim, t.id, a, b, traversal);
        }
    }
    Some(Movement { distance: actual, crossed_occupied, blocked })
}

pub(crate) fn inspect(dim: &str) -> String {
    if journal::busy(dim) {
        return "Carriages are being moved between places; waiting for loading or saving to finish"
            .into();
    }
    let table = db();
    let Some(l) = table.get(dim) else {
        return "Trains are not loaded yet".into();
    };
    if l.failed {
        return "The saved trains could not be read; the file was not changed".into();
    }
    let out = l
        .trains
        .values()
        .map(|t| {
            let lead = t
                .cars
                .first()
                .and_then(|c| c.axles.first())
                .map(|a| {
                    format!(
                        "{:032x}:{:?}@{:.3}",
                        a.pos.graph, a.pos.nodes, a.pos.distance
                    )
                })
                .unwrap_or_default();
            format!(
                "{:032x} {} · carriages={} · drive={:.3} m/tick · {} · station={:?} · {} · controls={}",
                t.id,
                t.name,
                t.cars.len(),
                t.speed,
                lead,
                t.station,
                if t.derailed {
                    "derailed"
                } else {
                    "on the rails"
                },
                t.driver.map_or("—", |d| if d.received {
                    "confirmed"
                } else {
                    "waiting for an answer"
                })
            )
        })
        .collect::<Vec<_>>();
    if out.is_empty() {
        "No assembled trains".into()
    } else {
        out.join("\n")
    }
}

pub(super) fn register(r: &mut dyn Registrar) {
    controls::register(r);
    journal::register(r);
    loading::register(r);
}
pub(crate) fn station_request(dim: &str, player: PlayerRef, at: IVec3, disassemble: bool) {
    assemble::request(dim, player, at, disassemble)
}
pub(crate) fn body_control(
    h: &mut dyn ServerHost,
    l: LevelRef,
    dim: &str,
    w: &LevelWorld,
    b: u64,
    c: IVec3,
    p: PlayerRef,
) -> bool {
    if w.subs
        .get(&b)
        .and_then(|s| s.train)
        .is_some_and(|id| journal::frozen(dim, id))
    {
        return true;
    }
    if let Some(id) = w.subs.get(&b).and_then(|s| s.train) {
        transfer::claim(dim, id);
    }
    relocate::arm(h, dim, w, b, c, p)
        || riders::click(h, l, dim, w, b, c, p)
        || controls::click(h, l, dim, w, b, c, p)
}
pub(crate) fn unload(dim: &str) {
    transfer::unload(dim);
    halves::unload(dim);
    db().remove(dim);
    assemble::unload(dim);
    commands::unload(dim);
    riders::unload(dim);
    journal::unload(dim);
    loading::unload(dim);
    relocate::unload(dim);
    status::unload(dim);
    ARRIVED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|(d, _), _| d != dim);
}
pub(crate) fn prepare_tick(h: &mut dyn ServerHost, l: LevelRef, dim: &str, w: &mut LevelWorld) {
    if !persist::load(h, dim) {
        return;
    }
    commands::clear_removed(h, l, dim, w);
    crossing::recall(h, dim);
    loading::tick(h, dim, w.tick);
    if !journal::ready(h, l, dim, w) {
        return;
    }
    journal::return_schedule(h, l, dim);
    journal::assembly_awards(h, l, dim);
    riders::travellers(h, l, dim);
    transfer::visit(h, l, dim, w);
    controls::check(h, l, dim, w);
    relocate::tick(h, l, dim, w);
    status::tick(h, dim);
    assemble::tick(h, l, dim, w);
    if journal::busy(dim) {
        return;
    }
    if w.tick % 40 == 1 {
        riders::discover(h, l, dim);
    }
    if w.scene.body_count() == 0 {
        update_stations(h, l, dim);
    }
    let mut need: Vec<_> = db()
        .get(dim)
        .into_iter()
        .flat_map(|e| e.trains.values())
        .filter(|t| t.cars.iter().any(|c| c.body.is_none() && c.away.is_none()))
        .cloned()
        .collect();
    for t in &mut need {
        if w.tick % 40 == 1 {
            assemble::wake_plots(h, l, dim, t);
        }
        assemble::adopt(h, l, w, t);
    }
    if let Some(table) = db().get_mut(dim) {
        for t in need {
            table.trains.insert(t.id, t);
        }
    }
}
/// Train.tick remembers the speed once if an actor needs the train to
/// stand still, then restores it within the original ±1 block/tick cap.
fn stall_motion(speed: &mut f64, held: &mut Option<f64>, stalled: bool) {
    if stalled {
        held.get_or_insert(*speed);
        *speed = 0.;
    } else if let Some(v) = held.take() {
        *speed = v.clamp(-1., 1.);
    }
}
fn approach(v: f64, to: f64, n: f64) -> f64 {
    v + (to - v).clamp(-n, n)
}
fn berth_window(speed: f64, accel: f64) -> (f64, f64) {
    let brake = speed.powi(2) / (2. * accel);
    (0.75 * brake, 32_f64.max(1.5 * brake))
}
fn manual_look_ahead(dim: &str, t: &Train, d: Driver, dir: f64) -> Option<(u128, Route)> {
    let heading = if dir != 0. { dir } else if t.speed != 0. { t.speed } else if d.reverse { -1. } else { 1. };
    let (min,max)=berth_window(t.speed,accel(t.fuel>0));
    station_approach(dim,t,t.double_ended && heading < 0.,min,max)
}
fn station_approach(dim: &str, t: &Train, behind: bool, min: f64, max: f64) -> Option<(u128, Route)> {
    let a=if behind { t.cars.last()?.axles.last()? } else { t.cars.first()?.axles.first()? };
    let g=network::graph(dim,a.pos.graph)?;
    let occupied: HashSet<_>=db().values().flat_map(|l|l.trains.values())
        .filter(|other|other.id!=t.id && !other.derailed).filter_map(|other|other.station).collect();
    network::station_targets(dim).into_iter()
        .filter(|st| t.station!=Some(st.id) && !occupied.contains(&st.id))
        .filter_map(|st| {
            let p=network::station_position(dim,st.id)?;
            if p.graph!=a.pos.graph {return None;}
            let (target,_,_)=travel::sample(&g,p)?;
            if network::home_at(a.contact)==network::home_at(target)
                && a.contact.distance_squared(target)>max*max+1e-7 {return None;}
            let r=planned(dim,&g,a.pos,p,behind)?;
            (r.distance >= min && r.distance <= max).then_some((st.id,r))
        })
        .min_by(|a,b|a.1.distance.total_cmp(&b.1.distance))
}
fn snapshot_environment(h: &mut dyn ServerHost, l: LevelRef, w: &LevelWorld, t: &mut Train) {
    t.cargo = t
        .cars
        .iter()
        .filter_map(|c| c.body)
        .flat_map(|id| crate::transport::storage_cells(h, w, id))
        .collect();
    for c in &t.cars {
        let Some(sub) = c.body.and_then(|id| w.subs.get(&id)) else {
            continue;
        };
        for v in &sub.visuals {
            let p = c.plot + v.local;
            if fluids::is_tank(&block_id(h, v.state)) {
                let at = fluids::tank_base_at(h, l, p).unwrap_or(p);
                if !t.cargo.contains(&at) {
                    t.cargo.push(at);
                }
            }
        }
    }
}
fn burn_fuel(h: &mut dyn ServerHost, l: LevelRef, w: &LevelWorld, t: &mut Train) {
    if t.fuel > 0 {
        t.fuel -= 1;
        return;
    }
    if w.tick % 4 != 0 {
        return;
    }
    let ids: Vec<_> = t.cars.iter().filter_map(|c| c.body).collect();
    let ids: Box<dyn Iterator<Item = u64>> = if t.speed < 0. {
        Box::new(ids.into_iter().rev())
    } else {
        Box::new(ids.into_iter())
    };
    for id in ids {
        let p = crate::transport::storage_cells(h, w, id);
        for &at in &p {
            if block_of(&state_at(h, l, at)) == "create:item_vault" {
                continue;
            }
            let Some(st) = crate::transport::extract_at(h, l, at, None, 1, &|h, s| {
                h.item_burn_time(s.item()).is_some_and(|t| t > 0)
            }) else {
                continue;
            };
            t.fuel = h.item_burn_time(st.item()).unwrap_or(0);
            if let Some(rem) = h.item_crafting_remainder(&st) {
                let where_ = w.scene.pose(id).map_or(at.as_dvec3(), |p| p.origin);
                crate::transport::store_or_drop(h, l, &p, where_, vec![rem]);
            }
            return;
        }
    }
}
// Positive travel runs from the last axle towards the first. In the
// assembly frame this is -front. Project each car separately on bends.
// Scene impulses are in tonne*m/s, train speed is in blocks per tick.
fn rail_delta(scene: &Scene, t: &Train) -> f64 {
    let mut mass = 0.;
    let mut impulse = 0.;
    for c in &t.cars {
        // Вагон во втором измерении едет за этими.
        let Some(id) = c.body else { continue };
        let m = scene.mass(id);
        let axis = c.rotation * -t.front.as_dvec3();
        mass += m;
        // Тяжести нет: в Create поезд не скатывается с уклона и не теряет на нём тягу.
        impulse += scene.rail_impulse(id).dot(axis);
    }
    if mass > 0. && impulse.is_finite() { impulse / mass * crate::DT } else { 0. }
}

struct RailStep {
    graph: std::sync::Arc<Network>,
    steer: i8,
    traversal: Traversal,
    end: Option<u128>,
    progress: Option<(u128, f64, bool)>,
    arrival: Option<(u128, f64)>,
    driver: Option<Driver>,
    // Targets are constrained by signals, track ends and loaded chunks before physics.
    targets: Vec<(u64, BodyPose, DVec3, DVec3, DVec3)>,
    free_roll: bool,
    distance: f64,
    blocked: bool,
}

fn tick_one(
    h: &mut dyn ServerHost,
    l: LevelRef,
    dim: &str,
    w: &mut LevelWorld,
    t: &mut Train,
    reverse_crash_driver: &mut Option<Driver>,
    step: &mut Option<RailStep>,
) -> bool {
    if !network::ready_for_motion(dim) {
        return false;
    }
    let saved = (t.speed, t.station, t.destination, t.derailed, t.fuel, t.arrival.armed);
    let driver = controls::active(h, t);
    if t.manual_dock.is_some_and(|m| !m.held(driver,t.destination)) {
        if t.manual_dock.is_some_and(|m| t.destination==Some(m.target)) {
            t.destination=None;
            t.route.clear();
        }
        t.manual_dock=None;
    }
    riders::refresh(h, l, dim, w, t);
    t.passengers += t.guest.passengers + halves::players(t.id);
    for d in 0..2 {
        t.conductor_sides[d] |= t.guest.sides[d];
        t.conductor |= t.conductor_sides[d];
    }
    status::observe(t.id, dim, t.conductor);
    if w.tick % 5 == 0 || t.cargo.is_empty() && w.tick % 20 == 1 {
        snapshot_environment(h, l, w, t);
    }
    if t.crashed {
        t.speed_before_stall = None;
        horn::drive(h, l, w, t, None);
        arrival::tick(h, l, w, t, None);
        return saved.5 != t.arrival.armed;
    }
    // Пока второе измерение не загружено, его рельсов в графе нет: это не сход.
    if !network::far_loaded(dim) && t.cars.iter().any(|c| c.away.is_some()
        || c.axles.iter().any(|a| !network::home_at(a.contact)))
    {
        return false;
    }
    let mut graph = None;
    let mut valid = true;
    let mut positions = vec![];
    for a in t.cars.iter().flat_map(|c| c.axles.iter()) {
        let Some((p, g)) = network::revalidate(dim, a.pos, a.contact, a.tangent) else {
            valid = false;
            break;
        };
        if graph.as_ref().is_some_and(|(id, _)| *id != p.graph) {
            valid = false;
            break;
        }
        positions.push(p);
        graph = Some((p.graph, g));
    }
    if !valid {
        status::track_problem(t.id, "track_missing");
    } else if t.derailed {
        status::successful_migration(t.id);
    }
    t.derailed = !valid;
    if valid {
        for (a, p) in t.cars.iter_mut().flat_map(|c| &mut c.axles).zip(positions) {
            a.pos = p;
        }
    }
    if t.derailed {
        t.speed_before_stall = None;
        horn::drive(h, l, w, t, None);
        arrival::tick(h, l, w, t, None);
        t.speed = 0.;
        t.station = None;
        t.destination = None;
        t.route.clear();
        return saved != (t.speed, t.station, t.destination, t.derailed, t.fuel, t.arrival.armed);
    }
    let Some((_, g)) = graph else { return false };
    horn::drive(h, l, w, t, driver);
    // PortableStorageInterfaceMovement never stalls train carriages, only
    // regular contraptions. Actual blocking drill/deployer actors still do.
    let stalled = t.cars.iter().filter_map(|c|c.body).any(|id|
        crate::actors::stalled(dim,id) || crate::deployer::stalled(dim,id));
    stall_motion(&mut t.speed,&mut t.speed_before_stall,stalled);
    if stalled {
        return saved != (t.speed,t.station,t.destination,t.derailed,t.fuel,t.arrival.armed);
    }
    let mut steer = 0;
    let mut braking = false;
    let mut powered = false;
    let mut nav_end = None;
    let mut progress_this_tick = None;
    let mut arrival_target = None;
    if let Some(d) = driver.filter(|d|d.received) {
        let (dir, s, slow) = controls::drive(d);
        if dir != 0. {
            burn_fuel(h, l, w, t);
        }
        steer = s;
        let accel = if dir * t.speed < 0. {
            2. * self::accel(t.fuel > 0)
        } else {
            self::accel(t.fuel > 0)
        };
        let turn = t
            .cars
            .iter()
            .flat_map(|c| &c.axles)
            .any(|a| travel::edge(&g, a.pos.nodes).is_some_and(|e| e.curve.is_some()));
        let top = top_speed(t.fuel > 0);
        let max = if turn {
            turn_speed(t.fuel > 0)
        } else {
            top * manual()
        };
        braking = d.input & controls::SPACE != 0;
        let mut target = dir * (if slow { max / 4. } else { max }).min(top * manual() * t.throttle);
        let looking=t.station.is_none() && t.destination.is_none()
            && (d.input&controls::SPACE!=0 || w.tick%6==0);
        let berth=looking.then(||manual_look_ahead(dim,t,d,dir)).flatten();
        if looking { t.look_ahead=berth.as_ref().map(|b|b.0); }
        else if t.station.is_some() || t.destination.is_some() { t.look_ahead=None; }
        if d.input & controls::SPACE != 0 {
            if t.station.is_some() {
                target = 0.
            } else if t.destination.is_none()
                && let Some((id, r)) = berth
            {
                t.destination = Some(id);
                t.manual_dock=Some(ManualDock{lease:d.lease,target:id,backwards:r.backwards,
                    initial:r.distance,distance:r.distance});
                t.route = r.spans;
                t.backwards = r.backwards;
            }
        } else if t.destination.is_some() {
            t.destination = None;
            t.route.clear();
        }
        if t.destination.is_none() {
            if d.received && slow && !crash::countering(target,t.speed) {
                *reverse_crash_driver=Some(d);
            }
            if dir != 0. || braking {
                powered = true;
                t.speed = approach(t.speed, target, accel);
            }
        }
    }
    // The engine/driver is a speed controller, not a switch that turns physics
    // off during a route. Apply external impulse before its final stopping clamp.
    let station_brake = driver.is_none() && t.destination.is_none()
        && operations::schedule::controls_motion(dim, t.id);
    let delta = if !station_brake && !braking { rail_delta(&w.scene, t) } else { 0. };
    // Сопротивление нужно только тяге винтов: сам поезд Create его не знает.
    let drag = if delta == 0. { 1. } else { 1. + crate::physics::UNIVERSAL_DRAG * crate::DT };
    // `Navigation.tick`: без машиниста с нужной стороны поездка отменяется.
    if t.destination.is_some() && t.manual_dock.is_none() && status::conductor_known(t.id) {
        let [front, back] = t.conductor_sides;
        if !(if t.backwards { back } else { front }) {
            status::missing_conductor(t.id, t.backwards && front);
            t.destination = None;
            t.route.clear();
        } else {
            status::found_conductor(t.id);
        }
    }
    if let Some(dest) = t.destination {
        if driver.is_none() {
            burn_fuel(h, l, w, t);
        }
        let to = network::station_position(dim, dest);
        let plan=to.and_then(|p| if let Some(m)=t.manual_dock {
            let a=if m.backwards{t.cars.last()?.axles.last()?}else{t.cars.first()?.axles.first()?};
            planned(dim,&g,a.pos,p,m.backwards)
        }else{routes_in(dim,t,p,Some(t.backwards))});
        if let Some(r) = plan {
            if let Some(m)=t.manual_dock.as_mut() {m.distance=r.distance;}
            arrival_target = Some((dest, r.distance));
            if driver.is_none(){ progress_this_tick=Some((dest,r.distance,r.backwards)); }
            t.route = r.spans;
            t.backwards = r.backwards;
            let turn = t
                .cars
                .iter()
                .flat_map(|c| &c.axles)
                .any(|a| travel::edge(&g, a.pos.nodes).is_some_and(|e| e.curve.is_some()));
            let sign = if r.backwards { -1. } else { 1. };
            let lead = t.cars.iter().flat_map(|c| &c.axles).map(|a| a.pos);
            let lead = if r.backwards {
                lead.last()
            } else {
                lead.into_iter().next()
            };
            let distance = SCOUT
                .get()
                .zip(lead)
                .and_then(|(scout, axle)| {
                    scout(
                        dim,
                        t.id,
                        axle,
                        r.backwards,
                        &t.route,
                        t.speed.powi(2) / (2. * accel(t.fuel > 0)) + 6.,
                        to,
                    )
                })
                .map_or(r.distance, |d| d.clamp(0., r.distance));
            let aim = (2. * accel(t.fuel > 0) * distance).sqrt().min(
                if turn {
                    turn_speed(t.fuel > 0)
                } else {
                    top_speed(t.fuel > 0)
                } * t.throttle,
            );
            t.speed = ((approach(t.speed, aim * sign, accel(t.fuel > 0)) + delta) / drag).clamp(-speed_cap(), speed_cap());
            // A powered propeller must still respect a scheduled occupied signal:
            // moving the whole path and clipping afterward would overshoot it.
            if distance < r.distance && t.speed * sign > distance { t.speed = distance * sign; }
            if t.speed * sign > 0. && t.speed.abs() >= r.distance {
                t.speed = r.distance * sign;
                nav_end = Some(dest);
            }
            if r.distance <= STOP {
                t.speed = 0.;
                nav_end = Some(dest);
            }
        } else {
            t.destination = None;
            t.route.clear();
        }
    } else if station_brake {
        t.speed = approach(t.speed, 0., accel(t.fuel > 0));
    } else if !braking {
        let pushed = t.speed + delta;
        // `Train.tickPassiveSlowdown` и `approachTargetSpeed(0)` машиниста без клавиш.
        let rolling = if powered { pushed } else { approach(pushed, 0., accel(t.fuel > 0)) };
        t.speed = (rolling / drag).clamp(-speed_cap(), speed_cap());
        if t.speed.abs() < STOP { t.speed = 0.; }
    }
    let requested = t.speed;
    let traversal = Traversal::current(driver, t.destination);
    let mut preview = t.clone();
    let split = in_portal(t);
    let trial = travel_consist(dim, &mut preview, &g, requested, steer, traversal,
        |pos| if split { true } else if network::home_at(IVec3::from_array(pos).as_dvec3()) { l.is_loaded(h, pos) }
            else { network::far_loaded(dim) }, false);
    let blocked = trial.as_ref().is_some_and(|m| m.blocked);
    let distance = trial.map_or(0., |m| m.distance);
    let mut targets = Vec::new();
    for car in &preview.cars {
        if car.away.is_some() { continue; }
        let Some((id, start)) = car.body.and_then(|id| Some((id, w.scene.pose(id)?))) else { return false };
        let (pos, rot) = transfer::placed(dim, &g, car, t.front).unwrap_or((start.origin, start.rotation));
        let delta = pos + rot * start.com_local - start.com_world();
        let axis = (start.rotation * -t.front.as_dvec3()).normalize_or_zero();
        let turn = crate::shape::turn_between(start.rotation, rot);
        targets.push((id, start, delta, axis, turn));
        w.scene.drive_rail_body(id, delta / crate::DT, turn / crate::DT, axis);
    }
    *step = Some(RailStep { graph:g, steer, traversal, end:nav_end, progress:progress_this_tick,
        arrival:arrival_target, driver, targets, distance, blocked, free_roll: !braking && !station_brake && t.destination.is_none() });
    saved != (t.speed,t.station,t.destination,t.derailed,t.fuel,t.arrival.armed)
}

// Contact on the overhang of a turning carriage can prevent yaw even when its
// COM reaches its planned location. Never commit that untraversed arc to the axles.
fn solved_fraction(start: BodyPose, end: BodyPose, linear: DVec3, turn: DVec3) -> f64 {
    let mut f = 1_f64;
    for (wanted, actual) in [(linear,end.com_world()-start.com_world()),
            (turn,crate::shape::turn_between(start.rotation, end.rotation))] {
        if wanted.length_squared() > 1e-14 {
            let a = actual.dot(wanted)/wanted.length_squared();
            // Finite step integration can undershoot a rotation very slightly
            // even on empty track: do not turn that roundoff into a permanent stall.
            f = f.min(if a > 0.99999 {1.} else {a.clamp(0.,1.)});
        }
    }
    f
}

/// At rest a side contact can set a final velocity on the last substep. Use
/// the actually swept distance for THIS tick, and its final velocity only for
/// the NEXT tick. Multiplying final momentum by a whole tick would teleport a
/// parked wagon through space that the shared contact solver never traversed.
fn accepted_rail_distance(distance:f64, fraction:f64, free_roll:bool, swept:f64) -> f64 {
    if distance.abs()<STOP && free_roll {swept.clamp(-2.,2.)} else {distance*fraction}
}

/// Скорость колёс после шага. На кривой центр вагона проходит меньше колёс, поэтому сравнивается
/// его скорость с заданной ему же, а не с путём по рельсам: иначе каждая кривая тормозит поезд.
fn solved_speed(distance:f64, actual:f64, asked:f64) -> f64 {
    if distance.abs() > STOP && asked.abs() > STOP {distance * actual / asked} else {actual}
}

fn finish_step(h:&mut dyn ServerHost,l:LevelRef,dim:&str,w:&mut LevelWorld,t:&mut Train,step:RailStep) -> bool {
    let saved = (t.speed,t.station,t.destination,t.derailed,t.fuel,t.arrival.armed);
    let RailStep {graph:g, steer, traversal, end:mut nav_end, progress:progress_this_tick,
        arrival:mut arrival_target, driver, targets, distance, blocked, free_roll} = step;
    let mut fraction: f64 = 1.;
    let mut momentum = 0.;
    let mut asked = 0.;
    let mut swept = 0.;
    let mut mass = 0.;
    for &(id, start, delta, axis, turn) in &targets {
        if let Some(end) = w.scene.pose(id) {
            fraction = fraction.min(solved_fraction(start, end, delta, turn));
            let m = w.scene.mass(id);
            momentum += w.scene.linvel(id).dot(axis) * m * crate::DT;
            asked += delta.dot(axis) * m;
            swept += (end.com_world()-start.com_world()).dot(axis) * m;
            mass += m;
        }
        w.scene.park_rail_body(id);
        w.scene.set_pose(id,start.origin,start.rotation);
    }
    let rolling = free_roll && t.speed.abs()<STOP && mass>0.;
    let requested = accepted_rail_distance(distance,fraction,rolling,
        if mass>0. {swept/mass} else {0.});
    if (requested - t.speed).abs() > STOP { nav_end = None; }
    // Все вагоны уже за порталом: тел здесь нет, скорость прежняя.
    let absent = targets.is_empty() && distance.abs() > STOP;
    t.speed = if absent { t.speed } else if mass > 0. && (distance.abs() > STOP || rolling && momentum.abs()>STOP*mass) {
        solved_speed(distance, momentum / mass, asked / mass).clamp(-2.,2.)
    } else { 0. };
    let mut moved = 0.;
    if requested.abs() >= STOP {
        let mut chunks = HashMap::new();
        let far = network::far_loaded(dim);
        let split = in_portal(t);
        let loaded = |[x, y, z]: [i32; 3]| {
            if split { return true; }
            if !network::home_at(DVec3::X * f64::from(x)) { return far; }
            *chunks.entry((x.div_euclid(16), z.div_euclid(16)))
                .or_insert_with(|| l.is_loaded(h, [x, y, z]))
        };
        if let Some(motion) = move_train(dim, t, &g, requested, steer, traversal, loaded) {
            moved = motion.distance;
            if motion.crossed_occupied && traversal == Traversal::DirectDriver
                && let Some(d) = driver
                && let Some(p) = h.player(d.player).filter(|&p| controls::peer(d, p))
            {
                crate::advancements::award(h, p, crate::advancements::Builtin::RedSignal);
            }
        } else {
            // A rejected path is not proof of lost physical contact. Keep all
            // axles unchanged, stop, and clear the stale route for fresh input.
            t.speed = 0.;
            t.destination = None;
            t.route.clear();
            nav_end = None;
            arrival_target = None;
        }
        if moved.abs() > STOP {
            t.station = None;
        }
        if (requested - moved).abs() > STOP {
            t.speed = 0.;
            nav_end = None;
        }
    }
    if blocked {
        t.speed = 0.;
        if nav_end.is_none() {
            t.destination = None;
            t.route.clear();
            arrival_target = None;
        }
        status::track_problem(t.id, "end_of_track");
    } else if t.speed != 0. {
        status::track_ok(t.id);
    }
    if let Some(dest) = nav_end {
        t.station = Some(dest);
        t.destination = None;
        t.route.clear();
        t.speed = 0.;
    }
    if t.station.is_none()
        && t.speed.abs() < STOP
        && !t.derailed
        && t.cars.iter().all(|c| {
            transfer::placed(dim, &g, c, t.front).is_some_and(|(o, q)| {
                o.distance_squared(o.round()) < 1e-7 && Scene::snapped_rotation(q).1 < 1e-3
            })
        })
    {
        if let Some((id, _)) = station_approach(dim, t, false, 0., 1e-6) {
            t.station = Some(id);
        }
    }
    for c in &mut t.cars {
        c.travel = (c.travel + moved).rem_euclid(65536.);
        let old = c.body.and_then(|id| w.scene.pose(id));
        if let Some((origin, rot)) = transfer::placed(dim, &g, c, t.front) {
            c.origin = origin;
            c.rotation = rot;
        }
        if let Some(id) = c.body {
            if let Some(p) = old {
                let com = c.origin + c.rotation * p.com_local;
                let v = (com - p.to_world(p.com_local)) / crate::DT;
                let angular = crate::shape::turn_between(p.rotation, c.rotation) / crate::DT;
                w.scene.rail_velocity(id, v, angular);
            }
            w.scene.set_pose(id, c.origin, c.rotation);
        }
    }
    if let Some((id,distance,backwards))=progress_this_tick.filter(|(id,_,_)|Some(*id)==t.destination) {
        // The train has now advanced along the same route; signals may have
        // capped actual motion (moved), not the total route distance.
        let started=t.progress.filter(|(existing,_)|*existing==id).map_or(0.,|(_,p)|p.started);
        t.progress=Some((id,RouteProgress{remaining:remaining_after_move(distance,moved,backwards),started}));
    } else {
        t.progress=None;
    }
    if t.destination.is_none() {t.manual_dock=None;}
    arrival::tick(h, l, w, t, arrival_target);
    moved.abs() > STOP || saved != (t.speed, t.station, t.destination, t.derailed, t.fuel, t.arrival.armed)
}
pub(crate) fn move_tick(h: &mut dyn ServerHost, l: LevelRef, dim: &str, w: &mut LevelWorld,
    simulate: impl FnOnce(&mut dyn ServerHost, &mut Scene) -> Vec<u64>) -> Vec<u64> {
    let trains: Vec<_> = db()
        .get(dim)
        .into_iter()
        .flat_map(|e| e.trains.values())
        .filter(|t| {
            !journal::frozen(dim, t.id)
                && t.cars.iter().all(|c| {
                    c.settled() && (c.away.is_some() || c.body.is_some_and(|b| w.subs.contains_key(&b)))
                })
        })
        .cloned()
        .collect();
    let mut moved = vec![];
    let mut reversing=HashMap::new();
    let mut prepared = Vec::new();
    for mut t in trains {
        for id in t.cars.iter().filter_map(|c| c.body) {
            w.scene.rail_velocity(id, DVec3::ZERO, DVec3::ZERO);
        }
        let before = (t.speed, t.cars[0].travel);
        let mut reverse_crash_driver=None;
        let mut step = None;
        let dirty = tick_one(h, l, dim, w, &mut t,&mut reverse_crash_driver, &mut step);
        prepared.push((t, step, before, reverse_crash_driver, dirty));
    }
    let active = prepared.iter().filter_map(|(_,step,..)|step.as_ref())
        .flat_map(|s|s.targets.iter().map(|r|r.0)).collect();
    let mut active: HashSet<u64> = active;
    let guests = transfer::carry(dim, w);
    active.extend(guests.iter().map(|g| g.0));
    w.scene.freeze_inactive_rails(&active);
    w.scene.finish_rail_tick();
    let fell = simulate(h, &mut w.scene);
    transfer::carried(h, l, dim, w, guests);
    for (mut t, step, before, reverse_crash_driver, mut dirty) in prepared {
        if let Some(step) = step {
            dirty |= finish_step(h,l,dim,w,&mut t,step);
        }
        riders::move_anchors(h,dim,w,&t);
        if let Some(d)=reverse_crash_driver { reversing.insert(t.id,d); }
        if t.cars[0].travel != before.1 && !t.derailed {
            moved.push((t.id, before.0));
        }
        doors::tick(h, l, dim, w, &t);
        dirty |= transfer::leave(h, l, dim, w, &mut t);
        if let Some(entry) = db().get_mut(dim) {
            entry.saved_dirty |= dirty;
            entry.trains.insert(t.id, t);
        }
    }
    halves::refresh(dim);
    halves::apply(h, dim, w);
    halves::soften(dim, w, false);
    riders::through_portals(h, dim);
    crash::resolve(h, l,dim, &moved,&reversing);
    let should_save = db().get(dim).is_some_and(|e| {
        e.saved_dirty && (w.tick % 20 == 0 || e.trains.values().all(|t| t.speed.abs() < STOP))
    });
    if should_save {
        let _ = persist::store(h, dim);
    }
    update_stations(h, l, dim);
    fell
}
/// `create.train.unnamed`: имя нового поезда. Хранится по-английски, как его отдаёт сервер Create.
pub(crate) const UNNAMED: &str = "Unnamed Train";
pub(crate) fn name_text(name: &str) -> mod_api::Text {
    if name == UNNAMED { mod_api::Text::translate("create.train.unnamed", vec![]) } else { mod_api::Text::literal(name) }
}
/// Что станция знает о подъезжающем или стоящем поезде (`StationBlockEntity.tick`).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Berth {
    pub id: u128,
    pub name: String,
    pub present: bool,
    pub can_disassemble: bool,
    pub backwards: bool,
    pub double_ended: bool,
    /// Есть расписание; внутри — взято ли оно со станции.
    pub schedule: Option<bool>,
    /// `bogeySpacing` вагонов.
    pub spacing: Vec<i32>,
    /// До остановки, восьмыми долями блока.
    pub distance: i32,
}
impl Berth {
    const KEY: &'static str = "PbBerth";
    fn of(t: &Train, stop: u128) -> Option<Self> {
        let present = t.station == Some(stop);
        let distance = if present {
            0.
        } else {
            let (id, p) = t.progress?;
            if id != stop || t.destination != Some(stop) || !(0. ..=30.).contains(&p.remaining) {
                return None;
            }
            p.remaining
        };
        Some(Self {
            id: t.id,
            name: t.name.clone(),
            present,
            can_disassemble: present && t.cars.iter().all(|c| {
                c.body.is_some() && c.away.is_none() && c.settled() && Scene::snapped_rotation(c.rotation).1 < 1e-3
            }),
            backwards: t.backwards,
            double_ended: t.double_ended,
            schedule: None,
            spacing: t.cars.iter().map(|c| match c.bogeys.as_slice() {
                [a, b, ..] => (*b - *a).abs().element_sum(),
                _ => 0,
            }).collect(),
            distance: (distance * 8.).round() as i32,
        })
    }
    fn tag(berth: Option<&Self>) -> Tag {
        // Пустой список стирает прежнюю запись: `merge_data` сливает списки целиком.
        let Some(b) = berth else { return Tag::List(vec![]) };
        let flags = i8::from(b.present) | i8::from(b.can_disassemble) << 1 | i8::from(b.backwards) << 2
            | i8::from(b.double_ended) << 3 | i8::from(b.schedule.is_some()) << 4 | i8::from(b.schedule == Some(true)) << 5;
        let mut c = Compound::new();
        c.insert("Id".into(), crate::stocklink::uuid_tag(b.id));
        c.insert("Name".into(), Tag::String(b.name.as_str().into()));
        c.insert("Flags".into(), Tag::Byte(flags));
        c.insert("Cars".into(), Tag::IntArray(b.spacing.clone()));
        c.insert("Distance".into(), Tag::Int(b.distance));
        Tag::List(vec![Tag::Compound(c)])
    }
    pub(crate) fn read(nbt: &Compound) -> Option<Self> {
        let Some(Tag::List(rows)) = nbt.get(&Self::KEY.into()) else { return None };
        let Some(Tag::Compound(c)) = rows.first() else { return None };
        let Some(Tag::Byte(f)) = c.get(&"Flags".into()) else { return None };
        let bit = |i: u8| f >> i & 1 == 1;
        Some(Self {
            id: crate::stocklink::uuid_from(c.get(&"Id".into()))?,
            name: match c.get(&"Name".into()) { Some(Tag::String(s)) => s.to_string_lossy(), _ => String::new() },
            present: bit(0),
            can_disassemble: bit(1),
            backwards: bit(2),
            double_ended: bit(3),
            schedule: bit(4).then(|| bit(5)),
            spacing: match c.get(&"Cars".into()) { Some(Tag::IntArray(v)) => v.clone(), _ => vec![] },
            distance: match c.get(&"Distance".into()) { Some(Tag::Int(v)) => *v, _ => 0 },
        })
    }
}
// Include the station UUID so replacing a block at the same coordinate gets a fresh sync.
/// Кто у станции и какое расписание на ней лежит.
type StationOccupancy = (u128, Option<Berth>, Option<Compound>);
static ARRIVED: LazyLock<Mutex<HashMap<(String, IVec3), StationOccupancy>>> = LazyLock::new(Default::default);
pub(crate) fn station_present(dim: &str, p: IVec3) -> bool {
    ARRIVED.lock().unwrap_or_else(|e| e.into_inner())
        .get(&(dim.into(), p)).is_some_and(|(_, train, _)| train.as_ref().is_some_and(|b| b.present))
}
/// `TrainEditPacket`: имя поезда, который стоит у станции или подъезжает к ней.
pub(crate) fn rename(stop: u128, id: u128, name: &str) {
    let mut all = db();
    for e in all.values_mut() {
        if let Some(t) = e.trains.get_mut(&id).filter(|t| Berth::of(t, stop).is_some()) && t.name != name {
            t.name = name.to_owned();
            e.saved_dirty = true;
        }
    }
}
/// `GlobalStation.getPresentTrain`, если поезд записан в этом измерении.
pub(crate) fn present_train(dim: &str, stop: u128) -> Option<u128> {
    db().get(dim)?.trains.values().find(|t| t.station == Some(stop)).map(|t| t.id)
}
pub(crate) fn station_fault(nbt: &Compound) -> Option<(i32, String, Vec<String>)> {
    let Some(Tag::String(s)) = nbt.get(&assemble::FAULT.into()) else { return None };
    assemble::Fault::read(&s.to_string_lossy()).map(|f| (f.carriage, f.key, f.args))
}
pub(crate) fn clear_station_fault(h: &mut dyn ServerHost, l: LevelRef, at: IVec3) {
    assemble::clear_fault(h, l, at)
}
fn update_stations(h: &mut dyn ServerHost, l: LevelRef, dim: &str) {
    let stops = network::station_targets(dim);
    if stops.is_empty() {
        return;
    }
    // `getImminentTrain`: стоящий поезд, иначе ближайший из едущих сюда.
    let ids: HashSet<u128> = stops.iter().map(|s| s.id).collect();
    let mut berths: HashMap<u128, Berth> = HashMap::new();
    for (d, e) in db().iter() {
        for t in e.trains.values() {
            let Some(stop) = t.station.or(t.destination).filter(|s| ids.contains(s)) else { continue };
            if journal::frozen(d, t.id) {
                continue;
            }
            let Some(b) = Berth::of(t, stop) else { continue };
            if berths.get(&stop).is_none_or(|o| (!b.present, b.distance) < (!o.present, o.distance)) {
                berths.insert(stop, b);
            }
        }
    }
    for (stop, b) in crate::addons::loconautics::train::berths(dim) {
        if ids.contains(&stop) && berths.get(&stop).is_none_or(|o| !o.present) {
            berths.insert(stop, b);
        }
    }
    for b in berths.values_mut().filter(|b| b.present) {
        b.schedule = super::operations::schedule::program(b.id);
    }
    for st in stops {
        if !l.is_loaded(h, st.block.to_array()) {
            continue;
        }
        super::operations::schedule::land(h, l, st.block);
        let auto = super::operations::schedule::auto_item(h, l, st.block).and_then(|s| s.to_nbt(&*h));
        let state = (st.id, berths.remove(&st.id), auto);
        let key = (dim.to_string(), st.block);
        let old = ARRIVED.lock().unwrap_or_else(|e| e.into_inner()).get(&key).cloned();
        if old.as_ref() == Some(&state) {
            continue;
        }
        let Some(be) = h.block_entity(l, st.block.to_array()) else {
            continue;
        };
        let here = state.1.as_ref().filter(|b| b.present);
        let present = here.is_some();
        let mut c = Compound::new();
        c.insert("PbTrainPresent".into(), Tag::Byte(i8::from(present)));
        c.insert("PbArrivedTrain".into(), Tag::String(here.map_or("", |b| &b.name).into()));
        c.insert(Berth::KEY.into(), Berth::tag(state.1.as_ref()));
        // Содержимое слота клиенту само не приходит. Пустой compound старое не стёр бы.
        c.insert(super::operations::schedule::SHOWN.into(), state.2.clone().map_or(Tag::Byte(0), Tag::Compound));
        if be.merge_data(h, c).is_ok() {
            let changed = old.is_none_or(|(id, b, _)| id != st.id || b.is_some_and(|b| b.present) != present);
            ARRIVED
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(key, state);
            h.block_entity_sync(st.block.to_array());
            if changed && let Some(s) = l.block_state(h, st.block.to_array()) {
                let _ = l.update_neighbors(
                    h,
                    st.block.to_array(),
                    s,
                    mod_api::NeighbourUpdate::Neighbours,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rolling_car(scene: &mut Scene) -> u64 {
        let block = crate::BlockSpec::full(IVec3::ZERO, crate::Material::DEFAULT);
        let id = scene.add_body(&[block], DVec3::ZERO, DQuat::IDENTITY,
            DVec3::ZERO, DVec3::ZERO).unwrap();
        scene.set_track_driven(id);
        id
    }

    #[test]
    fn driven_wagon_pushes_free_blocks_until_a_wall_pins_them() {
        let mut scene = Scene::new();
        scene.set_gravity(0.);
        let id = rolling_car(&mut scene);
        let cargo = scene.add_body(&[crate::BlockSpec::full(IVec3::ZERO, crate::Material::DEFAULT)],
            DVec3::X*1.1, DQuat::IDENTITY, DVec3::ZERO, DVec3::ZERO).unwrap();
        scene.set_section(IVec3::ZERO, &[[3.,0.,0.,4.,1.,1.]]);
        for _ in 0..12 {
            scene.drive_rail_body(id,DVec3::X*8.,DVec3::ZERO,DVec3::X);
            scene.step(crate::DT,2);
            scene.park_rail_body(id);
        }
        let x = scene.pose(id).unwrap().origin.x;
        let cargo_x = scene.pose(cargo).unwrap().origin.x;
        // Мир держит свободный блок, а не вагон (`terrain_neither_stops_nor_shakes_a_wagon`).
        assert!(x > 0.4 && x < 1.2, "wagon x={x}");
        assert!(cargo_x > 1.6 && cargo_x < 2.2, "cargo x={cargo_x}");
    }

    #[test]
    fn propeller_moves_axles_and_reverses_on_rails() {
        let (g, mut t) = fixtures();
        t.destination = None;
        let mut scene = Scene::new();
        let id = rolling_car(&mut scene);
        t.cars[0].body = Some(id);
        let mut node = crate::kinetics::parse("aeronautics:wooden_propeller[facing=east,reversed=false]").unwrap();
        for sign in [1., -1.] {
            // Обычный винт толкает против `facing`, развёрнутый — по нему.
            node.reversed = sign > 0.;
            let f = crate::kinetics::thrust(&node, 64., 0.);
            scene.apply_impulse(id, DVec3::X * f * crate::DT, DVec3::Y);
            let dv = rail_delta(&scene, &t);
            assert!(dv * sign > 0.);
            let x = t.cars[0].axles[0].contact.x;
            move_train("propeller", &mut t, &g, dv, 0, Traversal::Signalled, |_| true).unwrap();
            assert!((t.cars[0].axles[0].contact.x - x - dv).abs() < 1e-8);
            scene.finish_rail_tick();
            assert!(rail_delta(&scene, &t).abs() < 1e-4);
        }
        scene.rail_velocity(id, DVec3::X * 6.4, DVec3::ZERO);
        node.reversed = true;
        assert!(crate::kinetics::thrust(&node, 64., scene.point_velocity(id, DVec3::ZERO).x).abs() < 1e-4);
    }

    #[test]
    fn curves_do_not_slow_a_train_but_contacts_do() {
        // Центр вагона на кривой идёт короче колёс: 0.18 против 0.2.
        assert!((solved_speed(0.2, 0.18, 0.18) - 0.2).abs() < 1e-12);
        assert!((solved_speed(-0.2, -0.18, -0.18) + 0.2).abs() < 1e-12);
        assert_eq!(solved_speed(0.2, 0., 0.18), 0.);
        assert!((solved_speed(0.2, -0.09, 0.18) + 0.1).abs() < 1e-12);
        assert_eq!(solved_speed(0., 0.03, 0.), 0.03);
    }

    #[test]
    fn rail_impulses_follow_each_car_and_share_mass() {
        let (_, mut t) = fixtures();
        let mut scene = Scene::new();
        let a = rolling_car(&mut scene);
        t.cars[0].body = Some(a);
        scene.apply_impulse(a, DVec3::Z, DVec3::ZERO);
        assert_eq!(rail_delta(&scene, &t), 0.);
        scene.apply_impulse(a, DVec3::X, DVec3::ZERO);
        let dv = rail_delta(&scene, &t);
        assert!(dv > 0.);
        let b = rolling_car(&mut scene);
        let mut second = t.cars[0].clone();
        second.body = Some(b);
        second.rotation = DQuat::from_rotation_y(std::f64::consts::FRAC_PI_2);
        t.cars.push(second);
        assert!((rail_delta(&scene, &t) - dv / 2.).abs() < 1e-10);
        scene.apply_impulse(b, DVec3::Z, DVec3::ZERO);
        assert!(rail_delta(&scene, &t).abs() < 1e-10);
        scene.finish_rail_tick();
        // Уклон поезд не двигает: в Create стоящий состав не скатывается.
        t.cars[0].rotation = DQuat::from_rotation_z(-0.25);
        assert_eq!(rail_delta(&scene, &t), 0.);
    }

    #[test]
    fn a_wagon_cannot_escape_sideways_when_pushed_diagonally() {
        let mut scene = Scene::new();
        scene.set_gravity(0.);
        let id=rolling_car(&mut scene);
        scene.drive_rail_body(id,DVec3::ZERO,DVec3::ZERO,DVec3::X);
        let slug = scene.add_body(&[crate::BlockSpec::full(IVec3::ZERO, crate::Material::DEFAULT)],
            DVec3::new(-1.3,0.,-1.3),DQuat::IDENTITY,DVec3::new(8.,0.,8.),DVec3::ZERO).unwrap();
        for _ in 0..25 { scene.step(crate::DT,crate::SUBSTEPS); }
        let q=scene.pose(id).unwrap();
        assert!(q.origin.z.abs()<0.02 && q.rotation.angle_between(DQuat::IDENTITY)<0.02,
            "rail car deflected off track: {q:?}");
        assert!(scene.pose(slug).unwrap().origin.is_finite());
        assert!(scene.remove_body(id).is_some());
    }

    #[test]
    fn parked_contact_commits_only_the_substep_actually_travelled() {
        let mut scene=Scene::new();scene.set_gravity(0.);
        let id=rolling_car(&mut scene);
        scene.drive_rail_body(id,DVec3::ZERO,DVec3::ZERO,DVec3::X);
        let from=scene.pose(id).unwrap().com_world().x;
        let mut n=0;
        scene.step_with(crate::DT,8,|s,_|{
            n+=1;
            if n==8 {s.set_velocity(id,DVec3::X*5.,DVec3::ZERO);}
        });
        let swept=scene.pose(id).unwrap().com_world().x-from;
        let final_travel=scene.linvel(id).x*crate::DT;
        assert!(swept>0. && swept<final_travel*0.20);
        assert!((accepted_rail_distance(0.,1.,true,swept)-swept).abs()<1e-12);
        assert_eq!(accepted_rail_distance(0.,1.,false,swept),0.,"scheduled stop must hold");
        assert_eq!(accepted_rail_distance(1.,0.25,true,swept),0.25,"moving contact");
    }

    #[test]
    fn physical_substep_forces_see_current_motion_and_are_not_deferred_or_repeated() {
        let mut s=Scene::new();s.set_gravity(0.);
        let id=rolling_car(&mut s);
        s.rail_velocity(id,DVec3::X*2.,DVec3::ZERO);
        assert!((s.point_velocity(id,DVec3::ZERO).x-2.).abs()<1e-10);
        s.drive_rail_body(id,DVec3::X*4.,DVec3::ZERO,DVec3::X);
        let start=s.pose(id).unwrap().com_world();
        assert!((s.point_velocity(id,start).x-4.).abs()<1e-10);
        let push=s.mass(id)*2.;
        s.apply_impulse(id,DVec3::X*push,start);
        assert!((s.linvel(id).x-6.).abs()<1e-10);
        assert_eq!(s.rail_impulse(id),DVec3::ZERO,"already applied during this solve");
        s.park_rail_body(id);
        s.apply_impulse(id,DVec3::X*push,start);
        assert_eq!(s.rail_impulse(id),DVec3::X*push,"pre-step thrust is queued only once");
    }

    #[test]
    fn corner_contact_caps_the_whole_solved_rail_arc() {
        let a=BodyPose{origin:DVec3::ZERO,rotation:DQuat::IDENTITY,com_local:DVec3::ZERO};
        let turn=DVec3::Y*0.20;
        let delta=DVec3::X*0.5;
        for (actual,expected) in [(0.,0.),(0.05,0.25),(0.2,1.)] {
            let b=BodyPose{origin:delta,rotation:DQuat::from_rotation_y(actual),..a};
            assert!((solved_fraction(a,b,delta,turn)-expected).abs()<1e-9);
        }
    }

    pub(super) fn fixtures() -> (Network, Train) {
        let [a, b, c] = [[0, 0, 1], [20, 0, 1], [40, 0, 1]];
        let g = Network {
            edges: vec![
                network::Edge {
                    ends: [a, b],
                    length: 10.,
                    curve: None,
                    portal: false,
                },
                network::Edge {
                    ends: [b, c],
                    length: 10.,
                    curve: None,
                    portal: false,
                },
            ],
            nodes: BTreeMap::from([(a, vec![0]), (b, vec![0, 1]), (c, vec![1])]),
        };
        let ax = |d| {
            axle(
                &g,
                EdgePosition {
                    graph: 9,
                    nodes: [a, b],
                    distance: d,
                },
            )
            .unwrap()
        };
        let t = Train {
            id: 42,
            owner: 44,
            name: "Линия".into(),
            front: IVec3::NEG_X,
            cars: vec![Carriage {
                plot: IVec3::new(20_000_256, 300, 20_000_256),
                cells: vec![IVec3::ZERO, IVec3::Y],
                added: vec![],
                leased: None,
                bogeys: vec![IVec3::ZERO],
                axles: vec![ax(8.), ax(6.)],
                origin: DVec3::new(7., 1., 0.),
                rotation: DQuat::IDENTITY,
                body: Some(11),
                away: None,
                transit: None,
                hop: 0,
                glue: vec![[IVec3::ZERO, IVec3::Y]],
                travel: 0.,
            }],
            speed: 0.2,
            speed_before_stall: None,
            throttle: 0.6,
            station: None,
            destination: Some(91),
            progress: None,
            manual_dock: None,
            look_ahead: None,
            route: vec![],
            trail: vec![],
            gaps: vec![2.],
            backwards: false,
            derailed: false,
            crashed: false,
            double_ended: true,
            driver: None,
            horn: None,
            arrival: arrival::Arrival::default(),
            conductor: false,
            conductor_sides: [false; 2],
            seated: vec![],
            fuel: 0,
            passengers: 0,
            cargo: vec![],
            guest: Default::default(),
            epoch: 0,
        };
        (g, t)
    }
    #[test]
    fn repeated_rail_incidence_is_anchored_to_the_actual_wheel_spacing() {
        let (g, t) = fixtures();
        let head = t.cars[0].axles[0].pos;
        let tail = t.cars[0].axles[1].pos;
        let one = head.nodes;
        let two = [one[1], [40, 0, 1]];
        let mut next = head;
        next.nodes = two;
        next.distance = 1.;
        let p = wheel_cursors(
            &g,
            &[next, tail],
            &[0, 1],
            &[5.],
            &[one, travel::reverse(one), one, two],
            1.,
        )
        .unwrap();
        assert_eq!(p[1].0, 2);
        assert_eq!(p[1].1, tail);
        assert!(
            wheel_cursors(
                &g,
                &[next, tail],
                &[0, 1],
                &[4.],
                &[one, travel::reverse(one), one, two],
                1.
            )
            .is_none()
        );
    }

    #[test]
    fn captured_westbound_station_is_reachable_after_reverse() {
        let (_, mut t) = fixtures();
        let [a, b, c, d, e] = [
            [164, 112, 109],
            [160, 112, 109],
            [128, 112, 109],
            [96, 112, 109],
            [76, 112, 109],
        ];
        let mut g = Network::default();
        for (ends, length) in [([a, b], 2.), ([b, c], 16.), ([c, d], 16.), ([d, e], 10.)] {
            let i = g.edges.len();
            g.edges.push(network::Edge {
                ends,
                length,
                curve: None,
                portal: false,
            });
            for n in ends {
                g.nodes.entry(n).or_default().push(i);
            }
        }
        let q = |nodes, distance| EdgePosition {
            graph: 9,
            nodes,
            distance,
        };
        t.front = IVec3::X;
        t.cars[0].axles = vec![
            axle(&g, q([c, d], 13.67)).unwrap(),
            axle(&g, q([c, d], 11.67)).unwrap(),
        ];
        t.trail = vec![[c, d]];
        t.gaps = vec![2.];
        let at = q([d, e], 5.5);
        let route = travel::route(&g, t.cars[0].axles[0].pos, at, false).unwrap();
        t.destination = Some(42);
        t.route = route.spans;
        assert!(
            (move_train("fixture", &mut t, &g, route.distance, 0, Traversal::Signalled, |_| true).unwrap().distance - 7.83).abs() < 1e-8
        );
        assert_eq!(t.cars[0].axles[0].pos, at);
        let a = &t.cars[0].axles;
        assert!((a[0].contact.distance(a[1].contact) - 2.).abs() < 1e-8);
    }

    #[test]
    fn save_owners_axles_ids_plot_and_motion_without_runtime_ids() {
        let (_, t) = fixtures();
        let initial = persist::encode(&BTreeMap::from([(42, t)]));
        let read = persist::decode(&initial).unwrap();
        let t = &read[&42];
        assert_eq!(t.id, 42);
        assert_eq!(t.owner, 44);
        assert_eq!(t.destination, Some(91));
        assert_eq!(t.speed, 0.2);
        assert_eq!(t.cars[0].axles[0].pos.distance, 8.);
        assert!(t.cars[0].body.is_none());
        assert_eq!(persist::encode(&read), initial);
    }
    #[test]
    fn train_portable_interface_only_works_at_original_pass_by_speed() {
        assert!(portable_speed(0.) && portable_speed(0.25) && portable_speed(-0.25));
        assert!(!portable_speed(0.251) && !portable_speed(-0.251) && !portable_speed(f64::NAN));
    }
    #[test]
    fn manual_berth_requires_held_original_lease_and_braking_window() {
        assert_eq!(berth_window(0.,3./400.), (0.,32.));
        let (lo,hi)=berth_window(1.,3./400.);
        assert!((lo-50.).abs()<1e-10 && (hi-100.).abs()<1e-10);
        let mut driver=Driver{player:7,lease:19,received:true,entity:5,car:0,away:false,
            control:IVec3::ZERO,reverse:false,input:controls::SPACE,age:3};
        let plan=ManualDock{lease:19,target:21,backwards:false,distance:7.,initial:9.};
        assert!(plan.held(Some(driver),Some(21)));
        assert!(!plan.held(None,Some(21)) && !plan.held(Some(driver),Some(22)));
        driver.input=0;
        assert!(!plan.held(Some(driver),Some(21)));
    }
    #[test]
    fn mounted_stall_keeps_first_velocity_and_restores_original_cap_once() {
        let mut speed = -1.7;
        let mut saved = None;
        stall_motion(&mut speed,&mut saved,true);
        assert_eq!((speed,saved),(0.,Some(-1.7)));
        stall_motion(&mut speed,&mut saved,true);
        assert_eq!((speed,saved),(0.,Some(-1.7)));
        stall_motion(&mut speed,&mut saved,false);
        assert_eq!((speed,saved),(-1.,None));
        speed = 0.2;
        stall_motion(&mut speed,&mut saved,false);
        assert_eq!((speed,saved),(0.2,None));
    }
    #[test]
    fn navigation_projection_rejects_stale_targets_and_invalid_distances() {
        let (_,mut t)=fixtures();
        t.progress=Some((91,RouteProgress{remaining:20.,started:80.}));
        assert_eq!(projected_travel(&t).unwrap().distance.remaining,20.);
        t.destination=Some(92);
        assert!(projected_travel(&t).is_none());
        t.progress=Some((92,RouteProgress{remaining:f64::NAN,started:80.}));
        assert!(projected_travel(&t).is_none());
        t.progress=Some((92,RouteProgress{remaining:10.,started:20.}));
        t.derailed=true;
        assert!(projected_travel(&t).is_none());
        t.derailed=false;
        assert!(projected_travel(&t).is_some());
        t.destination=None;
        assert!(projected_travel(&t).is_none());
        assert_eq!(remaining_after_move(10.,-1.,true),9.);
        assert_eq!(remaining_after_move(10.,-1.,false),11.); // still braking from a reversal
        assert_eq!(remaining_after_move(10.,0.,false),10.); // held at a signal
    }
    #[test]
    fn travelling_consist_preserves_spacing_pose_and_stops_at_end() {
        let (g, mut t) = fixtures();
        t.destination = None;
        assert_eq!(move_train("fake", &mut t, &g, 3., 0, Traversal::Signalled, |_| true).map(|m| m.distance), Some(3.));
        assert_eq!(t.cars[0].axles[0].pos.distance, 1.);
        assert_eq!(t.cars[0].axles[1].pos.distance, 9.);
        let (o, q) = origin(&g, &t.cars[0], t.front).unwrap();
        assert!(o.distance(DVec3::new(9.5, 1., 0.)) < 1e-8);
        assert!(q.dot(DQuat::IDENTITY).abs() > 0.999);
        assert_eq!(move_train("fake", &mut t, &g, 10., 0, Traversal::Signalled, |_| true).map(|m| m.distance), Some(9.));
        assert_eq!(t.cars[0].axles[0].pos.distance, 10.);
        assert_eq!(t.cars[0].axles[1].pos.distance, 8.);
    }
    #[test]
    fn refused_direction_cannot_swing_bogie_into_parallel_line() {
        let (g, mut t) = fixtures();
        assert_eq!(move_train("fake", &mut t, &g, -20., 0, Traversal::Signalled, |_| true).map(|m| m.distance), Some(-6.));
        assert_eq!(t.cars[0].axles[0].pos.distance, 2.);
        assert_eq!(t.cars[0].axles[1].pos.distance, 0.);
    }
    #[test]
    fn direct_signal_mode_needs_acknowledged_controls_without_space_or_destination() {
        let mut d = Driver {
            player: 1, lease: 1, received: false, entity: 1,
            car: 0, control: IVec3::ZERO, away: false, reverse: false, input: 0, age: 0,
        };
        assert_eq!(Traversal::current(None, None), Traversal::Signalled);
        assert_eq!(Traversal::current(Some(d), None), Traversal::Signalled);
        d.received = true;
        assert_eq!(Traversal::current(Some(d), None), Traversal::DirectDriver);
        assert_eq!(Traversal::current(Some(d), Some(2)), Traversal::Signalled);
        d.input = controls::SPACE;
        assert_eq!(Traversal::current(Some(d), None), Traversal::Signalled);
        assert_eq!(Traversal::current(Some(d), Some(2)), Traversal::Signalled);
    }

    #[test]
    fn a_train_in_a_portal_does_not_need_loaded_chunks_behind_it() {
        let (_, mut t) = fixtures();
        assert!(!in_portal(&t));
        t.cars[0].away = Some(Default::default());
        assert!(in_portal(&t));
    }

    #[test]
    fn train_manual_override_never_moves_into_an_unloaded_chunk() {
        let (g, mut t) = fixtures();
        t.destination = None;
        let before = t.cars[0].axles.iter().map(|a| a.pos).collect::<Vec<_>>();
        let trail = t.trail.clone();
        let expected = move_train("isolated", &mut t.clone(), &g, 1.5, 0, Traversal::DirectDriver, |_| true)
            .unwrap();
        assert_eq!(expected.distance, 1.5);
        assert_eq!(move_train("isolated", &mut t, &g, 1.5, 0, Traversal::DirectDriver, |[x, _, _]| x <= 8),
            Some(Movement::STOPPED));
        assert!(t.cars[0].axles.iter().map(|a| a.pos).eq(before));
        assert_eq!(t.trail, trail);
    }

}

#[cfg(test)]
#[path="train/edit_break_tests.rs"]
mod edit_break_tests;
