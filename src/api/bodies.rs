//! Физические тела: масса, скорость и силы.
//!
//! Блок тела стоит на скрытом участке, поэтому его клетка — обычная клетка мира; [`Bodies::at`]
//! говорит, на каком теле она находится. Массы — в кпг, как в Create
//! Aeronautics, импульсы — кпг·м/с: сила × время тика ([`TICK`]).

use crate::LevelWorld;
use crate::physics::SABLE_MASS;
use mod_api::{LevelRef, ServerHost};
use rapier3d_f64::glamx::{DVec3, IVec3};
use std::sync::RwLock;

/// Длина тика в секундах.
pub const TICK: f64 = crate::DT;

type Tick = Box<dyn Fn(&mut dyn ServerHost, &mut Bodies<'_>) + Send + Sync>;

static TICKS: RwLock<Vec<&'static Tick>> = RwLock::new(Vec::new());

/// Звать `f` каждый тик каждого измерения, до шага физики.
pub fn on_tick(f: impl Fn(&mut dyn ServerHost, &mut Bodies<'_>) + Send + Sync + 'static) {
    let f: Tick = Box::new(f);
    TICKS.write().unwrap_or_else(|e| e.into_inner()).push(Box::leak(Box::new(f)));
}

/// Тела одного измерения.
pub struct Bodies<'a> {
    pub level: LevelRef,
    pub dimension: &'a str,
    pub(crate) world: &'a mut LevelWorld,
}

impl<'a> Bodies<'a> {
    pub(crate) fn new(world: &'a mut LevelWorld, dimension: &'a str, level: LevelRef) -> Self {
        Bodies { level, dimension, world }
    }
}

impl Bodies<'_> {
    /// Тело, на участке которого лежит клетка.
    pub fn at(&self, pos: [i32; 3]) -> Option<u64> {
        let cell = IVec3::from_array(pos);
        if !crate::plot::in_area(cell.x, cell.z) {
            return None;
        }
        self.world.subs.iter().find_map(|(id, sub)| {
            let base = sub.plot.filter(|_| sub.plot_ready)?;
            sub.visuals.iter().any(|v| base + v.local == cell).then_some(*id)
        })
    }

    /// Тело, чей участок занимает эту клетку, даже если в ней воздух.
    pub fn at_plot(&self, pos: [i32; 3]) -> Option<u64> {
        self.nearest(pos).map(|(id, _)| id)
    }

    /// То же вместе с ближайшей к `pos` клеткой тела, в которой есть блок.
    pub fn nearest(&self, pos: [i32; 3]) -> Option<(u64, [i32; 3])> {
        let cell = IVec3::from_array(pos);
        if !crate::plot::in_area(cell.x, cell.z) {
            return None;
        }
        let near = |a: IVec3| (a - cell).abs().max_element();
        self.world.subs.iter().filter_map(|(id, sub)| {
            // Чужой участок не подходит, как бы близко он ни был.
            let base = sub.plot.filter(|b| sub.plot_ready && crate::plot::slot_of(*b) == crate::plot::slot_of(cell))?;
            let cell = sub.visuals.iter().map(|v| base + v.local).min_by_key(|c| (near(*c), c.to_array()))?;
            Some((near(cell), *id, cell.to_array()))
        }).min().map(|(_, id, cell)| (id, cell))
    }

    fn base(&self, body: u64) -> Option<DVec3> {
        self.world.subs.get(&body)?.plot.map(|p| p.as_dvec3())
    }

    /// Точка участка → точка мира.
    pub fn to_world(&self, body: u64, point: [f64; 3]) -> Option<[f64; 3]> {
        let local = DVec3::from_array(point) - self.base(body)?;
        Some(self.world.scene.pose(body)?.to_world(local).to_array())
    }

    /// Точка мира → точка участка.
    pub fn to_plot(&self, body: u64, point: [f64; 3]) -> Option<[f64; 3]> {
        let local = self.world.scene.pose(body)?.to_local(DVec3::from_array(point));
        Some((local + self.base(body)?).to_array())
    }

    /// Повернуть направление из сетки тела в мир.
    pub fn direction(&self, body: u64, dir: [f64; 3]) -> Option<[f64; 3]> {
        Some((self.world.scene.pose(body)?.rotation * DVec3::from_array(dir)).to_array())
    }

    /// Центр масс в мире.
    pub fn center_of_mass(&self, body: u64) -> Option<[f64; 3]> {
        Some(self.world.scene.pose(body)?.com_world().to_array())
    }

    /// Масса, кпг.
    pub fn mass(&self, body: u64) -> f64 {
        self.world.scene.mass(body) / SABLE_MASS
    }

    /// Во сколько раз импульс в точке мира меняет её скорость вдоль `dir`: 1/кпг.
    pub fn inverse_mass(&self, body: u64, point: [f64; 3], dir: [f64; 3]) -> f64 {
        self.world.scene.inverse_normal_mass(body, DVec3::from_array(point), DVec3::from_array(dir)) * SABLE_MASS
    }

    /// То же для закрутки вокруг `dir`.
    pub fn inverse_inertia(&self, body: u64, dir: [f64; 3]) -> f64 {
        self.world.scene.inverse_inertia(body, DVec3::from_array(dir)) * SABLE_MASS
    }

    /// Скорость точки тела, м/с.
    pub fn velocity(&self, body: u64, point: [f64; 3]) -> [f64; 3] {
        self.world.scene.point_velocity(body, DVec3::from_array(point)).to_array()
    }

    /// Угловая скорость, рад/с.
    pub fn angular_velocity(&self, body: u64) -> [f64; 3] {
        self.world.scene.angvel(body).to_array()
    }

    /// Толкнуть тело в точке мира.
    pub fn push(&mut self, body: u64, impulse: [f64; 3], point: [f64; 3]) {
        self.world.scene.apply_impulse(body, DVec3::from_array(impulse) * SABLE_MASS, DVec3::from_array(point));
    }

    /// The same, with an arrow of `group` on Contraption Diagrams.
    pub(crate) fn push_named(&mut self, group: crate::physics::ForceGroup, body: u64, impulse: [f64; 3], point: [f64; 3]) {
        self.world.scene.apply_named_impulse(group, body, DVec3::from_array(impulse) * SABLE_MASS, DVec3::from_array(point), TICK);
    }

    /// Закрутить тело (момент импульса в осях мира).
    pub fn twist(&mut self, body: u64, impulse: [f64; 3]) {
        self.world.scene.apply_angular_impulse(body, DVec3::from_array(impulse) * SABLE_MASS);
    }

    /// Moves the body whose middle is within two blocks of `near` straight down, middle to height `y`.
    pub(crate) fn lower_to(&mut self, near: DVec3, y: f64) -> bool {
        let scene = &mut self.world.scene;
        for id in scene.body_ids() {
            if let Some(p) = scene.pose(id).filter(|p| (p.com_world() - near).abs().max_element() < 2.0) {
                return scene.set_pose(id, p.origin + DVec3::Y * (y - p.com_world().y), p.rotation);
            }
        }
        false
    }

    /// The body right under someone's feet.
    pub(crate) fn standing(&self, feet: [f64; 3]) -> Option<u64> {
        self.world.scene.body_at(DVec3::from_array(feet) - DVec3::Y * 0.2)
    }

    /// Root parent structure carrying `body` if `body` is a part on a bearing/slider.
    pub(crate) fn root_carrier(&self, body: u64) -> u64 {
        self.world.scene.root_carrier(body)
    }

    /// A point of the body's own grid in the world.
    pub(crate) fn local_to_world(&self, body: u64, point: [f64; 3]) -> Option<[f64; 3]> {
        Some(self.world.scene.pose(body)?.to_world(DVec3::from_array(point)).to_array())
    }

    /// Speed of the centre of mass and spin.
    pub(crate) fn set_velocity(&mut self, body: u64, speed: [f64; 3], spin: [f64; 3]) {
        self.world.scene.set_velocity(body, DVec3::from_array(speed), DVec3::from_array(spin));
    }

    pub(crate) fn weightless(&mut self, body: u64, on: bool) {
        self.world.scene.weightless(body, on);
    }

    /// Fixed where it is, as by a fixed constraint to the world.
    pub(crate) fn hold_still(&mut self, body: u64, on: bool) {
        self.world.scene.hold_still(body, on);
    }

    /// Поворот тела кватернионом `[x, y, z, w]`.
    pub fn rotation(&self, body: u64) -> Option<[f64; 4]> {
        self.world.scene.pose(body).map(|p| p.rotation.to_array())
    }

    /// Где точка участка `at` тела `child` и как оно повёрнуто — в сетке участка `parent`.
    pub fn relative(&self, child: u64, parent: u64, at: [f64; 3]) -> Option<([f64; 3], [f64; 4])> {
        let base = |id: u64| self.world.subs.get(&id).and_then(|s| s.plot).map(|b| b.as_dvec3());
        let (c, p) = (self.world.scene.pose(child)?, self.world.scene.pose(parent)?);
        let at = p.to_local(c.to_world(DVec3::from_array(at) - base(child)?)) + base(parent)?;
        Some((at.to_array(), (p.rotation.inverse() * c.rotation).to_array()))
    }

    /// Подвести `child` к `parent`: точка участка `at` должна прийти в точку участка `to`, а поворот
    /// `child` в сетке `parent` стать `turn`. За этот тик проходится доля `share` остатка пути;
    /// тела при этом не сталкиваются друг с другом. Звать каждый тик.
    pub fn draw_together(&mut self, child: u64, parent: u64, at: [f64; 3], to: [f64; 3], turn: [f64; 4], share: f64) -> bool {
        let scene = &mut self.world.scene;
        let (Some(c), Some(p)) = (scene.pose(child), scene.pose(parent)) else { return false };
        let base = |id: u64| self.world.subs.get(&id).and_then(|s| s.plot).map(|b| b.as_dvec3());
        let (Some(own), Some(home)) = (base(child), base(parent)) else { return false };
        let point = DVec3::from_array(at) - own;
        let now = p.to_local(c.to_world(point));
        let spin = p.rotation.inverse() * c.rotation;
        let turn = rapier3d_f64::glamx::DQuat::from_array(turn);
        if share >= 1.0 {
            return scene.hold(Some(parent), child, DVec3::from_array(to) - home, point, turn.normalize());
        }
        scene.hold(Some(parent), child, now.lerp(DVec3::from_array(to) - home, share), point, spin.slerp(turn, share).normalize())
    }

    /// То же с местом в мире: точка участка `at` идёт в точку мира `to`, `turn` — поворот тела в мире.
    /// Пока тело так держат, ни силы, ни касания его не сдвинут, а с блоками мира оно не сталкивается.
    pub fn moor(&mut self, body: u64, at: [f64; 3], to: [f64; 3], turn: [f64; 4], share: f64) -> bool {
        let (Some(pose), Some(base)) = (self.world.scene.pose(body), self.base(body)) else { return false };
        let point = DVec3::from_array(at) - base;
        let turn = rapier3d_f64::glamx::DQuat::from_array(turn);
        // Готовая сцепка от положения тела не зависит: иначе она никогда не уснула бы.
        let (goal, turn) = if share >= 1.0 {
            (DVec3::from_array(to), turn.normalize())
        } else {
            (pose.to_world(point).lerp(DVec3::from_array(to), share), pose.rotation.slerp(turn, share).normalize())
        };
        self.world.scene.hold(None, body, goal, point, turn)
    }

    /// Подвести `child` к `parent` за этот тик: точка участка `at` приходит в точку участка `to`, поворот
    /// `child` в сетке `parent` становится `turn`. Двигаются оба, по массам и моментам; друг с другом
    /// тела в это время не сталкиваются. Звать каждый тик.
    pub fn pull_together(&mut self, child: u64, parent: u64, at: [f64; 3], to: [f64; 3], turn: [f64; 4]) -> bool {
        let base = |id: u64| self.world.subs.get(&id).and_then(|s| s.plot).map(|b| b.as_dvec3());
        let (Some(own), Some(home)) = (base(child), base(parent)) else { return false };
        let turn = rapier3d_f64::glamx::DQuat::from_array(turn).normalize();
        self.world.scene.pull(parent, child, DVec3::from_array(to) - home, DVec3::from_array(at) - own, turn, TICK)
    }

    fn docked(&self, child: u64, parent: u64, at: [f64; 3], to: [f64; 3], turn: [f64; 4]) -> Option<(DVec3, rapier3d_f64::glamx::DQuat)> {
        let base = self.world.subs.get(&child)?.plot?;
        let goal = DVec3::from_array(self.to_world(parent, to)?);
        let rotation = self.world.scene.pose(parent)?.rotation * rapier3d_f64::glamx::DQuat::from_array(turn);
        Some((goal - rotation * (DVec3::from_array(at) - base.as_dvec3()), rotation))
    }

    /// Поставить `child` как в [`draw_together`](Self::draw_together) и сделать его блоки блоками `parent`.
    /// Блоки встают поверх чужих, как у Simulated.
    pub fn merge(&mut self, host: &mut dyn ServerHost, child: u64, parent: u64, at: [f64; 3], to: [f64; 3], turn: [f64; 4]) -> bool {
        let Some((origin, rotation)) = self.docked(child, parent, at, to, turn) else { return false };
        let Some(base) = self.world.subs.get(&parent).and_then(|s| s.plot) else { return false };
        if self.world.subs.get(&child).is_none_or(|s| s.train.is_some()) {
            return false;
        }
        self.world.scene.set_pose(child, origin, rotation);
        crate::bearing::merge_into(host, self.dimension, self.world, self.level, child, parent, base, false, true)
    }

    /// Ускорение свободного падения (вниз), м/с².
    pub fn gravity(&self) -> f64 {
        self.world.scene.gravity()
    }

    /// Давление воздуха на высоте `y`: 1 у моря, 0 у потолка мира.
    pub fn air_pressure(&self, y: f64) -> f64 {
        crate::air_pressure(y, self.world.top_y)
    }
}

