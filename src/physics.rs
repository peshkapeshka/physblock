//! Физическое ядро physblock: «подуровни» (sub-levels) — группы блоков, которые движутся
//! как одно твёрдое тело, сталкиваются с миром и друг с другом.
//!
//! Решатель — Rapier (f64): воксельные коллайдеры для полных блоков, кубоиды для неполных
//! (плиты, ступеньки, заборы — по их настоящим collision-коробкам), масса из плотности
//! материала, трение и упругость по блокам. Мир вокруг тел подгружается секциями 16³
//! как статические коллайдеры.
//!
//! Модуль не знает о Horizon: всё, что нужно от игры, приходит готовыми данными, поэтому
//! его можно гонять `cargo test`.

use rapier3d_f64::glamx::{DMat3, DQuat, DVec3, I64Vec3, IVec3};
use rapier3d_f64::prelude::*;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

/// Коробка столкновения в мировых или локальных координатах: min xyz, max xyz.
pub type Box6 = [f64; 6];

/// Материал блока: от него зависят масса и поведение при контакте.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    /// Масса блока в блоках Sable (`sable:mass`: обычный 1, тяжёлый 2, сверхтяжёлый 4,
    /// лёгкий 0.5, сверхлёгкий 0.25). Плотность коллайдера считается из неё и формы блока.
    pub mass: f64,
    /// Множитель трения (`sable:friction`: обычный 1, лёд 0, липкие 1.65). Трение контакта —
    /// 0.525 × множители обеих сторон, как в Sable.
    pub friction: f64,
    /// Упругость (`sable:restitution`: слизь 0.5); у контакта — бо́льшая из двух.
    pub restitution: f64,
    /// Объём для плавучести (`sable:volume`: полный 1, плиты и ступени 0.5, заборы 0.25).
    pub volume: f64,
    /// Хрупкий (листва, лёд, тыква…, как `sable:fragile`): от удара быстрее
    /// `FRAGILE_SPEED` ломается, а тело проходит сквозь него, не теряя скорости.
    pub fragile: bool,
    /// Leaves of a felled tree: they hold nothing up and break at any touch, however slow.
    pub brittle: bool,
}

impl Material {
    pub const DEFAULT: Material = Material { mass: 1.0, friction: 1.0, restitution: 0.0, volume: 1.0, fragile: false, brittle: false };

    fn key(&self) -> (u64, u64, u64, u64, bool, bool) {
        (self.mass.to_bits(), self.friction.to_bits(), self.restitution.to_bits(), self.volume.to_bits(), self.fragile, self.brittle)
    }

    /// Плотность коллайдера блока с формой объёмом `box_volume`: масса блока — его масса Sable.
    fn density(&self, box_volume: f64) -> f64 {
        SABLE_MASS * self.mass.max(0.01) / box_volume.max(0.02)
    }
}

/// Скорость удара (м/с), от которой ломается хрупкий блок (Sable `FragileBlockCallback`: 4).
pub const FRAGILE_SPEED: f64 = 4.0;
/// Бит `user_data` коллайдера тела: его блоки хрупкие.
const FRAGILE_BIT: u128 = 1 << 64;
/// The same for blocks that break at any touch.
const BRITTLE_BIT: u128 = 1 << 65;
/// Nearer than this counts as touching (blocks).
const TOUCH: f64 = 0.02;

/// Удар в блок: чей блок (тело или мир), точка внутри этого блока (мир) и скорость сближения
/// по нормали контакта до решения (м/с).
#[derive(Clone, Copy, Debug)]
pub struct Impact {
    pub body: Option<u64>,
    pub point: DVec3,
    pub speed: f64,
}

/// Перехват контактов перед решением (как хуки Sable): записывает удары, а контакт с хрупким
/// блоком тела при сильном ударе убирает — тело его проламывает.
#[derive(Default)]
struct ImpactHooks {
    impacts: std::sync::Mutex<Vec<Impact>>,
    kin: std::sync::RwLock<Kin>,
}

/// Which bodies never touch each other.
#[derive(Default)]
struct Kin {
    /// Body and the structure it is a part of. A contraption on a bearing or a piston belongs to the structure
    /// that carries it, as in the original: it touches neither that structure nor its other parts.
    family: HashMap<u64, u64>,
    /// Two structures joined to each other (swivel bearing, docking connector), smaller number first.
    pairs: std::collections::HashSet<(u64, u64)>,
}

impl Kin {
    fn apart(&self, a: u64, b: u64) -> bool {
        let of = |id: u64| self.family.get(&id).copied().unwrap_or(id);
        of(a) == of(b) || self.pairs.contains(&(a.min(b), a.max(b)))
    }
}

/// Удары слабее не записываются (м/с).
const IMPACT_MIN: f64 = 1.5;

/// Тоньше этого полоска касания — не упор.
const SEAM: f64 = 0.05;

/// Ложный упор верёвки в торец соседней секции мира: каждая — свой коллайдер, и точка, чуть
/// просевшая в ровный пол, на стыке задевает торец полоской в глубину просадки. `n` — нормаль.
fn seam(n: DVec3, points: impl Iterator<Item = DVec3>) -> bool {
    let axis = n.abs().max_position();
    if n[axis].abs() < 0.999 {
        return false;
    }
    let (mut lo, mut hi) = (DVec3::MAX, DVec3::MIN);
    for p in points {
        (lo, hi) = (lo.min(p), hi.max(p));
    }
    (0..3).any(|k| k != axis && hi[k] - lo[k] < SEAM)
}

impl PhysicsHooks for ImpactHooks {
    /// The joints' own switch for contacts is not enough: the solver still got contacts between a turning
    /// part and its structure, and threw them apart at hundreds of blocks a second.
    fn filter_contact_pair(&self, ctx: &PairFilterContext) -> Option<SolverFlags> {
        let id = |c: ColliderHandle| ctx.colliders.get(c).map(|c| c.user_data).filter(|u| *u != 0 && *u != u128::MAX).map(|u| u as u64);
        if let (Some(a), Some(b)) = (id(ctx.collider1), id(ctx.collider2)) {
            if self.kin.read().unwrap_or_else(|e| e.into_inner()).apart(a, b) {
                return None;
            }
        }
        Some(SolverFlags::default())
    }

    fn modify_solver_contacts(&self, ctx: &mut ContactModificationContext) {
        let (Some(c1), Some(c2)) = (ctx.colliders.get(ctx.collider1), ctx.colliders.get(ctx.collider2)) else { return };
        let vel = |h: Option<RigidBodyHandle>, p: DVec3| h.and_then(|h| ctx.bodies.get(h)).map_or(DVec3::ZERO, |b| b.velocity_at_point(p));
        let (b1, b2) = (ctx.rigid_body1, ctx.rigid_body2);
        let (u1, u2) = (c1.user_data, c2.user_data);
        let (pos1, pos2) = (*c1.position(), *c2.position());
        let Some(m) = ctx.rigid_mut() else { return };
        let n = *m.normal;
        // Точка верёвки ударов не наносит и на стыке секций мира не цепляется.
        if u1 == u128::MAX || u2 == u128::MAX {
            if (u1 == 0 || u2 == 0) && seam(n, m.manifold.points.iter().map(|c| pos1 * c.local_p1)) {
                m.solver_contacts.clear();
            }
            return;
        }
        let (soft1, soft2) = (u1 & BRITTLE_BIT != 0, u2 & BRITTLE_BIT != 0);
        if soft1 || soft2 {
            let mut out = self.impacts.lock().unwrap_or_else(|e| e.into_inner());
            for c in m.manifold.points.iter().filter(|c| c.dist <= TOUCH) {
                if let Some(id) = soft1.then_some(u1 as u64) {
                    out.push(Impact { body: Some(id), point: pos1 * c.local_p1 - n * 0.02, speed: 0.0 });
                }
                if let Some(id) = soft2.then_some(u2 as u64) {
                    out.push(Impact { body: Some(id), point: pos2 * c.local_p2 + n * 0.02, speed: 0.0 });
                }
            }
            drop(out);
            m.solver_contacts.clear();
            return;
        }
        let Some(pt) = m.manifold.points.iter().min_by(|a, b| a.dist.partial_cmp(&b.dist).unwrap_or(std::cmp::Ordering::Equal)) else { return };
        let p1 = pos1 * pt.local_p1;
        let p2 = pos2 * pt.local_p2;
        let speed = (vel(b1, p1) - vel(b2, p2)).dot(n);
        if speed < IMPACT_MIN {
            return;
        }
        // Сторона тела: id в младших битах (шарики верёвок — u128::MAX, мир — 0).
        let owner = |u: u128| -> Option<Option<u64>> {
            match u {
                u128::MAX => None,
                0 => Some(None),
                u => Some(Some((u & u64::MAX as u128) as u64)),
            }
        };
        let mut out = self.impacts.lock().unwrap_or_else(|e| e.into_inner());
        // Точки чуть внутрь своих блоков: нормаль направлена от первого ко второму.
        if let Some(o) = owner(u1) {
            out.push(Impact { body: o, point: p1 - n * 0.02, speed });
        }
        if let Some(o) = owner(u2) {
            out.push(Impact { body: o, point: p2 + n * 0.02, speed });
        }
        drop(out);
        let fragile = |u: u128| u != u128::MAX && u & FRAGILE_BIT != 0;
        if speed >= FRAGILE_SPEED && (fragile(u1) || fragile(u2)) {
            m.solver_contacts.clear();
        }
    }
}

/// Один блок будущего тела в его локальной сетке.
#[derive(Clone, Debug)]
pub struct BlockSpec {
    pub local: IVec3,
    /// Коробки формы относительно угла блока (0..1). Пусто — у блока нет коллизии
    /// (цветок, факел): ему достаётся маленький кубик, чтобы он не проваливался сквозь мир.
    pub boxes: Vec<Box6>,
    pub material: Material,
}

impl BlockSpec {
    pub fn full(local: IVec3, material: Material) -> Self {
        Self { local, boxes: vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]], material }
    }

    fn is_full_cube(&self) -> bool {
        self.boxes.len() == 1 && is_unit_box(&self.boxes[0])
    }
}

fn is_unit_box(b: &Box6) -> bool {
    const E: f64 = 1e-6;
    b[0].abs() < E
        && b[1].abs() < E
        && b[2].abs() < E
        && (b[3] - 1.0).abs() < E
        && (b[4] - 1.0).abs() < E
        && (b[5] - 1.0).abs() < E
}

/// Тело-подуровень. Его система координат — локальная сетка блоков: блок `local`
/// занимает куб [local, local + 1].
pub struct Body {
    pub handle: RigidBodyHandle,
    pub blocks: Vec<IVec3>,
    pub specs: HashMap<IVec3, BlockSpec>,
    /// Тиков подряд, которые тело провело во сне (для авто-возврата в мир).
    pub asleep_ticks: u32,
    /// Едет на вагонетке: сквозь мир, без тяжести (как постройка Create на вагонетке).
    pub carried: bool,
    /// Постройка механизма Create (подшипник, поршень, шкив…): сквозь блоки мира, как в Create.
    pub no_world: bool,
    /// Сцеплено с местом в мире (`hold`): блоки мира его не толкают.
    moored: bool,
    // Rapier ignores impulses on kinematic bodies. The rail solver consumes
    // them once per tick and supplies the actual velocity for airflow.
    track: Option<TrackMotion>,
}

#[derive(Default)]
struct TrackMotion {
    solving: bool,
    // A collider-less fixed guide gives contacts two transverse reaction axes. It
    // belongs to one car only, and is removed together with that physical body.
    guide: Option<(RigidBodyHandle, ImpulseJointHandle)>,
    impulse: DVec3,
    velocity: DVec3,
    angular: DVec3,
}

/// Группа столкновений секций мира.
const WORLD_GROUP: Group = Group::GROUP_1;
/// Вагоны поездов.
const RAIL_GROUP: Group = Group::GROUP_4;

/// Сила тяжести по умолчанию (Sable `DEFAULT_GRAVITY`: 11 м/с², не 9.81).
pub const SABLE_GRAVITY: f64 = 11.0;
/// Sable `DEFAULT_UNIVERSAL_DRAG`.
pub(crate) const UNIVERSAL_DRAG: f64 = 0.09;
/// Массы Sable в «блоках» (обычный блок 1), у нас — плотности (камень 2–2.4): силы, взятые из
/// Sable, умножаются на это.
pub const SABLE_MASS: f64 = 2.0;

/// Трение коллайдера с множителем `mult`: контакты перемножают трение сторон, и у двух
/// обычных блоков выходит 0.525, как у Sable.
pub(crate) fn contact_friction(mult: f64) -> f64 {
    0.525f64.sqrt() * mult
}

fn body_user_data(id: u64, m: Material) -> u128 {
    id as u128 | if m.fragile { FRAGILE_BIT } else { 0 } | if m.brittle { BRITTLE_BIT } else { 0 }
}

fn body_groups(carried: bool) -> InteractionGroups {
    if carried {
        InteractionGroups::new(Group::ALL, Group::ALL.difference(WORLD_GROUP), InteractionTestMode::And)
    } else {
        InteractionGroups::all()
    }
}

/// Вагоны: сквозь мир и друг сквозь друга. В Create поезд с блоками не сталкивается
/// (`supportsTerrainCollision` верно только для поступательных построек), а столкновение поездов
/// считает `Train.collideWithOtherTrains` по рельсам (`railway/train/crash.rs`). Контакт с землёй
/// или соседним вагоном на кривой обрывал ход: поезд трясло или он вставал. Свободные тела толкает.
fn rail_groups() -> InteractionGroups {
    InteractionGroups::new(RAIL_GROUP, Group::ALL.difference(WORLD_GROUP | RAIL_GROUP), InteractionTestMode::And)
}

impl Body {
    fn groups(&self) -> InteractionGroups {
        if self.track.is_some() { rail_groups() } else { body_groups(self.carried || self.no_world || self.moored) }
    }
}

fn world_groups() -> InteractionGroups {
    InteractionGroups::new(WORLD_GROUP, Group::ALL, InteractionTestMode::And)
}

/// Секция мира 16³ в виде статических коллайдеров.
struct Section {
    colliders: Vec<ColliderHandle>,
    hash: u64,
    last_needed: u64,
}

/// Результат луча по телам.
#[derive(Clone, Copy, Debug)]
pub struct RayHit {
    pub body: u64,
    pub point: DVec3,
    pub normal: DVec3,
    pub distance: f64,
}

/// Жидкость в точке: плотность (т/м³), сопротивление (1/с на единицу вытесненной массы)
/// и скорость течения (м/с).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fluid {
    pub density: f64,
    pub drag: f64,
    pub flow: DVec3,
}

impl Fluid {
    /// Вода: плотность 1, заметное сопротивление.
    /// Вода как в Sable: выталкивает 10.5 на объём блока против веса 11 обычного блока
    /// (обычный блок тонет медленно, лёгкие всплывают), тормозит 1.7 на объём (×`SABLE_MASS`).
    pub const WATER: Fluid = Fluid { density: SABLE_MASS * 10.5 / SABLE_GRAVITY, drag: 1.7 * SABLE_GRAVITY / 10.5, flow: DVec3::ZERO };
    /// Лава: тяжелее камня, вязкая — камень в ней плавает.
    pub const LAVA: Fluid = Fluid { density: 3.1 * SABLE_MASS * 10.5 / SABLE_GRAVITY, drag: 4.0, flow: DVec3::ZERO };
}

/// Поза тела для отрисовки и переноса сущностей.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BodyPose {
    /// Мировая позиция локальной точки (0, 0, 0).
    pub origin: DVec3,
    pub rotation: DQuat,
    /// Центр масс в локальной сетке.
    pub com_local: DVec3,
}

impl BodyPose {
    pub fn to_world(&self, local: DVec3) -> DVec3 {
        self.origin + self.rotation * local
    }
    pub fn to_local(&self, world: DVec3) -> DVec3 {
        self.rotation.inverse() * (world - self.origin)
    }
    pub fn com_world(&self) -> DVec3 {
        self.to_world(self.com_local)
    }
}

pub struct Scene {
    world: PhysicsWorld,
    bodies: HashMap<u64, Body>,
    sections: HashMap<IVec3, Section>,
    next_id: u64,
    tick: u64,
    /// Ниже этой высоты тело считается упавшим в пустоту.
    pub kill_y: f64,
    /// Шарниры подшипников: ключ → шарнир.
    hinges: HashMap<u64, Hinge>,
    /// Жёсткие сцепки (`hold`).
    holds: HashMap<HoldKey, Hold>,
    /// Пары без столкновений на один шаг (`pull`).
    pulls: Vec<ImpulseJointHandle>,
    /// Клетки мира без коллизии для тел (подшипники: к ним вплотную крутится постройка).
    pub ignore_cells: HashSet<IVec3>,
    /// Верёвки: ключ → верёвка.
    ropes: HashMap<u64, Rope>,
    /// Тела, которые сборщик выравнивает по сетке мира: неподвижная точка и шарнир с моторами.
    aligns: HashMap<u64, (RigidBodyHandle, ImpulseJointHandle)>,
    /// Loconautics' carriages on their rail.
    rails: HashMap<u64, (RigidBodyHandle, ImpulseJointHandle)>,
    /// Удары за последний шаг.
    hooks: ImpactHooks,
    /// Forces of the bodies a Contraption Diagram looks at, since [`Scene::take_forces`].
    forces: HashMap<u64, Vec<PointForce>>,
}

/// `ForceGroups` of Sable, in its order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ForceGroup {
    Gravity,
    Drag,
    Levitation,
    BalloonLift,
    Propulsion,
    Lift,
    Magnetic,
}

/// A force on a body, in its own grid and in pixel newtons.
#[derive(Clone, Copy, Debug)]
pub struct PointForce {
    pub group: ForceGroup,
    pub at: DVec3,
    pub force: DVec3,
    /// Worked out anew in every part of a tick.
    pub brief: bool,
}

/// Which cells touch each other: a number for each cell, the same for all of one heap.
fn heaps(cells: &[IVec3]) -> Vec<usize> {
    let at: HashMap<IVec3, usize> = cells.iter().enumerate().map(|(i, c)| (*c, i)).collect();
    let mut heap = vec![usize::MAX; cells.len()];
    for i in 0..cells.len() {
        let mut next = vec![i];
        while let Some(n) = next.pop() {
            if heap[n] != usize::MAX {
                continue;
            }
            heap[n] = i;
            let sides = [IVec3::X, IVec3::Y, IVec3::Z].into_iter().flat_map(|a| [a, -a]);
            next.extend(sides.filter_map(|d| at.get(&(cells[n] + d)).copied()));
        }
    }
    heap
}

/// `LiftProviderGroup`: the forces of touching blocks as one, at their weighted middle.
fn gathered(cells: &[IVec3], forces: &[DVec3]) -> Vec<(DVec3, DVec3)> {
    let mut sums: HashMap<usize, (DVec3, DVec3, f64)> = HashMap::new();
    for ((heap, cell), f) in heaps(cells).into_iter().zip(cells).zip(forces) {
        let s = sums.entry(heap).or_default();
        s.0 += *f;
        s.1 += (cell.as_dvec3() + 0.5) * f.length();
        s.2 += f.length();
    }
    sums.into_values().filter(|s| s.0.length_squared() >= 1e-6 && s.2 > 0.0).map(|s| (s.1 / s.2, s.0)).collect()
}

/// Верёвка между двумя телами, телом и миром или двумя точками мира — как в Sable
/// (`sable_rapier/.../rope.rs`): цепочка точек-кубиков без вращения, соседние связаны мягким
/// верёвочным шарниром (дальше длины звена не отойти), пружиной к длине звена (верёвка не
/// складывается гармошкой) и демпфером относительной скорости (гасит дрожь цепочки). Точки
/// сталкиваются с миром и телами, но не друг с другом: верёвка огибает блоки и ложится на землю.
/// Конец `a` — сторона хозяина (лебёдки): там точки прибавляются и убираются по одной, первое
/// звено — переменной длины (остаток).
/// Между телами ещё прямой шарнир на всю длину: лёгкая цепочка тяжёлое тело не удержит, он — да.
struct Rope {
    /// Прямой шарнир между концами (если концы на разных телах).
    joint: Option<ImpulseJointHandle>,
    /// Неподвижные точки мира (концы на мире) — убрать вместе с верёвкой.
    anchors: Vec<RigidBodyHandle>,
    a: Option<u64>,
    b: Option<u64>,
    /// Тела концов и точки крепления в них.
    ha: RigidBodyHandle,
    la: DVec3,
    hb: RigidBodyHandle,
    lb: DVec3,
    /// Точки от конца `a` к концу `b`.
    beads: Vec<RigidBodyHandle>,
    /// Звенья (шарнир длины и демпфер): `links[0]` — от `a` к первой точке, … последнее — к `b`.
    links: Vec<(ImpulseJointHandle, ImpulseJointHandle)>,
    length: f64,
}

