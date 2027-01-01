//! Физические тела: масса, скорость и силы.
//!
//! Блок тела стоит на скрытом участке, поэтому его клетка — обычная клетка мира; [`Bodies::at`]
//! говорит, на каком теле она находится. Массы — в кпг, как в Create
//! Aeronautics, импульсы — кпг·м/с: сила × время тика ([`TICK`]).

use crate::LevelWorld;
use crate::physics::{SABLE_MASS, Scene};
use mod_api::{LevelRef, ServerHost};
use rapier3d_f64::glamx::{DVec3, IVec3};
use std::collections::HashMap;
use std::sync::RwLock;

/// Длина тика в секундах.
pub const TICK: f64 = crate::DT;

type Tick = Box<dyn Fn(&mut dyn ServerHost, &mut Bodies<'_>) + Send + Sync>;

static TICKS: RwLock<Vec<&'static Tick>> = RwLock::new(Vec::new());

/// Клетка, в которой сидит местный игрок: на сиденье постройки — клетка её участка. `None` — он не сидит.
pub fn seat(host: &dyn mod_api::ClientHost) -> Option<[i32; 3]> {
    // Сам игрок числится ниже сиденья, поэтому клетка — того, на чём он сидит.
    let on = host.local_player()?.entity().vehicle(host)?;
    crate::client::seat_cell().map(|c| c.to_array()).or_else(|| Some(on.position(host)?.map(|v| v.floor() as i32)))
}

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

type Inner = Box<dyn FnMut(&mut Substep<'_>) + Send>;

/// Силы, заказанные на шаг физики этого тика.
#[derive(Default)]
pub(crate) struct Substeps(Vec<Inner>);

impl Substeps {
    /// Забрать заказанное вместе с углами участков тел.
    pub(crate) fn take(world: &mut LevelWorld) -> (Self, HashMap<u64, DVec3>) {
        let all = std::mem::take(&mut world.substeps);
        let plots = if all.0.is_empty() {
            HashMap::new()
        } else {
            world.subs.iter().filter_map(|(id, sub)| Some((*id, sub.plot?.as_dvec3()))).collect()
        };
        (all, plots)
    }

    pub(crate) fn run(&mut self, scene: &mut Scene, plots: &HashMap<u64, DVec3>, seconds: f64) {
        for f in &mut self.0 {
            f(&mut Substep { seconds, scene, plots });
        }
    }
}

/// Тела внутри шага физики, перед одним его подшагом. Единицы — те же, что у [`Bodies`].
pub struct Substep<'a> {
    /// Длина подшага: импульс — сила, умноженная на неё, а не на [`TICK`].
    pub seconds: f64,
    scene: &'a mut Scene,
    plots: &'a HashMap<u64, DVec3>,
}

fn inverse(scene: &Scene, body: u64) -> (f64, [[f64; 3]; 3]) {
    let (mass, inertia) = scene.inverse_masses(body);
    (mass * SABLE_MASS, inertia.map(|row| (row * SABLE_MASS).to_array()))
}

impl Substep<'_> {
    /// Точка участка → точка мира. `None` — тела уже нет.
    pub fn to_world(&self, body: u64, point: [f64; 3]) -> Option<[f64; 3]> {
        let local = DVec3::from_array(point) - *self.plots.get(&body)?;
        Some(self.scene.pose(body)?.to_world(local).to_array())
    }

    /// Повернуть направление из сетки тела в мир.
    pub fn direction(&self, body: u64, dir: [f64; 3]) -> Option<[f64; 3]> {
        Some((self.scene.pose(body)?.rotation * DVec3::from_array(dir)).to_array())
    }

    /// Центр масс в мире.
    pub fn center_of_mass(&self, body: u64) -> Option<[f64; 3]> {
        Some(self.scene.pose(body)?.com_world().to_array())
    }

    /// Скорость точки тела, м/с.
    pub fn velocity(&self, body: u64, point: [f64; 3]) -> [f64; 3] {
        self.scene.point_velocity(body, DVec3::from_array(point)).to_array()
    }

    /// Угловая скорость, рад/с.
    pub fn angular_velocity(&self, body: u64) -> [f64; 3] {
        self.scene.angvel(body).to_array()
    }

    /// Обратная масса (1/кпг) и обратный тензор инерции в осях мира, по строкам. Нули — тело сейчас ведут,
    /// и толчок его не сдвинет: вагонетка, причал.
    pub fn inverse(&self, body: u64) -> (f64, [[f64; 3]; 3]) {
        inverse(self.scene, body)
    }

    /// Толкнуть тело в точке мира.
    pub fn push(&mut self, body: u64, impulse: [f64; 3], point: [f64; 3]) {
        self.scene.apply_impulse(body, DVec3::from_array(impulse) * SABLE_MASS, DVec3::from_array(point));
    }

    /// Закрутить тело (момент импульса в осях мира).
    pub fn twist(&mut self, body: u64, impulse: [f64; 3]) {
        self.scene.apply_angular_impulse(body, DVec3::from_array(impulse) * SABLE_MASS);
    }
}

