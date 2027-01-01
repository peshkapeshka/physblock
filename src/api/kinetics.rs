//! Вращение: как блок аддона входит в сеть, берёт из неё и отдаёт в неё.
//!
//! ```ignore
//! KineticBlock::new("mymod:mill")   // имя уже объявленного блока
//!     .bottom_shaft()               // вал снизу
//!     .cog(Cog::Small)              // и зубья малой шестерни вокруг
//!     .stress_impact(4.0)           // нагрузка на об/мин
//!     .part(Part::up("mymod:block/mill/wheel").cog_phase())
//!     .register(r);
//! ```

use super::{Axis, State, Table, opposite, vec_of};
use crate::kinetics::{self as net, Kind, Node};
use mod_api::{BlockEntityPart, BlockEntityTypeKey, BlockPart, Direction, Registrar, ServerHost};
use rapier3d_f64::glamx::IVec3;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, RwLock};

/// Куда у блока выходят валы. Обычно все они лежат на одной оси, вокруг неё же он крутится;
/// валы поперёк неё есть только у редукторов ([`Shape::sides`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    axis: Axis,
    /// Скорость вала на положительном конце оси и на отрицательном относительно скорости
    /// блока; 0 — вала нет.
    ends: [f32; 2],
    /// То же для четырёх сторон поперёк оси, см. [`across`].
    cross: [f32; 4],
    /// Скорость половины, дальней от источника, относительно ближней.
    far: f32,
}

impl Shape {
    /// Без валов: блок цепляется только зубьями.
    pub fn none(axis: Axis) -> Shape {
        Shape { axis, ends: [0.0; 2], cross: [0.0; 4], far: 1.0 }
    }

    /// Вал насквозь.
    pub fn through(axis: Axis) -> Shape {
        Shape { axis, ends: [1.0; 2], cross: [0.0; 4], far: 1.0 }
    }

    /// Вал насквозь из двух половин, как у муфты и реверса Create: та, что дальше от
    /// источника, крутится в `far` раз быстрее ближней, с какой бы стороны он ни был.
    /// 0 — половины разъединены.
    pub fn split(axis: Axis, far: f32) -> Shape {
        Shape { far: if far.is_finite() { far } else { 0.0 }, ..Shape::through(axis) }
    }

    /// Вал с одной стороны.
    pub fn one(side: Direction) -> Shape {
        Shape::none(Axis::of(side)).ratio(side, 1.0)
    }

    /// Редуктор: у каждой из шести сторон свой вал, и `ratio(сторона)` говорит, во сколько раз
    /// он быстрее блока. Отрицательное — в обратную сторону, 0 — вала нет.
    pub fn sides(axis: Axis, ratio: impl Fn(Direction) -> f32) -> Shape {
        let mut shape = Shape::none(axis);
        for side in [Direction::East, Direction::West, Direction::Up, Direction::Down, Direction::South, Direction::North] {
            let r = Some(ratio(side)).filter(|r| r.is_finite()).unwrap_or(0.0);
            match across(axis.index(), vec_of(side)) {
                Some(i) => shape.cross[i] = r,
                None => shape = shape.ratio(side, r),
            }
        }
        shape
    }

    /// Вал со стороны `side` крутится в `ratio` раз быстрее блока. Отрицательное — в обратную
    /// сторону, 0 — отключён. Сторона поперёк оси не меняет ничего.
    pub fn ratio(mut self, side: Direction, ratio: f32) -> Shape {
        if Axis::of(side) == self.axis && ratio.is_finite() {
            let v = vec_of(side);
            self.ends[usize::from(v.x + v.y + v.z < 0)] = ratio;
        }
        self
    }
}

/// Номер стороны `d` среди четырёх поперёк оси `axis`: оси по порядку, у каждой сначала плюс.
fn across(axis: usize, d: IVec3) -> Option<usize> {
    let own = (0..3).find(|&i| d[i] != 0)?;
    let nth = (0..3).filter(|&i| i != axis).position(|i| i == own)?;
    Some(nth * 2 + usize::from(d[own] < 0))
}

/// Зубья вокруг оси.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Cog {
    #[default]
    None,
    /// Как малая шестерня Create.
    Small,
    /// Как большая: с малой по диагонали — вдвое медленнее её.
    Large,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Pose {
    /// Как есть.
    Fixed,
    /// Модель стоит вдоль Y, как вал Create: кладётся вдоль оси блока.
    Axis,
    /// Модель смотрит вверх / на юг: поворачивается к `facing` блока.
    Up,
    South,
}

/// Подвижная деталь: модель, которую рисует physblock поверх модели блока.
#[derive(Clone, Copy, Debug)]
pub struct Part {
    model: &'static str,
    pose: Pose,
    speed: f32,
    cog: bool,
    outer: bool,
    back: bool,
    when: Option<fn(&State<'_>) -> bool>,
}

impl Part {
    fn new(model: &str, pose: Pose) -> Part {
        Part { model: Box::leak(model.to_owned().into_boxed_str()), pose, speed: 1.0, cog: false, outer: false, back: false, when: None }
    }

    /// Модель без поворота, крутится вокруг оси блока.
    pub fn fixed(model: &str) -> Part {
        Part::new(model, Pose::Fixed)
    }

    /// Модель, сделанная вдоль Y (как `create:block/shaft`), — вдоль оси блока.
    pub fn along_axis(model: &str) -> Part {
        Part::new(model, Pose::Axis)
    }

    /// Модель, сделанная лицом вверх, — лицом к `facing` блока.
    pub fn up(model: &str) -> Part {
        Part::new(model, Pose::Up)
    }

    /// Moved up by `y` blocks, with its axis of rotation.
    pub fn raised(self, _y: f32) -> Part {
        self
    }

    /// Модель, сделанная лицом на юг (как `create:block/shaft_half`), — лицом к `facing`.
    pub fn south(model: &str) -> Part {
        Part::new(model, Pose::South)
    }

    /// Во сколько раз быстрее блока; 0 — стоит.
    pub fn speed(mut self, times: f32) -> Part {
        self.speed = times;
        self
    }

    /// У детали зубья: начальный угол такой, чтобы они попадали между зубьями соседей.
    pub fn cog_phase(mut self) -> Part {
        self.cog = true;
        self
    }