type Moved = std::sync::Arc<dyn Fn(&str, &std::collections::HashMap<[i32; 3], [i32; 3]>) + Send + Sync>;

static MOVED: std::sync::RwLock<Vec<Moved>> = std::sync::RwLock::new(Vec::new());

/// На сервере: блоки переехали (`старая клетка → новая`) — собрались в тело или встали обратно.
/// Кто помнит клетки других блоков, поправляет их здесь. Блоки участка появляются через несколько тиков.
pub fn on_moved(f: impl Fn(&str, &std::collections::HashMap<[i32; 3], [i32; 3]>) + Send + Sync + 'static) {
    MOVED.write().unwrap_or_else(|e| e.into_inner()).push(std::sync::Arc::new(f));
}

pub(crate) fn moved(dim: &str, map: &std::collections::HashMap<IVec3, IVec3>) {
    let all = MOVED.read().unwrap_or_else(|e| e.into_inner()).clone();
    if all.is_empty() {
        return;
    }
    let map = map.iter().map(|(a, b)| (a.to_array(), b.to_array())).collect();
    for f in all {
        f(dim, &map);
    }
}

pub(crate) fn server_tick(host: &mut dyn ServerHost, world: &mut LevelWorld, dim: &str, level: LevelRef) {
    crate::redlink::bodies_tick(host, &mut Bodies { level, dimension: dim, world });
    let ticks = TICKS.read().unwrap_or_else(|e| e.into_inner()).clone();
    for f in ticks {
        f(host, &mut Bodies { level, dimension: dim, world });
    }
}