/// Длина звена верёвки (Simulated: `SEGMENT_LENGTH`).
pub const ROPE_SEG: f64 = 1.0;
/// Полуразмер точки-кубика верёвки (кубик, а не шар: шар с шарнирами в rapier 0.36
/// ломает граф контактов).
const ROPE_RADIUS: f64 = 0.12;
/// Масса точки (Sable: 0.35).
const ROPE_MASS: f64 = 0.35;
/// Трение точки. В Sable 0.15, но с ним точка у ребра блока заклинивает: груз тянет её почти
/// отвесно в опору, и отпущенная лебёдкой верёвка лежит петлёй, а груз не опускается.
const ROPE_FRICTION: f64 = 0.0;
/// Сопротивление воздуха точки (Sable: universal_drag по умолчанию).
const ROPE_DRAG: f64 = 0.09;
/// Мягкость шарниров звеньев (Sable: JOINT_SPRING_FREQUENCY, JOINT_SPRING_DAMPING_RATIO).
const ROPE_JOINT_HZ: f64 = 550.0;
const ROPE_JOINT_DAMPING: f64 = 4.0;
/// Пружина звена к его длине (Sable: MIN_BOUND_STIFFNESS / MIN_BOUND_DAMPING).
const ROPE_MIN_STIFFNESS: f64 = 150.0;
const ROPE_MIN_DAMPING: f64 = 10.0;
/// Демпфер относительной скорости соседних точек (Sable: damping_strength).
const ROPE_LINK_DAMPING: f64 = 18.0;
/// Группа столкновений точек верёвок (друг с другом не сталкиваются).
const ROPE_GROUP: Group = Group::GROUP_3;

/// Точка ломаной на расстоянии `d` от её начала.
fn point_along(line: &[DVec3], mut d: f64) -> DVec3 {
    for w in line.windows(2) {
        let len = w[0].distance(w[1]);
        if d <= len && len > 0.0 {
            return w[0].lerp(w[1], d / len);
        }
        d -= len;
    }
    line.last().copied().unwrap_or(DVec3::ZERO)
}

fn rope_groups() -> InteractionGroups {
    InteractionGroups::new(ROPE_GROUP, Group::ALL.difference(ROPE_GROUP), InteractionTestMode::And)
}

/// Запросы к телам — без шариков верёвок.
fn bodies_only() -> QueryFilter<'static> {
    QueryFilter::only_dynamic().groups(InteractionGroups::new(Group::ALL.difference(ROPE_GROUP), Group::ALL.difference(ROPE_GROUP), InteractionTestMode::And))
}

/// Сцепка: тело `child`, его точка в 1/4096 блока и к чему — к телу или к миру.
type HoldKey = (u64, [i64; 3], Option<u64>);

/// Жёсткий сустав сцепки. Живёт, пока `hold` зовут каждый тик.
struct Hold {
    joint: ImpulseJointHandle,
    /// Неподвижное тело без коллайдеров, если сцеплено с миром.
    anchor: Option<RigidBodyHandle>,
    p1: DVec3,
    turn: DQuat,
    /// Звали ли его с прошлого шага.
    fresh: bool,
}

/// Шарнир подшипника: тело `child` вращается вокруг оси относительно тела `parent`
/// (или неподвижной точки мира — тогда `anchor`, его неподвижное тело без коллайдеров).
struct Hinge {
    joint: ImpulseJointHandle,
    anchor: Option<RigidBodyHandle>,
    parent: Option<u64>,
    child: u64,
    /// Ось в системе родителя (у мира — в мировой).
    axis: DVec3,
    /// Ползун (поршень, шкив) вместо поворота: тело едет вдоль оси.
    slider: bool,
    /// Жёсткая связь: оси нет.
    weld: bool,
    /// Joins two structures; the child is not a part of the parent.
    apart: bool,
    /// Точки шарнира: в сетке родителя (у мира — мировая) и в сетке тела.
    p1: DVec3,
    p2: DVec3,
    /// Наклон оси относительно родителя.
    tilt: DQuat,
    /// Exact-angle bearing target `(from_rad, to_rad, speed_rad_per_s)` applied across substeps
    /// in `seat_hinges` so wind and plane maneuvers never push flaps off their shaft angle.
    fixed: Option<(f64, f64, f64)>,
}

impl Default for Scene {
    fn default() -> Self {
        Self::new()
    }
}

/// Крыло тела: клетка и нормаль в его сетке, подъёмная сила и сопротивление вдоль нормали.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wing {
    pub cell: IVec3,
    pub normal: IVec3,
    pub lift: f64,
    pub drag: f64,
}

impl Wing {
    /// Парус Create.
    pub fn create(cell: IVec3, normal: IVec3) -> Self {
        Wing { cell, normal, lift: 0.62, drag: 0.75 }
    }
}

impl Scene {

    pub fn new() -> Self {
        let mut world = PhysicsWorld::new();
        world.gravity = DVec3::new(0.0, -SABLE_GRAVITY, 0.0);
        // Решатель — как у Sable (`Rapier3D` scene / `PhysicsConfigData`): мягкость контактов
        // 40 Гц / 5, допуск проникновения 0.0025, быстрое выталкивание, больше итераций (Sable:
        // 18 на 2 подшага; здесь подшагов 4).
        let ip = &mut world.integration_parameters;
        ip.contact_softness = SpringCoefficients::new(40.0, 5.0);
        ip.normalized_allowed_linear_error = 0.0025;
        ip.normalized_max_corrective_velocity = 50.0;
        ip.max_ccd_substeps = 3;
        ip.num_solver_iterations = 18;
        ip.num_internal_pgs_iterations = 2;
        ip.num_internal_stabilization_iterations = 2;
        Self {
            world,
            bodies: HashMap::new(),
            sections: HashMap::new(),
            next_id: 1,
            tick: 0,
            kill_y: -200.0,
            hinges: HashMap::new(),
            holds: HashMap::new(),
            pulls: Vec::new(),
            ignore_cells: HashSet::new(),
            ropes: HashMap::new(),
            aligns: HashMap::new(),
            rails: HashMap::new(),
            hooks: ImpactHooks::default(),
            forces: HashMap::new(),
        }
    }

    /// Record the forces on a body until [`take_forces`](Self::take_forces).
    pub fn watch_forces(&mut self, id: u64) {
        self.forces.entry(id).or_default();
    }

    pub fn take_forces(&mut self, id: u64) -> Vec<PointForce> {
        self.forces.remove(&id).unwrap_or_default()
    }

    pub fn watches_forces(&self, id: u64) -> bool {
        self.forces.contains_key(&id)
    }

    /// `applyAndRecordPointForce`: an impulse over `dt` that a diagram shows.
    pub fn apply_named_impulse(&mut self, group: ForceGroup, id: u64, impulse: DVec3, point: DVec3, dt: f64) {
        self.note_impulse(group, id, impulse, point, dt);
        self.apply_impulse(id, impulse, point);
    }

    /// `recordPointForce`, point and impulse in the world.
    pub fn note_impulse(&mut self, group: ForceGroup, id: u64, impulse: DVec3, point: DVec3, dt: f64) {
        let Some(pose) = self.pose(id).filter(|_| self.watches_forces(id)) else { return };
        let force = pose.rotation.inverse() * impulse / (SABLE_MASS * dt);
        self.note(id, [PointForce { group, at: pose.to_local(point), force, brief: false }]);
    }

    fn note(&mut self, id: u64, forces: impl IntoIterator<Item = PointForce>) {
        if let Some(all) = self.forces.get_mut(&id) {
            all.extend(forces);
        }
    }

    pub fn set_gravity(&mut self, g: f64) {
        self.world.gravity = DVec3::new(0.0, -g, 0.0);
        self.world.wake_up_all(true);
    }

    pub fn gravity(&self) -> f64 {
        -self.world.gravity.y
    }

    pub fn body_ids(&self) -> Vec<u64> {
        let mut ids: Vec<u64> = self.bodies.keys().copied().collect();
        ids.sort_unstable();
        ids
    }

    pub fn body(&self, id: u64) -> Option<&Body> {
        self.bodies.get(&id)
    }

    pub fn body_count(&self) -> usize {
        self.bodies.len()
    }

    pub fn section_count(&self) -> usize {
        self.sections.len()
    }

    // ───────────────────────── тела ─────────────────────────

    /// Создать тело. `origin` — мировая позиция локальной точки (0,0,0).
    pub fn add_body(
        &mut self,
        blocks: &[BlockSpec],
        origin: DVec3,
        rotation: DQuat,
        linvel: DVec3,
        angvel: DVec3,
    ) -> Option<u64> {
        if blocks.is_empty() {
            return None;
        }
        let id = self.next_id;
        self.next_id += 1;

        let small = blocks.len() <= 8;
        let rb = RigidBodyBuilder::dynamic()
            .pose(Pose::from_parts(origin, rotation))
            .linvel(linvel)
            .angvel(angvel)
            // Сопротивление воздуха — `universal_drag` Sable, одно на ход и вращение.
            .linear_damping(UNIVERSAL_DRAG)
            .angular_damping(UNIVERSAL_DRAG)
            .gyroscopic_forces_enabled(true)
            // Мелкие обломки летят быстро: CCD не даёт им проскочить сквозь стену.
            .ccd_enabled(small)
            .user_data(id as u128)
            .build();
        let handle = self.world.insert_body(rb);
        if let Some(b) = self.world.bodies.get_mut(handle) {
            // Пороги сна Sable: засыпает при медленном ходе, но не при медленном вращении.
            let a = b.activation_mut();
            a.normalized_linear_threshold = 0.15;
            a.angular_threshold = 0.15;
        }

        self.attach_colliders(handle, id, blocks);

        self.bodies.insert(
            id,
            Body {
                handle,
                blocks: blocks.iter().map(|b| b.local).collect(),
                specs: blocks.iter().map(|b| (b.local, b.clone())).collect(),
                asleep_ticks: 0,
                carried: false,
                no_world: false,
                moored: false,
                track: None,
            },
        );
        Some(id)
    }

    /// Makes the cells for which `soft` holds break at any touch; pieces that come off keep it.
    pub fn make_brittle(&mut self, id: u64, soft: impl Fn(IVec3) -> bool) {
        let Some(body) = self.bodies.get(&id) else { return };
        let mut specs: Vec<BlockSpec> = body.specs.values().cloned().collect();
        for s in specs.iter_mut().filter(|s| soft(s.local)) {
            s.material.brittle = true;
        }
        self.set_blocks(id, &specs);
    }

    /// Коллайдеры тела по его блокам.
    fn attach_colliders(&mut self, handle: RigidBodyHandle, id: u64, blocks: &[BlockSpec]) {
        // Полные блоки — воксельные коллайдеры, по одному на материал.
        let mut voxel_groups: HashMap<(u64, u64, u64, u64, bool, bool), (Material, Vec<I64Vec3>)> = HashMap::new();
        for b in blocks.iter().filter(|b| b.is_full_cube()) {
            voxel_groups
                .entry(b.material.key())
                .or_insert_with(|| (b.material, Vec::new()))
                .1
                .push(I64Vec3::new(b.local.x as i64, b.local.y as i64, b.local.z as i64));
        }
        for (_, (mat, cells)) in voxel_groups {
            let c = ColliderBuilder::voxels(DVec3::ONE, &cells)
                .density(mat.density(1.0))
                .friction(contact_friction(mat.friction))
                .friction_combine_rule(CoefficientCombineRule::Multiply)
                .restitution(mat.restitution)
                .restitution_combine_rule(CoefficientCombineRule::Max)
                .user_data(body_user_data(id, mat))
                .active_hooks(ActiveHooks::MODIFY_SOLVER_CONTACTS | ActiveHooks::FILTER_CONTACT_PAIRS)
                .build();
            self.world.insert_collider(c, Some(handle));
        }
        // Неполные блоки — кубоиды по их настоящей форме.
        for b in blocks.iter().filter(|b| !b.is_full_cube()) {
            let base = b.local.as_dvec3();
            let boxes: Vec<Box6> = if b.boxes.is_empty() {
                vec![[0.35, 0.0, 0.35, 0.65, 0.3, 0.65]]
            } else {
                b.boxes.clone()
            };
            let total: f64 = boxes.iter().map(|bx| (bx[3] - bx[0]) * (bx[4] - bx[1]) * (bx[5] - bx[2])).sum();
            for bx in boxes {
                let half = DVec3::new(bx[3] - bx[0], bx[4] - bx[1], bx[5] - bx[2]) * 0.5;
                if half.min_element() <= 1e-4 {
                    continue;
                }
                let center = base + DVec3::new(bx[0], bx[1], bx[2]) + half;
                let c = ColliderBuilder::cuboid(half.x, half.y, half.z)
                    .translation(center)
                    .density(b.material.density(total))
                    .friction(contact_friction(b.material.friction))
                    .friction_combine_rule(CoefficientCombineRule::Multiply)
                    .restitution(b.material.restitution)
                    .restitution_combine_rule(CoefficientCombineRule::Max)
                    .user_data(body_user_data(id, b.material))
                    .active_hooks(ActiveHooks::MODIFY_SOLVER_CONTACTS | ActiveHooks::FILTER_CONTACT_PAIRS)
                    .build();
                self.world.insert_collider(c, Some(handle));
            }
        }

    }

    /// Клетки, для которых `skip` истинно, ни с чем не сталкиваются; масса тела прежняя.
    pub fn pass_through(&mut self, id: u64, skip: impl Fn(IVec3) -> bool) {
        let Some(body) = self.bodies.get(&id) else { return };
        let handle = body.handle;
        let (free, solid): (Vec<_>, Vec<_>) = body.specs.values().cloned().partition(|b| skip(b.local));
        let old = self.world.bodies.get(handle).map(|rb| rb.colliders().to_vec()).unwrap_or_default();
        for c in old {
            self.world.colliders.remove(
                c,
                &mut self.world.islands,
                &mut self.world.bodies,
                &mut self.world.soft_bodies,
                false,
            );
        }
        let groups = body.groups();
        self.attach_colliders(handle, id, &free);
        let ghosts = self.world.bodies.get(handle).map(|rb| rb.colliders().to_vec()).unwrap_or_default();
        for &c in &ghosts {
            if let Some(col) = self.world.colliders.get_mut(c) {
                col.set_collision_groups(InteractionGroups::none());
            }
        }
        self.attach_colliders(handle, id, &solid);
        for c in self.world.bodies.get(handle).map(|rb| rb.colliders().to_vec()).unwrap_or_default() {
            if let Some(col) = self.world.colliders.get_mut(c).filter(|_| !ghosts.contains(&c)) {
                col.set_collision_groups(groups);
            }
        }
        if let Some(rb) = self.world.bodies.get_mut(handle) {
            rb.recompute_mass_properties_from_colliders(&self.world.colliders);
        }
    }

    /// Заменить блоки тела (поставили или сломали блок). Поза тела не меняется:
    /// его система координат — сетка блоков, поэтому ничего не прыгает.
    pub fn set_blocks(&mut self, id: u64, blocks: &[BlockSpec]) -> bool {
        let Some(body) = self.bodies.get(&id) else { return false };
        let handle = body.handle;
        // Центр масс сдвинется: скорость тела задаётся в нём, поэтому новая скорость — скорость
        // той точки сетки, где он окажется (иначе блоки дёрнутся при постройке на ходу).
        let before = self.world.bodies.get(handle).map(|rb| (rb.center_of_mass(), rb.linvel(), rb.angvel()));
        let old: Vec<ColliderHandle> =
            self.world.bodies.get(handle).map(|rb| rb.colliders().to_vec()).unwrap_or_default();
        for c in old {
            self.world.colliders.remove(
                c,
                &mut self.world.islands,
                &mut self.world.bodies,
                &mut self.world.soft_bodies,
                true,
            );
        }
        self.attach_colliders(handle, id, blocks);
        let groups = self.bodies.get(&id).map_or_else(InteractionGroups::all, Body::groups);
        if let Some(rb) = self.world.bodies.get(handle) {
            for c in rb.colliders().to_vec() {
                if let Some(col) = self.world.colliders.get_mut(c) {
                    col.set_collision_groups(groups);
                }
            }
        }
        if let Some(rb) = self.world.bodies.get_mut(handle) {
            rb.recompute_mass_properties_from_colliders(&self.world.colliders);
            if let Some((com, v, w)) = before {
                rb.set_linvel(v + w.cross(rb.center_of_mass() - com), false);
            }
            rb.wake_up(true);
        }
        let body = self.bodies.get_mut(&id).unwrap();
        body.blocks = blocks.iter().map(|b| b.local).collect();
        body.specs = blocks.iter().map(|b| (b.local, b.clone())).collect();
        body.asleep_ticks = 0;
        true
    }

    pub fn angvel(&self, id: u64) -> DVec3 {
        self.bodies
            .get(&id)
            .and_then(|b| self.world.bodies.get(b.handle))
            .map_or(DVec3::ZERO, |rb| rb.angvel())
    }

    /// Точка внутри конкретного тела?
    pub fn point_in_body(&self, id: u64, p: DVec3) -> bool {
        let Some(body) = self.bodies.get(&id) else { return false };
        let Some(rb) = self.world.bodies.get(body.handle) else { return false };
        rb.colliders().iter().any(|ch| {
            self.world.colliders.get(*ch).is_some_and(|c| c.shape().contains_point(c.position(), p))
        })
    }