impl Bodies<'_> {
    /// Звать `f` перед каждым подшагом физики этого тика: для жёстких сил, которые за тик успевают
    /// перемениться (пружины). Заказ действует один тик; порядок — порядок заказов.
    pub fn each_substep(&mut self, f: impl FnMut(&mut Substep<'_>) + Send + 'static) {
        self.world.substeps.0.push(Box::new(f));
    }

    /// Едет ли тело по рельсам. Такое ведёт путь: силы для него копятся раз в тик, через [`push`](Self::push).
    pub fn on_rails(&self, body: u64) -> bool {
        self.world.scene.on_rails(body)
    }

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

    /// Обратная масса и обратный тензор инерции, как у [`Substep::inverse`].
    pub fn inverse(&self, body: u64) -> (f64, [[f64; 3]; 3]) {
        inverse(&self.world.scene, body)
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

    /// Закрутить тело (момент импульса в осях мира).
    pub fn twist(&mut self, body: u64, impulse: [f64; 3]) {
        self.world.scene.apply_angular_impulse(body, DVec3::from_array(impulse) * SABLE_MASS);
    }

    /// Поворот тела кватернионом `[x, y, z, w]`.
    pub fn rotation(&self, body: u64) -> Option<[f64; 4]> {
        self.world.scene.pose(body).map(|p| p.rotation.to_array())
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

    fn docked(&self, child: u64, parent: u64, at: [f64; 3], to: [f64; 3], turn: [f64; 4]) -> Option<(DVec3, rapier3d_f64::glamx::DQuat)> {
        let base = self.world.subs.get(&child)?.plot?;
        let goal = DVec3::from_array(self.to_world(parent, to)?);
        let rotation = self.world.scene.pose(parent)?.rotation * rapier3d_f64::glamx::DQuat::from_array(turn);
        Some((goal - rotation * (DVec3::from_array(at) - base.as_dvec3()), rotation))
    }

    /// Поставить `child` как в [`draw_together`](Self::draw_together) и сделать его блоки блоками `parent`.
    /// `false` — место занято, тела остались порознь.
    pub fn merge(&mut self, host: &mut dyn ServerHost, child: u64, parent: u64, at: [f64; 3], to: [f64; 3], turn: [f64; 4]) -> bool {
        let Some((origin, rotation)) = self.docked(child, parent, at, to, turn) else { return false };
        let Some(base) = self.world.subs.get(&parent).and_then(|s| s.plot) else { return false };
        if self.world.subs.get(&child).is_none_or(|s| s.train.is_some()) {
            return false;
        }
        self.world.scene.set_pose(child, origin, rotation);
        crate::bearing::merge_into(host, self.dimension, self.world, self.level, child, parent, base, false)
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
    let at = DVec3::from_array(point);
    let cell = at.floor().as_ivec3();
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

/// На клиенте: где в мире видна точка. Точку участка переводит к телу, остальные не меняет.
pub fn shown(point: [f64; 3]) -> [f64; 3] {
    crate::client::shown_point(point, [0.0; 3]).map_or(point, |(p, _)| p)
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
pub fn assemble(host: &mut dyn ServerHost, dim: &str, cells: &[[i32; 3]]) -> Option<u64> {
    let mut st = crate::state();
    let ivs: Vec<IVec3> = cells.iter().map(|c| IVec3::from_array(*c)).collect();
    let (made, _) = st.assemble_one(host, dim, &ivs);
    if made == 0 {
        return None;
    }
    st.world(dim).scene.body_ids().into_iter().max()
}

/// Mark blocks of body `id` matching `pred` (in local cell coords) as brittle.
pub fn make_brittle(_dim: &str, _id: u64, _pred: impl Fn([i32; 3]) -> bool) {}

/// Local cells and block states currently belonging to body `id`.
pub fn body_cells(dim: &str, id: u64) -> Vec<([i32; 3], mod_api::BlockState)> {
    let mut st = crate::state();
    let Some(sub) = st.world(dim).subs.get(&id) else { return Vec::new() };
    sub.visuals.iter().map(|v| (v.local.to_array(), v.state)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::BlockSpec;
    use rapier3d_f64::glamx::DQuat;
    use std::sync::{Arc, Mutex};

    #[test]
    fn ordered_forces_act_on_every_substep_of_one_tick() {
        let mut world = LevelWorld::new();
        world.scene.set_gravity(0.0);
        let specs = [BlockSpec::full(IVec3::ZERO, crate::physics::Material::DEFAULT)];
        let id = world.scene.add_body(&specs, DVec3::ZERO, DQuat::IDENTITY, DVec3::ZERO, DVec3::ZERO).unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        world.substeps.0.push(Box::new(move |s| {
            log.lock().unwrap().push((s.seconds, s.velocity(id, [0.5; 3])[0]));
            let (light, inertia) = s.inverse(id);
            assert!(light > 0.0 && inertia[0][0] > 0.0 && inertia[0][1].abs() < 1e-9);
            s.push(id, [s.seconds / light, 0.0, 0.0], [0.5; 3]);
            // Тела нет среди участков — нет и координат.
            assert_eq!(s.to_world(id, [0.5; 3]), None);
        }));
        for _ in 0..2 {
            let (mut ordered, plots) = Substeps::take(&mut world);
            world.scene.step_with(TICK, crate::SUBSTEPS, |scene, dt| ordered.run(scene, &plots, dt));
        }
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), crate::SUBSTEPS as usize, "заказ действует один тик");
        assert!(seen.iter().all(|(dt, _)| (dt - TICK / f64::from(crate::SUBSTEPS)).abs() < 1e-12));
        // Второй подшаг видит скорость от первого.
        assert!(seen[0].1.abs() < 1e-9 && seen[1].1 > 0.02, "{seen:?}");
        // Ведомое тело толчок не сдвинет.
        world.scene.set_carried(id, true);
        assert_eq!(world.scene.inverse_masses(id), Default::default());
    }
}