/// Давление воздуха на высоте `y` в мире с потолком `top` (`min_y + height`), и для клиента.
pub fn air_pressure(y: f64, top: f64) -> f64 {
    crate::air_pressure(y, top)
}

/// То же для кадра между тиками (`partial`): туда игра рисует саму постройку.
pub fn shown_frame(point: [f64; 3], partial: f32) -> [f64; 3] {
    shown_on(DVec3::from_array(point).floor().as_ivec3(), point, partial)
}

/// То же для точки рядом с клеткой `cell`: она едет с её телом.
pub(crate) fn shown_on(cell: IVec3, point: [f64; 3], partial: f32) -> [f64; 3] {
    let at = DVec3::from_array(point);
    let (body, local) = crate::kinetics::client_key(cell);
    match crate::client::frame_pose(body, f64::from(partial)) {
        Some(pose) if body != 0 => pose.to_world(local.as_dvec3() + (at - cell.as_dvec3())).to_array(),
        _ => point,
    }
}

/// На клиенте: чья это клетка участка; у обычного места мира — `None`.
pub fn shown_body(pos: [i32; 3]) -> Option<u64> {
    Some(crate::kinetics::client_key(IVec3::from_array(pos)).0).filter(|b| *b != 0)
}

/// На клиенте: стоит ли игрок на той постройке, чья это клетка.
pub fn standing_on(pos: [i32; 3]) -> bool {
    let (body, _) = crate::kinetics::client_key(IVec3::from_array(pos));
    body != 0 && crate::client::rides(body)
}