    /// Деталь — наружная шестерня ([`KineticBlock::outer_cog`]): крутится с её скоростью.
    pub fn outer(mut self) -> Part {
        self.outer = true;
        self.cog = true;
        self
    }

    /// Деталь — второй вал ([`KineticBlock::second_shaft`]): крутится с его скоростью.
    pub fn second(mut self) -> Part {
        self.outer = true;
        self
    }

    /// Смотрит в обратную сторону: против `facing`.
    pub fn back(mut self) -> Part {
        self.back = true;
        self
    }

    /// Рисовать, только когда это верно для состояния блока.
    pub fn when(mut self, test: fn(&State<'_>) -> bool) -> Part {
        self.when = Some(test);
        self
    }
}

type OfState<T> = Box<dyn Fn(&State<'_>) -> T + Send + Sync>;

pub(crate) struct Def {
    shape: OfState<Shape>,
    cog: Cog,
    outer: Option<OfState<f32>>,
    /// Второй вал и его мощность за 1 об/мин.
    second: Option<(OfState<Shape>, f64)>,
    chain: bool,
    crank: bool,
    impact: f64,
    capacity: f64,
    /// Нагрузка и мощность по состоянию вместо двух постоянных.
    stress: Option<OfState<(f64, f64)>>,
    generated: Option<OfState<f32>>,
    minimum: f32,
    parts: Vec<Part>,
    shaft_ends: bool,
}

/// Описание вращающегося блока.
pub struct KineticBlock {
    id: String,
    def: Def,
}

impl KineticBlock {
    /// `id` — имя блока вместе с пространством имён. Без других вызовов это вал насквозь по
    /// свойству `axis` (или `facing`), без нагрузки.
    pub fn new(id: &str) -> KineticBlock {
        let def = Def {
            shape: Box::new(|s| Shape::through(s.axis().unwrap_or(Axis::Y))),
            cog: Cog::None,
            outer: None,
            second: None,
            chain: false,
            crank: false,
            impact: 0.0,
            capacity: 0.0,
            stress: None,
            generated: None,
            minimum: 0.0,
            parts: Vec::new(),
            shaft_ends: true,
        };
        KineticBlock { id: id.to_owned(), def }
    }

    /// Валы по состоянию блока. Готовые случаи — методы ниже.
    pub fn shape(mut self, shape: impl Fn(&State<'_>) -> Shape + Send + Sync + 'static) -> Self {
        self.def.shape = Box::new(shape);
        self
    }

    /// Вал сзади: против `facing` (как у вентилятора).
    pub fn back_shaft(self) -> Self {
        self.shape(|s| Shape::one(opposite(s.facing().unwrap_or(Direction::North))))
    }

    /// Вал спереди: в сторону `facing` (как у мотора).
    pub fn front_shaft(self) -> Self {
        self.shape(|s| Shape::one(s.facing().unwrap_or(Direction::North)))
    }

    /// Вал снизу, ось вертикальная (как у жерновов).
    pub fn bottom_shaft(self) -> Self {
        self.shape(|_| Shape::one(Direction::Down))
    }

    /// Вал насквозь поперёк горизонтального `facing` (как у пресса сбоку).
    pub fn cross_shaft(self) -> Self {
        self.shape(|s| Shape::through(if s.axis() == Some(Axis::X) { Axis::Z } else { Axis::X }))
    }

    /// Без валов, только зубья: ось — по состоянию или вертикальная.
    pub fn no_shaft(self) -> Self {
        self.shape(|s| Shape::none(s.axis().unwrap_or(Axis::Y)))
    }

    pub fn cog(mut self, cog: Cog) -> Self {
        self.def.cog = cog;
        self
    }

    /// Малая шестерня снаружи, которая крутится отдельно от вала: `ratio` — её скорость
    /// относительно вала, 0 — расцеплены. Вести может и вал, и шестерня; если от шестерни вал
    /// пришлось бы раскрутить выше предельной скорости, они расцепляются. Отношение не из
    /// состояния блока задаёт [`set_outer_ratio`].
    pub fn outer_cog(mut self, ratio: impl Fn(&State<'_>) -> f32 + Send + Sync + 'static) -> Self {
        self.def.outer = Some(Box::new(ratio));
        self
    }

    /// Второй вал в той же клетке, со своей сетью: с первым не связан, крутит его
    /// [`set_second_speed`] с мощностью `capacity` за 1 об/мин; без неё вал просто проходит
    /// насквозь. Ось может быть и другой: так скрещиваются два независимых вала.
    /// С [`KineticBlock::outer_cog`] не сочетается.
    pub fn second_shaft(mut self, shape: impl Fn(&State<'_>) -> Shape + Send + Sync + 'static, capacity: f64) -> Self {
        self.def.second = Some((Box::new(shape), capacity.max(0.0)));
        self
    }

    /// Цепь, как у цепного привода Create: блок сцепляется цепью с соседями — и своими, и Create.
    /// Нужны свойства `axis`, `axis_along_first` и `part` (`none`, `start`, `middle`, `end`);
    /// ставят его с [`chain_placement`], а в `update_shape` зовут [`chain_update`].
    pub fn chain(mut self) -> Self {
        self.def.chain = true;
        self
    }

    /// Рукоятка, как у Create: ПКМ (кроме ключа) полсекунды крутит сеть со скоростью 32, с Shift —
    /// обратно, и утомляет игрока. Нужно свойство `facing`; мощность задаёт
    /// [`KineticBlock::stress_capacity`].
    pub fn hand_crank(mut self) -> Self {
        self.def.crank = true;
        self
    }

    /// Нагрузка на сеть за 1 об/мин. У пресса Create — 8, у жерновов — 4, у вентилятора — 2.
    pub fn stress_impact(mut self, su: f64) -> Self {
        self.def.impact = su.max(0.0);
        self
    }

    /// Мощность источника за 1 об/мин. У водяного колеса Create — 32, у мотора — 16384.
    pub fn stress_capacity(mut self, su: f64) -> Self {
        self.def.capacity = su.max(0.0);
        self
    }

    /// Нагрузка и мощность за 1 об/мин по состоянию блока — если он то потребляет, то отдаёт вращение.
    /// Заменяет [`KineticBlock::stress_impact`] и [`KineticBlock::stress_capacity`], в том числе в очках.
    pub fn stress_by(mut self, stress: impl Fn(&State<'_>) -> (f64, f64) + Send + Sync + 'static) -> Self {
        self.def.stress = Some(Box::new(stress));
        self
    }

    /// Источник: с какой скоростью он крутит сеть в этом состоянии (0 — не крутит).
    /// Скорость не из состояния блока задаёт [`set_generated_speed`].
    pub fn generates(mut self, rpm: impl Fn(&State<'_>) -> f32 + Send + Sync + 'static) -> Self {
        self.def.generated = Some(Box::new(rpm));
        self
    }

    /// Наименьшая рабочая скорость: ниже неё очки предупреждают «недостаточно быстро».
    /// Останавливать машину должен сам аддон.
    pub fn minimum_speed(mut self, rpm: f32) -> Self {
        self.def.minimum = rpm.max(0.0);
        self
    }

    /// Подвижная деталь.
    pub fn part(mut self, part: Part) -> Self {
        self.def.parts.push(part);
        self
    }

    /// Не рисовать концы валов (`create:block/shaft_half`): они уже есть в деталях.
    pub fn hide_shafts(mut self) -> Self {
        self.def.shaft_ends = false;
        self
    }

    /// Объявить тип блок-сущности с именем блока и подключить всё: сеть, вид, ключ, очки.
    /// К тому же типу аддон может добавить свою часть: `r.block_entity_part(&key, MyPart)`.
    pub fn register(self, r: &mut dyn Registrar) -> BlockEntityTypeKey {
        let id = self.id.clone();
        self.define();
        let key = r.block_entity_type(&id).blocks(&[&id]).build();
        attach(r, &key);
        key
    }

    /// Только описать блок. Тип блок-сущности аддон объявляет сам и подключает его [`attach`].
    pub fn define(self) {
        super::wrench::allow(&self.id);
        let mut all = DEFS.write().unwrap_or_else(|e| e.into_inner());
        let def: &'static Def = Box::leak(Box::new(self.def));
        let index = all.len().min(u16::MAX as usize) as u16;
        all.push(def);
        drop(all);
        BLOCKS.set(&self.id, index);
    }
}

/// Для `state_for_placement`: повернуть `facing` блока с валом сзади, как подшипник Create, —
/// к соседнему валу, а без него лицом к игроку (с Shift — от него).
pub fn directional_placement(level: &dyn mod_api::LevelHost, e: &mod_api::StateForPlacementEvent<'_>) -> Option<mod_api::BlockState> {
    crate::mech::directional(level, e)
}

/// То же для блока с валом поперёк лица (`facing` и `axis_along_first`), как рука Create.
pub fn directional_axis_placement(level: &dyn mod_api::LevelHost, e: &mod_api::StateForPlacementEvent<'_>) -> Option<mod_api::BlockState> {
    crate::mech::directional_axis(level, e)
}

/// Состояние блока с цепью ([`KineticBlock::chain`]) для установки в клетку `pos`: какая он
/// часть цепи, решают соседи.
pub fn chain_placement(level: &dyn mod_api::LevelHost, pos: [i32; 3], state: &str) -> String {
    let pos = IVec3::from_array(pos);
    crate::mech::chain_refresh(state, |d| level.block_state((pos + d).to_array()).and_then(|b| level.state_string(b)))
}

/// Для `update_shape` блока с цепью: новое состояние, если сосед изменил цепь.
pub fn chain_update(level: &dyn mod_api::LevelHost, e: &mod_api::UpdateShapeEvent) -> Option<mod_api::BlockState> {
    let state = level.state_string(e.state)?;
    let neighbour = level.state_string(e.neighbour).unwrap_or_default();
    level.block_state_id(&crate::create::chain_shape(level, &state, crate::create::direction_axis(e.direction), &neighbour)?)
}

/// Ось валов, которые уже смотрят в клетку `pos`; None — их нет или оси разные
/// (`RotatedPillarKineticBlock.getPreferredAxis`).
pub fn preferred_axis(level: &dyn mod_api::LevelHost, pos: [i32; 3]) -> Option<Axis> {
    let pos = IVec3::from_array(pos);
    let mut found = None;
    for (i, axis) in [Axis::X, Axis::Y, Axis::Z].into_iter().enumerate() {
        for d in [net::unit(i), -net::unit(i)] {
            let node = level.block_state((pos + d).to_array()).and_then(|b| level.state_string(b)).and_then(|s| net::parse(&s));
            if node.is_some_and(|n| net::port(&n, -d)) {
                if found.is_some_and(|f| f != axis) {
                    return None;
                }
                found = Some(axis);
            }
        }
    }
    found
}

/// Зубья блока в клетке `pos` — своего, Create или другого аддона — и их ось.
pub fn cog_at(level: &dyn mod_api::LevelHost, pos: [i32; 3]) -> Option<(Cog, Axis)> {
    let node = level.block_state(pos).and_then(|b| level.state_string(b)).and_then(|s| net::parse(&s))?;
    let cog = if net::large_cog(node.kind) { Cog::Large } else if net::small_cog(node.kind) { Cog::Small } else { return None };
    Some((cog, [Axis::X, Axis::Y, Axis::Z][node.axis]))
}

/// Выходит ли у блока в клетке `pos` вал на сторону `side`.
pub fn shaft_towards(level: &dyn mod_api::LevelHost, pos: [i32; 3], side: Direction) -> bool {
    let node = level.block_state(pos).and_then(|b| level.state_string(b)).and_then(|s| net::parse(&s));
    node.is_some_and(|n| net::port(&n, crate::create::direction_vec(side)))
}

/// Вал насквозь поперёк лица: ось по `facing` и `axis_along_first`.
pub fn cross_axis(state: &State<'_>) -> Axis {
    let facing = state.facing().unwrap_or(Direction::North);
    match net::gauge_axis(Axis::of(facing).index(), state.is("axis_along_first")) {
        0 => Axis::X,
        1 => Axis::Y,
        _ => Axis::Z,
    }
}

/// Подключить вращение к своему типу блок-сущности. Блоки типа должны быть описаны через
/// [`KineticBlock::define`].
pub fn attach(r: &mut dyn Registrar, kind: &BlockEntityTypeKey) {
    if let Err(e) = r.block_entity_part(kind, Joined) {
        eprintln!("physblock: вращение аддона не подключено: {e:?}");
    }
}

// ───────────────────────── чтение и управление ─────────────────────────

/// Сеть, в которой стоит блок.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Network {
    /// Занято, в единицах нагрузки.
    pub stress: f64,
    /// Всего.
    pub capacity: f64,
}

impl Network {
    /// Перегружена: вся сеть стоит.
    pub fn overstressed(&self) -> bool {
        self.stress > self.capacity + 1e-3
    }
}

/// Сервер: скорость блока сейчас, об/мин. 0 — стоит, сеть перегружена или блока нет в сети.
pub fn speed(host: &dyn ServerHost, pos: [i32; 3]) -> f32 {
    speed_in(host.dimension(), pos)
}

/// То же по имени измерения (`minecraft:overworld`).
pub fn speed_in(dimension: &str, pos: [i32; 3]) -> f32 {
    crate::mech::speed_at(dimension, IVec3::from_array(pos)) as f32
}

/// Предельная скорость, об/мин (`maxRotationSpeed` Create).
pub fn max_speed() -> f32 {
    net::max_rpm() as f32
}

/// Сервер: сеть блока.
pub fn network(host: &dyn ServerHost, pos: [i32; 3]) -> Network {
    let (stress, capacity) = crate::mech::stress_at(host.dimension(), IVec3::from_array(pos));
    Network { stress, capacity }
}

/// Сервер: клетки всех блоков той же сети, вместе с самим блоком. Перебирает вращение всего
/// измерения: зовите, когда сеть изменилась, а не каждый тик.
pub fn network_blocks(host: &dyn ServerHost, pos: [i32; 3]) -> Vec<[i32; 3]> {
    let cells = crate::mech::net_cells(host.dimension(), IVec3::from_array(pos));
    cells.into_iter().filter(|p| p.y < net::OUTER.y / 2).map(|p| p.to_array()).collect()
}

/// Клиент: скорость блока для отрисовки и частиц. Клетка — та, что пришла в хук, в том числе
/// у блока на постройке.
pub fn client_speed(pos: [i32; 3]) -> f32 {
    net::world_speed(IVec3::from_array(pos))
}

/// Клиент: сеть блока.
pub fn client_network(pos: [i32; 3]) -> Option<Network> {
    let (body, cell) = net::client_key(IVec3::from_array(pos));
    net::client_net(body, cell).map(|(stress, capacity, _)| Network { stress: stress as f64, capacity: capacity as f64 })
}

#[derive(Clone, Copy, Default)]
struct Live {
    rpm: Option<f32>,
    ratio: Option<f32>,
    second: Option<f32>,
    impact: Option<f64>,
    capacity: Option<f64>,
    /// Блок уже был в сети: пропадёт — запись тоже.
    seen: bool,
}

static LIVE: LazyLock<Mutex<HashMap<String, HashMap<IVec3, Live>>>> = LazyLock::new(Default::default);

fn live(host: &dyn ServerHost, pos: [i32; 3], change: impl FnOnce(&mut Live)) {
    let mut all = LIVE.lock().unwrap_or_else(|e| e.into_inner());
    change(all.entry(host.dimension().to_owned()).or_default().entry(IVec3::from_array(pos)).or_default());
}

/// Сервер: источник крутит с этой скоростью, пока не скажут иначе. Действует со следующего
/// тика. После загрузки мира её надо задать снова, поэтому проще звать каждый тик.
pub fn set_generated_speed(host: &dyn ServerHost, pos: [i32; 3], rpm: f32) {
    let rpm = if rpm.is_finite() { rpm.clamp(-net::max_rpm() as f32, net::max_rpm() as f32) } else { 0.0 };
    live(host, pos, |l| l.rpm = Some(rpm));
}

/// Сервер: скорость наружной шестерни относительно вала вместо описанной; 0 — расцепить.
pub fn set_outer_ratio(host: &dyn ServerHost, pos: [i32; 3], ratio: f32) {
    live(host, pos, |l| l.ratio = Some(if ratio.is_finite() { ratio } else { 0.0 }));
}

/// Сервер: крутить второй вал с этой скоростью ([`KineticBlock::second_shaft`]). Читают его
/// скорость [`outer_speed`] и [`client_outer_speed`].
pub fn set_second_speed(host: &dyn ServerHost, pos: [i32; 3], rpm: f32) {
    let rpm = if rpm.is_finite() { rpm.clamp(-net::max_rpm() as f32, net::max_rpm() as f32) } else { 0.0 };
    live(host, pos, |l| l.second = Some(rpm));
}

/// Сервер: скорость наружной шестерни, об/мин.
pub fn outer_speed(host: &dyn ServerHost, pos: [i32; 3]) -> f32 {
    crate::mech::speed_at(host.dimension(), IVec3::from_array(pos) + net::OUTER) as f32
}

/// Клиент: скорость наружной шестерни.
pub fn client_outer_speed(pos: [i32; 3]) -> f32 {
    net::world_speed(IVec3::from_array(pos) + net::OUTER)
}

/// Сервер: нагрузка блока за 1 об/мин вместо описанной.
pub fn set_stress_impact(host: &dyn ServerHost, pos: [i32; 3], su: f64) {
    live(host, pos, |l| l.impact = Some(su.max(0.0)));
}

/// Сервер: мощность источника за 1 об/мин вместо описанной.
pub fn set_stress_capacity(host: &dyn ServerHost, pos: [i32; 3], su: f64) {
    live(host, pos, |l| l.capacity = Some(su.max(0.0)));
}

static CLIENT_FAR: LazyLock<Mutex<HashMap<[i32; 3], f32>>> = LazyLock::new(Default::default);

/// Server: the far half of a [`Shape::split`] turns at this speed whatever the near one does.
pub fn set_far_speed(host: &dyn ServerHost, pos: [i32; 3], rpm: f32) {
    let rpm = if rpm.is_finite() { rpm.clamp(-net::max_rpm() as f32, net::max_rpm() as f32) } else { 0.0 };
    live(host, pos, |l| l.second = Some(rpm));
}

/// Client: the same speed, to draw a far half that nothing is joined to.
pub fn set_client_far_speed(pos: [i32; 3], rpm: f32) {
    CLIENT_FAR.lock().unwrap_or_else(|e| e.into_inner()).insert(pos, rpm);
}

/// Whether the kinetic block state `state` exposes a shaft port towards `dir`.
pub fn has_port(state: &str, dir: Direction) -> bool {
    net::parse(state).is_some_and(|n| net::port(&n, vec_of(dir)))
}

/// Перед расчётом сетей: подставить заданное на ходу.
pub(crate) fn prepare(dim: &str, nodes: &mut HashMap<IVec3, Node>) {
    let mut all = LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(cells) = all.get_mut(dim) else { return };
    cells.retain(|p, l| {
        let Some(Kind::Addon(a)) = nodes.get_mut(p).map(|n| &mut n.kind) else { return !l.seen };
        l.seen = true;
        if let Some(v) = l.rpm {
            a.rpm = v.to_bits();
        }
        if let (Some(v), Some(_)) = (l.ratio, a.gear) {
            a.gear = Some(v.to_bits());
        }
        if let (Some(v), Some(s)) = (l.second, &mut a.second) {
            s.2 = v.to_bits();
        }
        if let Some(v) = l.impact {
            a.impact = (v as f32).to_bits();
        }
        if let Some(v) = l.capacity {
            a.capacity = (v as f32).to_bits();
        }
        true
    });
}

pub(crate) fn clear() {
    LIVE.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

// ───────────────────────── для решателя ─────────────────────────

static DEFS: RwLock<Vec<&'static Def>> = RwLock::new(Vec::new());
static BLOCKS: Table<u16> = Table::new();

/// Блок аддона в сети: числа — биты `f32`, чтобы вид блока сравнивался целиком.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Addon {
    def: u16,
    ends: [u32; 2],
    cross: [u32; 4],
    far: u32,
    pub(crate) cog: Cog,
    /// Скорость наружной шестерни относительно вала; None — её нет.
    gear: Option<u32>,
    /// Второй вал: концы, мощность, скорость, ось.
    second: Option<([u32; 2], u32, u32, u8)>,
    pub(crate) chain: Option<(net::ChainPart, bool)>,
    rpm: u32,
    impact: u32,
    capacity: u32,
}

impl Addon {
    /// Во сколько раз вал со стороны `d` быстрее блока; None — вала нет.
    pub(crate) fn end(&self, axis: usize, d: IVec3) -> Option<f64> {
        let a = net::unit(axis);
        let bits = if d == a { self.ends[0] } else if d == -a { self.ends[1] } else { self.cross[across(axis, d)?] };
        Some(f32::from_bits(bits) as f64).filter(|r| *r != 0.0)
    }

    /// Скорость дальней от источника половины относительно ближней.
    pub(crate) fn far(&self) -> f64 {
        f32::from_bits(self.far) as f64
    }

    pub(crate) fn gear(&self) -> Option<f64> {
        self.gear.map(|g| f32::from_bits(g) as f64)
    }

    /// Узел наружной шестерни: только зубья, без нагрузки и мощности. У второго вала — его концы.
    pub(crate) fn outer(&self) -> Option<Addon> {
        if let Some((ends, capacity, rpm, _)) = self.second {
            return Some(Addon { ends, cross: [0; 4], far: 1f32.to_bits(), cog: Cog::None, gear: None, chain: None, rpm, impact: 0, capacity, ..*self });
        }
        self.gear?;
        Some(Addon { ends: [0; 2], cross: [0; 4], far: 1f32.to_bits(), cog: Cog::Small, chain: None, rpm: 0, impact: 0, capacity: 0, ..*self })
    }

    pub(crate) fn second_axis(&self) -> Option<usize> {
        self.second.map(|s| s.3 as usize)
    }

    pub(crate) fn rpm(&self) -> f64 {
        f32::from_bits(self.rpm) as f64
    }

    pub(crate) fn impact(&self) -> f64 {
        f32::from_bits(self.impact) as f64
    }

    pub(crate) fn cranked(&self) -> bool {
        self.def().is_some_and(|d| d.crank)
    }

    pub(crate) fn set_rpm(&mut self, rpm: i32) {
        self.rpm = (rpm as f32).to_bits();
    }

    pub(crate) fn capacity(&self) -> f64 {
        f32::from_bits(self.capacity) as f64
    }

    pub(crate) fn minimum(&self) -> f32 {
        self.def().map_or(0.0, |d| d.minimum)
    }

    fn def(&self) -> Option<&'static Def> {
        DEFS.read().unwrap_or_else(|e| e.into_inner()).get(self.def as usize).copied()
    }
}

/// Блок аддона по записи состояния.
pub(crate) fn parse(state: &str) -> Option<Node> {
    if state.starts_with("minecraft:") || state.starts_with("create:") {
        return None;
    }
    let index = *BLOCKS.get(net::block_of(state))?;
    let def = *DEFS.read().unwrap_or_else(|e| e.into_inner()).get(index as usize)?;
    let view = State::new(state);
    let shape = (def.shape)(&view);
    let rpm = def.generated.as_ref().map_or(0.0, |f| f(&view));
    let (impact, capacity) = def.stress.as_ref().map_or((def.impact, def.capacity), |f| f(&view));
    let kind = Kind::Addon(Addon {
        def: index,
        ends: shape.ends.map(f32::to_bits),
        cross: shape.cross.map(f32::to_bits),
        far: shape.far.to_bits(),
        cog: def.cog,
        gear: def.outer.as_ref().map(|f| f(&view)).map(|r| if r.is_finite() { r } else { 0.0 }.to_bits()),
        second: def.second.as_ref().map(|(f, su)| {
            let s = f(&view);
            (s.ends.map(f32::to_bits), (*su as f32).to_bits(), 0, s.axis.index() as u8)
        }),
        chain: def.chain.then(|| (net::CHAIN_PARTS.iter().find(|p| Some(p.0) == view.get("part")).map_or(net::ChainPart::None, |p| p.1), view.is("axis_along_first"))),
        rpm: if rpm.is_finite() { rpm } else { 0.0 }.to_bits(),
        impact: (impact.max(0.0) as f32).to_bits(),
        capacity: (capacity.max(0.0) as f32).to_bits(),
    });
    let dir = view.facing().map_or(0, |f| vec_of(f).element_sum());
    Some(Node { kind, axis: shape.axis.index(), dir, reversed: false, rpm: 0 })
}

/// Модели деталей всех аддонов — их надо загрузить.
pub(crate) fn models() -> Vec<&'static str> {
    let mut out: Vec<&'static str> = DEFS.read().unwrap_or_else(|e| e.into_inner()).iter().flat_map(|d| d.parts.iter().map(|p| p.model)).collect();
    out.extend(super::draw::models());
    out.sort_unstable();
    out.dedup();
    out
}

// ───────────────────────── блок-сущность ─────────────────────────

/// Часть, которая вводит блок в сеть и рисует его.
struct Joined;

#[mod_api::horizon_part]
impl BlockEntityPart for Joined {
    fn block_entity_ticks(&self, _host: &dyn mod_api::Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        join(host, e.pos);
    }

    fn block_entity_render_bounding_box(&self, _host: &dyn mod_api::ClientHost, e: &mut mod_api::BlockEntityRenderBoundingBoxEvent<'_>) {
        for i in 0..3 {
            e.bounds[i] = e.bounds[i].min(-1.0);
            e.bounds[i + 3] = e.bounds[i + 3].max(2.0);
        }
    }

    fn block_entity_submit(&self, host: &dyn mod_api::ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        if let Some(s) = host.block_state_string(e.state) {
            crate::createui::submit_box(&mut *e.draw, IVec3::from_array(e.pos));
            draw_parts(Some(host), &mut *e.draw, &s, e.pos);
        }
    }
}

#[mod_api::horizon_part]
impl BlockPart for Joined {
    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<mod_api::InteractionResult> {
        let s = host.block_state_string(e.state)?;
        if let Some(Node { kind: Kind::Addon(a), .. }) = parse(&s)
            && a.cranked()
            && e.click.stack.is_none_or(|st| st.item().id(&*host) != "create:wrench")
        {
            return crate::create::crank_use(host, e.click);
        }
        crate::create::case_click(host, e.click, &s)
    }
}

/// Сервер: этот блок в сети в этом тике. [`attach`] делает это сам; звать вручную нужно, только
/// если у блока своя блок-сущность без `attach`.
pub fn join(host: &dyn ServerHost, pos: [i32; 3]) {
    let dim = host.dimension();
    let state = crate::level_of(host, dim).and_then(|l| l.block_state(host, pos)).and_then(|b| host.block_state_string(b));
    if let Some(s) = state {
        net::record(dim, IVec3::from_array(pos), s);
    }
}

/// Нарисовать концы валов и детали блока (координаты — от угла его клетки).
pub fn render(draw: &mut dyn mod_api::BlockEntityDrawContext, state: &str, pos: [i32; 3]) {
    draw_parts(None, draw, state, pos);
}

/// Скорость конца разделённого вала: как у соседа, а без него — по множителю.
fn half_speed(host: Option<&dyn mod_api::ClientHost>, cell: IVec3, node: &Node, d: IVec3, otherwise: f32) -> f32 {
    let next = host.and_then(|h| crate::create::client_state(h, cell + d)).and_then(|s| net::parse(&s));
    match next.and_then(|n| net::link(cell, node, cell + d, &n)).filter(|r| *r != 0.0) {
        Some(r) => net::world_speed(cell + d) / r as f32,
        None => otherwise,
    }
}

fn draw_parts(host: Option<&dyn mod_api::ClientHost>, draw: &mut dyn mod_api::BlockEntityDrawContext, state: &str, pos: [i32; 3]) {
    let Some(node) = parse(state) else { return };
    let Kind::Addon(a) = node.kind else { return };
    let Some(def) = a.def() else { return };
    let cell = IVec3::from_array(pos);
    let speed = net::world_speed(cell);
    let _fast = crate::create::fast();
    let mut turn = [0.0; 3];
    turn[node.axis] = 1.0;
    if def.shaft_ends {
        for (shaft, sign) in (0..3).flat_map(|i| [(i, 1), (i, -1)]) {
            let side = net::unit(shaft) * sign;
            let Some(ratio) = a.end(node.axis, side) else { continue };
            let own = speed * ratio as f32;
            let rpm = if a.far() == 1.0 { own } else { half_speed(host, cell, &node, side, own * a.far() as f32) };
            let mut around = [0.0; 3];
            around[shaft] = 1.0;
            crate::create::turn(draw, around, [0.5; 3], rpm * 0.3, net::phase(Kind::Shaft, shaft, cell));
            crate::create::draw_model(draw, "create:block/shaft_half", &net::turn_steps(net::facing_turns_south(shaft, sign)), None);
        }
    }
    let view = State::new(state);
    // Деталь смотрит туда же, куда блок; без `facing` — к концу с валом.
    let (axis, dir) = match view.facing() {
        Some(f) => (Axis::of(f).index(), vec_of(f).element_sum()),
        None => (node.axis, 1),
    };
    for part in def.parts.iter().filter(|p| p.when.is_none_or(|test| test(&view))) {
        if part.speed == 0.0 {
            crate::create::rest(draw);
        } else {
            let phase = net::phase(if part.cog { node.kind } else { Kind::Shaft }, node.axis, cell);
            let speed = if part.outer { net::world_speed(cell + net::OUTER) } else { speed };
            crate::create::turn(draw, turn, [0.5; 3], speed * part.speed * 0.3, phase);
        }
        let dir = if part.back { -dir } else { dir };
        let turns = match part.pose {
            Pose::Fixed => (0, 0),
            Pose::Axis => net::axis_turns(node.axis),
            Pose::Up => net::facing_turns_up(axis, dir),
            Pose::South => net::facing_turns_south(axis, dir),
        };
        crate::create::draw_model(draw, part.model, &net::turn_steps(turns), None);
    }
    crate::create::rest(draw);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nodes(list: &[(IVec3, &str)]) -> HashMap<IVec3, Node> {
        list.iter().map(|(p, s)| (*p, net::parse(s).unwrap_or_else(|| panic!("{s}")))).collect()
    }

    #[test]
    fn addon_generator_drives_create_and_carries_its_load() {
        KineticBlock::new("apitest:motor").front_shaft().stress_capacity(8.0).generates(|s| s.number("level").unwrap_or(0) as f32 * 16.0).define();
        let net_of = |level: u8| {
            let motor = format!("apitest:motor[facing=east,level={level}]");
            let n = nodes(&[(IVec3::ZERO, &motor), (IVec3::X, "create:shaft[axis=x]"), (IVec3::X * 2, "create:encased_fan[facing=east]")]);
            net::solve_nets(&n)
        };
        let (speeds, nets) = net_of(2);
        assert_eq!(speeds[&(IVec3::X * 2)], 32.0);
        assert_eq!((nets[0].stress.stress, nets[0].stress.capacity), (64.0, 256.0));
        assert!(net_of(0).0.is_empty());
        // Сзади вала нет.
        let n = nodes(&[(IVec3::ZERO, "apitest:motor[facing=east,level=1]"), (IVec3::NEG_X, "create:shaft[axis=x]")]);
        assert!(!net::solve(&n).contains_key(&IVec3::NEG_X));
    }

    #[test]
    fn second_shaft_is_its_own_network() {
        KineticBlock::new("apitest:spring").shape(|s| Shape::one(super::super::opposite(s.facing().unwrap()))).second_shaft(|s| Shape::one(s.facing().unwrap()), 8.0).stress_impact(16.0).define();
        let mut n = nodes(&[
            (IVec3::NEG_X, "create:creative_motor[facing=east,rpm=p32]"),
            (IVec3::ZERO, "apitest:spring[facing=east]"),
            (IVec3::X, "create:shaft[axis=x]"),
        ]);
        let run = |n: &HashMap<IVec3, Node>| {
            let mut n = n.clone();
            net::add_outer(&mut n);
            net::solve(&n)
        };
        let v = run(&n);
        assert_eq!((v[&IVec3::ZERO], v.get(&IVec3::X)), (32.0, None));
        let Some(Kind::Addon(a)) = n.get_mut(&IVec3::ZERO).map(|n| &mut n.kind) else { panic!() };
        a.second.as_mut().unwrap().2 = (-16f32).to_bits();
        let v = run(&n);
        assert_eq!((v[&IVec3::ZERO], v[&IVec3::X]), (32.0, -16.0));
    }

    #[test]
    fn crossed_shafts_pass_through_apart() {
        KineticBlock::new("apitest:cross").shape(|_| Shape::through(Axis::X)).second_shaft(|_| Shape::through(Axis::Z), 0.0).define();
        let run = |second: bool| {
            let mut n = nodes(&[
                (IVec3::NEG_X, "create:creative_motor[facing=east,rpm=p32]"),
                (IVec3::ZERO, "apitest:cross"),
                (IVec3::X, "create:shaft[axis=x]"),
                (IVec3::Z, "create:shaft[axis=z]"),
            ]);
            if second {
                n.insert(IVec3::NEG_Z, net::parse("create:creative_motor[facing=south,rpm=n16]").unwrap());
            }
            net::add_outer(&mut n);
            let v = net::solve(&n);
            [IVec3::X, IVec3::Z].map(|p| v.get(&p).copied())
        };
        assert_eq!(run(false), [Some(32.0), None]);
        assert_eq!(run(true), [Some(32.0), Some(-16.0)]);
    }

    #[test]
    fn addon_chain_joins_create_chain_drive() {
        KineticBlock::new("apitest:chain").cog(Cog::Small).chain().define();
        let run = |part: &str| {
            let own = format!("apitest:chain[axis=y,axis_along_first=true,part={part}]");
            let n = nodes(&[
                (IVec3::NEG_Y, "create:creative_motor[facing=up,rpm=p32]"),
                (IVec3::ZERO, "create:encased_chain_drive[axis=y,axis_along_first=true,part=start]"),
                (IVec3::X, &own),
                (IVec3::new(1, 0, 1), "create:cogwheel[axis=y]"),
            ]);
            let v = net::solve(&n);
            [IVec3::X, IVec3::new(1, 0, 1)].map(|p| v.get(&p).copied())
        };
        assert_eq!(run("end"), [Some(32.0), Some(-32.0)]);
        let pair = |ends: [&str; 2]| {
            let own = ends.map(|part| format!("apitest:chain[axis=y,axis_along_first=true,part={part}]"));
            let n = nodes(&[(IVec3::NEG_Y, "create:creative_motor[facing=up,rpm=p32]"), (IVec3::ZERO, &own[0]), (IVec3::X, &own[1])]);
            net::solve(&n).get(&IVec3::X).copied()
        };
        assert_eq!((pair(["start", "end"]), pair(["none", "none"])), (Some(32.0), Some(-32.0)));
    }

    #[test]
    fn addon_cogs_mesh_like_create_ones() {
        KineticBlock::new("apitest:wheel").no_shaft().cog(Cog::Large).define();
        KineticBlock::new("apitest:pinion").cog(Cog::Small).define();
        let n = nodes(&[
            (IVec3::new(0, -1, 0), "create:creative_motor[facing=up,rpm=p16]"),
            (IVec3::ZERO, "create:large_cogwheel[axis=y]"),
            (IVec3::new(1, 0, 1), "apitest:pinion[axis=y]"),
            (IVec3::new(2, 0, 1), "create:cogwheel[axis=y]"),
            (IVec3::new(3, 0, 2), "apitest:wheel[axis=y]"),
        ]);
        let v = net::solve(&n);
        assert_eq!([v[&IVec3::new(1, 0, 1)], v[&IVec3::new(2, 0, 1)], v[&IVec3::new(3, 0, 2)]], [-32.0, 32.0, -16.0]);
    }

    #[test]
    fn end_ratio_works_both_ways_and_zero_disconnects() {
        KineticBlock::new("apitest:doubler").shape(|s| Shape::through(Axis::X).ratio(Direction::East, if s.is("open") { 0.0 } else { 2.0 })).define();
        let line = |facing: &str, motor: i32, end: i32, open: bool| {
            let (motor_state, middle) = (format!("create:creative_motor[facing={facing},rpm=p32]"), format!("apitest:doubler[open={open}]"));
            let n = nodes(&[(IVec3::X * motor, &motor_state), (IVec3::ZERO, &middle), (IVec3::X * end, "create:shaft[axis=x]")]);
            net::solve(&n).get(&(IVec3::X * end)).copied()
        };
        assert_eq!(line("east", -1, 1, false), Some(64.0));
        assert_eq!(line("west", 1, -1, false).map(f64::abs), Some(16.0));
        assert_eq!(line("east", -1, 1, true), None);
    }

    #[test]
    fn gearbox_sides_drive_each_other() {
        // Как шестисторонний редуктор: вал вдоль оси вдвое медленнее и в обратную сторону.
        KineticBlock::new("apitest:gearbox").shape(|_| Shape::sides(Axis::Y, |d| {
            let v = vec_of(d);
            v.element_sum() as f32 * if v.y != 0 { -0.5 } else { 1.0 }
        })).define();
        let n = nodes(&[
            (IVec3::NEG_X, "create:creative_motor[facing=east,rpm=p32]"),
            (IVec3::ZERO, "apitest:gearbox"),
            (IVec3::X, "create:shaft[axis=x]"),
            (IVec3::Z, "create:shaft[axis=z]"),
            (IVec3::NEG_Z, "create:shaft[axis=z]"),
            (IVec3::Y, "create:shaft[axis=y]"),
            (IVec3::NEG_Y, "create:shaft[axis=y]"),
        ]);
        let v = net::solve(&n);
        assert_eq!([v[&IVec3::X], v[&IVec3::Z], v[&IVec3::NEG_Z]], [-32.0, -32.0, 32.0]);
        assert_eq!([v[&IVec3::Y], v[&IVec3::NEG_Y]], [16.0, -16.0]);
    }

    #[test]
    fn split_shaft_follows_its_source_from_either_side() {
        KineticBlock::new("apitest:split").shape(|s| Shape::split(Axis::X, s.number("far").unwrap_or(0) as f32 - 1.0)).define();
        let line = |facing: &str, motor: i32, far: i32| {
            let (motor_state, middle) = (format!("create:creative_motor[facing={facing},rpm=p32]"), format!("apitest:split[far={far}]"));
            let n = nodes(&[(IVec3::X * motor, &motor_state), (IVec3::ZERO, &middle), (IVec3::X * -motor, "create:shaft[axis=x]")]);
            let v = net::solve(&n);
            (v[&IVec3::ZERO], v.get(&(IVec3::X * -motor)).copied())
        };
        for (facing, motor) in [("east", -1), ("west", 1)] {
            let (own, same) = line(facing, motor, 2);
            assert_eq!(own.abs(), 32.0);
            assert_eq!(same, Some(own));
            assert_eq!(line(facing, motor, 0), (own, Some(-own)));
            assert_eq!(line(facing, motor, 1), (own, None));
        }
    }

    #[test]
    fn outer_cog_turns_apart_from_the_shaft() {
        KineticBlock::new("apitest:outer").shape(|_| Shape::through(Axis::X)).outer_cog(|s| s.number("n").unwrap_or(0) as f32 / 4.0).define();
        let cog = IVec3::Y;
        // Мотор на валу либо на шестерне рядом с наружной.
        let run = |n: u8, rpm: i32, by_shaft: bool| {
            let (middle, motor) = (format!("apitest:outer[n={n}]"), format!("create:creative_motor[facing=east,rpm=p{rpm}]"));
            let mut all = nodes(&[(IVec3::ZERO, &middle), (cog, "create:cogwheel[axis=x]"), (IVec3::X, "create:shaft[axis=x]"), (if by_shaft { IVec3::NEG_X } else { cog - IVec3::X }, &motor)]);
            net::add_outer(&mut all);
            let v = net::solve(&all);
            [IVec3::X, net::OUTER, cog].map(|p| v.get(&p).copied())
        };
        assert_eq!(run(4, 32, true), [Some(32.0), Some(32.0), Some(-32.0)]);
        assert_eq!(run(1, 32, true), [Some(32.0), Some(8.0), Some(-8.0)]);
        assert_eq!(run(1, 32, false), [Some(-128.0), Some(-32.0), Some(32.0)]);
        // 0 — расцеплены, и каждая половина живёт сама.
        assert_eq!(run(0, 32, true), [Some(32.0), None, None]);
        assert_eq!(run(0, 32, false), [None, Some(-32.0), Some(32.0)]);
        // Вал пошёл бы вчетверо быстрее 128: расцепляется, а не ломается.
        assert_eq!(run(1, 128, false), [None, Some(-128.0), Some(128.0)]);
    }

    #[test]
    fn opposed_outer_cog_breaks_whole_block() {
        KineticBlock::new("apitest:outer_pair").shape(|_| Shape::through(Axis::X)).outer_cog(|_| 1.0).define();
        let mut all = nodes(&[
            (IVec3::NEG_X, "create:creative_motor[facing=east,rpm=p32]"),
            (IVec3::new(-1, 1, 0), "create:creative_motor[facing=east,rpm=p32]"),
            (IVec3::Y, "create:cogwheel[axis=x]"),
        ]);
        let known = all.clone();
        all.insert(IVec3::ZERO, net::parse("apitest:outer_pair").unwrap());
        net::add_outer(&mut all);
        let (speeds, _, broken) = net::solve_breaking(&all, &HashMap::new(), &HashMap::new(), &known);
        assert_eq!(broken, [IVec3::ZERO]);
        assert_eq!((speeds.get(&net::OUTER), speeds.get(&IVec3::Y)), (None, Some(&32.0)));
    }

    #[test]
    fn stress_follows_the_block_state() {
        KineticBlock::new("apitest:battery").front_shaft().stress_by(|s| if s.is("on") { (0.0, 32.0) } else { (64.0, 0.0) }).define();
        let of = |on: bool| parse(&format!("apitest:battery[facing=up,on={on}]")).unwrap().kind;
        assert_eq!([false, true].map(|on| (net::impact(of(on)), net::capacity(of(on)))), [(64.0, 0.0), (0.0, 32.0)]);
    }

    #[test]
    fn live_values_replace_declared_until_block_is_gone() {
        KineticBlock::new("apitest:live").front_shaft().stress_capacity(4.0).define();
        let at = IVec3::new(5, 0, 0);
        LIVE.lock().unwrap().entry("apitest:dim".into()).or_default().insert(at, Live { rpm: Some(-48.0), capacity: Some(10.0), ..Live::default() });
        let mut n = nodes(&[(at, "apitest:live[facing=up]")]);
        prepare("apitest:dim", &mut n);
        assert_eq!((net::fixed_speed(&n[&at]), net::capacity(n[&at].kind)), (Some(-48.0), 10.0));
        prepare("apitest:dim", &mut HashMap::new());
        assert!(LIVE.lock().unwrap()["apitest:dim"].is_empty());
    }
}