    /// Блок тела, в котором лежит мировая точка (или ближайший к ней).
    pub fn block_at(&self, id: u64, world: DVec3) -> Option<IVec3> {
        let body = self.bodies.get(&id)?;
        let local = self.pose(id)?.to_local(world);
        let base = local.floor().as_ivec3();
        if body.specs.contains_key(&base) {
            return Some(base);
        }
        let mut best: Option<(f64, IVec3)> = None;
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let c = base + IVec3::new(dx, dy, dz);
                    if body.specs.contains_key(&c) {
                        let d = (c.as_dvec3() + 0.5 - local).length();
                        if d < 1.2 && best.is_none_or(|b| d < b.0) {
                            best = Some((d, c));
                        }
                    }
                }
            }
        }
        best.map(|b| b.1)
    }

    /// Шаг выравнивания тела `id` к повороту `q` и к середине клетки мира, в которой сейчас
    /// клетка его центра масс (Simulated, `PhysicsAssemblerBlockEntity.startDisassembling`,
    /// `tickDisassembling`). Ответ: оставшиеся угол (градусы) и расстояние.
    pub fn align(&mut self, id: u64, q: DQuat) -> Option<(f64, f64)> {
        let pose = self.pose(id)?;
        let handle = self.bodies.get(&id)?.handle;
        let local = pose.com_local.floor() + 0.5;
        let now = pose.to_world(local);
        let goal = now.floor() + 0.5;
        let frame = Pose::from_parts(goal, q);
        if let Some((fixed, _)) = self.aligns.get(&id) {
            if let Some(rb) = self.world.bodies.get_mut(*fixed) {
                rb.set_position(frame, false);
            }
        } else {
            let fixed = self.world.insert_body(RigidBodyBuilder::fixed().pose(frame).build());
            let mut j = GenericJoint::new(JointAxesMask::empty());
            j.set_local_frame2(Pose::from_parts(local, DQuat::IDENTITY));
            for axis in [JointAxis::AngX, JointAxis::AngY, JointAxis::AngZ] {
                j.set_motor_position(axis, 0.0, 13000.0, 1000.0);
            }
            for axis in [JointAxis::LinX, JointAxis::LinY, JointAxis::LinZ] {
                j.set_motor_position(axis, 0.0, 1000.0, 50.0);
            }
            let joint = self.world.insert_impulse_joint(fixed, handle, j);
            self.aligns.insert(id, (fixed, joint));
        }
        self.world.wake_up(handle, true);
        Some((pose.rotation.angle_between(q).to_degrees(), now.distance(goal)))
    }

    pub fn stop_align(&mut self, id: u64) {
        if let Some((fixed, joint)) = self.aligns.remove(&id) {
            self.world.remove_impulse_joint(joint);
            self.world.remove_body_with_colliders(fixed, true);
        }
    }

    /// `RailGlue.glueBody`, `RIGID`: the body slides along `basis`' X through `point` and nowhere else; its own point
    /// `anchor` is held there, its rotation at `turn`.
    pub(crate) fn rail_hold(&mut self, id: u64, point: DVec3, basis: DQuat, anchor: DVec3, turn: DQuat) {
        let Some(handle) = self.bodies.get(&id).map(|b| b.handle) else { return };
        let frame = Pose::from_parts(point, basis);
        let local = Pose::from_parts(anchor, turn.inverse() * basis);
        if let Some((fixed, joint)) = self.rails.get(&id) {
            if let Some(rb) = self.world.bodies.get_mut(*fixed) {
                rb.set_position(frame, false);
            }
            if let Some(j) = self.world.impulse_joints.get_mut(*joint, false) {
                j.data.set_local_frame2(local);
            }
            return;
        }
        let fixed = self.world.insert_body(RigidBodyBuilder::fixed().pose(frame).build());
        let axes = JointAxesMask::LIN_Y | JointAxesMask::LIN_Z | JointAxesMask::ANG_X | JointAxesMask::ANG_Y | JointAxesMask::ANG_Z;
        let mut joint = GenericJoint::new(axes);
        joint.set_local_frame2(local);
        let joint = self.world.insert_impulse_joint(fixed, handle, joint);
        self.rails.insert(id, (fixed, joint));
    }

    pub(crate) fn rail_release(&mut self, id: u64) {
        if let Some((fixed, joint)) = self.rails.remove(&id) {
            self.world.remove_impulse_joint(joint);
            self.world.remove_body_with_colliders(fixed, true);
        }
    }

    pub fn remove_body(&mut self, id: u64) -> Option<Body> {
        self.stop_align(id);
        let dead: Vec<HoldKey> = self.holds.keys().filter(|k| k.0 == id || k.2 == Some(id)).copied().collect();
        for k in dead {
            self.drop_hold(k);
        }
        self.rail_release(id);
        let dead: Vec<u64> = self.hinges.iter().filter(|(_, h)| h.child == id || h.parent == Some(id)).map(|(k, _)| *k).collect();
        for k in dead {
            self.remove_hinge(k);
        }
        let dead: Vec<u64> = self.ropes.iter().filter(|(_, r)| r.a == Some(id) || r.b == Some(id)).map(|(k, _)| *k).collect();
        for k in dead {
            self.remove_rope(k);
        }
        let body = self.bodies.remove(&id)?;
        if let Some((guide,joint)) = body.track.as_ref().and_then(|t| t.guide) {
            self.world.remove_impulse_joint(joint);
            self.world.remove_body_with_colliders(guide, true);
        }
        self.world.remove_body_with_colliders(body.handle, true);
        Some(body)
    }

    pub fn pose(&self, id: u64) -> Option<BodyPose> {
        let body = self.bodies.get(&id)?;
        let rb = self.world.bodies.get(body.handle)?;
        let p = rb.position();
        Some(BodyPose {
            origin: p.translation,
            rotation: p.rotation,
            com_local: rb.local_center_of_mass(),
        })
    }

    /// Выставить тело по сетке перед разборкой, сохранив его локальные координаты.
    pub fn set_pose(&mut self, id: u64, origin: DVec3, rotation: DQuat) -> bool {
        let Some(body) = self.bodies.get(&id) else { return false };
        let Some(rb) = self.world.bodies.get_mut(body.handle) else { return false };
        rb.set_position(Pose::from_parts(origin, rotation), true);
        true
    }

    pub fn is_sleeping(&self, id: u64) -> bool {
        self.bodies
            .get(&id)
            .and_then(|b| self.world.bodies.get(b.handle))
            .is_none_or(|rb| rb.is_sleeping())
    }

    pub fn mass(&self, id: u64) -> f64 {
        self.bodies
            .get(&id)
            .and_then(|b| self.world.bodies.get(b.handle))
            .map_or(0.0, |rb| rb.mass())
    }

    pub fn linvel(&self, id: u64) -> DVec3 {
        self.bodies
            .get(&id)
            .and_then(|b| self.world.bodies.get(b.handle))
            .map_or(DVec3::ZERO, |rb| rb.linvel())
    }

    /// Скорость точки тела (для переноса стоящих на нём игроков).
    pub fn point_velocity(&self, id: u64, point: DVec3) -> DVec3 {
        let Some(rb) = self.bodies.get(&id).and_then(|b| self.world.bodies.get(b.handle)) else {
            return DVec3::ZERO;
        };
        if let Some(track) = self.bodies[&id].track.as_ref().filter(|t| !t.solving) {
            return track.velocity + track.angular.cross(point - rb.center_of_mass());
        }
        rb.linvel() + rb.angvel().cross(point - rb.center_of_mass())
    }

    pub fn apply_impulse(&mut self, id: u64, impulse: DVec3, point: DVec3) {
        if let Some(b) = self.bodies.get_mut(&id) {
            if let Some(track) = b.track.as_mut().filter(|t|!t.solving) {
                track.impulse += impulse;
                return;
            }
            if let Some(rb) = self.world.bodies.get_mut(b.handle) {
                rb.apply_impulse_at_point(impulse, point, true);
            }
        }
    }

    /// Момент импульса в осях мира. Тело на рельсах крутит только путь.
    pub fn apply_angular_impulse(&mut self, id: u64, impulse: DVec3) {
        if let Some(b) = self.bodies.get(&id).filter(|b| b.track.as_ref().is_none_or(|t| t.solving)) {
            if let Some(rb) = self.world.bodies.get_mut(b.handle) {
                rb.apply_torque_impulse(impulse, true);
            }
        }
    }

    /// Задать скорости тела (вагонетка ведёт постройку).
    /// Тело едет на вагонетке (сквозь мир, без тяжести) или снова свободно.
    pub fn set_carried(&mut self, id: u64, carried: bool) {
        let Some(body) = self.bodies.get_mut(&id) else { return };
        if body.carried == carried {
            return;
        }
        body.carried = carried;
        let handle = body.handle;
        let Some(rb) = self.world.bodies.get_mut(handle) else { return };
        rb.set_gravity_scale(if carried { 0.0 } else { 1.0 }, true);
        // Части на шарнирах постройку не сдвинут: её ведёт только вагонетка.
        rb.set_body_type(if carried { RigidBodyType::KinematicVelocityBased } else { RigidBodyType::Dynamic }, true);
        let groups = body_groups(carried || body.no_world || body.moored);
        for c in rb.colliders().to_vec() {
            if let Some(col) = self.world.colliders.get_mut(c) {
                col.set_collision_groups(groups);
            }
        }
    }

    /// Railway transforms are prescribed by wheel positions, not force-driven.
    pub(crate) fn rail_impulse(&self, id: u64) -> DVec3 {
        self.bodies.get(&id).and_then(|b| b.track.as_ref()).map_or(DVec3::ZERO, |t| t.impulse)
    }

    pub(crate) fn finish_rail_tick(&mut self) {
        for body in self.bodies.values_mut() {
            if let Some(track) = &mut body.track {
                track.impulse = DVec3::ZERO;
            }
        }
    }

    pub(crate) fn rail_velocity(&mut self, id: u64, velocity: DVec3, angular: DVec3) {
        if let Some(track) = self.bodies.get_mut(&id).and_then(|b| b.track.as_mut()) {
            track.velocity = velocity;
            track.angular = angular;
        }
    }

    /// Both the track and collisions act *inside* the same Rapier solver. Simply
    /// projecting a freely deflected body back after impact lets a wagon slip
    /// sideways around a corner of a wall, then teleport back into that wall.
    pub(crate) fn drive_rail_body(&mut self, id:u64, lin:DVec3, ang:DVec3, axis:DVec3) {
        let Some(b) = self.bodies.get_mut(&id) else { return };
        let Some(track) = &mut b.track else { return };
        let Some(rb) = self.world.bodies.get_mut(b.handle) else { return };
        let Some(axis) = lin.try_normalize().or_else(||axis.try_normalize()) else {return};
        track.solving=true;
        let basis = DQuat::from_rotation_arc(DVec3::X, axis);
        let com = rb.center_of_mass();
        let local = Pose::from_parts(rb.local_center_of_mass(),rb.rotation().inverse()*basis);
        rb.set_body_type(RigidBodyType::Dynamic, true);
        rb.set_linvel(lin, true);
        rb.set_angvel(ang, true);
        // Straight track also prevents contact-induced roll and yaw. On a bend,
        // allow the commanded rotation and let contacts limit its actual sweep.
        let axes = if ang.length_squared() < 1e-14 {JointAxesMask::LOCKED_PRISMATIC_AXES}
                   else {JointAxesMask::LIN_Y | JointAxesMask::LIN_Z};
        let frame = Pose::from_parts(com, basis);
        if let Some((a, j)) = track.guide {
            if let Some(anchor) = self.world.bodies.get_mut(a) {
                anchor.set_position(frame, false);
            }
            if let Some(joint) = self.world.impulse_joints.get_mut(j, true) {
                joint.data.locked_axes = axes;
                joint.data.set_local_frame2(local);
            }
        } else {
            let a = self.world.insert_body(RigidBodyBuilder::fixed().pose(frame).build());
            let mut joint = GenericJoint::new(axes);
            joint.set_local_frame2(local);
            track.guide = Some((a,self.world.insert_impulse_joint(a,b.handle,joint)));
        }
    }

    pub(crate) fn park_rail_body(&mut self, id:u64) {
        if let Some(b) = self.bodies.get_mut(&id) && let Some(rb) = self.world.bodies.get_mut(b.handle) {
            if let Some(t)=b.track.as_mut() {t.solving=false;}
            // Between ticks leave active cars dynamic: toggling both ends of a
            // contact manifold to kinematic and back discards the warm start.
            rb.set_linvel(DVec3::ZERO, true);
            rb.set_angvel(DVec3::ZERO, true);
        }
    }

    /// Only parked/stalled cars for which the route supplied NO solver step are
    /// held kinematic. A stationary freely rolling car remains a contact target.
    pub(crate) fn freeze_inactive_rails(&mut self, active:&HashSet<u64>) {
        for (&id,b) in &self.bodies {
            if b.track.is_some() && !active.contains(&id)
                && let Some(rb)=self.world.bodies.get_mut(b.handle) {
                rb.set_body_type(RigidBodyType::KinematicPositionBased, true);
                rb.set_linvel(DVec3::ZERO, false);
                rb.set_angvel(DVec3::ZERO, false);
            }
        }
    }

    pub fn set_track_driven(&mut self, id:u64) {
        self.set_carried(id,true);
        if let Some(body) = self.bodies.get_mut(&id) {
            body.track.get_or_insert_with(TrackMotion::default);
        }
        if let Some(body)=self.bodies.get(&id) && let Some(rb)=self.world.bodies.get_mut(body.handle) {
            rb.set_body_type(RigidBodyType::KinematicPositionBased,true);
            rb.enable_ccd(true);
            rb.set_linear_damping(0.);
            rb.set_angular_damping(0.);
            for &handle in rb.colliders() {
                if let Some(c) = self.world.colliders.get_mut(handle) {
                    c.set_collision_groups(rail_groups());
                }
            }
        }
    }

    /// Тело — постройка механизма: не сталкивается с блоками мира (тяжесть остаётся).
    pub fn set_no_world(&mut self, id: u64, no_world: bool) {
        let Some(body) = self.bodies.get_mut(&id) else { return };
        if body.no_world == no_world {
            return;
        }
        body.no_world = no_world;
        let groups = body_groups(no_world || body.carried || body.moored);
        let Some(rb) = self.world.bodies.get_mut(body.handle) else { return };
        for c in rb.colliders().to_vec() {
            if let Some(col) = self.world.colliders.get_mut(c) {
                col.set_collision_groups(groups);
            }
        }
        rb.wake_up(true);
    }

    pub fn set_velocity(&mut self, id: u64, lin: DVec3, ang: DVec3) {
        if let Some(b) = self.bodies.get(&id) {
            if let Some(rb) = self.world.bodies.get_mut(b.handle) {
                rb.set_linvel(lin, true);
                rb.set_angvel(ang, true);
            }
        }
    }

    /// `EndSeaPhysics`: from `start` down the void holds with one gravity for each block of depth, and brakes.
    pub fn end_sea(&mut self, id: u64, dt: f64, sea: &crate::simulated::endsea::Sea) {
        let gravity = self.world.gravity;
        let Some(b) = self.bodies.get(&id).filter(|b| !b.carried && b.track.is_none()) else { return };
        let Some(rb) = self.world.bodies.get_mut(b.handle) else { return };
        let Some(depth) = sea.depth(rb.center_of_mass().y) else { return };
        if rb.is_sleeping() || !rb.is_dynamic() {
            return;
        }
        let (v, w) = (rb.linvel(), rb.angvel());
        let (lift, drag) = (-gravity * (sea.gradient.signum() * depth * dt), -v * (3.5 * sea.drag * dt));
        rb.set_linvel(v + lift + drag, true);
        rb.set_angvel(w * (1.0 - 3.0 * sea.drag * dt), true);
        let mass = rb.mass();
        if let Some(pose) = self.pose(id) {
            let show = |group, force: DVec3| PointForce { group, at: pose.com_local, force: pose.rotation.inverse() * force, brief: false };
            self.note(id, [show(ForceGroup::Levitation, lift * mass), show(ForceGroup::Drag, drag * mass)]);
        }
    }

    pub fn weightless(&mut self, id: u64, on: bool) {
        let Some(b) = self.bodies.get(&id).filter(|b| !b.carried) else { return };
        if let Some(rb) = self.world.bodies.get_mut(b.handle) {
            rb.set_gravity_scale(if on { 0.0 } else { 1.0 }, true);
        }
    }

    pub fn hold_still(&mut self, id: u64, on: bool) {
        let Some(b) = self.bodies.get(&id).filter(|b| !b.carried && b.track.is_none()) else { return };
        let Some(rb) = self.world.bodies.get_mut(b.handle) else { return };
        let goal = if on { RigidBodyType::Fixed } else { RigidBodyType::Dynamic };
        if rb.body_type() != goal {
            rb.set_linvel(DVec3::ZERO, true);
            rb.set_angvel(DVec3::ZERO, true);
            rb.set_body_type(goal, true);
        }
    }

    pub fn wake(&mut self, id: u64) {
        if let Some(b) = self.bodies.get(&id) {
            self.world.wake_up(b.handle, true);
        }
    }

    /// Мировой AABB тела: min, max.
    pub fn body_aabb(&self, id: u64) -> Option<(DVec3, DVec3)> {
        let body = self.bodies.get(&id)?;
        let rb = self.world.bodies.get(body.handle)?;
        let mut out: Option<(DVec3, DVec3)> = None;
        for ch in rb.colliders() {
            if let Some(c) = self.world.colliders.get(*ch) {
                let a = c.compute_aabb();
                out = Some(match out {
                    None => (a.mins, a.maxs),
                    Some((lo, hi)) => (lo.min(a.mins), hi.max(a.maxs)),
                });
            }
        }
        out
    }

    // ───────────────────────── мир ─────────────────────────

    /// Секции 16³, которые нужны телам (с запасом `margin` блоков). `include_sleeping` —
    /// брать ли спящие тела (их опору тоже надо проверять: сломал блок снизу — тело падает).
    pub fn needed_sections(&self, margin: f64, include_sleeping: bool) -> HashSet<IVec3> {
        let mut out = HashSet::new();
        for (id, _) in self.bodies.iter() {
            if !include_sleeping && self.is_sleeping(*id) {
                continue;
            }
            let Some((lo, hi)) = self.body_aabb(*id) else { continue };
            // Быстро летящему телу нужен мир и впереди по курсу.
            let v = self.linvel(*id) * 0.1;
            let lo = (lo.min(lo + v) - DVec3::splat(margin)) / 16.0;
            let hi = (hi.max(hi + v) + DVec3::splat(margin)) / 16.0;
            let (lo, hi) = (lo.floor().as_ivec3(), hi.floor().as_ivec3());
            // Защита от огромных/улетевших тел.
            if (hi - lo).max_element() > 8 {
                continue;
            }
            for x in lo.x..=hi.x {
                for y in lo.y..=hi.y {
                    for z in lo.z..=hi.z {
                        out.insert(IVec3::new(x, y, z));
                    }
                }
            }
        }
        // Шарики верёвок: мир вокруг них, чтобы ложились на землю и огибали блоки.
        for r in self.ropes.values() {
            for h in &r.beads {
                let Some(b) = self.world.bodies.get(*h) else { continue };
                if !include_sleeping && b.is_sleeping() {
                    continue;
                }
                let p = b.translation();
                let lo = ((p - DVec3::splat(margin)) / 16.0).floor().as_ivec3();
                let hi = ((p + DVec3::splat(margin)) / 16.0).floor().as_ivec3();
                for x in lo.x..=hi.x {
                    for y in lo.y..=hi.y {
                        for z in lo.z..=hi.z {
                            out.insert(IVec3::new(x, y, z));
                        }
                    }
                }
            }
        }
        out
    }

    /// Сколько верёвок в сцене.
    pub fn rope_count(&self) -> usize {
        self.ropes.len()
    }

    pub fn has_section(&self, key: IVec3) -> bool {
        self.sections.contains_key(&key)
    }

    /// Отметить секцию нужной на этом тике (чтобы её не выгрузили).
    pub fn touch_section(&mut self, key: IVec3) {
        let tick = self.tick;
        if let Some(s) = self.sections.get_mut(&key) {
            s.last_needed = tick;
        }
    }

    /// Загрузить/обновить секцию мира по списку коллизионных коробок в мировых координатах.
    /// Возвращает true, если форма секции изменилась (тогда соседние тела будятся).
    pub fn set_section(&mut self, key: IVec3, world_boxes: &[Box6]) -> bool {
        self.set_section_with(key, world_boxes, &HashMap::new())
    }

    /// То же, с трением и упругостью блоков мира (`cells`: клетка → (множитель трения,
    /// упругость); нет клетки — обычный блок): лёд в мире скользкий и для тел, как в Sable.
    pub fn set_section_with(&mut self, key: IVec3, world_boxes: &[Box6], cells: &HashMap<IVec3, (f64, f64)>) -> bool {
        let base = key * 16;
        let base_f = base.as_dvec3();
        // Оставить только коробки блоков этой секции (соседние секции загрузят свои).
        let mut boxes: Vec<Box6> = world_boxes
            .iter()
            .copied()
            .filter(|b| {
                let cell = DVec3::new(b[0], b[1], b[2]).floor().as_ivec3();
                let block = cell - base;
                block.min_element() >= 0 && block.max_element() < 16 && !self.ignore_cells.contains(&cell)
            })
            .collect();
        boxes.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for b in &boxes {
            for v in b {
                ((v * 4096.0).round() as i64).hash(&mut h);
            }
        }
        let mut special: Vec<(&IVec3, &(f64, f64))> = cells.iter().collect();
        special.sort_by_key(|(c, _)| (c.x, c.y, c.z));
        for (c, (f, r)) in special {
            (c.x, c.y, c.z, f.to_bits(), r.to_bits()).hash(&mut h);
        }
        let hash = h.finish();
        let tick = self.tick;
        if let Some(s) = self.sections.get_mut(&key) {
            s.last_needed = tick;
            if s.hash == hash {
                return false;
            }
        }
        let had = self.sections.contains_key(&key);
        self.drop_section(key);

        let props = |cell: IVec3| cells.get(&cell).copied().unwrap_or((1.0, 0.0));
        let mut voxels: HashMap<(u64, u64), Vec<I64Vec3>> = HashMap::new();
        let mut partial = Vec::new();
        for b in boxes {
            let block = DVec3::new(b[0], b[1], b[2]).floor();
            let rel = [
                b[0] - block.x,
                b[1] - block.y,
                b[2] - block.z,
                b[3] - block.x,
                b[4] - block.y,
                b[5] - block.z,
            ];
            if is_unit_box(&rel) {
                let l = block.as_ivec3() - base;
                let (f, r) = props(block.as_ivec3());
                voxels.entry((f.to_bits(), r.to_bits())).or_default().push(I64Vec3::new(l.x as i64, l.y as i64, l.z as i64));
            } else {
                partial.push(b);
            }
        }
        let mut colliders = Vec::new();
        for ((f, r), cells) in voxels {
            let (f, r) = (f64::from_bits(f), f64::from_bits(r));
            let c = ColliderBuilder::voxels(DVec3::ONE, &cells)
                .translation(base_f)
                .friction(contact_friction(f))
                .friction_combine_rule(CoefficientCombineRule::Multiply)
                .restitution(r)
                .restitution_combine_rule(CoefficientCombineRule::Max)
                .collision_groups(world_groups())
                .build();
            colliders.push(self.world.colliders.insert(c));
        }
        for b in partial {
            let half = DVec3::new(b[3] - b[0], b[4] - b[1], b[5] - b[2]) * 0.5;
            if half.min_element() <= 1e-4 {
                continue;
            }
            let center = DVec3::new(b[0], b[1], b[2]) + half;
            let (f, r) = props(DVec3::new(b[0], b[1], b[2]).floor().as_ivec3());
            let c = ColliderBuilder::cuboid(half.x, half.y, half.z)
                .translation(center)
                .friction(contact_friction(f))
                .friction_combine_rule(CoefficientCombineRule::Multiply)
                .restitution(r)
                .restitution_combine_rule(CoefficientCombineRule::Max)
                .collision_groups(world_groups())
                .build();
            colliders.push(self.world.colliders.insert(c));
        }
        self.sections.insert(key, Section { colliders, hash, last_needed: tick });
        if had {
            self.wake_bodies_near(key);
        }
        had
    }

    fn drop_section(&mut self, key: IVec3) {
        if let Some(s) = self.sections.remove(&key) {
            for c in s.colliders {
                self.world.colliders.remove(
                    c,
                    &mut self.world.islands,
                    &mut self.world.bodies,
                    &mut self.world.soft_bodies,
                    true,
                );
            }
        }
    }

    fn wake_bodies_near(&mut self, key: IVec3) {
        let lo = (key * 16).as_dvec3() - DVec3::splat(1.0);
        let hi = lo + DVec3::splat(18.0);
        let ids: Vec<u64> = self.bodies.keys().copied().collect();
        for id in ids {
            if let Some((a, b)) = self.body_aabb(id) {
                if a.x <= hi.x && b.x >= lo.x && a.y <= hi.y && b.y >= lo.y && a.z <= hi.z && b.z >= lo.z
                {
                    self.wake(id);
                }
            }
        }
        // Верёвки рядом (Sable `wakeUp`): спящая верёвка не висит в воздухе над сломанным блоком.
        let keys: Vec<u64> = self
            .ropes
            .iter()
            .filter(|(_, r)| {
                r.beads.iter().any(|h| {
                    self.world.bodies.get(*h).is_some_and(|b| {
                        let p = b.translation();
                        p.cmpge(lo).all() && p.cmple(hi).all()
                    })
                })
            })
            .map(|(k, _)| *k)
            .collect();
        for k in keys {
            self.wake_rope(k);
        }
    }

    /// Выгрузить секции, не нужные `idle_ticks` тиков.
    pub fn evict_sections(&mut self, idle_ticks: u64) {
        let tick = self.tick;
        let old: Vec<IVec3> = self
            .sections
            .iter()
            .filter(|(_, s)| tick.saturating_sub(s.last_needed) > idle_ticks)
            .map(|(k, _)| *k)
            .collect();
        for k in old {
            self.drop_section(k);
        }
    }

    // ───────────────────────── жидкости ─────────────────────────

    /// Вода и лава вокруг тела `id` за один тик `dt`: каждая восьмая часть каждого блока,
    /// оказавшаяся в жидкости, выталкивается вверх весом вытесненной жидкости (Архимед:
    /// ρ·V·g) и тормозится о неё (сопротивление относительно течения). Тело легче
    /// жидкости всплывает и качается на ней, тяжёлое тонет медленнее, чем падает в воздухе.
    /// `fluid(p)` — жидкость в мировой точке `p`, None — воздух. Возвращает true, если
    /// хоть что-то тела было в жидкости.
    /// `fluid(p)` — жидкость в точке и высота её поверхности над этой точкой (мир).
    pub fn apply_fluids(&mut self, id: u64, dt: f64, mut fluid: impl FnMut(DVec3) -> Option<(Fluid, f64)>) -> bool {
        let Some(pose) = self.pose(id) else { return false };
        let Some(body) = self.bodies.get(&id) else { return false };
        let Some(rb) = self.world.bodies.get(body.handle) else { return false };
        let mass = rb.mass().max(1e-6);
        let g = self.gravity();
        // Подточки клетки: центры её восьмушек.
        const SUB: [f64; 2] = [0.25, 0.75];
        let mut pushes: Vec<(DVec3, DVec3, DVec3)> = Vec::new(); // точка, подъём, торможение
        let mut drag_sum = 0.0;
        for spec in body.specs.values() {
            // Плавучесть — по объёму блока Sable (`sable:volume`), а не по его коллизии.
            let part = spec.material.volume / 8.0;
            for x in SUB {
                for y in SUB {
                    for z in SUB {
                        let q = pose.to_world(spec.local.as_dvec3() + DVec3::new(x, y, z));
                        // Погружённая доля восьмушки — по поверхности жидкости, а не «вся или
                        // ничего»: иначе сила скачет, и плот качается на воде без конца.
                        let bottom = q.y - 0.25;
                        let Some((f, surface)) = fluid(DVec3::new(q.x, bottom, q.z)) else { continue };
                        let wet = ((surface - bottom) / 0.5).clamp(0.0, 1.0);
                        if wet <= 0.0 {
                            continue;
                        }
                        let part = part * wet;
                        let lift = DVec3::Y * (f.density * part * g * dt);
                        let v = rb.linvel() + rb.angvel().cross(q - rb.center_of_mass()) - f.flow;
                        let k = f.density * part * f.drag * dt;
                        drag_sum += k;
                        pushes.push((q, lift, -v * k));
                    }
                }
            }
        }
        if pushes.is_empty() {
            return false;
        }
        // Сопротивление не должно разворачивать скорость за один тик (лава вязкая, а
        // тело лёгкое): не больше 60 % скорости тела за тик.
        let scale = if drag_sum / mass > 0.6 { 0.6 * mass / drag_sum } else { 1.0 };
        let handle = body.handle;
        if let Some(rb) = self.world.bodies.get_mut(handle) {
            for (q, lift, drag) in pushes {
                rb.apply_impulse_at_point(lift + drag * scale, q, true);
            }
        }
        true
    }

    /// Парящие блоки тела (`cells` — материал и его клетки) за подшаг `dt`.
    pub fn apply_levitation(&mut self, id: u64, dt: f64, cells: &[(crate::levitation::Floating, Vec<IVec3>)], pressure: impl Fn(DVec3) -> f64) {
        use crate::levitation::{Body, Cluster, forces};
        // Что держится на шарнирах этого тела, висит на его же блоках.
        let hung: f64 = self.hinges.values().filter(|h| h.parent == Some(id)).map(|h| self.mass(h.child)).sum();
        let gravity = self.world.gravity;
        let (Some(pose), Some(b)) = (self.pose(id), self.bodies.get(&id)) else { return };
        if b.carried || b.track.is_some() {
            return;
        }
        let Some(rb) = self.world.bodies.get_mut(b.handle) else { return };
        let com = rb.center_of_mass();
        let clusters: Vec<Cluster> = cells
            .iter()
            .filter_map(|(m, cells)| {
                let points: Vec<DVec3> = cells.iter().map(|c| pose.to_world(c.as_dvec3() + 0.5) - com).collect();
                Cluster::new(*m, &points, |p| pressure(com + p))
            })
            .collect();
        let inertia = rb.mass_properties().effective_world_inv_inertia;
        let body = Body {
            velocity: rb.linvel(),
            angular: rb.angvel(),
            mass: (rb.mass() + hung) / SABLE_MASS,
            inverse_inertia: DMat3::from_cols(inertia * DVec3::X, inertia * DVec3::Y, inertia * DVec3::Z) * SABLE_MASS,
            gravity,
        };
        let (force, torque) = forces(&clusters, &body);
        if self.forces.contains_key(&id) {
            // One arrow for each material, against gravity; only the last part of the tick counts.
            let all = self.forces.entry(id).or_default();
            all.retain(|f| !f.brief);
            for (middle, lift, drag) in clusters.iter().map(|c| c.shown(&body)) {
                for (group, force) in [(ForceGroup::Levitation, gravity * -lift), (ForceGroup::Drag, drag)] {
                    all.push(PointForce { group, at: pose.to_local(middle + com), force: pose.rotation.inverse() * force, brief: true });
                }
            }
        }
        rb.apply_impulse(force * dt * SABLE_MASS, false);
        rb.apply_torque_impulse(torque * dt * SABLE_MASS, false);
    }

    // ───────────────────────── шарниры ─────────────────────────

    /// Соединить тело `child` шарниром с телом `parent` вокруг оси `axis`, одинаковой в
    /// сетках обоих тел (у мира — мировая ось). Точка шарнира: `p1` — в сетке родителя (у
    /// мира — мировая точка), `p2` — в сетке `child`. Тела в паре не сталкиваются. Старый
    /// шарнир с тем же ключом убирается.
    pub fn add_hinge(&mut self, key: u64, parent: Option<u64>, child: u64, p1: DVec3, p2: DVec3, axis: DVec3) -> bool {
        self.add_joint(key, parent, child, p1, p2, axis, None)
    }

    /// Ползун: тело `child` едет вдоль оси `axis` относительно `parent` (None — мира), от
    /// положения, где его точка `p2` совпадает с точкой `p1` родителя, в пределах `limits`
    /// (блоки вдоль оси). Без поворота.
    pub fn add_slider(&mut self, key: u64, parent: Option<u64>, child: u64, p1: DVec3, p2: DVec3, axis: DVec3, limits: [f64; 2]) -> bool {
        self.add_joint(key, parent, child, p1, p2, axis, Some(limits))
    }

    #[allow(clippy::too_many_arguments)]
    fn add_joint(&mut self, key: u64, parent: Option<u64>, child: u64, p1: DVec3, p2: DVec3, axis: DVec3, slider: Option<[f64; 2]>) -> bool {
        self.remove_hinge(key);
        let Some(cb) = self.bodies.get(&child).map(|b| b.handle) else { return false };
        let (h1, l1, anchor) = match parent {
            Some(p) => {
                let Some(b) = self.bodies.get(&p) else { return false };
                (b.handle, p1, None)
            }
            None => {
                let rb = RigidBodyBuilder::fixed().pose(Pose::from_parts(p1, DQuat::IDENTITY)).build();
                let h = self.world.insert_body(rb);
                (h, DVec3::ZERO, Some(h))
            }
        };
        let axis = axis.normalize_or_zero();
        if axis == DVec3::ZERO {
            if let Some(a) = anchor {
                self.world.remove_body_with_colliders(a, true);
            }
            return false;
        }
        let jh = match slider {
            None => {
                let joint = RevoluteJointBuilder::new(axis)
                    .local_anchor1(l1)
                    .local_anchor2(p2)
                    .contacts_enabled(false)
                    .motor_model(MotorModel::AccelerationBased)
                    .motor_velocity(0.0, HINGE_DAMPING)
                    .build();
                self.world.insert_impulse_joint(h1, cb, joint)
            }
            Some(limits) => {
                let joint = PrismaticJointBuilder::new(axis)
                    .local_anchor1(l1)
                    .local_anchor2(p2)
                    .limits(limits)
                    .contacts_enabled(false)
                    .motor_model(MotorModel::AccelerationBased)
                    .motor_velocity(0.0, HINGE_DAMPING)
                    .build();
                self.world.insert_impulse_joint(h1, cb, joint)
            }
        };
        self.hinges.insert(key, Hinge { joint: jh, anchor, parent, child, axis, slider: slider.is_some(), weld: false, apart: false, p1, p2, tilt: DQuat::IDENTITY, fixed: None });
        self.wake(child);
        true
    }

    /// Жёстко сцепить на один шаг: точка `p2` тела `child` — в точке `p1` тела `parent` (None — мира),
    /// поворот `child` относительно `parent` — `turn`. Сцепленные тела друг с другом не сталкиваются, а
    /// сцепленное с миром — с его блоками. Пока зовут каждый тик, сустав один и тот же: заданный
    /// каждый тик заново спорил бы с касаниями и силами, и тело раскачивалось бы. Мягкость — как у
    /// суставов Sable (`addFixedConstraint`).
    pub fn hold(&mut self, parent: Option<u64>, child: u64, p1: DVec3, p2: DVec3, turn: DQuat) -> bool {
        let Some(own) = self.bodies.get(&child).map(|b| b.handle) else { return false };
        let key = (child, (p2 * 4096.0).round().to_array().map(|v| v as i64), parent);
        let place = Pose::from_parts(p1, turn);
        if let Some(h) = self.holds.get_mut(&key) {
            h.fresh = true;
            // Стоящую сцепку не будить.
            if h.p1.distance_squared(p1) > 1e-16 || h.turn.dot(turn).abs() < 1.0 - 1e-15 {
                (h.p1, h.turn) = (p1, turn);
                if let Some(j) = self.world.impulse_joints.get_mut(h.joint, true) {
                    j.data.local_frame1 = place;
                }
            }
            return true;
        }
        let (home, anchor) = match parent {
            Some(p) => {
                let Some(b) = self.bodies.get(&p) else { return false };
                (b.handle, None)
            }
            None => {
                let h = self.world.insert_body(RigidBodyBuilder::fixed().build());
                (h, Some(h))
            }
        };
        let mut joint = GenericJointBuilder::new(JointAxesMask::LOCKED_FIXED_AXES).contacts_enabled(false).softness(Self::rope_softness()).build();
        joint.local_frame1 = place;
        joint.local_frame2 = Pose::from_parts(p2, DQuat::IDENTITY);
        let joint = self.world.insert_impulse_joint(home, own, joint);
        self.holds.insert(key, Hold { joint, anchor, p1, turn, fresh: true });
        if parent.is_none() {
            self.set_moored(child, true);
        }
        self.wake(child);
        true
    }

    fn drop_hold(&mut self, key: HoldKey) {
        let Some(h) = self.holds.remove(&key) else { return };
        self.world.remove_impulse_joint(h.joint);
        if let Some(a) = h.anchor {
            self.world.remove_body_with_colliders(a, true);
            if !self.holds.keys().any(|k| k.0 == key.0 && k.2.is_none()) {
                self.set_moored(key.0, false);
            }
        }
        self.wake(key.0);
        if let Some(p) = key.2 {
            self.wake(p);
        }
    }

    fn set_moored(&mut self, id: u64, moored: bool) {
        let Some(body) = self.bodies.get_mut(&id).filter(|b| b.moored != moored) else { return };
        body.moored = moored;
        let groups = body.groups();
        let Some(rb) = self.world.bodies.get(body.handle) else { return };
        for c in rb.colliders().to_vec() {
            // Проходимые клетки (`pass_through`) такими и остаются.
            if let Some(col) = self.world.colliders.get_mut(c).filter(|c| c.collision_groups() != InteractionGroups::none()) {
                col.set_collision_groups(groups);
            }
        }
    }

    /// Сводить два тела один шаг: за `dt` точка `p2` тела `child` приходит в точку `p1` тела `parent`,
    /// а поворот `child` относительно `parent` становится `turn`. Скорость делится по массам, поэтому
    /// общий импульс пары не меняется; друг с другом тела в это время не сталкиваются.
    pub fn pull(&mut self, parent: u64, child: u64, p1: DVec3, p2: DVec3, turn: DQuat, dt: f64) -> bool {
        let (Some(p), Some(c)) = (self.pose(parent), self.pose(child)) else { return false };
        let (Some(a), Some(b)) = (self.bodies.get(&parent).map(|b| b.handle), self.bodies.get(&child).map(|b| b.handle)) else { return false };
        let com = c.com_world();
        let rotation = p.rotation * turn;
        let goal = p.to_world(p1) + rotation * (c.com_local - p2);
        let mut spin = rotation * c.rotation.inverse();
        if spin.w < 0.0 {
            spin = -spin;
        }
        // Поворот делится по моментам инерции, сдвиг — по массам: лёгкое тело идёт к тяжёлому.
        let turning = spin.to_scaled_axis() / dt;
        let (wp, wc) = (self.angvel(parent), self.angvel(child));
        let axis = if turning.length() > 1e-6 { turning } else { wc - wp };
        let axis = axis.try_normalize().unwrap_or(DVec3::Y);
        let (ip, ic) = (1.0 / self.inverse_inertia(parent, axis).max(1e-9), 1.0 / self.inverse_inertia(child, axis).max(1e-9));
        let ang = (wp * ip + wc * ic - turning * ic) / (ip + ic);
        let (mp, mc) = (self.mass(parent), self.mass(child));
        let all = (mp + mc).max(1e-9);
        let own = p.com_world();
        let apart = ang.cross(com - own) + (goal - com) / dt;
        let total = self.point_velocity(parent, own) * mp + self.point_velocity(child, com) * mc;
        let vel = (total - apart * mc) / all;
        self.set_velocity(parent, vel, ang);
        self.set_velocity(child, vel + apart, ang + turning);
        let joint = GenericJointBuilder::new(JointAxesMask::empty()).contacts_enabled(false).build();
        let joint = self.world.insert_impulse_joint(a, b, joint);
        self.pulls.push(joint);
        true
    }

    /// Жёсткая связь: точка `p2` тела `child` — в точке `p1` тела `parent` (None — мира), поворот `child`
    /// относительно него — `turn`. Старая связь с тем же ключом заменяется.
    pub fn weld(&mut self, key: u64, parent: Option<u64>, child: u64, p1: DVec3, p2: DVec3, turn: DQuat) -> bool {
        self.remove_hinge(key);
        let Some(cb) = self.bodies.get(&child).map(|b| b.handle) else { return false };
        let (h1, l1, anchor) = match parent {
            Some(p) => {
                let Some(b) = self.bodies.get(&p) else { return false };
                (b.handle, p1, None)
            }
            None => {
                let h = self.world.insert_body(RigidBodyBuilder::fixed().pose(Pose::from_parts(p1, DQuat::IDENTITY)).build());
                (h, DVec3::ZERO, Some(h))
            }
        };
        let joint = FixedJointBuilder::new().local_frame1(Pose::from_parts(l1, turn)).local_frame2(Pose::from_parts(p2, DQuat::IDENTITY)).contacts_enabled(false).build();
        let joint = self.world.insert_impulse_joint(h1, cb, joint);
        self.hinges.insert(key, Hinge { joint, anchor, parent, child, axis: DVec3::Y, slider: false, weld: true, apart: false, p1, p2, tilt: DQuat::IDENTITY, fixed: None });
        self.wake(child);
        if let Some(p) = parent {
            self.wake(p);
        }
        true
    }

    /// Шарнир с ключом жив (оба тела на месте)?
    pub fn hinge_alive(&self, key: u64) -> bool {
        self.hinges.get(&key).is_some_and(|h| self.bodies.contains_key(&h.child) && h.parent.is_none_or(|p| self.bodies.contains_key(&p)))
    }

    /// Ползун ли это, а не шарнир.
    pub fn slider(&self, key: u64) -> bool {
        self.hinges.get(&key).is_some_and(|h| h.slider)
    }

    /// Тело, которое вращает шарнир.
    pub fn hinge_child(&self, key: u64) -> Option<u64> {
        self.hinges.get(&key).map(|h| h.child)
    }

    /// Тело, которое несёт шарнир (None — мир).
    pub fn hinge_parent(&self, key: u64) -> Option<u64> {
        self.hinges.get(&key).and_then(|h| h.parent)
    }

    /// Walk up carried bearing/slider hinges to the root parent structure that carries `id`.
    pub fn root_carrier(&self, mut id: u64) -> u64 {
        for _ in 0..16 {
            let Some(parent) = self.hinges.values().find_map(|h| (!h.weld && !h.apart && h.child == id).then_some(h.parent?)) else {
                break;
            };
            id = parent;
        }
        id
    }

    pub fn remove_hinge(&mut self, key: u64) {
        let Some(h) = self.hinges.remove(&key) else { return };
        self.world.remove_impulse_joint(h.joint);
        if let Some(a) = h.anchor {
            self.world.remove_body_with_colliders(a, true);
        }
    }

    /// Скорость мотора шарнира, рад/с.
    pub fn set_hinge_speed(&mut self, key: u64, w: f64) {
        let Some(h) = self.hinges.get_mut(&key) else { return };
        h.fixed = None;
        let child = h.child;
        let axis = if h.slider { JointAxis::LinX } else { JointAxis::AngX };
        if let Some(j) = self.world.impulse_joints.get_mut(h.joint, true) {
            j.data.set_motor_velocity(axis, w, HINGE_DAMPING);
        }
        if w != 0.0 {
            self.wake(child);
        }
    }

    /// Lock a rotational bearing to an exact shaft-driven angle transition `from -> to` (radians)
    /// over the current tick at angular velocity `w` (rad/s). Disables the soft Rapier motor so
    /// wind and plane maneuvers cannot drift the part or inject motor-kickback jitter into the carrier.
    pub fn set_hinge_fixed(&mut self, key: u64, from: f64, to: f64, w: f64) {
        let Some(h) = self.hinges.get_mut(&key).filter(|h| !h.slider && !h.weld) else { return };
        h.fixed = Some((from, to, w));
        let child = h.child;
        if let Some(j) = self.world.impulse_joints.get_mut(h.joint, w != 0.0) {
            j.data.set_motor_velocity(JointAxis::AngX, 0.0, 0.0);
        }
        if w != 0.0 {
            self.wake(child);
        }
    }

    /// Мотор шарнира держит угол `angle` (рад), который меняется со скоростью `w`. Пружина и
    /// вязкость — на единицу момента инерции.
    pub fn set_hinge_servo(&mut self, key: u64, angle: f64, w: f64, stiffness: f64, damping: f64) {
        let Some(h) = self.hinges.get_mut(&key).filter(|h| !h.slider) else { return };
        h.fixed = None;
        let child = h.child;
        if let Some(j) = self.world.impulse_joints.get_mut(h.joint, w != 0.0) {
            j.data.set_motor_model(JointAxis::AngX, MotorModel::AccelerationBased);
            j.data.set_motor(JointAxis::AngX, angle, w, stiffness, damping);
        }
        if w != 0.0 {
            self.wake(child);
        }
    }

    /// Мотор шарнира только тормозит: `friction` — кпг·м²/с.
    pub fn set_hinge_friction(&mut self, key: u64, friction: f64) {
        let Some(h) = self.hinges.get_mut(&key).filter(|h| !h.slider) else { return };
        h.fixed = None;
        let (child, parent) = (h.child, h.parent);
        let Some(j) = self.world.impulse_joints.get_mut(h.joint, false) else { return };
        // Уснувшее, пока его держали, само не упадёт.
        let held = j.data.motor(JointAxis::AngX).is_some_and(|m| m.stiffness != 0.0);
        j.data.set_motor_model(JointAxis::AngX, MotorModel::ForceBased);
        j.data.set_motor(JointAxis::AngX, 0.0, 0.0, 0.0, friction * SABLE_MASS);
        if held {
            self.wake(child);
            if let Some(p) = parent {
                self.wake(p);
            }
        }
    }

    /// Угол поворота тела шарнира от положения сборки (рад, со знаком вокруг оси).
    pub fn hinge_angle(&self, key: u64) -> Option<f64> {
        let h = self.hinges.get(&key)?;
        let rp = match h.parent {
            Some(p) => self.pose(p)?.rotation,
            None => DQuat::IDENTITY,
        };
        Some(rel_angle(rp * h.tilt, self.pose(h.child)?.rotation, h.axis))
    }

    /// Наклонить ось шарнира: `tilt` поворачивает её в сетке родителя.
    pub fn tilt_hinge(&mut self, key: u64, tilt: DQuat) {
        let Some(h) = self.hinges.get_mut(&key).filter(|h| !h.slider) else { return };
        let tilt = tilt.normalize();
        if !tilt.is_finite() || h.tilt.dot(tilt).abs() > 1.0 - 1e-12 {
            return;
        }
        let change = tilt * h.tilt.inverse();
        h.tilt = tilt;
        let child = h.child;
        if let Some(j) = self.world.impulse_joints.get_mut(h.joint, true) {
            j.data.local_frame1.rotation = change * j.data.local_frame1.rotation;
        }
        self.wake(child);
    }

    /// The solver leaves a small gap between a part and its bearing, which grows with speed and turning.
    /// Puts each part back on the axis of its bearing, with the speed of that place; its own turn about
    /// the axis stays. Only for parts lighter than what carries them.
    fn seat_hinges(&mut self, frac: f64) {
        let mut list: Vec<(u64, u64, DVec3, DVec3, DVec3, DQuat, Option<(f64, f64, f64)>)> = self
            .hinges
            .values()
            .filter(|h| !h.slider && !h.weld)
            .filter_map(|h| Some((h.parent?, h.child, h.p1, h.p2, h.axis, h.tilt, h.fixed)))
            .collect();
        // A part on a part: first the one that carries.
        let up: HashMap<u64, u64> = list.iter().map(|l| (l.1, l.0)).collect();
        let depth = |mut id: u64| {
            let mut n = 0;
            while let Some(p) = up.get(&id).filter(|_| n < 16) {
                (id, n) = (*p, n + 1);
            }
            n
        };
        list.sort_by_key(|l| (depth(l.1), l.1));
        for (parent, child, p1, p2, axis, tilt, fixed) in list {
            let (Some(p), Some(c)) = (self.pose(parent), self.pose(child)) else { continue };
            if (fixed.is_none() && self.is_sleeping(child)) || self.mass(child) > self.mass(parent) {
                continue;
            }
            let base = p.rotation * tilt;
            let (angle, spin) = match fixed {
                Some((from, to, w)) => {
                    let delta = (to - from + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
                    (from + delta * frac, Some(w))
                }
                None => (rel_angle(base, c.rotation, axis), None),
            };
            let turn = base * DQuat::from_axis_angle(axis, angle);
            let at = p.to_world(p1);
            let com = at + turn * (c.com_local - p2);
            let along = base * axis;
            let (wp, wc) = (self.angvel(parent), self.angvel(child));
            let ang = match spin {
                Some(w) => wp + along * w,
                None => wp + along * (wc - wp).dot(along),
            };
            let vel = self.point_velocity(parent, at) + ang.cross(com - at);
            let Some(rb) = self.bodies.get(&child).map(|b| b.handle).and_then(|h| self.world.bodies.get_mut(h)) else { continue };
            // The origin of the body from the wanted centre of mass.
            let origin = com - turn * rb.local_center_of_mass();
            rb.set_position(Pose::from_parts(origin, turn), false);
            rb.set_linvel(vel, false);
            rb.set_angvel(ang, false);
        }
    }

    /// Насколько ползун уехал от положения сборки (блоки вдоль оси).
    /// Мировое направление, в котором растёт `slider_offset`.
    pub fn slider_axis(&self, key: u64) -> Option<DVec3> {
        let h = self.hinges.get(&key)?;
        Some(match h.parent {
            Some(p) => self.pose(p)?.rotation * h.axis,
            None => h.axis,
        })
    }

    pub fn slider_offset(&self, key: u64) -> Option<f64> {
        let h = self.hinges.get(&key)?;
        let child = self.pose(h.child)?.to_world(h.p2);
        let (at, axis) = match h.parent {
            Some(p) => {
                let pp = self.pose(p)?;
                (pp.to_world(h.p1), pp.rotation * h.axis)
            }
            None => (h.p1, h.axis),
        };
        Some((child - at).dot(axis))
    }

    // ───────────────────────── верёвки ─────────────────────────

    /// Натянуть верёвку длиной `length` между точкой `pa` тела `a` и точкой `pb` тела `b`
    /// (точки — в сетках тел; None — мир, точка мировая). Старая верёвка с тем же ключом
    /// убирается. Точки ложатся по прямой между концами.
    pub fn add_rope(&mut self, key: u64, a: Option<u64>, pa: DVec3, b: Option<u64>, pb: DVec3, length: f64) -> bool {
        self.add_rope_along(key, a, pa, b, pb, length, &[])
    }

    /// То же, но точки сразу ставятся по ломаной `path` (мировые точки от `a` к `b`, например
    /// сохранённая форма верёвки): верёвка после загрузки не падает заново.
    #[allow(clippy::too_many_arguments)]
    pub fn add_rope_along(&mut self, key: u64, a: Option<u64>, pa: DVec3, b: Option<u64>, pb: DVec3, length: f64, path: &[DVec3]) -> bool {
        self.remove_rope(key);
        let mut anchors = Vec::new();
        let mut end = |scene: &mut Self, id: Option<u64>, p: DVec3| -> Option<(RigidBodyHandle, DVec3)> {
            match id {
                Some(id) => scene.bodies.get(&id).map(|x| (x.handle, p)),
                None => {
                    let rb = RigidBodyBuilder::fixed().pose(Pose::from_parts(p, DQuat::IDENTITY)).build();
                    let h = scene.world.insert_body(rb);
                    anchors.push(h);
                    Some((h, DVec3::ZERO))
                }
            }
        };
        let ea = end(self, a, pa);
        let eb = end(self, b, pb);
        let (Some((ha, la)), Some((hb, lb))) = (ea, eb) else {
            for h in anchors {
                self.world.remove_body_with_colliders(h, true);
            }
            return false;
        };
        let length = length.max(0.05);
        let joint = ((a.is_some() || b.is_some()) && a != b).then(|| {
            let j = RopeJointBuilder::new(length).local_anchor1(la).local_anchor2(lb).contacts_enabled(true).build();
            self.world.insert_impulse_joint(ha, hb, j)
        });
        let mut rope = Rope { joint, anchors, a, b, ha, la, hb, lb, beads: Vec::new(), links: Vec::new(), length };
        let (wa, wb) = (self.handle_point(ha, la), self.handle_point(hb, lb));
        let links = Self::link_count(length);
        // Точки — по ломаной (если её длина подходит), иначе по прямой. Первое звено у `a` —
        // остаток длины, остальные — по `ROPE_SEG`.
        let mut line = vec![wa];
        line.extend_from_slice(path);
        line.push(wb);
        let path_ok = path.len() >= 1 && line.windows(2).all(|w| w[0].is_finite() && w[1].is_finite());
        let total = if path_ok { line.windows(2).map(|w| w[0].distance(w[1])).sum::<f64>() } else { 0.0 };
        let first = (length - (links - 1) as f64 * ROPE_SEG).max(0.0);
        for i in 1..links {
            let p = if path_ok && total > 1e-6 {
                // Та же доля пути, что у точки в верёвке.
                let along = (first + (i - 1) as f64 * ROPE_SEG) / length;
                point_along(&line, along * total)
            } else {
                wa.lerp(wb, i as f64 / links as f64)
            };
            let h = self.new_bead(p, DVec3::ZERO);
            rope.beads.push(h);
        }
        self.relink(&mut rope);
        self.ropes.insert(key, rope);
        for id in [a, b].into_iter().flatten() {
            self.wake(id);
        }
        true
    }

    fn link_count(length: f64) -> usize {
        ((length / ROPE_SEG).ceil() as usize).clamp(1, 400)
    }

    fn handle_point(&self, h: RigidBodyHandle, local: DVec3) -> DVec3 {
        self.world.bodies.get(h).map_or(local, |b| b.position() * local)
    }

    /// Скорость точки `local` тела `h` (мир).
    fn handle_velocity(&self, h: RigidBodyHandle, local: DVec3) -> DVec3 {
        self.world.bodies.get(h).map_or(DVec3::ZERO, |b| b.velocity_at_point(b.position() * local))
    }

    fn new_bead(&mut self, p: DVec3, v: DVec3) -> RigidBodyHandle {
        let rb = RigidBodyBuilder::dynamic()
            .pose(Pose::from_parts(p, DQuat::IDENTITY))
            .linvel(v)
            .linear_damping(ROPE_DRAG)
            .angular_damping(ROPE_DRAG)
            .lock_rotations()
            .ccd_enabled(false)
            .user_data(u128::MAX)
            .build();
        let h = self.world.insert_body(rb);
        let c = ColliderBuilder::cuboid(ROPE_RADIUS, ROPE_RADIUS, ROPE_RADIUS)
            .mass(ROPE_MASS)
            .friction(ROPE_FRICTION)
            .friction_combine_rule(CoefficientCombineRule::Min)
            .active_hooks(ActiveHooks::MODIFY_SOLVER_CONTACTS | ActiveHooks::FILTER_CONTACT_PAIRS)
            .restitution(0.0)
            .collision_groups(rope_groups())
            .user_data(u128::MAX)
            .build();
        self.world.insert_collider(c, Some(h));
        h
    }

    fn rope_softness() -> SpringCoefficients<f64> {
        SpringCoefficients::new(ROPE_JOINT_HZ, ROPE_JOINT_DAMPING)
    }

    /// Звено между телами `h1` (точка `l1`) и `h2` (`l2`) длиной не больше `max` — как в
    /// Sable: мягкий верёвочный шарнир с пружиной к длине звена и демпфер относительной
    /// скорости концов звена.
    fn link(&mut self, h1: RigidBodyHandle, l1: DVec3, h2: RigidBodyHandle, l2: DVec3, max: f64) -> (ImpulseJointHandle, ImpulseJointHandle) {
        let max = max.max(1e-3);
        let mut j = RopeJointBuilder::new(max).local_anchor1(l1).local_anchor2(l2).contacts_enabled(false).softness(Self::rope_softness()).build();
        j.set_motor_position(max, ROPE_MIN_STIFFNESS, ROPE_MIN_DAMPING);
        let rope = self.world.insert_impulse_joint(h1, h2, j);
        let mut d = GenericJointBuilder::new(JointAxesMask::empty())
            .local_anchor1(l1)
            .local_anchor2(l2)
            .contacts_enabled(false)
            .softness(Self::rope_softness())
            .build();
        for axis in [JointAxis::LinX, JointAxis::LinY, JointAxis::LinZ] {
            d.set_motor_velocity(axis, 0.0, ROPE_LINK_DAMPING);
        }
        let damp = self.world.insert_impulse_joint(h1, h2, d);
        (rope, damp)
    }

    fn unlink(&mut self, l: (ImpulseJointHandle, ImpulseJointHandle)) {
        self.world.remove_impulse_joint(l.0);
        self.world.remove_impulse_joint(l.1);
    }

    /// Длина первого звена верёвки (у `a`): остаток длины после целых звеньев.
    fn first_len(r: &Rope) -> f64 {
        (r.length - r.beads.len() as f64 * ROPE_SEG).max(0.0)
    }

    /// Новая длина звена у готового шарнира (лебёдка тянет первое звено).
    fn set_link_len(&mut self, l: (ImpulseJointHandle, ImpulseJointHandle), max: f64) {
        let max = max.max(1e-3);
        if let Some(j) = self.world.impulse_joints.get_mut(l.0, true)
            && let Some(rope) = j.data.as_rope_mut()
        {
            rope.set_max_distance(max);
            rope.set_motor_position(max, ROPE_MIN_STIFFNESS, ROPE_MIN_DAMPING);
        }
    }

    /// Собрать звенья верёвки по её точкам: первое (у `a`) — остаток длины, прочие —
    /// `ROPE_SEG`.
    fn relink(&mut self, r: &mut Rope) {
        for l in std::mem::take(&mut r.links) {
            self.unlink(l);
        }
        let n = r.beads.len() + 1;
        let first = Self::first_len(r);
        let mut chain: Vec<(RigidBodyHandle, DVec3)> = vec![(r.ha, r.la)];
        chain.extend(r.beads.iter().map(|h| (*h, DVec3::ZERO)));
        chain.push((r.hb, r.lb));
        for i in 0..n {
            let max = if i == 0 { first } else { ROPE_SEG };
            let l = self.link(chain[i].0, chain[i].1, chain[i + 1].0, chain[i + 1].1, max);
            r.links.push(l);
        }
    }

    /// Тело и точка за первой точкой верёвки (вторая точка или конец `b`).
    fn after_first(r: &Rope, i: usize) -> (RigidBodyHandle, DVec3) {
        r.beads.get(i).map_or((r.hb, r.lb), |h| (*h, DVec3::ZERO))
    }

    /// Верёвка с ключом жива и связывает именно эти тела (в любом порядке)?
    pub fn rope_alive(&self, key: u64, a: Option<u64>, b: Option<u64>) -> bool {
        self.ropes.get(&key).is_some_and(|r| (r.a == a && r.b == b) || (r.a == b && r.b == a))
    }

    /// Новая длина верёвки (лебёдка), как в Sable: у конца `a` по одной прибавляются или
    /// убираются точки, остальные звенья не трогаются (верёвка не дёргается); новая точка
    /// появляется у самой точки крепления со скоростью крепления, длина первого звена —
    /// остаток.
    pub fn set_rope_length(&mut self, key: u64, length: f64) {
        let Some(mut r) = self.ropes.remove(&key) else { return };
        r.length = length.max(0.05);
        let want = Self::link_count(r.length) - 1;
        while r.beads.len() < want {
            // Первое звено a → X становится звеньями a → новая → X.
            let at = self.handle_point(r.ha, r.la);
            let (hx, lx) = Self::after_first(&r, 0);
            let next = self.handle_point(hx, lx);
            let p = at + (next - at).normalize_or_zero() * 0.05;
            let v = self.handle_velocity(r.ha, r.la);
            let h = self.new_bead(p, v);
            let old = r.links.remove(0);
            self.unlink(old);
            r.beads.insert(0, h);
            let second = self.link(h, DVec3::ZERO, hx, lx, ROPE_SEG);
            let first = self.link(r.ha, r.la, h, DVec3::ZERO, Self::first_len(&r));
            r.links.insert(0, second);
            r.links.insert(0, first);
        }
        while r.beads.len() > want {
            // Звенья a → первая → X становятся одним a → X.
            let h = r.beads.remove(0);
            let l0 = r.links.remove(0);
            let l1 = r.links.remove(0);
            self.unlink(l0);
            self.unlink(l1);
            self.world.remove_body_with_colliders(h, true);
            let (hx, lx) = Self::after_first(&r, 0);
            let first = self.link(r.ha, r.la, hx, lx, Self::first_len(&r));
            r.links.insert(0, first);
        }
        if let Some(l) = r.links.first().copied() {
            let first = Self::first_len(&r);
            self.set_link_len(l, first);
        }
        if let Some(j) = r.joint.and_then(|j| self.world.impulse_joints.get_mut(j, true))
            && let Some(rope) = j.data.as_rope_mut()
        {
            rope.set_max_distance(r.length);
        }
        for h in [r.ha, r.hb].into_iter().chain(r.beads.iter().copied()) {
            if let Some(b) = self.world.bodies.get_mut(h) {
                b.wake_up(true);
            }
        }
        self.ropes.insert(key, r);
    }

    fn bead_pos(&self, h: RigidBodyHandle) -> DVec3 {
        self.world.bodies.get(h).map_or(DVec3::ZERO, |b| b.translation())
    }

    /// Мировые точки верёвки: конец `a`, точки, конец `b`.
    pub fn rope_points(&self, key: u64) -> Option<Vec<DVec3>> {
        let r = self.ropes.get(&key)?;
        let mut out = Vec::with_capacity(r.beads.len() + 2);
        out.push(self.handle_point(r.ha, r.la));
        out.extend(r.beads.iter().map(|h| self.bead_pos(*h)));
        out.push(self.handle_point(r.hb, r.lb));
        Some(out)
    }

    /// Шевелится ли верёвка (хоть одна точка не спит).
    pub fn rope_moving(&self, key: u64) -> bool {
        self.ropes.get(&key).is_some_and(|r| r.beads.iter().any(|h| self.world.bodies.get(*h).is_some_and(|b| !b.is_sleeping())))
    }

    /// Разбудить верёвку (рядом поменялись блоки — Sable `wakeUp`).
    pub fn wake_rope(&mut self, key: u64) {
        let Some(r) = self.ropes.get(&key) else { return };
        let beads = r.beads.clone();
        for h in beads {
            if let Some(b) = self.world.bodies.get_mut(h) {
                b.wake_up(true);
            }
        }
    }

    pub fn remove_rope(&mut self, key: u64) {
        let Some(r) = self.ropes.remove(&key) else { return };
        for l in r.links.iter().copied() {
            self.unlink(l);
        }
        if let Some(j) = r.joint {
            self.world.remove_impulse_joint(j);
        }
        for h in r.beads.iter().chain(r.anchors.iter()) {
            self.world.remove_body_with_colliders(*h, true);
        }
    }

    /// Ключи всех верёвок.
    pub fn rope_keys(&self) -> Vec<u64> {
        self.ropes.keys().copied().collect()
    }

    // ───────────────────────── шаг ─────────────────────────

    /// Шаг симуляции на `dt` секунд, разбитый на `substeps` подшагов.
    /// Возвращает id тел, упавших ниже `kill_y` (они уже удалены).
    pub fn step(&mut self, dt: f64, substeps: u32) -> Vec<u64> {
        self.step_with(dt, substeps, |_, _| {})
    }

    /// Шаг с `pre` перед каждым подшагом (силы, зависящие от позы: вода и лава). Сила,
    /// посчитанная раз в тик по позе начала тика, раскачивала плот на воде без конца.
    pub fn step_with(&mut self, dt: f64, substeps: u32, pre: impl FnMut(&mut Scene, f64)) -> Vec<u64> {
        self.step_around(dt, substeps, pre, |_, _| {})
    }

    /// The same, with `post` after each substep.
    pub fn step_around(&mut self, dt: f64, substeps: u32, mut pre: impl FnMut(&mut Scene, f64), mut post: impl FnMut(&mut Scene, f64)) -> Vec<u64> {
        self.tick += 1;
        // `hold` зовут до шага: кого не звали, того больше не держат.
        let loose: Vec<HoldKey> = self.holds.iter_mut().filter_map(|(k, h)| (!std::mem::take(&mut h.fresh)).then_some(*k)).collect();
        for k in loose {
            self.drop_hold(k);
        }
        let mut n = substeps.max(1);
        // Voxel/voxel CCD can miss two opposing thin features when their
        // relative travel exceeds one voxel per substep. The ordinary shared
        // scene remains the only collision solver. Refine fast train ticks,
        // not idle trains or levels containing only ordinary bodies.
        let mut rail_speed:f64=0.;
        let mut other_speed:f64=0.;
        for b in self.bodies.values() {
            let Some(rb)=self.world.bodies.get(b.handle) else {continue};
            if rb.is_dynamic() {
                let mut v=rb.linvel().length();
                if b.track.is_some() && rb.angvel().length_squared()>1e-12 {
                    let r=b.blocks.iter().map(|p|(p.as_dvec3()+0.5-rb.local_center_of_mass()).length_squared())
                        .fold(0.,f64::max).sqrt()+0.8661;
                    v+=r*rb.angvel().length();
                }
                if b.track.is_some() {rail_speed=rail_speed.max(v);}
                other_speed=other_speed.max(v);
            }
        }
        if rail_speed>0. {
            n=n.max(((rail_speed+other_speed)*dt*4.).ceil().clamp(1.,32.) as u32);
        }
        let sub = dt / n as f64;
        self.sort_kin();
        for step_idx in 1..=n {
            pre(self, sub);
            self.world.integration_parameters.dt = sub;
            self.world.step_with_events(&self.hooks, &());
            self.seat_hinges(step_idx as f64 / n as f64);
            post(self, sub);
        }
        for joint in std::mem::take(&mut self.pulls) {
            self.world.remove_impulse_joint(joint);
        }
        let mut fell = Vec::new();
        let ids: Vec<u64> = self.bodies.keys().copied().collect();
        for id in ids {
            let sleeping = self.is_sleeping(id);
            let y = self.pose(id).map_or(0.0, |p| p.com_world().y);
            if let Some(b) = self.bodies.get_mut(&id) {
                b.asleep_ticks = if sleeping { b.asleep_ticks + 1 } else { 0 };
            }
            if y < self.kill_y {
                self.remove_body(id);
                fell.push(id);
            }
        }
        fell
    }

    fn sort_kin(&mut self) {
        let mut kin = Kin::default();
        let mut up: HashMap<u64, u64> = HashMap::new();
        for h in self.hinges.values() {
            let Some(p) = h.parent else { continue };
            if h.weld || h.apart {
                kin.pairs.insert((p.min(h.child), p.max(h.child)));
            } else {
                up.insert(h.child, p);
            }
        }
        for id in up.keys() {
            let mut top = *id;
            for _ in 0..16 {
                let Some(p) = up.get(&top) else { break };
                top = *p;
            }
            kin.family.insert(*id, top);
        }
        for (child, _, parent) in self.holds.keys() {
            if let Some(p) = parent {
                kin.pairs.insert((*p.min(child), *p.max(child)));
            }
        }
        *self.hooks.kin.write().unwrap_or_else(|e| e.into_inner()) = kin;
    }

    /// The hinge joins two structures (swivel bearing) and does not carry a part of one.
    pub fn hinge_apart(&mut self, key: u64) {
        if let Some(h) = self.hinges.get_mut(&key) {
            h.apart = true;
        }
    }

    /// Обобщённая обратная масса тела в мировой точке `point` по направлению `dir` (Sable
    /// `getInverseNormalMass`): во сколько раз импульс меняет скорость этой точки вдоль `dir`.
    pub fn inverse_normal_mass(&self, id: u64, point: DVec3, dir: DVec3) -> f64 {
        let Some(rb) = self.bodies.get(&id).and_then(|b| self.world.bodies.get(b.handle)) else { return 0.0 };
        let n = dir.normalize_or_zero();
        let mp = rb.mass_properties();
        let rn = (point - rb.center_of_mass()).cross(n);
        let lin = if rb.mass() > 0.0 { 1.0 / rb.mass() } else { 0.0 };
        lin + rn.dot(mp.effective_world_inv_inertia * rn)
    }

    /// Обратный момент инерции тела вокруг направления `dir`.
    pub fn inverse_inertia(&self, id: u64, dir: DVec3) -> f64 {
        let Some(rb) = self.bodies.get(&id).and_then(|b| self.world.bodies.get(b.handle)) else { return 0.0 };
        let n = dir.normalize_or_zero();
        n.dot(rb.mass_properties().effective_world_inv_inertia * n)
    }

    /// Удары с прошлого вызова (самые сильные — по одному на блок).
    pub fn take_impacts(&mut self) -> Vec<Impact> {
        let all = std::mem::take(&mut *self.hooks.impacts.lock().unwrap_or_else(|e| e.into_inner()));
        let mut best: HashMap<(Option<u64>, IVec3), Impact> = HashMap::new();
        for i in all {
            let cell = match i.body {
                Some(id) => match self.pose(id) {
                    Some(p) => p.to_local(i.point).floor().as_ivec3(),
                    None => continue,
                },
                None => i.point.floor().as_ivec3(),
            };
            let e = best.entry((i.body, cell)).or_insert(i);
            if i.speed > e.speed {
                *e = i;
            }
        }
        best.into_values().collect()
    }

    /// Воздух тормозит блоки тела: на каждый — сила против скорости его точки, из неё же и момент.
    pub fn apply_air_drag(&mut self, id: u64, cells: &[(IVec3, f64)], dt: f64, pressure: impl Fn(DVec3) -> f64) {
        let Some(pose) = self.pose(id) else { return };
        let (lin, ang, com) = (self.linvel(id), self.angvel(id), pose.com_world());
        let (mut total, mut torque) = (DVec3::ZERO, DVec3::ZERO);
        for (cell, drag) in cells {
            let at = pose.to_world(cell.as_dvec3() + 0.5);
            let arm = at - com;
            let f = (lin + ang.cross(arm)) * -(drag * pressure(at) * dt * SABLE_MASS);
            total += f;
            torque += arm.cross(f);
        }
        if total.length_squared() + torque.length_squared() > 1e-16 {
            self.apply_impulse(id, total, com);
            self.apply_angular_impulse(id, torque);
            if self.watches_forces(id) {
                let back = pose.rotation.inverse();
                let (at, forces): (Vec<_>, Vec<_>) = cells
                    .iter()
                    .map(|(cell, drag)| {
                        let q = pose.to_world(cell.as_dvec3() + 0.5);
                        (*cell, back * ((lin + ang.cross(q - com)) * -(drag * pressure(q))))
                    })
                    .unzip();
                self.note(id, gathered(&at, &forces).into_iter().map(|(at, force)| PointForce { group: ForceGroup::Drag, at, force, brief: false }));
            }
        }
    }

    /// Подъёмная сила и сопротивление парусов тела — как `BlockSubLevelLiftProvider` Sable
    /// (паруса Create работают крыльями). `sails` — крылья тела в его сетке,
    /// `pressure` — давление воздуха в мировой точке. Импульс за `dt` секунд.
    pub fn apply_lift(&mut self, id: u64, sails: &[Wing], dt: f64, pressure: impl Fn(DVec3) -> f64) {
        self.apply_lift_to(id, id, sails, dt, pressure);
    }

    /// The same for a part on a bearing: in the original it is a contraption fixed to the structure
    /// `carrier`, not a body, so the air pushes the structure. A light body of its own is thrown off
    /// its joint by the force of one tick.
    pub fn apply_lift_to(&mut self, id: u64, carrier: u64, sails: &[Wing], dt: f64, pressure: impl Fn(DVec3) -> f64) {
        // Mild parasitic drag along the sail plane so wings do not brake a plane to a halt
        // on top of universal drag and envelope drag.
        const DIRECTIONLESS: f64 = 0.015;
        let Some(pose) = self.pose(id) else { return };
        let (lin, ang) = self.bodies.get(&id).and_then(|b|b.track.as_ref()).filter(|t| !t.solving)
            .map(|t|(t.velocity,t.angular)).unwrap_or_else(||(self.linvel(id),self.angvel(id)));
        if lin.length_squared() + ang.length_squared() < 1e-8 {
            return;
        }
        let com = pose.com_world();
        let mut total = DVec3::ZERO;
        let mut torque = DVec3::ZERO;
        let mut shown: [(Vec<IVec3>, Vec<DVec3>); 2] = Default::default();
        for wing in sails {
            let local = wing.cell.as_dvec3() + 0.5;
            let at = pose.to_world(local);
            let p = pressure(at);
            if p <= 0.0 {
                continue;
            }
            // Local airflow velocity at the sail center (body frame).
            let v = pose.rotation.inverse() * (lin + ang.cross(at - com));
            let n = wing.normal.as_dvec3();
            let vn = n.dot(v);
            let v_tan = v - n * vn;
            let drag = n * (vn * wing.drag * p * dt);
            let free = v * (DIRECTIONLESS * p * dt);
            // Aerodynamic lift acts perpendicular to airflow `v` in the (v, n) plane (towards -n),
            // scaled by tangential airflow `v_tan` so gliding converts descent into forward speed
            // and pitching up does not tilt lift backward like an airbrake.
            let v_sq = v.length_squared();
            let lift_dir = if v_sq > 1e-12 {
                let perp = n - v * (vn / v_sq);
                let pl = perp.length();
                if pl > 1e-6 { perp / pl } else { n }
            } else {
                n
            };
            let lift = lift_dir * (v_tan.length() * wing.lift * p * dt);
            // Total aerodynamic impulse subtracted from body momentum.
            let f = -(pose.rotation * (drag + free + lift)) * SABLE_MASS;
            total += f;
            torque += (at - com).cross(f);
            if self.forces.contains_key(&id) {
                for ((cells, forces), f) in shown.iter_mut().zip([lift, drag + free]) {
                    cells.push(wing.cell);
                    forces.push(-f / dt);
                }
            }
        }
        for ((cells, forces), group) in shown.iter().zip([ForceGroup::Lift, ForceGroup::Drag]) {
            self.note(id, gathered(cells, forces).into_iter().map(|(at, force)| PointForce { group, at, force, brief: false }));
        }
        if total.length_squared() < 1e-12 && torque.length_squared() < 1e-12 {
            return;
        }
        let Some(b) = self.bodies.get_mut(&id) else { return };
        if let Some(track)=b.track.as_mut().filter(|t|!t.solving) {
            track.impulse+=total;
            return;
        }
        let handle = b.handle;
        if carrier != id && self.bodies.contains_key(&carrier) {
            self.apply_impulse(carrier, total, com);
            self.apply_angular_impulse(carrier, torque);
        } else if let Some(rb) = self.world.bodies.get_mut(handle) {
            rb.apply_impulse(total, false);
            rb.apply_torque_impulse(torque, false);
        }
    }

    // ───────────────────────── запросы ─────────────────────────

    /// Луч по подвижным телам (мир не учитывается).
    pub fn raycast(&self, origin: DVec3, dir: DVec3, max: f64) -> Option<RayHit> {
        let dir = dir.normalize_or_zero();
        if dir == DVec3::ZERO {
            return None;
        }
        let ray = Ray::new(origin, dir);
        let (ch, hit) = self.world.cast_ray_and_get_normal(&ray, max, true, bodies_only())?;
        let c = self.world.colliders.get(ch)?;
        Some(RayHit {
            body: c.user_data as u64,
            point: ray.point_at(hit.time_of_impact),
            normal: hit.normal,
            distance: hit.time_of_impact,
        })
    }

    /// Луч по миру и телам, кроме тела `except` и звеньев верёвок (колёса Offroad: луч
    /// подвески вниз, как `ClipContext.Block.COLLIDER` с `sable$setIgnoredSubLevel`).
    /// Ответ — расстояние, нормаль (мировая) и тело, в которое попал луч (None — мир).
    pub fn raycast_scene(&self, origin: DVec3, dir: DVec3, max: f64, except: Option<u64>) -> Option<(f64, DVec3, Option<u64>)> {
        let dir = dir.normalize_or_zero();
        if dir == DVec3::ZERO {
            return None;
        }
        let ray = Ray::new(origin, dir);
        let groups = InteractionGroups::new(Group::ALL.difference(ROPE_GROUP), Group::ALL.difference(ROPE_GROUP), InteractionTestMode::And);
        let mut filter = QueryFilter::default().groups(groups);
        if let Some(h) = except.and_then(|id| self.bodies.get(&id)).map(|b| b.handle) {
            filter = filter.exclude_rigid_body(h);
        }
        let (ch, hit) = self.world.cast_ray_and_get_normal(&ray, max, true, filter)?;
        let parent = self.world.colliders.get(ch).and_then(|c| c.parent());
        let body = parent.and_then(|p| self.bodies.iter().find(|(_, b)| b.handle == p).map(|(id, _)| *id));
        Some((hit.time_of_impact, hit.normal, body))
    }

    /// Тело, внутри которого находится точка.
    pub fn body_at(&self, point: DVec3) -> Option<u64> {
        let qp = self.world.query_pipeline_with_filter(bodies_only());
        qp.intersect_point(point).next().map(|(_, c)| c.user_data as u64)
    }

    // ───────────────────────── возврат в мир ─────────────────────────

    /// Поворот тела, округлённый до ближайшего кратного 90° по всем осям, и угол (рад)
    /// между ним и настоящим поворотом.
    pub fn snapped_rotation(rot: DQuat) -> (DQuat, f64) {
        let axes = [DVec3::X, DVec3::Y, DVec3::Z, -DVec3::X, -DVec3::Y, -DVec3::Z];
        let snap = |v: DVec3| {
            *axes
                .iter()
                .max_by(|a, b| a.dot(v).partial_cmp(&b.dot(v)).unwrap())
                .unwrap()
        };
        let x = snap(rot * DVec3::X);
        let mut y = snap(rot * DVec3::Y);
        if y.dot(x).abs() > 0.5 {
            // Вырожденный случай (~45°): берём ось, ортогональную x.
            y = axes
                .iter()
                .copied()
                .filter(|a| a.dot(x).abs() < 0.5)
                .max_by(|a, b| a.dot(rot * DVec3::Y).partial_cmp(&b.dot(rot * DVec3::Y)).unwrap())
                .unwrap();
        }
        let z = x.cross(y);
        let m = rapier3d_f64::glamx::DMat3::from_cols(x, y, z);
        let q = DQuat::from_mat3(&m).normalize();
        let angle = q.angle_between(rot);
        (q, angle)
    }

    /// Куда встанет каждый блок тела при возврате в мир: (локальный блок, мировой блок,
    /// число четвертьоборотов вокруг вертикали — чтобы повернуть ступеньки и т.п.).
    pub fn settle_targets(&self, id: u64) -> Option<Vec<(IVec3, IVec3, u8)>> {
        let body = self.bodies.get(&id)?;
        let pose = self.pose(id)?;
        let (q, _) = Self::snapped_rotation(pose.rotation);
        let fwd = q * DVec3::Z;
        // Четвертьобороты вокруг Y (только если тело не лежит на боку).
        let upright = (q * DVec3::Y).y > 0.5;
        let turns = if upright {
            let a = fwd.x.atan2(fwd.z); // 0 — +Z
            (((a / std::f64::consts::FRAC_PI_2).round() as i32).rem_euclid(4)) as u8
        } else {
            0
        };
        let out = body
            .blocks
            .iter()
            .map(|b| {
                let center = pose.origin + q * (b.as_dvec3() + DVec3::splat(0.5));
                (*b, (center - DVec3::splat(0.5)).round().as_ivec3(), turns)
            })
            .collect();
        Some(out)
    }
}