/// Whether `(x, z)` lies inside the hidden structure plot area.
pub fn in_plot(x: i32, z: i32) -> bool {
    crate::plot::in_area(x, z)
}

/// World-space center of `pos` (mapped to the physics body if `pos` is in a plot).
pub fn seen_center(pos: [i32; 3]) -> [f64; 3] {
    crate::plot::seen_center(IVec3::from_array(pos)).to_array()
}

/// Assemble world blocks `cells` into a single physics body in `dim`, returning the new body id.
/// Call from a regular server tick hook (not inside `bodies::on_tick`, which holds the state lock).
pub fn assemble(host: &mut dyn ServerHost, dim: &str, cells: &[[i32; 3]]) -> Option<u64> {
    let mut st = crate::state();
    let ivs: Vec<IVec3> = cells.iter().map(|c| IVec3::from_array(*c)).collect();
    let (made, _) = st.assemble_one(host, dim, &ivs);
    if made == 0 {
        return None;
    }
    st.world(dim).scene.body_ids().into_iter().max()
}

/// Mark blocks of body `id` matching `pred` (in local cell coords) as brittle (break at any touch).
pub fn make_brittle(dim: &str, id: u64, pred: impl Fn([i32; 3]) -> bool) {
    let mut st = crate::state();
    st.world(dim).scene.make_brittle(id, |c| pred(c.to_array()));
}

/// Local cells and block states currently belonging to body `id`.
pub fn body_cells(dim: &str, id: u64) -> Vec<([i32; 3], mod_api::BlockState)> {
    let mut st = crate::state();
    let Some(sub) = st.world(dim).subs.get(&id) else { return Vec::new() };
    sub.visuals.iter().map(|v| (v.local.to_array(), v.state)).collect()
}

/// На клиенте: где в мире видна точка. Точку участка переводит к телу, остальные не меняет.
pub fn shown(point: [f64; 3]) -> [f64; 3] {
    crate::client::shown_point(point, [0.0; 3]).map_or(point, |(p, _)| p)
}