/// Сила мотора шарнира (чем больше, тем жёстче он держит заданную скорость).
const HINGE_DAMPING: f64 = 1.0e4;

/// Угол поворота `child` относительно `parent` вокруг оси `axis` (в системе родителя).
pub fn rel_angle(parent: DQuat, child: DQuat, axis: DVec3) -> f64 {
    let mut rel = parent.inverse() * child;
    if rel.w < 0.0 {
        rel = -rel;
    }
    2.0 * DVec3::new(rel.x, rel.y, rel.z).dot(axis).atan2(rel.w)
}

// ───────────────────────── связность блоков ─────────────────────────

/// Все 26 соседей клетки: по граням, рёбрам и углам (блоки, касающиеся по диагонали,
/// тоже скреплены).
pub fn neighbors26() -> impl Iterator<Item = IVec3> {
    (-1..=1).flat_map(|x| (-1..=1).flat_map(move |y| (-1..=1).map(move |z| IVec3::new(x, y, z)))).filter(|d| *d != IVec3::ZERO)
}

/// Разбить множество блоков на связные компоненты (касание гранью, ребром или углом).
pub fn connected_components(blocks: &HashSet<IVec3>) -> Vec<Vec<IVec3>> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let dirs: Vec<IVec3> = neighbors26().collect();
    let mut sorted: Vec<IVec3> = blocks.iter().copied().collect();
    sorted.sort_by_key(|v| (v.y, v.x, v.z));
    for start in sorted {
        if !seen.insert(start) {
            continue;
        }
        let mut comp = vec![start];
        let mut stack = vec![start];
        while let Some(p) = stack.pop() {
            for &d in &dirs {
                let n = p + d;
                if blocks.contains(&n) && seen.insert(n) {
                    comp.push(n);
                    stack.push(n);
                }
            }
        }
        out.push(comp);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Поршень: тело едет мотором ползуна вдоль оси и встаёт в пределе.
    #[test]
    fn rope_holds_body_and_reels_it_in() {
        let mut scene = Scene::new();
        scene.kill_y = -1000.0;
        let specs = vec![BlockSpec::full(IVec3::ZERO, Material::DEFAULT)];
        // Блок под точкой мира (0.5, 20, 0.5) на верёвке 5 блоков (за верх блока).
        let id = scene.add_body(&specs, DVec3::new(0.0, 15.0, 0.0), DQuat::IDENTITY, DVec3::ZERO, DVec3::ZERO).unwrap();
        assert!(scene.add_rope(9, None, DVec3::new(0.5, 20.0, 0.5), Some(id), DVec3::new(0.5, 1.0, 0.5), 5.0));
        for _ in 0..60 {
            scene.step(0.05, crate::SUBSTEPS);
        }
        let top = scene.pose(id).unwrap().to_world(DVec3::new(0.5, 1.0, 0.5));
        assert!((20.0 - top.y - 5.0).abs() < 0.1, "hangs at {top:?}");
        // Лебёдка выбирает верёвку (как в игре — не быстрее полублока за тик) — блок поднимается.
        let mut len = 5.0;
        while len > 2.0 {
            len = (len - 0.25f64).max(2.0);
            scene.set_rope_length(9, len);
            scene.step(0.05, crate::SUBSTEPS);
        }
        for _ in 0..60 {
            scene.step(0.05, crate::SUBSTEPS);
        }
        let top = scene.pose(id).unwrap().to_world(DVec3::new(0.5, 1.0, 0.5));
        assert!((20.0 - top.y - 2.0).abs() < 0.1, "reeled to {top:?}");
        assert!(scene.rope_alive(9, Some(id), None));
        scene.remove_body(id);
        assert!(scene.rope_keys().is_empty());
    }

    /// Провисшая в воздухе верёвка (как у Sable: мягкие звенья, пружина к длине звена,
    /// демпфер соседей) успокаивается: не дрожит, звенья не слипаются и не растягиваются.
    #[test]
    fn hanging_rope_settles_without_jitter() {
        let mut scene = Scene::new();
        let (a, b) = (DVec3::new(0.5, 30.0, 0.5), DVec3::new(6.5, 30.0, 0.5));
        assert!(scene.add_rope(5, None, a, None, b, 10.0));
        for _ in 0..200 {
            scene.step(0.05, crate::SUBSTEPS);
        }
        let p0 = scene.rope_points(5).unwrap();
        scene.step(0.05, crate::SUBSTEPS);
        let p1 = scene.rope_points(5).unwrap();
        let shake = p0.iter().zip(&p1).map(|(x, y)| x.distance(*y)).fold(0.0, f64::max);
        assert!(shake < 0.01, "дрожит: {shake}");
        let mid = p1[p1.len() / 2];
        assert!(mid.y < 27.0, "не провисла: {mid:?}");
        for w in p1[1..p1.len() - 1].windows(2) {
            let d = w[0].distance(w[1]);
            assert!(d > ROPE_SEG * 0.7 && d < ROPE_SEG * 1.1, "звено {d}");
        }
    }

    /// Длинная верёвка между двумя точками над полом ложится на пол, а не висит сквозь него.
    #[test]
    fn slack_rope_lies_on_floor() {
        let mut scene = Scene::new();
        let (a, b) = (DVec3::new(0.5, 1.5, 0.5), DVec3::new(4.5, 1.5, 0.5));
        assert!(scene.add_rope(3, None, a, None, b, 12.0));
        run(&mut scene, 200);
        let pts = scene.rope_points(3).unwrap();
        assert_eq!(pts.len(), 13);
        let low = pts.iter().map(|p| p.y).fold(f64::MAX, f64::min);
        assert!(low > 0.0 && low < 0.2, "lowest {low}");
        // Лебёдка выбирает — звеньев меньше.
        scene.set_rope_length(3, 4.2);
        run(&mut scene, 100);
        assert_eq!(scene.rope_points(3).unwrap().len(), 6);
    }

    /// Лебёдка на плато отпускает верёвку, блок висит за краем: он опускается на всю отпущенную
    /// длину, а не застревает, пока лишняя верёвка лежит петлёй у лебёдки.
    #[test]
    fn paid_out_rope_slides_over_the_edge() {
        // Масса, скорость лебёдки, сколько тиков груз до этого висел, где край плато. Секции мира —
        // отдельные коллайдеры, и при крае не на нуле под верёвкой лежит их стык.
        let cases = [(0.5, 0.125, 40, 0), (1.0, 0.45, 300, 0), (2.0, 0.125, 200, 1), (2.0, 0.125, 200, 2), (1.0, 0.05, 40, 3)];
        let bad: Vec<String> = std::thread::scope(|s| {
            let runs: Vec<_> = cases.into_iter().map(|c| s.spawn(move || payout(c))).collect();
            runs.into_iter().filter_map(|r| r.join().unwrap()).collect()
        });
        assert!(bad.is_empty(), "верёвка застряла: {bad:#?}");
    }

    /// Груз за краем плато на верёвке лебёдки; что пошло не так.
    fn payout((mass, rate, rest, edge): (f64, f64, i32, i32)) -> Option<String> {
        let mut scene = Scene::new();
        scene.kill_y = -1000.0;
        // Плато из блоков, как в игре (воксели), верх на 30, и корпус лебёдки на нём.
        let plateau = |key: IVec3| {
            let mut out = vec![];
            for x in 0..16 {
                for y in 0..16 {
                    for z in 0..16 {
                        let p = key * 16 + IVec3::new(x, y, z);
                        if p.x < edge && (18..30).contains(&p.y) || p == IVec3::new(edge - 5, 30, 0) {
                            let f = p.as_dvec3();
                            out.push([f.x, f.y, f.z, f.x + 1.0, f.y + 1.0, f.z + 1.0]);
                        }
                    }
                }
            }
            out
        };
        let e = f64::from(edge);
        let hook = BlockSpec { local: IVec3::Y, boxes: vec![[0.25, 0.0, 0.25, 0.75, 0.3, 0.75]], material: Material::DEFAULT };
        let specs = [BlockSpec::full(IVec3::ZERO, Material { mass, ..Material::DEFAULT }), hook];
        let id = scene.add_body(&specs, DVec3::new(e, 28.0, 0.0), DQuat::IDENTITY, DVec3::ZERO, DVec3::ZERO).unwrap();
        let (a, b, corner) = (DVec3::new(e - 4.5, 30.97, 0.5), DVec3::new(0.5, 1.47, 0.5), DVec3::new(e + 0.12, 30.12, 0.5));
        let mut len = a.distance(corner) + corner.distance(scene.pose(id).unwrap().to_world(b));
        assert!(scene.add_rope_along(8, None, a, Some(id), b, len, &[corner]));
        let (mut tick, mut left) = (0, 200);
        while left > 0 {
            for key in scene.needed_sections(2.0, true) {
                if !scene.has_section(key) {
                    scene.set_section(key, &plateau(key));
                }
            }
            if tick >= rest && len < 12.0 {
                len += rate;
                scene.set_rope_length(8, len);
            } else if tick >= rest {
                left -= 1;
            }
            scene.step(0.05, crate::SUBSTEPS);
            tick += 1;
        }
        // По плато около 4.7, остальное — вниз.
        let down = 30.0 - scene.pose(id).unwrap().to_world(b).y;
        (down < 12.0 - 4.7 - 0.8).then(|| {
            let line: Vec<String> = scene.rope_points(8).unwrap().iter().map(|p| format!("({:.2} {:.2} {:.2})", p.x - e, p.y, p.z)).collect();
            format!("масса {mass}, {rate} за тик, висел {rest}, край {edge}: опустился на {down:.2}; {}", line.join(" "))
        })
    }

    /// Провисшая через стену верёвка выбирается лебёдкой: скользит по углам, не цепляется.
    #[test]
    fn reeled_rope_slides_over_corners() {
        let mut scene = Scene::new();
        let wall = |key: IVec3| {
            let mut out = floor_boxes(key);
            for x in 0..2 {
                for y in 0..4 {
                    for z in -2..3 {
                        let p = IVec3::new(x, y, z);
                        if p.div_euclid(IVec3::splat(16)) == key {
                            let f = p.as_dvec3();
                            out.push([f.x, f.y, f.z, f.x + 1.0, f.y + 1.0, f.z + 1.0]);
                        }
                    }
                }
            }
            out
        };
        let step = |scene: &mut Scene| {
            for key in scene.needed_sections(2.0, true) {
                if !scene.has_section(key) {
                    scene.set_section(key, &wall(key));
                }
            }
            scene.step(0.05, crate::SUBSTEPS);
        };
        assert!(scene.add_rope(6, None, DVec3::new(-2.5, 5.0, 0.5), None, DVec3::new(4.5, 5.0, 0.5), 14.0));
        for _ in 0..200 {
            step(&mut scene);
        }
        // Лебёдка выбирает 0.1 за тик до 7.6 (прямая 7).
        let mut len = 14.0;
        while len > 7.6 {
            len -= 0.1;
            scene.set_rope_length(6, len);
            step(&mut scene);
        }
        for _ in 0..100 {
            step(&mut scene);
        }
        let p = scene.rope_points(6).unwrap();
        let path: f64 = p.windows(2).map(|w| w[0].distance(w[1])).sum();
        assert!(path < len * 1.1, "stuck: path {path} for length {len}");
    }

    /// Верёвка через стену: шарики огибают её сверху, внутрь не проходят.
    #[test]
    fn rope_wraps_over_wall() {
        let mut scene = Scene::new();
        let wall = |key: IVec3| {
            let mut out = floor_boxes(key);
            if key == IVec3::ZERO {
                for y in 0..3 {
                    for z in -2..3 {
                        if z >= 0 {
                            out.push([2.0, y as f64, z as f64, 3.0, y as f64 + 1.0, z as f64 + 1.0]);
                        }
                    }
                }
            }
            out
        };
        assert!(scene.add_rope(4, None, DVec3::new(0.5, 4.0, 0.5), None, DVec3::new(4.5, 4.0, 0.5), 9.0));
        for _ in 0..200 {
            for key in scene.needed_sections(2.0, true) {
                if !scene.has_section(key) {
                    scene.set_section(key, &wall(key));
                }
            }
            scene.step(0.05, crate::SUBSTEPS);
        }
        for p in scene.rope_points(4).unwrap() {
            let inside = p.x > 2.0 && p.x < 3.0 && p.y < 3.0 && p.z > 0.0 && p.z < 1.0;
            assert!(!inside, "point {p:?} inside the wall");
        }
    }

    #[test]
    fn slider_motor_moves_body_to_limit() {
        let mut scene = Scene::new();
        scene.set_gravity(0.0);
        let specs = vec![BlockSpec::full(IVec3::ZERO, Material::DEFAULT)];
        let id = scene.add_body(&specs, DVec3::new(0.0, 10.0, 1.0), DQuat::IDENTITY, DVec3::ZERO, DVec3::ZERO).unwrap();
        assert!(scene.add_slider(3, None, id, DVec3::new(0.5, 10.5, 1.0), DVec3::new(0.5, 0.5, 0.0), DVec3::Z, [0.0, 2.0]));
        scene.set_hinge_speed(3, 4.0);
        for _ in 0..20 {
            scene.step(0.05, crate::SUBSTEPS);
        }
        let o = scene.slider_offset(3).unwrap();
        assert!((o - 2.0).abs() < 0.05, "{o}");
    }

    /// Связь на шаг сводит тела вплотную, и пара никуда не улетает.
    #[test]
    fn held_bodies_meet_and_stay() {
        let mut scene = Scene::new();
        let big: Vec<BlockSpec> = [0, 1].map(|x| BlockSpec::full(IVec3::new(x, 0, 0), Material::DEFAULT)).to_vec();
        let one = scene.add_body(&big, DVec3::new(0.0, 100.0, 0.0), DQuat::IDENTITY, DVec3::ZERO, DVec3::ZERO).unwrap();
        let two = scene.add_body(&[BlockSpec::full(IVec3::ZERO, Material::DEFAULT)], DVec3::new(5.0, 100.0, 0.0), DQuat::IDENTITY, DVec3::ZERO, DVec3::ZERO).unwrap();
        let (own, goal) = (DVec3::new(0.0, 0.5, 0.5), DVec3::new(2.0, 0.5, 0.5));
        for t in 0..15 {
            let (a, b) = (scene.pose(one).unwrap(), scene.pose(two).unwrap());
            let now = a.to_local(b.to_world(own));
            let share = if t < 9 { 0.3 } else { 1.0 };
            assert!(scene.hold(Some(one), two, now.lerp(goal, share), own, DQuat::IDENTITY));
            scene.step(0.05, crate::SUBSTEPS);
        }
        let (a, b) = (scene.pose(one).unwrap(), scene.pose(two).unwrap());
        assert!(a.to_local(b.to_world(own)).distance(goal) < 0.05, "{:?}", a.to_local(b.to_world(own)));
        // Вдоль оси пара стоит: общий импульс не меняется.
        assert!(scene.point_velocity(one, a.com_world()).x.abs() < 0.2);
        scene.step(0.05, crate::SUBSTEPS);
        assert!(scene.holds.is_empty() && scene.world.impulse_joints.is_empty());
    }

    /// Лёгкое тело поворачивается к тяжёлому, в каком бы порядке их ни назвали, и пара не улетает.
    #[test]
    fn the_light_body_does_the_turning() {
        let turn = DQuat::from_rotation_y(0.4);
        for heavy_first in [true, false] {
            let mut scene = Scene::new();
            scene.set_gravity(0.0);
            let big: Vec<BlockSpec> = (0..27).map(|i| BlockSpec::full(IVec3::new(i % 3, i / 9, i / 3 % 3), Material::DEFAULT)).collect();
            let big = scene.add_body(&big, DVec3::new(0.0, 100.0, 0.0), DQuat::IDENTITY, DVec3::ZERO, DVec3::ZERO).unwrap();
            let small = scene.add_body(&[BlockSpec::full(IVec3::ZERO, Material::DEFAULT)], DVec3::new(5.0, 100.0, 0.0), DQuat::IDENTITY, DVec3::ZERO, DVec3::ZERO).unwrap();
            let (parent, child, to, at) = if heavy_first {
                (big, small, DVec3::new(3.0, 0.5, 0.5), DVec3::new(0.0, 0.5, 0.5))
            } else {
                (small, big, DVec3::new(0.0, 0.5, 0.5), DVec3::new(3.0, 0.5, 0.5))
            };
            let from = scene.pose(parent).unwrap().to_local(scene.pose(child).unwrap().to_world(at));
            for t in 1..=14 {
                let part = (f64::from(t) / 10.0).powi(5).min(1.0);
                assert!(scene.pull(parent, child, from.lerp(to, part), at, DQuat::IDENTITY.slerp(turn, (part * 2.0).min(1.0)), 0.05));
                scene.step(0.05, crate::SUBSTEPS);
            }
            let (p, c) = (scene.pose(parent).unwrap(), scene.pose(child).unwrap());
            assert!(p.to_local(c.to_world(at)).distance(to) < 0.05, "{:?}", p.to_local(c.to_world(at)));
            assert!(scene.pose(big).unwrap().rotation.to_scaled_axis().length() < 0.1);
            for id in [big, small] {
                let com = scene.pose(id).unwrap().com_world();
                assert!(scene.point_velocity(id, com).length() < 0.3, "{:?}", scene.point_velocity(id, com));
            }
        }
    }

    /// Постройка, сцепленная с местом в мире вплотную к блоку, стоит неподвижно, не бьётся о него и
    /// не чувствует толчков, а отпущенная снова сталкивается.
    #[test]
    fn a_body_held_against_the_ground_stays_still() {
        let mut scene = Scene::new();
        scene.set_section(IVec3::ZERO, &[[4.0, 1.0, 4.0, 5.0, 3.0, 5.0]]);
        // Плита с перевесом на одну сторону на ножке; торец ножки — на блоке мира.
        let mut cells: Vec<IVec3> = (0..7).flat_map(|x| (0..7).map(move |z| IVec3::new(x, 1, z))).collect();
        cells.extend([IVec3::new(5, 2, 0), IVec3::new(6, 2, 0), IVec3::new(6, 2, 1), IVec3::new(3, 0, 3)]);
        let specs: Vec<BlockSpec> = cells.iter().map(|c| BlockSpec::full(*c, Material::DEFAULT)).collect();
        let id = scene.add_body(&specs, DVec3::new(1.05, 3.2, 0.9), DQuat::from_rotation_y(0.1), DVec3::ZERO, DVec3::ZERO).unwrap();
        let (own, goal) = (DVec3::new(3.5, 0.0, 3.5), DVec3::new(4.5, 3.0, 4.5));
        let mut last = scene.pose(id).unwrap();
        for t in 0..300 {
            let now = scene.pose(id).unwrap();
            let share = if t < 7 { 0.3 } else { 1.0 };
            assert!(scene.hold(None, id, now.to_world(own).lerp(goal, share), own, now.rotation.slerp(DQuat::IDENTITY, share)));
            if t > 100 {
                scene.apply_impulse(id, DVec3::new(20.0, 60.0, 0.0), now.com_world() + DVec3::X);
            }
            scene.step(0.05, crate::SUBSTEPS);
            let now = scene.pose(id).unwrap();
            if t > 10 {
                assert!(now.to_world(own).distance(goal) < 1e-3, "{t}: {:?}", now.to_world(own));
                assert!(now.origin.distance(last.origin) < 1e-3, "{t}: {:?} {:?}", now.origin, last.origin);
            }
            last = now;
        }
        assert!(scene.take_impacts().is_empty());
        for _ in 0..100 {
            scene.step(0.05, crate::SUBSTEPS);
        }
        assert!(scene.holds.is_empty() && scene.world.impulse_joints.is_empty() && !scene.bodies[&id].moored);
    }

    /// Подшипник: крест из блоков на горизонтальной оси крутится мотором шарнира, не падает
    /// и не уезжает от оси; отрицательная скорость крутит обратно.
    #[test]
    fn hinge_motor_spins_body_in_place() {
        let mut scene = Scene::new();
        // Крест в плоскости XY перед подшипником (ось +Z, точка шарнира (0.5, 10.5, 1)).
        let cells = [IVec3::new(0, 0, 0), IVec3::new(1, 0, 0), IVec3::new(-1, 0, 0), IVec3::new(0, 1, 0), IVec3::new(0, -1, 0), IVec3::new(2, 0, 0)];
        let specs: Vec<BlockSpec> = cells.iter().map(|c| BlockSpec::full(*c, Material::DEFAULT)).collect();
        let id = scene.add_body(&specs, DVec3::new(0.0, 10.0, 1.0), DQuat::IDENTITY, DVec3::ZERO, DVec3::ZERO).unwrap();
        let point = DVec3::new(0.5, 10.5, 1.0);
        assert!(scene.add_hinge(7, None, id, point, DVec3::new(0.5, 0.5, 0.0), DVec3::Z));
        let w = 16.0 * std::f64::consts::TAU / 60.0;
        scene.set_hinge_speed(7, w);
        for _ in 0..20 {
            scene.step(0.05, crate::SUBSTEPS);
        }
        let a = scene.hinge_angle(7).unwrap();
        assert!((a - w).abs() < 0.15, "за секунду повернулся на {a}, а не на {w}");
        let p = scene.pose(id).unwrap();
        assert!(p.to_world(DVec3::new(0.5, 0.5, 0.0)).distance(point) < 0.05, "уехал от оси");
        scene.set_hinge_speed(7, -w);
        for _ in 0..20 {
            scene.step(0.05, crate::SUBSTEPS);
        }
        assert!(scene.hinge_angle(7).unwrap().abs() < 0.2);
        scene.remove_body(id);
        assert!(!scene.hinge_alive(7));
    }

    /// Следящий мотор держит угол под грузом на плече и доворачивает его; тормоз — отпускает.
    #[test]
    fn hinge_servo_holds_and_follows_the_angle() {
        let mut scene = Scene::new();
        let specs: Vec<BlockSpec> = (0..4).map(|x| BlockSpec::full(IVec3::new(x, 0, 0), Material::DEFAULT)).collect();
        let id = scene.add_body(&specs, DVec3::new(0.0, 10.0, 1.0), DQuat::IDENTITY, DVec3::ZERO, DVec3::ZERO).unwrap();
        assert!(scene.add_hinge(7, None, id, DVec3::new(0.5, 10.5, 1.0), DVec3::new(0.5, 0.5, 0.0), DVec3::Z));
        let run = |scene: &mut Scene, from: f64, w: f64, ticks: i32| {
            let mut to = from;
            for _ in 0..ticks {
                to += w * 0.05;
                scene.set_hinge_servo(7, wrapped(to), w, 1600.0, 40.0);
                scene.step(0.05, crate::SUBSTEPS);
            }
            to
        };
        fn wrapped(a: f64) -> f64 {
            (a + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI
        }
        run(&mut scene, 0.0, 0.0, 40);
        assert!(scene.hinge_angle(7).unwrap().abs() < 0.03, "провис: {:?}", scene.hinge_angle(7));
        // Больше пол-оборота: через шов ±180°.
        let to = run(&mut scene, 0.0, 2.0, 50);
        run(&mut scene, to, 0.0, 20);
        assert!(wrapped(scene.hinge_angle(7).unwrap() - to).abs() < 0.03, "отстал: {:?} от {to}", scene.hinge_angle(7));
        scene.set_hinge_friction(7, 0.3);
        let mut swing = 0.0f64;
        for _ in 0..40 {
            scene.step(0.05, crate::SUBSTEPS);
            swing = swing.max(wrapped(scene.hinge_angle(7).unwrap() - to).abs());
        }
        assert!(swing > 0.3, "отпущенный висит: {swing}");
    }

    /// Падение на пол записывает удар (тело и мир); хрупкий блок тела при сильном ударе
    /// пол не держит — тело его проламывает (как у Sable).
    #[test]
    fn impacts_are_recorded_and_fragile_blocks_give_way() {
        let mut scene = Scene::new();
        let stone = Material::DEFAULT;
        let id = scene.add_body(&[BlockSpec::full(IVec3::ZERO, stone)], DVec3::new(0.0, 6.0, 0.0), DQuat::IDENTITY, DVec3::ZERO, DVec3::ZERO).unwrap();
        let mut hits = Vec::new();
        for _ in 0..40 {
            run(&mut scene, 1);
            hits.extend(scene.take_impacts());
        }
        let top = hits.iter().filter(|i| i.body == Some(id)).map(|i| i.speed).fold(0.0, f64::max);
        assert!(top > FRAGILE_SPEED, "удар тела {top}");
        assert!(hits.iter().any(|i| i.body.is_none() && i.point.y < 0.0), "удар в мир: {hits:?}");
        // Тот же блок, но хрупкий: пол не останавливает его в первый же удар.
        let mut scene = Scene::new();
        let leaves = Material { fragile: true, ..stone };
        let id = scene.add_body(&[BlockSpec::full(IVec3::ZERO, leaves)], DVec3::new(0.0, 6.0, 0.0), DQuat::IDENTITY, DVec3::ZERO, DVec3::ZERO).unwrap();
        let mut low = f64::MAX;
        for _ in 0..40 {
            run(&mut scene, 1);
            low = low.min(scene.pose(id).unwrap().origin.y);
        }
        assert!(low < -0.3, "хрупкий блок не проломился: {low}");
    }

    /// Leaves of a felled tree are reported at a gentle touch and carry nothing; the trunk is stopped as always.
    #[test]
    fn brittle_blocks_break_at_a_touch() {
        let mut scene = Scene::new();
        let specs = [BlockSpec::full(IVec3::ZERO, Material::DEFAULT), BlockSpec::full(IVec3::NEG_Y, Material { fragile: true, ..Material::DEFAULT })];
        let id = scene.add_body(&specs, DVec3::new(0.0, 1.05, 0.0), DQuat::IDENTITY, DVec3::ZERO, DVec3::ZERO).unwrap();
        run(&mut scene, 20);
        assert!((scene.pose(id).unwrap().origin.y - 1.0).abs() < 0.1, "ordinary leaves carry");
        scene.take_impacts();
        scene.make_brittle(id, |c| c == IVec3::NEG_Y);
        let mut hit = false;
        for _ in 0..40 {
            run(&mut scene, 1);
            hit |= scene.take_impacts().iter().any(|i| i.body == Some(id) && scene.pose(id).unwrap().to_local(i.point).floor().as_ivec3() == IVec3::NEG_Y);
        }
        let y = scene.pose(id).unwrap().origin.y;
        assert!(hit, "touch not reported");
        assert!(y.abs() < 0.1, "the trunk lies on the ground: {y}");
    }

    /// Плоский парус, лежащий горизонтально (нормаль вверх), падает медленнее голого блока:
    /// в Sable паруса Create — крылья.
    #[test]
    fn air_drag_limits_the_fall_speed() {
        let mut scene = Scene::new();
        let block = BlockSpec::full(IVec3::ZERO, Material { mass: 0.25, ..Material::DEFAULT });
        let id = scene.add_body(&[block], DVec3::new(0.0, 500.0, 0.0), DQuat::IDENTITY, DVec3::ZERO, DVec3::ZERO).unwrap();
        for _ in 0..400 {
            scene.apply_air_drag(id, &[(IVec3::ZERO, 0.33)], 0.05, |_| 1.0);
            scene.step(0.05, crate::SUBSTEPS);
        }
        // Предел: g / (0.33 / 0.25 + общее торможение 0.09).
        let v = -scene.linvel(id).y;
        let want = SABLE_GRAVITY / (0.33 / 0.25 + UNIVERSAL_DRAG);
        assert!((v - want).abs() < 0.6, "{v} вместо {want}");
    }

    /// A fast plane with a light, tilted rudder and a turning propeller: both stay on their bearings.
    #[test]
    fn light_parts_stay_on_their_bearings_in_a_fast_turn() {
        let mut scene = Scene::new();
        let light = Material { mass: 0.15, ..Material::DEFAULT };
        let hull: Vec<BlockSpec> = (0..10).flat_map(|x| (-2..3).map(move |z| BlockSpec::full(IVec3::new(x, 0, z), Material::DEFAULT))).collect();
        let speed = DVec3::X * 45.0;
        let plane = scene.add_body(&hull, DVec3::new(0.0, 500.0, 0.0), DQuat::IDENTITY, speed, DVec3::ZERO).unwrap();
        // Rudder: a standing sheet on a bearing with an upright axis, behind the hull and turned by 27 degrees.
        let sheet: Vec<IVec3> = (-1..2).flat_map(|x| (0..3).map(move |y| IVec3::new(x, y, 0))).collect();
        let specs: Vec<BlockSpec> = sheet.iter().map(|c| BlockSpec::full(*c, light)).collect();
        let rudder = scene.add_body(&specs, DVec3::new(0.0, 501.0, 0.0), DQuat::IDENTITY, speed, DVec3::ZERO).unwrap();
        let (r1, r2) = (DVec3::new(0.5, 1.0, 0.5), DVec3::new(0.5, 0.0, 0.5));
        assert!(scene.add_hinge(1, Some(plane), rudder, r1, r2, DVec3::Y));
        let wings: Vec<Wing> = sheet.iter().map(|c| Wing { cell: *c, normal: IVec3::Z, lift: 0.0, drag: 1.75 }).collect();
        // Propeller in front, 200 rpm.
        let blades: Vec<BlockSpec> = [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)].iter().map(|(y, z)| BlockSpec::full(IVec3::new(0, *y, *z), light)).collect();
        let prop = scene.add_body(&blades, DVec3::new(10.0, 500.0, 0.0), DQuat::IDENTITY, speed, DVec3::ZERO).unwrap();
        let (q1, q2) = (DVec3::new(10.0, 0.5, 0.5), DVec3::new(0.0, 0.5, 0.5));
        assert!(scene.add_hinge(2, Some(plane), prop, q1, q2, DVec3::X));
        scene.set_hinge_speed(2, 21.0);
        let (mut gap, mut lean, mut turn) = (0.0f64, 0.0f64, 0.0f64);
        for t in 0..60 {
            scene.set_hinge_speed(1, if t < 10 { 27f64.to_radians() * 2.0 } else { 0.0 });
            let to = scene.hinge_parent(1).unwrap();
            scene.apply_lift_to(rudder, to, &wings, 0.05, |_| 1.0);
            scene.step(0.05, crate::SUBSTEPS);
            let p = scene.pose(plane).unwrap();
            for (id, a, b, axis) in [(rudder, r1, r2, DVec3::Y), (prop, q1, q2, DVec3::X)] {
                let c = scene.pose(id).unwrap();
                gap = gap.max(p.to_world(a).distance(c.to_world(b)));
                lean = lean.max((p.rotation * axis).angle_between(c.rotation * axis).to_degrees());
            }
            turn = turn.max(scene.angvel(plane).length());
        }
        println!("gap {gap:.4} lean {lean:.3} turn {turn:.2} rudder {:.1}", scene.hinge_angle(1).unwrap().to_degrees());
        assert!(gap < 1e-3 && lean < 0.1, "gap {gap}, lean {lean}");
        assert!(turn > 0.05 && scene.angvel(plane).is_finite(), "{turn}");
        assert!((scene.hinge_angle(1).unwrap().to_degrees() - 27.0).abs() < 4.0);
    }

    /// Flaps of a plane swing through their own hull and through each other without a jolt.
    #[test]
    fn parts_never_hit_their_own_structure() {
        let mut scene = Scene::new();
        let light = Material { mass: 0.15, ..Material::DEFAULT };
        let hull: Vec<BlockSpec> = (0..10).flat_map(|x| (-3..4).flat_map(move |z| (0..2).map(move |y| BlockSpec::full(IVec3::new(x, y, z), Material::DEFAULT)))).collect();
        let speed = DVec3::X * 20.0;
        let plane = scene.add_body(&hull, DVec3::new(0.0, 500.0, 0.0), DQuat::IDENTITY, speed, DVec3::ZERO).unwrap();
        let sheet: Vec<BlockSpec> = (0..3).flat_map(|x| (0..3).map(move |z| BlockSpec::full(IVec3::new(x, 0, z), light))).collect();
        let (a, b) = (DVec3::new(-0.5, 0.5, 0.5), DVec3::new(0.5, 0.5, 0.5));
        for (key, z) in [(1, 0.0), (2, 1.0)] {
            let part = scene.add_body(&sheet, DVec3::new(-1.0, 500.0, z), DQuat::IDENTITY, speed, DVec3::ZERO).unwrap();
            assert!(scene.add_hinge(key, Some(plane), part, a + DVec3::Z * z, b, DVec3::Z));
        }
        for t in 0..60 {
            let way = if t % 20 < 10 { 3.0 } else { -3.0 };
            scene.set_hinge_speed(1, way);
            scene.set_hinge_speed(2, -way);
            let before = scene.linvel(plane);
            scene.step(0.05, crate::SUBSTEPS);
            let jolt = scene.linvel(plane).distance(before);
            assert!(jolt < 3.0, "tick {t}: {jolt}");
        }
    }

    #[test]
    fn sail_without_lift_only_brakes_along_its_normal() {
        let push = |normal: IVec3| {
            let mut scene = Scene::new();
            let block = BlockSpec::full(IVec3::ZERO, Material::DEFAULT);
            let id = scene.add_body(&[block], DVec3::new(0.0, 200.0, 0.0), DQuat::IDENTITY, DVec3::X * 10.0, DVec3::ZERO).unwrap();
            let before = scene.linvel(id);
            scene.apply_lift(id, &[Wing { cell: IVec3::ZERO, normal, lift: 0.0, drag: 1.75 }], 0.05, |_| 1.0);
            scene.linvel(id) - before
        };
        let (along, across) = (push(IVec3::X), push(IVec3::Y));
        assert!(along.x < across.x * 20.0 && across.x < 0.0, "{along} {across}");
        assert!(along.y.abs() < 1e-9 && across.y.abs() < 1e-9);
    }

    #[test]
    fn sail_slows_a_falling_body() {
        let fall = |sail: bool| {
            let mut scene = Scene::new();
            let cells: Vec<BlockSpec> = (0..3).flat_map(|x| (0..3).map(move |z| BlockSpec::full(IVec3::new(x, 0, z), Material { mass: 0.15, ..Material::DEFAULT }))).collect();
            let id = scene.add_body(&cells, DVec3::new(0.0, 200.0, 0.0), DQuat::IDENTITY, DVec3::ZERO, DVec3::ZERO).unwrap();
            let sails: Vec<Wing> = cells.iter().map(|c| Wing::create(c.local, IVec3::NEG_Y)).collect();
            for _ in 0..60 {
                if sail {
                    scene.apply_lift(id, &sails, 0.05, |_| 1.0);
                }
                scene.step(0.05, crate::SUBSTEPS);
            }
            scene.linvel(id).y
        };
        let (bare, winged) = (fall(false), fall(true));
        assert!(winged > bare * 0.5, "парус не тормозит: {winged} против {bare}");
        assert!(winged < 0.0, "парус не должен поднимать вверх: {winged}");
    }

    /// Сломали половину вращающегося тела: оставшиеся блоки продолжают двигаться как раньше
    /// (центр масс сдвинулся, но скорость пересчитана в новом центре).
    #[test]
    fn changing_blocks_keeps_block_velocities() {
        let mut scene = Scene::new();
        scene.set_gravity(0.0);
        let cells: Vec<BlockSpec> = (0..6).map(|x| BlockSpec::full(IVec3::new(x, 0, 0), Material::DEFAULT)).collect();
        let id = scene.add_body(&cells, DVec3::new(0.0, 50.0, 0.0), DQuat::IDENTITY, DVec3::ZERO, DVec3::new(0.0, 2.0, 0.0)).unwrap();
        let probe = DVec3::new(0.5, 0.5, 0.5);
        let before = scene.point_velocity(id, scene.pose(id).unwrap().to_world(probe));
        scene.set_blocks(id, &cells[..2]);
        let after = scene.point_velocity(id, scene.pose(id).unwrap().to_world(probe));
        assert!(before.distance(after) < 1e-6, "{before:?} → {after:?}");
    }

    /// Плоский пол: всё, что ниже y = 0, — камень.
    fn floor_boxes(key: IVec3) -> Vec<Box6> {
        let mut out = Vec::new();
        let base = key * 16;
        for x in 0..16 {
            for y in 0..16 {
                for z in 0..16 {
                    let p = base + IVec3::new(x, y, z);
                    if p.y < 0 {
                        let f = p.as_dvec3();
                        out.push([f.x, f.y, f.z, f.x + 1.0, f.y + 1.0, f.z + 1.0]);
                    }
                }
            }
        }
        out
    }

    fn run(scene: &mut Scene, ticks: usize) {
        for _ in 0..ticks {
            for key in scene.needed_sections(2.0, true) {
                if !scene.has_section(key) {
                    scene.set_section(key, &floor_boxes(key));
                }
            }
            scene.step(0.05, crate::SUBSTEPS);
        }
    }

    /// Шаг с морем: ниже `sea` — вода (дна нет, пол глубоко).
    fn run_sea(scene: &mut Scene, id: u64, sea: f64, fluid: Fluid, ticks: usize) {
        for _ in 0..ticks {
            scene.step_with(0.05, crate::SUBSTEPS, |s, dt| {
                s.apply_fluids(id, dt, |p| (p.y < sea).then_some((fluid, sea)));
            });
        }
    }

    #[test]
    fn passed_through_cells_touch_nothing_but_keep_their_mass() {
        let blocks: Vec<BlockSpec> = (0..2).map(|y| BlockSpec::full(IVec3::Y * y, Material::DEFAULT)).collect();
        let rest = |free: bool| {
            let mut s = Scene::new();
            let id = s.add_body(&blocks, DVec3::new(0., 1.5, 0.), DQuat::IDENTITY, DVec3::ZERO, DVec3::ZERO).unwrap();
            let mass = s.mass(id);
            if free {
                s.pass_through(id, |p| p.y == 0);
            }
            assert!((s.mass(id) - mass).abs() < 1e-9);
            run(&mut s, 60);
            s.pose(id).unwrap().origin.y
        };
        let (plain, sunk) = (rest(false), rest(true));
        assert!(plain.abs() < 0.1 && (sunk + 1.).abs() < 0.1, "{plain} {sunk}");
    }
    #[test]
    fn wood_floats_and_stone_sinks() {
        let wood = Material { mass: 0.3, ..Material::DEFAULT };
        let blocks: Vec<BlockSpec> = (0..3).flat_map(|x| (0..3).map(move |z| BlockSpec::full(IVec3::new(x, 0, z), wood))).collect();
        let mut s = Scene::new();
        s.kill_y = -1000.0;
        let raft = s.add_body(&blocks, DVec3::new(0.0, 70.0, 0.0), DQuat::IDENTITY, DVec3::ZERO, DVec3::ZERO).unwrap();
        run_sea(&mut s, raft, 64.0, Fluid::WATER, 400);
        let y = s.pose(raft).unwrap().com_world().y;
        // Плот массой 0.3 блока сидит в воде на 0.3·11/10.5 ≈ 31 %: центр на 0.19 выше воды.
        assert!((y - 64.19).abs() < 0.15, "raft at {y}");
        assert!(s.linvel(raft).length() < 0.2);

        let mut s = Scene::new();
        s.kill_y = -1000.0;
        let stone: Vec<BlockSpec> = vec![BlockSpec::full(IVec3::ZERO, Material { mass: 2.0, ..Material::DEFAULT })];
        let rock = s.add_body(&stone, DVec3::new(0.0, 60.0, 0.0), DQuat::IDENTITY, DVec3::ZERO, DVec3::ZERO).unwrap();
        run_sea(&mut s, rock, 64.0, Fluid::WATER, 40);
        let v = s.linvel(rock).y;
        assert!(v < -0.5 && v > -8.0, "stone sinks slowly: {v}");
        // В лаве камень всплывает.
        let mut s = Scene::new();
        s.kill_y = -1000.0;
        let rock = s.add_body(&stone, DVec3::new(0.0, 60.0, 0.0), DQuat::IDENTITY, DVec3::ZERO, DVec3::ZERO).unwrap();
        run_sea(&mut s, rock, 64.0, Fluid::LAVA, 100);
        assert!(s.pose(rock).unwrap().com_world().y > 63.0);
    }

    #[test]
    fn cube_falls_and_rests_on_floor() {
        let mut s = Scene::new();
        let blocks: Vec<BlockSpec> = (0..2)
            .flat_map(|x| (0..2).map(move |z| BlockSpec::full(IVec3::new(x, 0, z), Material::DEFAULT)))
            .collect();
        let id = s.add_body(&blocks, DVec3::new(0.0, 6.0, 0.0), DQuat::IDENTITY, DVec3::ZERO, DVec3::ZERO).unwrap();
        run(&mut s, 200);
        let p = s.pose(id).unwrap();
        assert!((p.origin.y - 0.0).abs() < 0.05, "y = {}", p.origin.y);
        assert!(s.linvel(id).length() < 0.05);
    }

    #[test]
    fn tower_on_edge_topples() {
        // Высокая тонкая колонна, стоящая с наклоном, должна упасть.
        let mut s = Scene::new();
        let blocks: Vec<BlockSpec> =
            (0..6).map(|y| BlockSpec::full(IVec3::new(0, y, 0), Material::DEFAULT)).collect();
        let rot = DQuat::from_rotation_z(0.3);
        let id = s.add_body(&blocks, DVec3::new(0.0, 0.05, 0.0), rot, DVec3::ZERO, DVec3::ZERO).unwrap();
        run(&mut s, 200);
        let p = s.pose(id).unwrap();
        let up = p.rotation * DVec3::Y;
        assert!(up.y < 0.3, "колонна не упала: up = {up:?}");
    }

    #[test]
    fn bodies_stack() {
        let mut s = Scene::new();
        let a = s
            .add_body(&[BlockSpec::full(IVec3::ZERO, Material::DEFAULT)], DVec3::new(0.0, 0.5, 0.0), DQuat::IDENTITY, DVec3::ZERO, DVec3::ZERO)
            .unwrap();
        let b = s
            .add_body(&[BlockSpec::full(IVec3::ZERO, Material::DEFAULT)], DVec3::new(0.0, 3.0, 0.0), DQuat::IDENTITY, DVec3::ZERO, DVec3::ZERO)
            .unwrap();
        run(&mut s, 200);
        let (pa, pb) = (s.pose(a).unwrap(), s.pose(b).unwrap());
        assert!(pa.origin.y.abs() < 0.05, "нижний y = {}", pa.origin.y);
        assert!((pb.origin.y - 1.0).abs() < 0.08, "верхний y = {}", pb.origin.y);
    }

    #[test]
    fn slab_shape_is_used() {
        // Плита высотой 0.5 должна лечь на высоту 0, а верх — на 0.5.
        let mut s = Scene::new();
        let slab = BlockSpec { local: IVec3::ZERO, boxes: vec![[0.0, 0.0, 0.0, 1.0, 0.5, 1.0]], material: Material::DEFAULT };
        let id = s.add_body(&[slab], DVec3::new(0.0, 2.0, 0.0), DQuat::IDENTITY, DVec3::ZERO, DVec3::ZERO).unwrap();
        run(&mut s, 150);
        assert!(s.pose(id).unwrap().origin.y.abs() < 0.05);
        let hit = s.raycast(DVec3::new(0.5, 3.0, 0.5), -DVec3::Y, 10.0).unwrap();
        assert!((hit.point.y - 0.5).abs() < 0.02, "верх плиты {}", hit.point.y);
    }

    #[test]
    fn removing_support_wakes_body() {
        let mut s = Scene::new();
        // Пол + колонна-опора под блоком на высоте 5.
        let pillar = |key: IVec3, with: bool| {
            let mut v = floor_boxes(key);
            if with && key == IVec3::ZERO {
                for y in 0..5 {
                    let f = DVec3::new(0.0, y as f64, 0.0);
                    v.push([f.x, f.y, f.z, f.x + 1.0, f.y + 1.0, f.z + 1.0]);
                }
            }
            v
        };
        let id = s
            .add_body(&[BlockSpec::full(IVec3::ZERO, Material::DEFAULT)], DVec3::new(0.0, 5.5, 0.0), DQuat::IDENTITY, DVec3::ZERO, DVec3::ZERO)
            .unwrap();
        for _ in 0..150 {
            for key in s.needed_sections(2.0, true) {
                if !s.has_section(key) {
                    s.set_section(key, &pillar(key, true));
                }
            }
            s.step(0.05, crate::SUBSTEPS);
        }
        assert!((s.pose(id).unwrap().origin.y - 5.0).abs() < 0.05);
        // Сломали опору.
        for key in s.needed_sections(2.0, true) {
            s.set_section(key, &pillar(key, false));
        }
        for _ in 0..150 {
            for key in s.needed_sections(2.0, true) {
                if !s.has_section(key) {
                    s.set_section(key, &pillar(key, false));
                }
            }
            s.step(0.05, crate::SUBSTEPS);
        }
        assert!(s.pose(id).unwrap().origin.y < 0.5, "тело зависло в воздухе");
    }

    #[test]
    fn edit_blocks_keeps_pose() {
        let mut s = Scene::new();
        let three: Vec<BlockSpec> = (0..3).map(|x| BlockSpec::full(IVec3::new(x, 0, 0), Material::DEFAULT)).collect();
        let id = s.add_body(&three, DVec3::new(0.0, 0.0, 0.0), DQuat::IDENTITY, DVec3::ZERO, DVec3::ZERO).unwrap();
        run(&mut s, 60);
        let m3 = s.mass(id);
        let before = s.pose(id).unwrap().origin;
        assert!(s.set_blocks(id, &three[..2]));
        assert!((s.mass(id) - m3 * 2.0 / 3.0).abs() < 1e-6);
        assert!((s.pose(id).unwrap().origin - before).length() < 1e-9);
        assert_eq!(s.block_at(id, DVec3::new(1.5, 0.5, 0.5)), Some(IVec3::new(1, 0, 0)));
        assert!(s.point_in_body(id, DVec3::new(0.5, 0.5, 0.5)));
        assert!(!s.point_in_body(id, DVec3::new(2.5, 0.5, 0.5)));
    }

    #[test]
    fn snapping() {
        let (q, a) = Scene::snapped_rotation(DQuat::from_rotation_y(1.5));
        assert!(a < 0.1);
        assert!((q * DVec3::Z - DVec3::X).length() < 1e-6);
    }

    #[test]
    fn components() {
        let set: HashSet<IVec3> =
            [IVec3::ZERO, IVec3::X, IVec3::new(5, 0, 0)].into_iter().collect();
        assert_eq!(connected_components(&set).len(), 2);
        // По диагонали — одно целое.
        let diag: HashSet<IVec3> = [IVec3::ZERO, IVec3::new(1, 1, 0), IVec3::new(2, 2, 1)].into_iter().collect();
        assert_eq!(connected_components(&diag).len(), 1);
    }

    #[test]
    fn fixed_hinge_flap_returns_exact_zero_after_twenty_taps_in_flight() {
        let mut scene = Scene::new();
        let hull: Vec<BlockSpec> = (-3..=3)
            .flat_map(|x| (-1..=1).map(move |z| BlockSpec::full(IVec3::new(x, 0, z), Material::DEFAULT)))
            .collect();
        let flap_cells: Vec<BlockSpec> = (0..3)
            .map(|z| BlockSpec::full(IVec3::new(0, 0, z), Material { mass: 0.25, ..Material::DEFAULT }))
            .collect();
        let plane = scene
            .add_body(&hull, DVec3::new(0.0, 2000.0, 0.0), DQuat::IDENTITY, DVec3::X * 22.0, DVec3::new(0.3, -0.2, 0.4))
            .unwrap();
        let flap = scene
            .add_body(&flap_cells, DVec3::new(-4.0, 2000.0, -1.0), DQuat::IDENTITY, DVec3::X * 22.0, DVec3::ZERO)
            .unwrap();
        let (p1, p2) = (DVec3::new(-3.5, 0.5, 0.5), DVec3::new(0.5, 0.5, 1.5));
        assert!(scene.add_hinge(7, Some(plane), flap, p1, p2, DVec3::Z));
        let wings: Vec<Wing> = (0..3).map(|z| Wing::create(IVec3::new(0, 0, z), IVec3::Y)).collect();

        let mut aim = 0.0f64;
        let step = 10f64.to_radians();
        for _ in 0..20 {
            for delta in [step, step, step, -step, -step, -step, -step, -step, -step, step, step, step] {
                let to = aim + delta;
                scene.set_hinge_fixed(7, aim, to, delta / 0.05);
                scene.apply_lift_to(flap, plane, &wings, 0.05, |_| 1.0);
                scene.step(0.05, crate::SUBSTEPS);
                let actual = scene.hinge_angle(7).unwrap();
                assert!((actual - to).abs() < 1e-4, "expected {to}, got {actual}");
                aim = to;
            }
        }
        assert!(aim.abs() < 1e-9);
        assert!(scene.hinge_angle(7).unwrap().abs() < 1e-4);
    }

    #[test]
    fn biplane_floats_and_glides_without_excess_slowdown() {
        let mut scene = Scene::new();
        // Representative 110 kpg biplane with 121 Create sails (facing=up -> normal=-Y).
        let mut blocks = Vec::new();
        let mut sails = Vec::new();
        for x in -5..=5 {
            for z in -5..=5 {
                let c = IVec3::new(x, 0, z);
                blocks.push(BlockSpec::full(c, Material { mass: 0.25, ..Material::DEFAULT }));
                sails.push(Wing::create(c, IVec3::NEG_Y));
            }
        }
        // Fuselage ballast symmetric around x=0 (~80 kpg -> total ~110 kpg).
        for x in -3..=3 {
            for z in -1..=1 {
                blocks.push(BlockSpec::full(IVec3::new(x, 1, z), Material { mass: 3.8, ..Material::DEFAULT }));
            }
        }
        let id = scene
            .add_body(&blocks, DVec3::new(0.0, 500.0, 0.0), DQuat::IDENTITY, DVec3::X * 16.5, DVec3::ZERO)
            .unwrap();
        let start_y = scene.pose(id).unwrap().com_world().y;
        // Glide unpowered for 2 seconds (40 ticks) with substepped aero.
        for _ in 0..40 {
            scene.step_with(0.05, crate::SUBSTEPS, |s, dt| {
                s.apply_lift(id, &sails, dt, |_| 1.0);
            });
        }
        let end_v = scene.linvel(id);
        let end_y = scene.pose(id).unwrap().com_world().y;
        // At cruise speed (16.5 m/s) lift balances weight: the plane floats near level and glides
        // smoothly without braking itself to a halt (>75% speed retained after 2s unpowered).
        assert!(end_v.x > 12.5, "plane slowed down too much while gliding: vx={:.2}", end_v.x);
        assert!(end_y > start_y - 2.0, "plane sank instead of floating: dy={:.2}", end_y - start_y);
    }
}

