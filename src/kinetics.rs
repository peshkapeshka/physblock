//! Create (MIT) — ContraptionControlsRenderer.
//! Create (MIT) — AllBlocks, MechanicalCrafterBlock, ICogWheel.
//! Create (MIT) — RollerRenderer, RollerActorVisual, AllPartialModels.
//! Create (MIT) — SequencedGearshiftBlockEntity, SplitShaftBlockEntity, KineticBlockEntity.copySequenceContextFrom.
//! Create (MIT) — HosePulleyBlock, HosePulleyBlockEntity, HosePulleyFluidHandler, HosePulleyRenderer.
//! Create (MIT) — AllPartialModels (WhistleRenderer).
//! Create (MIT) — PoweredShaftBlockEntity, GeneratingKineticBlockEntity, AllPartialModels.
//! Create (MIT) — AllPartialModels (DeskBellRenderer, TableClothRenderer).
//! Create (MIT) — RotationPropagator, KineticNetwork (какой источник ведёт сеть, что ломается).
//! Create (MIT) — GantryCarriageRenderer (поворот шестерён каретки на теле).
//! Кинетика блоков Create: валы, шестерни, большие шестерни, творческий мотор и пропеллеры
//! Aeronautics.
//!
//! Правила передачи вращения — как в Create (поведение описано по его документации и
//! игре; код не переносился):
//!  * вал передаёт вращение вдоль своей оси — валу, шестерне, мотору, пропеллеру, смотрящим
//!    на него своей осью;
//!  * две малые шестерни с общей осью, стоящие рядом в плоскости колеса, крутятся в разные
//!    стороны с той же скоростью;
//!  * малая шестерня по диагонали от большой (та же ось) крутится вдвое быстрее и в другую
//!    сторону;
//!  * две большие шестерни с перпендикулярными осями, стоящие по диагонали в плоскости этих
//!    осей, передают вращение один к одному;
//!  * мотор задаёт скорость своей сети; две несогласные скорости в одной сети (или больше
//!    256 об/мин) — сеть стоит.
//!
//! Скорость везде — обороты в минуту вокруг положительного направления оси блока
//! (против часовой стрелки, если смотреть с её положительного конца); за тик это
//! `rpm * 0.3` градуса.
//!
//! Сервер каждый тик собирает кинетические блоки из тиков их блок-сущностей
//! (`record`), в начале следующего тика уровня считает сети (`solve`) и рассылает
//! крутящиеся блоки клиентам (`KineticMsg`).

use crate::cfg;
use mod_api::PayloadCodec;
use rapier3d_f64::glamx::IVec3;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Mutex;

/// Наибольшая скорость (`maxRotationSpeed`).
pub fn max_rpm() -> f64 {
    cfg::MAX_ROTATION_SPEED.get() as f64
}
/// Скорость творческого мотора по модулю: от 1 до 256 (как в Create).
pub const MOTOR_MAX: i32 = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Shaft,
    Cog,
    LargeCog,
    Motor,
    Propeller { andesite: bool },
    /// Коробка передач: валы во все стороны, кроме оси `axis`.
    Gearbox,
    /// Вентилятор в корпусе: дует в сторону `facing` (ось и знак), вал сзади.
    Fan,
    /// Сегмент механического ремня.
    Belt(Belt),
    /// Ручка: вал сзади (против `facing`); `rpm` — скорость, которую она даёт сейчас.
    Crank,
    /// Цепной привод (или регулируемый, `gearshift`): часть цепочки и ось связи
    /// (`axis_along_first`). У регулируемого `rpm` — сила сигнала редстоуна.
    Chain { gearshift: bool, part: ChainPart, first: bool },
    /// Водяное колесо (большое — 3×3); `rpm` — скорость, которую даёт поток.
    WaterWheel { large: bool },
    /// Механический пресс: вал вдоль оси `facing`.
    Press,
    /// Вал в корпусе, реверсивный редуктор, сцепление (`reversed` — есть сигнал редстоуна).
    Split(Split),
    /// Поворотный стол: вал снизу.
    Turntable,
    /// Спидометр (или стрессометр, `stress`): стрелка на гранях (`facing`), вал по оси.
    /// Спидометр, стрессометр и жидкостный вентиль (`valve`): все — `DirectionalAxisKineticBlock`.
    Gauge { facing: u8, along: bool, stress: bool, valve: bool },
    /// Лебёдка Create Simulated (`RopeWinchBlock`: DirectionalAxisKineticBlock): вал насквозь
    /// поперёк `facing`, верёвка — в сторону `facing` (src/rope.rs).
    Winch { facing: u8, along: bool },
    /// Крепление колеса Create Offroad (`WheelMountBlock`: HorizontalKineticBlock): колесо
    /// в сторону `facing`, вал сзади (src/wheel.rs).
    WheelMount { facing: u8 },
    /// Шестерня в корпусе (`EncasedCogwheelBlock`): малая или большая, андезитовая или
    /// латунная; валы наружу — по оси вверх (`top`, к плюсу) и вниз (`bottom`, к минусу).
    /// Чей корпус — см. [`casing`].
    EncasedCog { large: bool, casing: u8, top: bool, bottom: bool },
    /// Регулятор скорости вращения: вал по горизонтальной оси, большая шестерня над ним
    /// крутится со скоростью `rpm` (`SpeedControllerBlockEntity`).
    SpeedController,
    /// Механический насос (`PumpBlock`): малая шестерня по оси `facing`, гонит жидкость к нему.
    Pump { facing: u8 },
    /// Механическое табло (`FlapDisplayBlock`): малая шестерня без вала по оси `facing`.
    Board { facing: u8 },
    Crafter { facing: u8 },
    /// Маховик (`FlywheelBlock`): вал насквозь, большое колесо из OBJ-модели Create.
    Flywheel,
    /// Цепной конвейер (`ChainConveyorBlock`): ось Y, валы сверху и снизу, цепи к другим
    /// конвейерам — дальние связи сети (src/chainconv.rs).
    ChainConveyor,
    /// Подшипник (механический или ветряной): вал сзади, постройка спереди (`facing`).
    /// У ветряного `rpm` — скорость, которую дают паруса собранной мельницы.
    Bearing { windmill: bool },
    /// Часовой подшипник: вал сзади, стрелки спереди (`facing`).
    Clock,
    /// Механический поршень: вал поперёк (`facing` + `axis_along_first`, как у спидометра).
    Piston { sticky: bool, facing: u8 },
    /// Канатный шкив: вал по горизонтальной оси `axis`, канат вниз.
    Pulley,
    /// Вал портального крана (`gantry_shaft`): вал по оси `facing`.
    GantryShaft,
    /// Каретка портального крана: вал поперёк (`facing` + `axis_along_first`), рельс сзади.
    Gantry { facing: u8 },
    /// Шкив лифта: вал поперёк горизонтального `facing`, кабина внизу.
    Elevator { facing: u8 },
    /// Шланговый шкив (`HosePulleyBlock`): вал только с `facing.getClockWise()`, труба — с
    /// противоположной стороны, шланг вниз.
    Hose { facing: u8 },
    /// Механический бур: вал сзади, бур спереди (`facing`).
    Drill,
    /// Механическая пила: смотрит в `facing`; у горизонтальной вал сзади, у вертикальной —
    /// поперёк (`axis_along_first`, как у поршня).
    Saw { facing: u8 },
    /// Автономный активатор (`DeployerBlock`: DirectionalAxisKineticBlock).
    Deployer { facing: u8 },
    /// Механический комбайн (`facing` — горизонтальный): работает только на движущейся
    /// постройке, валов нет.
    Harvester,
    Roller,
    /// Механический плуг: как комбайн, без валов.
    Plough,
    /// Часы с кукушкой: циферблат в сторону `facing`, вал сзади.
    Cuckoo,
    /// Механический миксер: шестерня без вала по оси Y.
    Mixer,
    /// Жернова: шестерня по оси Y, вал снизу.
    Millstone,
    /// Баллон (`BacktankBlock`: HorizontalKineticBlock): вал только сверху, ось Y.
    Backtank { netherite: bool, facing: u8 },
    /// Дробильное колесо: вал по оси `axis` с обеих сторон.
    CrushingWheel,
    /// Механическая рука: шестерня по оси Y, вал снизу.
    Arm,
    /// Метатель: бросает в сторону `facing` (горизонтальный), вал поперёк.
    Ejector { facing: u8 },
    /// Блок аддона (src/api/kinetics.rs).
    Addon(crate::api::kinetics::Addon),
}

/// Вал в корпусе и его разновидности (`SplitShaftBlockEntity`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Split {
    Encased { casing: u8 },
    Gearshift,
    Sequenced,
    Clutch,
}

pub const FACINGS: [&str; 6] = ["down", "up", "north", "south", "west", "east"];

/// Ось вращения блока с `facing` и `axis_along_first` (`DirectionalAxisKineticBlock`).
pub fn gauge_axis(facing_axis: usize, along: bool) -> usize {
    match facing_axis {
        0 => if along { 1 } else { 2 },
        1 => if along { 0 } else { 2 },
        _ => if along { 0 } else { 1 },
    }
}

/// Множитель половины раздельного вала в сторону `d`, если ведущая сторона — `src`
/// (`GearshiftBlockEntity`, `ClutchBlockEntity.getRotationSpeedModifier`).
pub fn split_factor(n: &Node, src: Option<IVec3>, d: IVec3, speed: f64) -> f64 {
    if let Kind::Addon(a) = n.kind {
        return if src.is_none_or(|s| s == d) || port_factor(n, d) == 0.0 { 1.0 } else { a.far_at(speed) };
    }
    let Kind::Split(k) = n.kind else { return 1.0 };
    let Some(src) = src else { return 1.0 };
    if d == src || !n.reversed {
        return 1.0;
    }
    match k {
        Split::Sequenced => n.rpm as f64,
        Split::Gearshift => -1.0,
        Split::Clutch => 0.0,
        Split::Encased { .. } => 1.0,
    }
}

/// Часть цепного привода (`ChainDriveBlock.Part`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChainPart {
    None,
    Start,
    Middle,
    End,
}

pub const CHAIN_PARTS: [(&str, ChainPart); 4] =
    [("none", ChainPart::None), ("start", ChainPart::Start), ("middle", ChainPart::Middle), ("end", ChainPart::End)];

/// Ось, вдоль которой цепной привод с осью `axis` связан с соседями
/// (`ChainDriveBlock.getConnectionAxis`).
pub fn chain_connection_axis(axis: usize, first: bool) -> usize {
    if first {
        if axis == 0 { 1 } else { 0 }
    } else if axis == 2 {
        1
    } else {
        2
    }
}

/// Цепной привод (ось, часть, ось связи) после того, как сосед со стороны `face` (ось и
/// знак) стал `nb` (`ChainDriveBlock.updateShape`; None — сосед не цепной привод).
pub fn chain_update(axis: usize, part: ChainPart, first: bool, face: (usize, i32), nb: Option<(usize, ChainPart, bool)>) -> (ChainPart, bool) {
    let (face_axis, sign) = face;
    let positive = sign > 0;
    let conn = chain_connection_axis(axis, first);
    if axis == face_axis {
        return (part, first);
    }
    let along_first = |a: usize| if a == 0 { face_axis == 1 } else { face_axis == 0 };
    let Some((oaxis, opart, ofirst)) = nb else {
        if along_first(axis) != first || part == ChainPart::None {
            return (part, first);
        }
        if part == ChainPart::Middle {
            return (if positive { ChainPart::End } else { ChainPart::Start }, first);
        }
        if (part == ChainPart::Start) == positive {
            return (ChainPart::None, first);
        }
        return (part, first);
    };
    if oaxis == face_axis {
        return (part, first);
    }
    if opart != ChainPart::None && chain_connection_axis(oaxis, ofirst) != face_axis {
        return (part, first);
    }
    let (mut part, mut first) = (part, first);
    if part == ChainPart::None {
        part = if positive { ChainPart::Start } else { ChainPart::End };
        first = along_first(axis);
    } else if conn != face_axis {
        return (part, first);
    }
    if (part == ChainPart::Start) != positive {
        part = ChainPart::Middle;
    }
    (part, first)
}

/// Связаны ли цепью цепной привод `a` и сосед `b` в стороне `d` от него
/// (`ChainDriveBlock.areBlocksConnected`).
pub fn chain_connected(a: &Node, b: &Node, d: IVec3) -> bool {
    let (Kind::Chain { part, first, .. }, Kind::Chain { first: bfirst, .. }) = (a.kind, b.kind) else { return false };
    let conn = chain_connection_axis(a.axis, first);
    if chain_connection_axis(b.axis, bfirst) != conn {
        return false;
    }
    let (axis, sign) = (0..3).find(|&i| d[i] != 0).map_or((0, 0), |i| (i, d[i].signum()));
    if axis != conn {
        return false;
    }
    (sign > 0 && matches!(part, ChainPart::Middle | ChainPart::Start)) || (sign < 0 && matches!(part, ChainPart::Middle | ChainPart::End))
}

/// Множитель регулируемого цепного привода при сигнале `signal`
/// (`ChainGearshiftBlockEntity.getModifierForSignal`); у остальных — 1.
pub fn chain_modifier(n: &Node) -> f64 {
    match n.kind {
        Kind::Chain { gearshift: true, .. } if n.rpm != 0 => 1.0 + (n.rpm as f64 + 1.0) / 16.0,
        _ => 1.0,
    }
}

/// Скорость, которую блок задаёт своей сети сам: мотор, крутящаяся ручка, колесо в потоке.
pub fn fixed_speed(n: &Node) -> Option<f64> {
    match n.kind {
        Kind::Motor => Some((n.rpm * n.dir) as f64),
        Kind::Shaft | Kind::Crank | Kind::WaterWheel { .. } | Kind::Bearing { windmill: true } if n.rpm != 0 => Some(n.rpm as f64),
        Kind::Addon(a) => Some(a.rpm()).filter(|r| *r != 0.0),
        _ => None,
    }
}

/// Наклон ремня (`slope`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Slope {
    Horizontal,
    Upward,
    Downward,
    Vertical,
    Sideways,
}

/// Часть ремня (`part`): начало, середина, конец, середина на валу.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    Start,
    Middle,
    End,
    Pulley,
}

/// Состояние сегмента ремня: куда смотрит (горизонтально: 0 — север, 1 — восток, 2 — юг,
/// 3 — запад), наклон, часть и есть ли корпус.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Belt {
    pub facing: u8,
    pub slope: Slope,
    pub part: Part,
    pub casing: bool,
}

pub const SLOPES: [(&str, Slope); 5] = [
    ("horizontal", Slope::Horizontal),
    ("upward", Slope::Upward),
    ("downward", Slope::Downward),
    ("vertical", Slope::Vertical),
    ("sideways", Slope::Sideways),
];
pub const PARTS: [(&str, Part); 4] = [("start", Part::Start), ("middle", Part::Middle), ("end", Part::End), ("pulley", Part::Pulley)];
pub const HORIZONTAL: [&str; 4] = ["north", "east", "south", "west"];

impl Belt {
    /// Единичный вектор `facing`.
    pub fn facing_vec(&self) -> IVec3 {
        match self.facing {
            0 => IVec3::NEG_Z,
            1 => IVec3::X,
            2 => IVec3::Z,
            _ => IVec3::NEG_X,
        }
    }
    /// Ось `facing` (0 — X, 2 — Z) и её знак.
    pub fn facing_axis(&self) -> (usize, i32) {
        let v = self.facing_vec();
        if v.x != 0 { (0, v.x) } else { (2, v.z) }
    }
    pub fn diagonal(&self) -> bool {
        matches!(self.slope, Slope::Upward | Slope::Downward)
    }
    /// Ось вращения ремня: Y у бокового, иначе поперёк `facing` (как у Create).
    pub fn rotation_axis(&self) -> usize {
        if self.slope == Slope::Sideways {
            1
        } else if self.facing_axis().0 == 0 {
            2
        } else {
            0
        }
    }
    /// Есть ли у сегмента вал (шкив): у всех, кроме середины.
    pub fn has_pulley(&self) -> bool {
        self.part != Part::Middle
    }
    /// Везёт ли ремень предметы и существ (вертикальный и боковой — нет).
    pub fn can_transport(&self) -> bool {
        !matches!(self.slope, Slope::Vertical | Slope::Sideways)
    }
    /// Соседний сегмент цепочки вперёд (к концу) или назад (к началу), как
    /// `BeltBlock.nextSegmentPosition` в Create. None — это край цепочки.
    pub fn next(&self, pos: IVec3, forward: bool) -> Option<IVec3> {
        if (self.part == Part::End && forward) || (self.part == Part::Start && !forward) {
            return None;
        }
        Some(pos + self.step(forward))
    }
    /// Шаг цепочки от сегмента к следующему (вперёд) или предыдущему.
    pub fn step(&self, forward: bool) -> IVec3 {
        let o = if forward { 1 } else { -1 };
        let (_, sign) = self.facing_axis();
        match self.slope {
            Slope::Vertical => IVec3::Y * sign * o,
            Slope::Upward => self.facing_vec() * o + IVec3::Y * o,
            Slope::Downward => self.facing_vec() * o - IVec3::Y * o,
            _ => self.facing_vec() * o,
        }
    }
    pub fn state_string(&self) -> String {
        let slope = SLOPES.iter().find(|s| s.1 == self.slope).map_or("horizontal", |s| s.0);
        let part = PARTS.iter().find(|p| p.1 == self.part).map_or("start", |p| p.0);
        format!(
            "create:belt[casing={},facing={},part={part},slope={slope},waterlogged=false]",
            self.casing, HORIZONTAL[self.facing as usize & 3]
        )
    }
}

/// Направление (ось, знак) по имени горизонтального `facing`.
pub fn horizontal_index(s: &str) -> Option<u8> {
    HORIZONTAL.iter().position(|h| *h == s).map(|i| i as u8)
}

/// Разбор состояния ремня.
pub fn parse_belt(state: &str) -> Option<Belt> {
    if block_of(state) != "create:belt" {
        return None;
    }
    let facing = horizontal_index(prop(state, "facing")?)?;
    let slope = SLOPES.iter().find(|s| Some(s.0) == prop(state, "slope"))?.1;
    let part = PARTS.iter().find(|p| Some(p.0) == prop(state, "part"))?.1;
    Some(Belt { facing, slope, part, casing: prop(state, "casing") == Some("true") })
}

/// Множитель скорости вала коробки передач, выходящего в сторону `d`: соседний вал там
/// крутится со скоростью коробки, умноженной на него (как `RotationPropagator` в Create).
/// У остальных блоков — 1.
pub fn port_factor(n: &Node, d: IVec3) -> f64 {
    if let Kind::Addon(a) = n.kind {
        return a.end(n.axis, d).unwrap_or(0.0);
    }
    if n.kind != Kind::Gearbox {
        return 1.0;
    }
    let axes: Vec<usize> = (0..3).filter(|&i| i != n.axis).collect();
    let (axis, sign) = (0..3).find(|&i| d[i] != 0).map_or((0, 1), |i| (i, d[i].signum()));
    if axis == axes[0] { sign as f64 } else { -sign as f64 }
}

/// Кинетический блок: вид, ось (0 — X, 1 — Y, 2 — Z), куда смотрит (у мотора и пропеллера
/// ±1 вдоль оси, иначе 0), развёрнут ли пропеллер и скорость мотора.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Node {
    pub kind: Kind,
    pub axis: usize,
    pub dir: i32,
    pub reversed: bool,
    pub rpm: i32,
}

/// Значение свойства `key` в строке состояния `ns:id[k=v,...]`.
pub fn prop<'a>(state: &'a str, key: &str) -> Option<&'a str> {
    let inner = state.split_once('[')?.1.strip_suffix(']')?;
    inner.split(',').find_map(|kv| kv.split_once('=').filter(|(k, _)| *k == key).map(|(_, v)| v))
}

pub fn block_of(state: &str) -> &str {
    state.split_once('[').map_or(state, |(b, _)| b)
}

/// Скорость мотора из свойства `rpm`: `p16` — 16, `n16` — −16.
pub fn rpm_value(s: &str) -> Option<i32> {
    let (sign, n) = match s.split_at_checked(1)? {
        ("p", n) => (1, n),
        ("n", n) => (-1, n),
        _ => return None,
    };
    n.parse::<i32>().ok().map(|v| v * sign)
}

pub fn rpm_name(v: i32) -> String {
    if v < 0 { format!("n{}", -v) } else { format!("p{v}") }
}

/// Корпуса валов и шестерён: андезитовый, латунный, дальше — цветные Loconautics.
const CREATE_CASINGS: [&str; 2] = ["create:andesite", "create:brass"];

/// Чей корпус у блока `<корпус>_encased_<что>` и что в нём.
pub(crate) fn casing(block: &str) -> Option<(u8, &str)> {
    let (name, what) = block.split_once("_encased_")?;
    let n = CREATE_CASINGS.iter().position(|c| *c == name).or_else(|| crate::addons::loconautics::bolted(name).map(|i| i + CREATE_CASINGS.len()))?;
    Some((n as u8, what))
}

/// Начало имени корпуса и его блоков.
pub(crate) fn casing_name(casing: u8) -> String {
    let n = usize::from(casing);
    CREATE_CASINGS.get(n).map_or_else(|| crate::addons::loconautics::bolted_name(n - CREATE_CASINGS.len()), |c| (*c).to_owned())
}

/// Каким корпусом станет предмет в руке.
pub(crate) fn casing_of_item(item: &str) -> Option<u8> {
    let name = item.strip_suffix("_casing")?;
    casing(&format!("{name}_encased_shaft")).map(|(n, _)| n)
}

/// Звук постановки корпуса (`EncasableBlock.playEncaseSound`).
pub(crate) fn casing_sound(casing: u8) -> &'static str {
    if usize::from(casing) < CREATE_CASINGS.len() { "minecraft:block.wood.place" } else { "minecraft:block.netherite_block.place" }
}

fn axis_index(s: &str) -> Option<usize> {
    match s {
        "x" => Some(0),
        "y" => Some(1),
        "z" => Some(2),
        _ => None,
    }
}

/// Направление `facing` как (ось, знак).
pub fn facing_axis(s: &str) -> Option<(usize, i32)> {
    match s {
        "east" => Some((0, 1)),
        "west" => Some((0, -1)),
        "up" => Some((1, 1)),
        "down" => Some((1, -1)),
        "south" => Some((2, 1)),
        "north" => Some((2, -1)),
        _ => None,
    }
}

pub fn parse(state: &str) -> Option<Node> {
    let kind = match block_of(state) {
        "create:shaft" | crate::engine::POWERED | crate::girders::ENCASED => Kind::Shaft,
        "create:cogwheel" => Kind::Cog,
        "create:large_cogwheel" => Kind::LargeCog,
        "create:creative_motor" => Kind::Motor,
        "aeronautics:wooden_propeller" => Kind::Propeller { andesite: false },
        "aeronautics:andesite_propeller" => Kind::Propeller { andesite: true },
        "create:gearbox" => Kind::Gearbox,
        "create:encased_fan" => Kind::Fan,
        "create:belt" => Kind::Belt(parse_belt(state)?),
        "create:hand_crank" => Kind::Crank,
        b if crate::valve::is_handle(b) => Kind::Crank,
        "create:encased_chain_drive" | "create:adjustable_chain_gearshift" => Kind::Chain {
            gearshift: block_of(state) == "create:adjustable_chain_gearshift",
            part: CHAIN_PARTS.iter().find(|p| Some(p.0) == prop(state, "part"))?.1,
            first: prop(state, "axis_along_first") == Some("true"),
        },
        "create:water_wheel" => Kind::WaterWheel { large: false },
        "create:large_water_wheel" => Kind::WaterWheel { large: true },
        "create:mechanical_press" => Kind::Press,
        "create:mechanical_bearing" => Kind::Bearing { windmill: false },
        "create:windmill_bearing" => Kind::Bearing { windmill: true },
        "create:clockwork_bearing" => Kind::Clock,
        "create:mechanical_piston" | "create:sticky_mechanical_piston" => Kind::Piston {
            sticky: block_of(state) == "create:sticky_mechanical_piston",
            facing: FACINGS.iter().position(|f| Some(*f) == prop(state, "facing"))? as u8,
        },
        "create:rope_pulley" => Kind::Pulley,
        crate::fluids::HOSE => Kind::Hose { facing: FACINGS.iter().position(|f| Some(*f) == prop(state, "facing"))? as u8 },
        "create:elevator_pulley" => Kind::Elevator { facing: FACINGS.iter().position(|f| Some(*f) == prop(state, "facing"))? as u8 },
        "create:gantry_shaft" => Kind::GantryShaft,
        "create:mechanical_drill" => Kind::Drill,
        "create:mechanical_harvester" => Kind::Harvester,
        crate::roller::ID => Kind::Roller,
        "create:mechanical_plough" => Kind::Plough,
        "create:cuckoo_clock" | crate::mysterious_clock::ID => Kind::Cuckoo,
        "create:mechanical_mixer" => Kind::Mixer,
        "create:millstone" => Kind::Millstone,
        crate::backtank::COPPER | crate::backtank::NETHERITE => Kind::Backtank {
            netherite: block_of(state) == crate::backtank::NETHERITE,
            facing: FACINGS.iter().position(|f| Some(*f) == prop(state, "facing"))? as u8,
        },
        "create:crushing_wheel" => Kind::CrushingWheel,
        "create:mechanical_arm" => Kind::Arm,
        "create:weighted_ejector" => Kind::Ejector { facing: FACINGS.iter().position(|f| Some(*f) == prop(state, "facing"))? as u8 },
        "create:deployer" => Kind::Deployer { facing: FACINGS.iter().position(|f| Some(*f) == prop(state, "facing"))? as u8 },
        "create:mechanical_saw" => Kind::Saw { facing: FACINGS.iter().position(|f| Some(*f) == prop(state, "facing"))? as u8 },
        "create:gantry_carriage" => Kind::Gantry { facing: FACINGS.iter().position(|f| Some(*f) == prop(state, "facing"))? as u8 },
        b if casing(b).is_some_and(|(_, what)| what == "shaft") => Kind::Split(Split::Encased { casing: casing(b)?.0 }),
        "create:sequenced_gearshift" => Kind::Split(Split::Sequenced),
        "create:gearshift" => Kind::Split(Split::Gearshift),
        "create:clutch" => Kind::Split(Split::Clutch),
        "create:turntable" => Kind::Turntable,
        "create:speedometer" | "create:stressometer" | crate::fluids::VALVE => Kind::Gauge {
            valve: block_of(state) == crate::fluids::VALVE,
            facing: FACINGS.iter().position(|f| Some(*f) == prop(state, "facing"))? as u8,
            along: prop(state, "axis_along_first") == Some("true"),
            stress: block_of(state) == "create:stressometer",
        },
        b if casing(b).is_some_and(|(_, what)| matches!(what, "cogwheel" | "large_cogwheel")) => Kind::EncasedCog {
            large: block_of(state).ends_with("large_cogwheel"),
            casing: casing(b)?.0,
            top: prop(state, "top_shaft") == Some("true"),
            bottom: prop(state, "bottom_shaft") == Some("true"),
        },
        "create:rotation_speed_controller" => Kind::SpeedController,
        "offroad:wheel_mount" => Kind::WheelMount { facing: FACINGS.iter().position(|f| Some(*f) == prop(state, "facing"))? as u8 },
        "simulated:rope_winch" => Kind::Winch {
            facing: FACINGS.iter().position(|f| Some(*f) == prop(state, "facing"))? as u8,
            along: prop(state, "axis_along_first") == Some("true"),
        },
        "create:flywheel" => Kind::Flywheel,
        "create:chain_conveyor" => Kind::ChainConveyor,
        crate::crafter::ID => Kind::Crafter { facing: FACINGS.iter().position(|f| Some(*f) == prop(state, "facing"))? as u8 },
        "create:display_board" => Kind::Board { facing: FACINGS.iter().position(|f| Some(*f) == prop(state, "facing"))? as u8 },
        "create:mechanical_pump" => Kind::Pump { facing: FACINGS.iter().position(|f| Some(*f) == prop(state, "facing"))? as u8 },
        _ => return crate::api::kinetics::parse(state),
    };
    let node = match kind {
        Kind::Shaft | Kind::Cog | Kind::LargeCog | Kind::Gearbox | Kind::Chain { .. } | Kind::WaterWheel { large: true } | Kind::Pulley | Kind::CrushingWheel | Kind::Flywheel => {
            Node { kind, axis: axis_index(prop(state, "axis")?)?, dir: 0, reversed: false, rpm: 0 }
        }
        Kind::Fan | Kind::Crank | Kind::WaterWheel { large: false } | Kind::Press | Kind::Bearing { .. } | Kind::Clock | Kind::GantryShaft | Kind::Drill | Kind::Harvester | Kind::Roller | Kind::Plough | Kind::Cuckoo => {
            let (axis, dir) = facing_axis(prop(state, "facing")?)?;
            // У рельса портального крана `reversed` — под сигналом (`powered`).
            let reversed = kind == Kind::GantryShaft && prop(state, "powered") == Some("true");
            Node { kind, axis, dir, reversed, rpm: 0 }
        }
        Kind::Belt(b) => Node { kind, axis: b.rotation_axis(), dir: 0, reversed: false, rpm: 0 },
        Kind::ChainConveyor => Node { kind, axis: 1, dir: 0, reversed: false, rpm: 0 },
        Kind::Split(Split::Sequenced) => Node {
            kind,
            axis: if prop(state, "vertical") == Some("true") { 1 } else { axis_index(prop(state, "axis")?)? },
            dir: 0, reversed: true, rpm: 0,
        },
        Kind::Split(_) => Node { kind, axis: axis_index(prop(state, "axis")?)?, dir: 0, reversed: prop(state, "powered") == Some("true"), rpm: 0 },
        Kind::Turntable | Kind::Mixer | Kind::Millstone | Kind::Arm | Kind::Backtank { .. } => Node { kind, axis: 1, dir: 0, reversed: false, rpm: 0 },
        Kind::Gauge { facing, along, .. } | Kind::Winch { facing, along } => {
            let (fa, _) = facing_axis(FACINGS[facing as usize])?;
            Node { kind, axis: gauge_axis(fa, along), dir: 0, reversed: false, rpm: 0 }
        }
        Kind::Piston { facing, .. } | Kind::Gantry { facing } | Kind::Deployer { facing } => {
            let (fa, dir) = facing_axis(FACINGS[facing as usize])?;
            let along = prop(state, "axis_along_first") == Some("true");
            Node { kind, axis: gauge_axis(fa, along), dir, reversed: along, rpm: 0 }
        }
        Kind::Saw { facing } => {
            // `SawBlock.getRotationAxis`: у горизонтальной — ось `facing`, у вертикальной —
            // как у `DirectionalAxisKineticBlock`.
            let (fa, dir) = facing_axis(FACINGS[facing as usize])?;
            let along = prop(state, "axis_along_first") == Some("true");
            let axis = if fa == 1 { gauge_axis(fa, along) } else { fa };
            Node { kind, axis, dir, reversed: along, rpm: 0 }
        }
        Kind::WheelMount { facing } => {
            // `WheelMountBlock.getRotationAxis`: ось — сама `facing`.
            let (fa, dir) = facing_axis(FACINGS[facing as usize])?;
            Node { kind, axis: fa, dir, reversed: false, rpm: 0 }
        }
        Kind::Ejector { facing } => {
            // `HorizontalKineticBlock`: ось по часовой от `facing`.
            let (fa, dir) = facing_axis(FACINGS[facing as usize])?;
            Node { kind, axis: if fa == 0 { 2 } else { 0 }, dir, reversed: false, rpm: 0 }
        }
        Kind::Elevator { facing } | Kind::Hose { facing } => {
            // `ElevatorPulleyBlock`/`HosePulleyBlock.getRotationAxis`: ось по часовой от `facing`.
            let (fa, dir) = facing_axis(FACINGS[facing as usize])?;
            Node { kind, axis: if fa == 0 { 2 } else { 0 }, dir, reversed: false, rpm: 0 }
        }
        Kind::Motor => {
            let (axis, dir) = facing_axis(prop(state, "facing")?)?;
            let rpm = prop(state, "rpm").and_then(rpm_value).unwrap_or(16);
            Node { kind, axis, dir, reversed: false, rpm }
        }
        Kind::EncasedCog { .. } => Node { kind, axis: axis_index(prop(state, "axis")?)?, dir: 0, reversed: false, rpm: 0 },
        Kind::Pump { .. } | Kind::Board { .. } | Kind::Crafter { .. } => {
            let (axis, dir) = facing_axis(prop(state, "facing")?)?;
            Node { kind, axis, dir, reversed: false, rpm: 0 }
        }
        Kind::SpeedController => {
            let axis = axis_index(prop(state, "axis")?)?;
            let rpm = prop(state, "rpm").and_then(rpm_value).unwrap_or(16);
            Node { kind, axis, dir: 0, reversed: false, rpm }
        }
        // Блок аддона уже разобран целиком (`api::kinetics::parse`).
        Kind::Addon(_) => return None,
        Kind::Propeller { .. } => {
            let (axis, dir) = facing_axis(prop(state, "facing")?)?;
            Node { kind, axis, dir, reversed: prop(state, "reversed") == Some("true"), rpm: 0 }
        }
    };
    Some(node)
}

pub fn unit(axis: usize) -> IVec3 {
    let mut v = IVec3::ZERO;
    v[axis] = 1;
    v
}

/// Есть ли у блока вал, выходящий в сторону `d` (единичный вектор).
pub fn port(n: &Node, d: IVec3) -> bool {
    let a = unit(n.axis);
    match n.kind {
        Kind::Shaft | Kind::Cog | Kind::LargeCog | Kind::Flywheel | Kind::ChainConveyor => d == a || d == -a,
        Kind::Motor => d == a * n.dir,
        Kind::Propeller { .. } | Kind::Fan => d == -a * n.dir,
        Kind::Gearbox => d[n.axis] == 0,
        Kind::Belt(b) => b.has_pulley() && (d == a || d == -a),
        Kind::Crank | Kind::Bearing { .. } | Kind::Clock | Kind::Drill | Kind::Cuckoo | Kind::WheelMount { .. } => d == -a * n.dir,
        Kind::Harvester | Kind::Roller | Kind::Plough => false,
        Kind::Saw { facing } => {
            if FACINGS[facing as usize] == "up" || FACINGS[facing as usize] == "down" {
                d == a || d == -a
            } else {
                d == -a * n.dir
            }
        }
        Kind::Piston { .. } | Kind::Pulley | Kind::GantryShaft | Kind::Gantry { .. } | Kind::Elevator { .. } | Kind::Deployer { .. } => d == a || d == -a,
        // `HosePulleyBlock.hasShaftTowards`: только `facing.getClockWise()`.
        Kind::Hose { facing } => crate::hose::facing_vec(facing).is_some_and(|f| d == crate::hose::clockwise(f)),
        Kind::Chain { .. } | Kind::WaterWheel { .. } | Kind::Press | Kind::Split(_) | Kind::Gauge { .. } | Kind::Winch { .. } => d == a || d == -a,
        Kind::Turntable | Kind::Millstone => d == IVec3::NEG_Y,
        // `BacktankBlock.hasShaftTowards`: только `UP`.
        Kind::Backtank { .. } => d == IVec3::Y,
        Kind::Mixer | Kind::Arm => false,
        Kind::CrushingWheel | Kind::Ejector { .. } | Kind::SpeedController => d == a || d == -a,
        // `EncasedCogwheelBlock.hasShaftTowards`: плюс оси — верхний вал, минус — нижний.
        Kind::EncasedCog { top, bottom, .. } => (d == a && top) || (d == -a && bottom),
        // Насос — шестерня без вала (`PumpBlock` как `ICogWheel`).
        Kind::Pump { .. } | Kind::Board { .. } | Kind::Crafter { .. } => false,
        Kind::Addon(k) => k.end(n.axis, d).is_some(),
    }
}

/// `GantryCarriageBlockEntity.getGantryPinionModifier`: рельс (ось, сторона `facing`) и
/// каретка (ось и сторона `facing`).
pub fn gantry_pinion(shaft_axis: usize, shaft_dir: i32, pin_axis: usize, pin_dir: i32) -> f64 {
    let m = shaft_dir as f64;
    let flip = match shaft_axis {
        // Y: шестерня на север или восток.
        1 => (pin_axis == 2 && pin_dir < 0) || (pin_axis == 0 && pin_dir > 0),
        // X: вниз или на юг.
        0 => (pin_axis == 1 && pin_dir < 0) || (pin_axis == 2 && pin_dir > 0),
        // Z: вверх или на запад.
        _ => (pin_axis == 1 && pin_dir > 0) || (pin_axis == 0 && pin_dir < 0),
    };
    if flip { -m } else { m }
}

/// Наружная шестерня блока аддона — второй узел той же клетки, под ключом «клетка + OUTER».
/// Столько по высоте не бывает ни в мире, ни на участке тела.
pub(crate) const OUTER: IVec3 = IVec3::new(0, 1 << 24, 0);

/// Наружная ли это шестерня.
pub(crate) fn is_outer(p: IVec3) -> bool {
    p.y >= OUTER.y / 2
}

/// Клетка узла.
pub(crate) fn cell_of(p: IVec3) -> IVec3 {
    if is_outer(p) { p - OUTER } else { p }
}

/// Наружная шестерня блока, если она у него есть.
pub(crate) fn outer_node(n: &Node) -> Option<Node> {
    let Kind::Addon(a) = n.kind else { return None };
    Some(Node { kind: Kind::Addon(a.outer()?), ..*n })
}

/// Добавить блокам их наружные шестерни.
pub(crate) fn add_outer(nodes: &mut HashMap<IVec3, Node>) {
    let more: Vec<_> = nodes.iter().filter_map(|(p, n)| Some((*p + OUTER, outer_node(n)?))).collect();
    nodes.extend(more);
}

/// Передача между соседями: скорость `b` = скорость `a` × ответ. None — не связаны.
pub fn link(pa: IVec3, a: &Node, pb: IVec3, b: &Node) -> Option<f64> {
    if pa.y.abs_diff(pb.y) == OUTER.y as u32 && cell_of(pa) == cell_of(pb) {
        let Kind::Addon(k) = a.kind else { return None };
        let r = k.gear().filter(|r| *r != 0.0)?;
        return Some(if is_outer(pb) { r } else { 1.0 / r });
    }
    let (pa, pb) = (cell_of(pa), cell_of(pb));
    let d = pb - pa;
    let l1 = d.x.abs() + d.y.abs() + d.z.abs();
    if l1 == 1 && port(a, d) && port(b, -d) {
        // У всех, кроме блоков аддонов, множители — ±1.
        return Some(port_factor(a, d) / port_factor(b, -d));
    }
    // Рельс под сигналом и каретка на нём — шестерня на рейке (`GantryShaftBlockEntity
    // .propagateRotationTo`, `getGantryPinionModifier`).
    if l1 == 1 {
        let pinion = |shaft: &Node, carriage: &Node, d: IVec3| -> Option<f64> {
            let Kind::Gantry { facing } = carriage.kind else { return None };
            let (ca, cd) = facing_axis(FACINGS[facing as usize])?;
            (shaft.kind == Kind::GantryShaft && shaft.reversed && unit(ca) * cd == d && ca != shaft.axis).then(|| gantry_pinion(shaft.axis, shaft.dir, ca, cd))
        };
        if let Some(m) = pinion(a, b, d).or_else(|| pinion(b, a, -d)) {
            return Some(m);
        }
    }
    // Сегменты одного ремня крутятся вместе.
    if let (Kind::Belt(ba), Kind::Belt(bb)) = (a.kind, b.kind) {
        let linked = [true, false].into_iter().any(|fwd| ba.next(pa, fwd) == Some(pb) && bb.next(pb, !fwd) == Some(pa));
        return linked.then_some(1.0);
    }
    // Цепной привод: связанные цепью крутятся в одну сторону, регулируемый меняет скорость.
    if matches!(a.kind, Kind::Chain { .. }) && matches!(b.kind, Kind::Chain { .. }) {
        return (l1 == 1 && chain_connected(a, b, d)).then(|| chain_modifier(a) / chain_modifier(b));
    }
    let same_axis = a.axis == b.axis;
    let in_plane = same_axis && d[a.axis] == 0;
    match (a.kind, b.kind) {
        (x, y) if small_cog(x) && small_cog(y) && in_plane && l1 == 1 => Some(-1.0),
        (x, y) if large_cog(x) && small_cog(y) && in_plane && l1 == 2 && d.abs().max_element() == 1 => Some(-2.0),
        (x, y) if small_cog(x) && large_cog(y) && in_plane && l1 == 2 && d.abs().max_element() == 1 => Some(-0.5),
        (x, y) if large_cog(x) && large_cog(y) && !same_axis => {
            let third = 3 - a.axis - b.axis;
            let (da, db) = (d[a.axis], d[b.axis]);
            (da.abs() == 1 && db.abs() == 1 && d[third] == 0).then(|| db as f64 / da as f64)
        }
        _ => None,
    }
}

/// Малая шестерня (`ICogWheel` без `isLargeCog`): цепляется с соседними по зубьям.
pub fn small_cog(k: Kind) -> bool {
    if let Kind::Addon(a) = k {
        return a.cog == crate::api::kinetics::Cog::Small;
    }
    matches!(k, Kind::Cog | Kind::Mixer | Kind::Millstone | Kind::Arm | Kind::Pump { .. } | Kind::Board { .. } | Kind::Crafter { .. } | Kind::EncasedCog { large: false, .. })
}

/// Большая шестерня (`ICogWheel.isLargeCog`), в корпусе или без.
pub fn large_cog(k: Kind) -> bool {
    if let Kind::Addon(a) = k {
        return a.cog == crate::api::kinetics::Cog::Large;
    }
    matches!(k, Kind::LargeCog | Kind::EncasedCog { large: true, .. })
}

/// Регулятор скорости `a` ведёт большую шестерню `b` над собой (`isLargeCogToSpeedController`):
/// её ось горизонтальна и поперёк оси регулятора. Ответ — её скорость.
pub fn controller_drive(a: &Node, b: &Node, d: IVec3) -> Option<f64> {
    (a.kind == Kind::SpeedController && d == IVec3::Y && large_cog(b.kind) && b.axis != 1 && b.axis != a.axis).then_some(a.rpm as f64)
}

// ───────────────────────── нагрузка ─────────────────────────

/// Нагрузка блока на сеть, ед. на об/мин (`stressValues.v2.impact` Create, у аддонов — их
/// значения по умолчанию).
pub fn impact(k: Kind) -> f64 {
    macro_rules! of {
        ($block:literal) => {
            const { cfg::Stress::impact($block) }.get()
        };
    }
    match k {
        Kind::WheelMount { .. } => of!("wheel_mount"),
        Kind::Winch { .. } => of!("rope_winch"),
        Kind::Propeller { andesite: true, .. } => of!("andesite_propeller"),
        Kind::Propeller { .. } => of!("wooden_propeller"),
        Kind::Shaft => of!("shaft"),
        Kind::Cog => of!("cogwheel"),
        Kind::LargeCog => of!("large_cogwheel"),
        Kind::Gearbox => of!("gearbox"),
        Kind::Fan => of!("encased_fan"),
        Kind::Belt(_) => of!("belt"),
        Kind::Chain { gearshift: false, .. } => of!("encased_chain_drive"),
        Kind::Chain { gearshift: true, .. } => of!("adjustable_chain_gearshift"),
        Kind::Press => of!("mechanical_press"),
        Kind::Split(Split::Gearshift) => of!("gearshift"),
        Kind::Split(Split::Sequenced) => of!("sequenced_gearshift"),
        Kind::Split(Split::Clutch) => of!("clutch"),
        Kind::Turntable => of!("turntable"),
        Kind::Gauge { valve: true, .. } => 0.0,
        Kind::Gauge { stress: false, .. } => of!("speedometer"),
        Kind::Gauge { stress: true, .. } => of!("stressometer"),
        Kind::SpeedController => of!("rotation_speed_controller"),
        Kind::Pump { .. } => of!("mechanical_pump"),
        Kind::Board { .. } => of!("display_board"),
        Kind::Crafter { .. } => of!("mechanical_crafter"),
        Kind::Flywheel => of!("flywheel"),
        Kind::ChainConveyor => of!("chain_conveyor"),
        Kind::Bearing { windmill: false } => of!("mechanical_bearing"),
        Kind::Clock => of!("clockwork_bearing"),
        Kind::Piston { sticky: false, .. } => of!("mechanical_piston"),
        Kind::Piston { sticky: true, .. } => of!("sticky_mechanical_piston"),
        Kind::Pulley => of!("rope_pulley"),
        Kind::GantryShaft => of!("gantry_shaft"),
        Kind::Elevator { .. } => of!("elevator_pulley"),
        Kind::Hose { .. } => of!("hose_pulley"),
        Kind::Drill => of!("mechanical_drill"),
        Kind::Saw { .. } => of!("mechanical_saw"),
        Kind::Deployer { .. } => of!("deployer"),
        Kind::Cuckoo => of!("cuckoo_clock"),
        Kind::Mixer => of!("mechanical_mixer"),
        Kind::Millstone => of!("millstone"),
        Kind::Backtank { netherite: false, .. } => of!("copper_backtank"),
        Kind::Backtank { netherite: true, .. } => of!("netherite_backtank"),
        Kind::CrushingWheel => of!("crushing_wheel"),
        Kind::Arm => of!("mechanical_arm"),
        Kind::Ejector { .. } => of!("weighted_ejector"),
        Kind::Addon(a) => a.impact(),
        _ => 0.0,
    }
}

/// Мощность источника, ед. на об/мин (`stressValues.v2.capacity`).
pub fn capacity(k: Kind) -> f64 {
    macro_rules! of {
        ($block:literal) => {
            const { cfg::Stress::capacity($block) }.get()
        };
    }
    match k {
        Kind::Motor => of!("creative_motor"),
        Kind::Crank => of!("hand_crank"),
        Kind::WaterWheel { large: false } => of!("water_wheel"),
        Kind::WaterWheel { large: true } => of!("large_water_wheel"),
        Kind::Bearing { windmill: true } => of!("windmill_bearing"),
        Kind::Addon(a) => a.capacity(),
        _ => 0.0,
    }
}

/// Нагрузка и мощность одной сети (`KineticNetwork`), в ед.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stress {
    pub stress: f64,
    pub capacity: f64,
}

impl Stress {
    /// Перегружена (`overStressed`): нагрузка больше мощности; без `disableStress`.
    pub fn over(&self) -> bool {
        !cfg::DISABLE_STRESS.get() && self.stress > self.capacity + 1e-6
    }
}

/// Сеть: её нагрузка и блоки с «теоретической» скоростью (какой она была бы без перегрузки).
#[derive(Clone, Debug, Default)]
pub struct Net {
    pub stress: Stress,
    pub cells: HashMap<IVec3, f64>,
    /// Блоки на выходе последовательной передачи → её позиция.
    pub sequences: HashMap<IVec3, IVec3>,
}

/// Скорости всех крутящихся блоков. Блоки сетей без мотора, перегруженных сетей и сломанные
/// встречным вращением или превышением скорости в ответ не попадают.
pub fn solve(nodes: &HashMap<IVec3, Node>) -> HashMap<IVec3, f64> {
    solve_nets(nodes).0
}

/// Скорости (как `solve`) и сети с нагрузкой. Мощность источника — его мощность × |его
/// скорость|, нагрузка блока — нагрузка × |его скорость| (`getActualCapacityOf`,
/// `getActualStressOf`). Перегруженная сеть стоит вся.
pub fn solve_nets(nodes: &HashMap<IVec3, Node>) -> (HashMap<IVec3, f64>, Vec<Net>) {
    solve_nets_with(nodes, &HashMap::new())
}

/// `solve_nets` с дальними связями `extra` (цепи цепных конвейеров): блок → блоки с той же
/// скоростью (`ChainConveyorBlockEntity.propagateRotationTo` = 1).
pub fn solve_nets_with(nodes: &HashMap<IVec3, Node>, extra: &HashMap<IVec3, Vec<IVec3>>) -> (HashMap<IVec3, f64>, Vec<Net>) {
    solve_with_engines(nodes, extra, &HashMap::new())
}

/// Мощность силового вала зависит от котла и числа подключённых двигателей.
pub(crate) fn solve_with_engines(
    nodes: &HashMap<IVec3, Node>, extra: &HashMap<IVec3, Vec<IVec3>>, engines: &HashMap<IVec3, f64>,
) -> (HashMap<IVec3, f64>, Vec<Net>) {
    let (speeds, nets, _) = solve_breaking(nodes, extra, engines, &HashMap::new());
    (speeds, nets)
}

/// Скорости, сети и блоки, которые Create ломает (`RotationPropagator.propagateNewSource`:
/// `world.destroyBlock(pos, true)`): встречное вращение или скорость выше предельной.
/// `known` — блоки прошлого тика: они уже согласованы, поэтому ломается тот, кто добавился
/// или изменился. Сломанные блоки в скоростях и сетях не участвуют.
pub(crate) fn solve_breaking(
    nodes: &HashMap<IVec3, Node>, extra: &HashMap<IVec3, Vec<IVec3>>, engines: &HashMap<IVec3, f64>, known: &HashMap<IVec3, Node>,
) -> (HashMap<IVec3, f64>, Vec<Net>, Vec<IVec3>) {
    let mut broken: Vec<IVec3> = Vec::new();
    let mut left;
    let mut current = nodes;
    loop {
        let outer = current.keys().any(|p| is_outer(*p));
        let mut p = Propagator { outer, nodes: current, extra, engines, active: HashSet::new(), speed: HashMap::new(), parent: HashMap::new(), group: HashMap::new() };
        match p.run(known) {
            Ok(()) => {
                let (speeds, nets) = p.finish();
                return (speeds, nets, broken);
            }
            Err(pos) => {
                // Блок ломается целиком, с наружной шестернёй.
                broken.push(cell_of(pos));
                left = nodes.iter().filter(|(p, _)| !broken.contains(&cell_of(**p))).map(|(p, n)| (*p, *n)).collect::<HashMap<_, _>>();
                current = &left;
            }
        }
    }
}

/// `RotationPropagator`: блок берёт скорость у более быстрого соседа (`setSource`), равные и
/// более медленные источники лишь добавляют мощность.
struct Propagator<'a> {
    /// Есть ли в сетях наружные шестерни: без них вторые узлы клеток не ищутся.
    outer: bool,
    nodes: &'a HashMap<IVec3, Node>,
    extra: &'a HashMap<IVec3, Vec<IVec3>>,
    engines: &'a HashMap<IVec3, f64>,
    active: HashSet<IVec3>,
    /// `getTheoreticalSpeed`.
    speed: HashMap<IVec3, f64>,
    /// `source`: у источника, который крутит себя сам, его нет.
    parent: HashMap<IVec3, IVec3>,
    /// Сеть блока (система непересекающихся множеств).
    group: HashMap<IVec3, IVec3>,
}

impl Propagator<'_> {
    /// `getGeneratedSpeed`; стоящий источник источником не считается (`isSource`).
    fn generated(&self, p: IVec3) -> Option<f64> {
        fixed_speed(&self.nodes[&p]).filter(|s| *s != 0.0)
    }

    /// Направление на источник блока; дальняя связь (цепь конвейеров) — ноль.
    fn source_dir(&self, p: IVec3) -> Option<IVec3> {
        let d = cell_of(*self.parent.get(&p)?) - cell_of(p);
        Some(if d.abs().max_element() > 1 { IVec3::ZERO } else { d })
    }

    fn root(&mut self, p: IVec3) -> IVec3 {
        let mut r = p;
        while let Some(&n) = self.group.get(&r) {
            r = n;
        }
        let mut c = p;
        while let Some(&n) = self.group.get(&c) {
            if n != r {
                self.group.insert(c, r);
            }
            c = n;
        }
        r
    }

    /// Соседи, с которыми блок может быть связан.
    fn around(&self, p: IVec3) -> Vec<IVec3> {
        let mut out = Vec::new();
        let cell = cell_of(p);
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let q = cell + IVec3::new(dx, dy, dz);
                    if q != p && self.active.contains(&q) {
                        out.push(q);
                    }
                    if self.outer && q + OUTER != p && self.active.contains(&(q + OUTER)) {
                        out.push(q + OUTER);
                    }
                }
            }
        }
        for &q in self.extra.get(&p).into_iter().flatten() {
            if (q - p).abs().max_element() > 1
                && self.active.contains(&q)
                && matches!((self.nodes[&p].kind, self.nodes[&q].kind), (Kind::ChainConveyor, Kind::ChainConveyor) | (Kind::Addon(_), Kind::Addon(_)))
                && self.extra.get(&q).is_some_and(|v| v.contains(&p))
            {
                out.push(q);
            }
        }
        out
    }

    /// Скорость, которую `p` передаёт `q` (`getConveyedSpeed`): при нынешнем источнике `q` и
    /// если источником станет `p`.
    fn conveyed(&self, p: IVec3, q: IVec3) -> Option<(f64, f64)> {
        let s = *self.speed.get(&p)?;
        let (a, b, d) = (&self.nodes[&p], &self.nodes[&q], cell_of(q) - cell_of(p));
        if d == IVec3::ZERO {
            let r = link(p, a, q, b)?;
            // Вал, которому шестерня дала бы скорость выше предельной, расцепляется с ней.
            let wheel = if is_outer(p) { s } else { self.speed.get(&q).copied().unwrap_or(0.0) };
            let shaft = if is_outer(p) { s * r } else { wheel / r };
            return (shaft.abs() <= max_rpm() + 1e-6).then_some((s * r, s * r));
        }
        if d.abs().max_element() > 1 {
            return Some((s, s));
        }
        // `SpeedControllerBlockEntity.getConveyedSpeed`: шестерня над регулятором тоже может его
        // вести — тогда его вал крутится с заданной скоростью.
        let (target, to_controller) = match controller_drive(a, b, d) {
            Some(t) => (t, false),
            None => match controller_drive(b, a, -d) {
                Some(t) => (t, true),
                None => {
                    let r = link(p, a, q, b)?;
                    let fa = split_factor(a, self.source_dir(p), d, s);
                    let fb = split_factor(b, Some(self.source_dir(q).unwrap_or(-d)), -d, self.speed.get(&q).copied().unwrap_or(0.0));
                    // Обход от выхода к входу делит скорость на множитель.
                    return (fa != 0.0 && fb != 0.0).then(|| (s * r * fa / fb, s * r * fa));
                }
            },
        };
        if target == 0.0 {
            return None;
        }
        let have = self.speed.get(&q).copied().unwrap_or(0.0);
        let (controller, wheel) = if to_controller { (q, p) } else { (p, q) };
        // `getDesiredOutputSpeed`.
        let desired = match self.parent.get(&controller) {
            None if to_controller => target,
            None => return None,
            Some(source) if *source == wheel => if to_controller { target } else { have },
            Some(_) => if to_controller { have } else { target },
        };
        let want = if desired >= 0.0 && have >= 0.0 {
            desired.max(have)
        } else if desired < 0.0 && have < 0.0 {
            desired.min(have)
        } else {
            desired
        };
        (want != 0.0).then_some((want, target))
    }

    /// `p` передаёт вращение `q`. `Ok(true)` — скорость `q` изменилась; `Err` — блок `p` ломается.
    fn push(&mut self, p: IVec3, q: IVec3) -> Result<bool, IVec3> {
        let Some((want, sourced)) = self.conveyed(p, q) else { return Ok(false) };
        if want.abs() > max_rpm() + 1e-6 {
            return Err(p);
        }
        let have = self.speed.get(&q).copied();
        // Двигатель на силовом валу поворачивается вслед за сетью (`engine::align`).
        let own = have.or_else(|| self.generated(q).map(|g| if self.engines.contains_key(&q) { g.abs() * want.signum() } else { g }));
        if own.is_some_and(|o| o.signum() != want.signum()) {
            return Err(p);
        }
        let (rp, rq) = (self.root(p), self.root(q));
        if rp != rq {
            self.group.insert(rq, rp);
        }
        match own {
            // Допуск — `Math.abs(speedOfNeighbour) / 256 / 256`.
            Some(o) if want.abs() <= o.abs() * (1.0 + 1.0 / 65536.0) => {
                if have.is_some() {
                    return Ok(false);
                }
                if want.abs() < o.abs() * (1.0 - 1.0 / 65536.0) {
                    self.speed.insert(q, o);
                    return Ok(true);
                }
            }
            _ => {}
        }
        self.speed.insert(q, sourced);
        self.parent.insert(q, p);
        Ok(true)
    }

    fn spread(&mut self, start: IVec3) -> Result<(), IVec3> {
        let mut queue = VecDeque::from([start]);
        while let Some(p) = queue.pop_front() {
            for q in self.around(p) {
                if self.push(p, q)? {
                    queue.push_back(q);
                }
            }
        }
        Ok(())
    }

    fn run(&mut self, known: &HashMap<IVec3, Node>) -> Result<(), IVec3> {
        // Сначала внешние приводы, затем самый быстрый паровой двигатель: остальные силовые
        // валы подхватывают вращение, каждый добавляет свою долю мощности.
        let key = |p: &IVec3| {
            let engine = self.engines.contains_key(p);
            (engine, if engine { -self.nodes[p].rpm.abs() } else { 0 }, p.x, p.y, p.z)
        };
        let (mut old, mut fresh): (Vec<IVec3>, Vec<IVec3>) = self.nodes.keys().partition(|p| known.get(p) == self.nodes.get(p));
        fresh.sort_by_key(key);
        old.sort_by_key(key);
        self.active.extend(old.iter().copied());
        for p in old {
            if let Some(g) = self.generated(p).filter(|_| !self.speed.contains_key(&p)) {
                self.speed.insert(p, g);
                self.spread(p)?;
            }
        }
        // Новые и изменившиеся блоки — по одному, как `handleAdded`.
        for p in fresh {
            self.active.insert(p);
            if let Some(g) = self.generated(p) {
                let near = self.around(p);
                let turn = near.iter().find_map(|&q| self.conveyed(q, p)).map(|(w, _)| w.signum());
                let engine = self.engines.contains_key(&p);
                self.speed.insert(p, turn.filter(|_| engine).map_or(g, |s| g.abs() * s));
            }
            // Сперва взять скорость у более быстрого соседа, затем передать дальше.
            for q in self.around(p) {
                if self.speed.contains_key(&p) && self.conveyed(p, q).is_some_and(|(w, _)| self.speed.get(&q).is_some_and(|h| h.signum() != w.signum())) {
                    return Err(p);
                }
                if self.speed.contains_key(&q) {
                    self.push(q, p).map_err(|_| p)?;
                }
            }
            if self.speed.contains_key(&p) {
                self.spread(p)?;
            }
        }
        Ok(())
    }

    /// Блок последовательной передачи, на выходе которого стоит `p` (`copySequenceContextFrom`).
    fn sequence(&self, p: IVec3) -> Option<IVec3> {
        let sequenced = |p: IVec3| self.nodes[&p].kind == Kind::Split(Split::Sequenced);
        if sequenced(p) {
            return None;
        }
        let mut c = p;
        for _ in 0..self.speed.len() {
            c = *self.parent.get(&c)?;
            if sequenced(c) {
                return Some(c);
            }
        }
        None
    }

    fn finish(mut self) -> (HashMap<IVec3, f64>, Vec<Net>) {
        let has_sequences = self.speed.keys().any(|p| self.nodes[p].kind == Kind::Split(Split::Sequenced));
        let mut cells: Vec<(IVec3, f64)> = self.speed.iter().map(|(p, s)| (*p, *s)).collect();
        cells.sort_by_key(|(p, _)| (p.x, p.y, p.z));
        let mut index: HashMap<IVec3, usize> = HashMap::new();
        let mut nets: Vec<Net> = Vec::new();
        for (p, s) in cells {
            let root = self.root(p);
            let i = *index.entry(root).or_insert_with(|| {
                nets.push(Net::default());
                nets.len() - 1
            });
            let (n, net) = (&self.nodes[&p], &mut nets[i]);
            if let Some(g) = fixed_speed(n) {
                net.stress.capacity += self.engines.get(&p).copied().unwrap_or_else(|| capacity(n.kind)) * g.abs();
            }
            net.stress.stress += impact(n.kind) * s.abs();
            if let Some(q) = has_sequences.then(|| self.sequence(p)).flatten() {
                net.sequences.insert(p, q);
            }
            net.cells.insert(p, s);
        }
        let out = nets.iter().filter(|n| !n.stress.over()).flat_map(|n| n.cells.iter().map(|(p, s)| (*p, *s))).collect();
        (out, nets)
    }
}

/// Сдвиг фазы (градусы), как у отрисовщика Create: блоки с чётной суммой координат поперёк
/// оси повёрнуты на 22.5°, большие шестерни с нечётной — на 11.25°. Одинаков у всех блоков
/// одной линии вала, поэтому вал и шестерня на нём стыкуются без шва, а соседние шестерни
/// стоят «зуб в паз».
pub fn phase(kind: Kind, axis: usize, cell: IVec3) -> f32 {
    let sum = (0..3).filter(|&i| i != axis).map(|i| cell[i]).sum::<i32>();
    if sum.rem_euclid(2) == 0 {
        22.5
    } else if large_cog(kind) {
        11.25
    } else {
        0.0
    }
}

/// Скорость воздуха за винтом, м/с на 1 об/мин.
pub(crate) fn propeller_airflow(andesite: bool) -> f64 {
    if andesite { cfg::AERO_ANDESITE_PROPELLER_AIRFLOW.wide() } else { cfg::AERO_WOODEN_PROPELLER_AIRFLOW.wide() }
}

/// Тяга пропеллера вдоль `facing` (кпг·м/с², у физики масса ещё ×`SABLE_MASS`) при скорости
/// `speed` вокруг положительной оси и скорости тела `airspeed` (м/с) вдоль `facing`.
/// Числа Aeronautics: 1 на 1 об/мин, поток воздуха 0.1 м/с на 1 об/мин. Воздух винт гонит вдоль
/// `facing` при положительной скорости, а сам толкает тело в обратную сторону.
pub fn thrust(n: &Node, speed: f64, airspeed: f64) -> f64 {
    let Kind::Propeller { andesite } = n.kind else { return 0.0 };
    let strength = if andesite { cfg::AERO_ANDESITE_PROPELLER_THRUST.wide() } else { cfg::AERO_WOODEN_PROPELLER_THRUST.wide() };
    let s = speed * n.dir as f64 * if n.reversed { -1.0 } else { 1.0 };
    let flow = propeller_airflow(andesite) * s;
    // Воздух, уже бегущий через винт, толкает слабее: на скорости потока тяга пропадает.
    let fall = if flow.abs() > 0.001 { ((flow + airspeed) / flow).clamp(0.0, 1.0) } else { 1.0 };
    -s * strength * fall
}

// ───────────────────────── сервер ─────────────────────────

/// Блоки, отозвавшиеся в тиках блок-сущностей (измерение → клетка → состояние).
static TICKED: Mutex<Option<HashMap<String, HashMap<IVec3, String>>>> = Mutex::new(None);

use std::sync::atomic::{AtomicUsize, Ordering};
static N_RECORDED: AtomicUsize = AtomicUsize::new(0);
static N_TAKEN: AtomicUsize = AtomicUsize::new(0);
static N_CLIENT: AtomicUsize = AtomicUsize::new(0);

/// Счётчики для `/physblock info`: отозвавшиеся блоки, взятые в расчёт, известные клиенту.
pub fn debug_line() -> String {
    format!(
        "block entity ticks {}, in the last calculation {}, turning on the client {}",
        N_RECORDED.load(Ordering::Relaxed),
        N_TAKEN.load(Ordering::Relaxed),
        N_CLIENT.load(Ordering::Relaxed)
    )
}

pub fn record(dim: &str, pos: IVec3, state: String) {
    N_RECORDED.fetch_add(1, Ordering::Relaxed);
    let mut g = TICKED.lock().unwrap_or_else(|e| e.into_inner());
    let map = g.get_or_insert_with(HashMap::new).entry(dim.to_owned()).or_default();
    if map.len() < 65_536 {
        map.insert(pos, state);
    }
}

/// Что отозвалось с прошлого раза в измерении `dim`.
pub fn take(dim: &str) -> HashMap<IVec3, String> {
    let t = TICKED.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|m| m.remove(dim)).unwrap_or_default();
    if !t.is_empty() {
        N_TAKEN.store(t.len(), Ordering::Relaxed);
    }
    t
}

pub fn clear() {
    *TICKED.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

// ───────────────────────── клиент ─────────────────────────

/// Крутящийся блок мира.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct KinPos {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub speed: f32,
}

/// Кинетический блок тела (клетка в его сетке); скорость 0 — стоит.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct KinCell {
    pub body: i64,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub speed: f32,
}

/// Блок Create на теле (клетка его сетки и состояние): клиенту — для подсказок, окошка
/// мотора и ручки сборщика на телах.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct KinBlock {
    pub body: i64,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub state: String,
    /// Что блок рисует поверх модели (фильтр активатора) — id предмета или пусто.
    pub extra: String,
}

/// Все крутящиеся блоки измерения и блоки Create на телах (сервер → клиент), когда что-то
/// поменялось.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct KineticMsg {
    pub dim: String,
    pub world: Vec<KinPos>,
    pub bodies: Vec<KinCell>,
    pub blocks: Vec<KinBlock>,
    pub bearings: Vec<KinBearing>,
    /// Постройки на вагонетках.
    pub carts: Vec<i64>,
    /// Сети с нагрузкой (для инженерных очков).
    pub nets: Vec<KinNet>,
    /// Участки тел: где стоят их настоящие блоки.
    pub plots: Vec<KinPlot>,
}

/// Участок тела: клетка тела `c` стоит в мире в `(x, y, z) + c`.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct KinPlot {
    pub body: i64,
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

/// Сеть для очков: нагрузка, мощность (ед.) и её блоки (тело 0 — мир) с теоретической
/// скоростью.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct KinNet {
    pub stress: f32,
    pub capacity: f32,
    pub cells: Vec<KinCell>,
}

/// Собранный подшипник: где он (тело 0 — в мире) и тело, которое он вращает.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct KinBearing {
    pub body: i64,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub child: i64,
    /// Клетка тела у механизма (у шкива — магнит).
    pub ax: i32,
    pub ay: i32,
    pub az: i32,
    /// Куда смотрит подшипник или часы (0 — постройка не вращается).
    pub fx: i32,
    pub fy: i32,
    pub fz: i32,
}

#[derive(Default)]
struct ClientKin {
    dim: String,
    world: HashMap<IVec3, f32>,
    bodies: HashMap<(u64, IVec3), f32>,
    // Каток передаёт угол, отдельно от скоростей валов.
    rollers: HashMap<(u64, IVec3), (f32, f32, u64)>,
    blocks: HashMap<(u64, IVec3), String>,
    extras: HashMap<(u64, IVec3), String>,
    bearings: HashMap<(u64, IVec3), (u64, IVec3)>,
    carts: HashSet<u64>,
    /// Куда смотрит подшипник, который вращает тело.
    turning: HashMap<u64, IVec3>,
    /// Сети: (нагрузка, мощность); клетка → (сеть, теоретическая скорость).
    nets: Vec<(f32, f32)>,
    net_of: HashMap<(u64, IVec3), (usize, f32)>,
    /// Тело → начало его участка.
    plots: HashMap<u64, IVec3>,
    ticks: u64,
}

static CLIENT: Mutex<Option<ClientKin>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut ClientKin) -> R) -> R {
    let mut g = CLIENT.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(ClientKin::default))
}

pub fn on_msg(msg: KineticMsg) {
    with(|k| {
        k.dim = msg.dim;
        k.plots = msg.plots.iter().map(|p| (p.body as u64, IVec3::new(p.x, p.y, p.z))).collect();
        k.world = msg.world.iter().map(|w| (IVec3::new(w.x, w.y, w.z), w.speed)).collect();
        k.bodies = msg.bodies.iter().map(|c| ((c.body as u64, IVec3::new(c.x, c.y, c.z)), c.speed)).collect();
        k.extras = msg.blocks.iter().filter(|c| !c.extra.is_empty()).map(|c| ((c.body as u64, IVec3::new(c.x, c.y, c.z)), c.extra.clone())).collect();
        k.blocks = msg.blocks.into_iter().map(|c| ((c.body as u64, IVec3::new(c.x, c.y, c.z)), c.state)).collect();
        let old = std::mem::take(&mut k.rollers);
        for (&cell, state) in &k.blocks {
            if block_of(state) == crate::roller::ID && let Some(angle) = k.bodies.remove(&cell) {
                let prev = old.get(&cell).map_or(angle, |(_, current, _)| *current);
                k.rollers.insert(cell, (prev, angle, k.ticks));
            }
        }
        k.carts = msg.carts.iter().map(|id| *id as u64).collect();
        k.turning = msg.bearings.iter().map(|b| (b.child as u64, IVec3::new(b.fx, b.fy, b.fz))).filter(|b| b.1 != IVec3::ZERO).collect();
        k.bearings = msg.bearings.iter().map(|b| ((b.body as u64, IVec3::new(b.x, b.y, b.z)), (b.child as u64, IVec3::new(b.ax, b.ay, b.az)))).collect();
        let over = |n: Option<&(f32, f32)>| !cfg::DISABLE_STRESS.get() && n.is_some_and(|n| n.0 > n.1);
        let (nets, net_of) = (std::mem::take(&mut k.nets), std::mem::take(&mut k.net_of));
        k.nets = msg.nets.iter().map(|n| (n.stress, n.capacity)).collect();
        k.net_of = msg
            .nets
            .iter()
            .enumerate()
            .flat_map(|(i, n)| n.cells.iter().map(move |c| ((c.body as u64, IVec3::new(c.x, c.y, c.z)), (i, c.speed))))
            .collect();
        // `KineticBlockEntity.read`: the network of a block became overstressed or recovered.
        crate::kinetic_fx::stressed(k.net_of.iter().filter(|(_, v)| v.1 != 0.0).filter_map(|(c, v)| {
            let now = over(k.nets.get(v.0));
            let before = net_of.get(c).is_some_and(|o| over(nets.get(o.0)));
            let base = if c.0 == 0 { IVec3::ZERO } else { *k.plots.get(&c.0)? };
            (now != before).then_some((c.1 + base, now))
        }));
        N_CLIENT.store(k.world.len() + k.bodies.len(), Ordering::Relaxed);
    });
}

pub fn client_clear() {
    crate::engine::clear_client();
    crate::mysterious_clock::clear_client_hands();
    with(|k| {
        k.world.clear();
        k.bodies.clear();
        k.rollers.clear();
        k.blocks.clear();
        k.extras.clear();
        k.bearings.clear();
        k.carts.clear();
        k.turning.clear();
        k.nets.clear();
        k.net_of.clear();
        k.plots.clear();
    });
}

/// Начало участка тела на клиенте (None — у второй половины вагона в портале его нет).
pub fn client_plot(body: u64) -> Option<IVec3> {
    with(|k| k.plots.get(&body).copied())
}

/// Клетка участка того кинетического блока постройки, что виден в точке мира `at`.
pub(crate) fn client_nearest(at: rapier3d_f64::glamx::DVec3) -> Option<IVec3> {
    let plots: Vec<(u64, IVec3)> = with(|k| k.plots.iter().map(|(id, b)| (*id, *b)).collect());
    let near = |(id, base): (u64, IVec3)| {
        let local = crate::client::body_pose(id)?.to_local(at);
        let cell = local.floor().as_ivec3();
        with(|k| k.net_of.contains_key(&(id, cell))).then(|| ((local - cell.as_dvec3() - 0.5).length_squared(), base + cell))
    };
    plots.into_iter().filter_map(near).min_by(|a, b| a.0.total_cmp(&b.0)).map(|n| n.1)
}

/// Ключ блока для клиентских таблиц: настоящий блок тела стоит на участке, а таблицы
/// хранят его под телом и клеткой. Блок мира остаётся `(0, pos)`.
pub fn client_key(pos: IVec3) -> (u64, IVec3) {
    if !crate::plot::in_area(pos.x, pos.z) {
        return (0, pos);
    }
    // Части распавшегося тела остаются на одном участке: своё тело — то, где есть клетка.
    let slot = crate::plot::slot_of(pos);
    let near: Vec<(u64, IVec3)> = with(|k| k.plots.iter().filter(|(_, b)| crate::plot::slot_of(**b) == slot).map(|(id, b)| (*id, pos - *b)).collect());
    match near[..] {
        [] => (0, pos),
        [one] => one,
        _ => near.iter().copied().find(|&(id, c)| crate::client::cell_state(id, c).is_some()).unwrap_or((0, pos)),
    }
}

fn resolve(body: u64, cell: IVec3) -> (u64, IVec3) {
    if body == 0 { client_key(cell) } else { (body, cell) }
}

/// Клиент: собрана ли постройка этого подшипника (`isRunning`).
pub(crate) fn bearing_running(body: u64, cell: IVec3) -> bool {
    with(|k| k.bearings.contains_key(&(body, cell)))
}

/// Клиент: состояние блока мира (`body` 0) или тела.
pub(crate) fn client_state(host: &dyn mod_api::ClientHost, body: u64, cell: IVec3) -> Option<String> {
    if body != 0 {
        return with(|k| k.blocks.get(&(body, cell)).cloned());
    }
    let level = host.local_player()?.entity().level(host)?;
    host.block_state_string(level.block_state(host, cell.to_array())?)
}

/// Клиент: тело, которое вращает подшипник.
pub(crate) fn bearing_child(body: u64, cell: IVec3) -> Option<u64> {
    with(|k| k.bearings.get(&(body, cell)).map(|b| b.0))
}

/// Клиент: подшипник, который вращает тело `body`: его ключ, клетка тела перед ним и куда он смотрит.
pub(crate) fn bearing_of(body: u64) -> Option<((u64, IVec3), IVec3, IVec3)> {
    with(|k| {
        let f = *k.turning.get(&body)?;
        k.bearings.iter().find(|(_, b)| b.0 == body).map(|(key, b)| (*key, b.1, f))
    })
}

/// Клиент: стоит ли блок `pos` на постройке механизма Create.
pub(crate) fn client_rides(pos: IVec3) -> bool {
    let (body, _) = client_key(pos);
    body != 0 && (crate::client::is_train(body) || with(|k| k.carts.contains(&body) || k.bearings.values().any(|b| b.0 == body)))
}

/// Клиент: верх механического подшипника на постройке, у которого нет своей части
/// (`StabilizedBearingVisual`), градусы вокруг положительного конца оси.
fn steady_top(body: u64, cell: IVec3, axis: usize, dir: i32) -> f32 {
    let f = unit(axis) * dir;
    if with(|k| k.carts.contains(&body)) {
        return crate::client::body_pose(body).map_or(0.0, |p| (crate::stabil::cart_top_angle(f, &p).to_degrees() * dir as f64) as f32);
    }
    let Some((base, at, anchor)) = with(|k| k.bearings.iter().find(|(_, b)| b.0 == body).map(|(key, b)| (key.0, key.1, b.1))) else { return 0.0 };
    let Some((on_axis, on_dir)) = with(|k| k.turning.get(&body).copied()).map(axis_sign) else { return 0.0 };
    let turned = bearing_angle(base, at, on_axis, on_dir).to_radians() as f64 * on_dir as f64;
    (crate::stabil::top_angle(f, cell, anchor, unit(on_axis) * on_dir, turned).to_degrees() * dir as f64) as f32
}

/// Сеть клетки (тело 0 — мир) на клиенте: нагрузка, мощность и теоретическая скорость.
pub fn client_net(body: u64, cell: IVec3) -> Option<(f32, f32, f32)> {
    let (body, cell) = resolve(body, cell);
    with(|k| {
        let (i, speed) = *k.net_of.get(&(body, cell))?;
        let (stress, capacity) = *k.nets.get(i)?;
        Some((stress, capacity, speed))
    })
}

/// Угол верха подшипника (градусы вокруг положительного конца оси `axis`): как повёрнуто
/// тело, которое он вращает, относительно того, на чём он стоит. 0 — не собран.
pub fn bearing_angle(body: u64, cell: IVec3, axis: usize, dir: i32) -> f32 {
    if let Some(a) = crate::ponder::show::anim(cell.to_array(), crate::ponder::script::Anim::Bearing) {
        return a;
    }
    let (body, cell) = resolve(body, cell);
    let Some((child, _)) = with(|k| k.bearings.get(&(body, cell)).copied()) else { return 0.0 };
    let Some(cp) = crate::client::body_pose(child) else { return 0.0 };
    let parent = if body == 0 { Some(rapier3d_f64::glamx::DQuat::IDENTITY) } else { crate::client::body_pose(body).map(|p| p.rotation) };
    let Some(pr) = parent else { return 0.0 };
    let f = (unit(axis) * dir).as_dvec3();
    (crate::physics::rel_angle(pr, cp.rotation, f).to_degrees() * dir as f64) as f32
}

/// Шкив мира `pos`: на сколько блоков ниже него центр магнита (None — не собран).
pub fn pulley_drop(pos: IVec3) -> Option<f64> {
    if let Some(a) = crate::ponder::show::anim(pos.to_array(), crate::ponder::script::Anim::Pulley) {
        return Some(a as f64);
    }
    pulley_drop_on(0, pos)
}

/// Шкив в клетке `cell` тела `body` (0 — мир): на сколько блоков ниже него (в сетке тела)
/// центр магнита.
pub fn pulley_drop_on(body: u64, cell: IVec3) -> Option<f64> {
    let (body, cell) = resolve(body, cell);
    let (child, anchor) = with(|k| k.bearings.get(&(body, cell)).copied())?;
    let cp = crate::client::body_pose(child)?;
    let m = cp.to_world(anchor.as_dvec3() + 0.5);
    let local_y = if body == 0 { m.y } else { crate::client::body_pose(body)?.to_local(m).y };
    Some((cell.y as f64 + 0.5 - local_y).max(0.0))
}

pub fn client_tick() {
    with(|k| k.ticks += 1);
}

/// Часы вращения на клиенте: тики и доля тика кадра.
pub fn clock(partial: f32) -> f64 {
    if let Some(f) = crate::ponder::show::frame() {
        return f.time() as f64;
    }
    with(|k| k.ticks as f64 + partial as f64)
}

/// Скорость блока мира `pos` на клиенте (0 — стоит).
pub fn world_speed(pos: IVec3) -> f32 {
    if let Some(rpm) = crate::ponder::show::rpm(pos.to_array()) {
        return rpm;
    }
    match client_key(pos) {
        (0, _) => with(|k| k.world.get(&pos).copied().unwrap_or(0.0)),
        (body, cell) => body_speed(body, cell),
    }
}

/// Состояние блока Create в клетке тела на клиенте.
pub(crate) fn body_panels() -> Vec<(u64, IVec3, String)> {
    with(|k| k.blocks.iter().filter(|(_,s)| block_of(s) == crate::controls::ID)
        .map(|(&(id,cell),s)| (id, cell, s.clone())).collect())
}

pub(crate) fn body_burners() -> Vec<(u64, IVec3)> {
    with(|k| k.blocks.iter()
        .filter(|(_, state)| crate::burner::heat_of(state) != 0)
        .map(|(&cell, _)| cell)
        .collect())
}

pub(crate) fn body_burner_extra(body: u64, cell: IVec3) -> Option<String> {
    with(|k| {
        let key = (body, cell);
        crate::burner::is_burner(block_of(k.blocks.get(&key)?))
            .then(|| k.extras.get(&key).cloned())
            .flatten()
    })
}

pub fn client_block(body: u64, cell: IVec3) -> Option<String> {
    with(|k| k.blocks.get(&(body, cell)).cloned())
}

/// Блок `block` на теле, чей центр ближе 0.3 к точке `p` (мировые координаты).
fn body_block_near(block: &str, p: rapier3d_f64::glamx::DVec3) -> Option<(u64, IVec3)> {
    if let Some(d) = crate::client::drawing() {
        return with(|k| k.blocks.get(&d).is_some_and(|s| block_of(s) == block)).then_some(d);
    }
    with(|k| {
        let mut best: Option<(f64, u64, IVec3)> = None;
        for (&(body, cell), s) in &k.blocks {
            if block_of(s) != block {
                continue;
            }
            let Some(pose) = crate::client::body_pose(body) else { continue };
            let d = pose.to_world(cell.as_dvec3() + 0.5).distance(p);
            if d < 0.3 && best.is_none_or(|b| d < b.0) {
                best = Some((d, body, cell));
            }
        }
        best.map(|b| (b.1, b.2))
    })
}

/// Крутящиеся блоки мира на клиенте: клетка и скорость.
pub fn client_world_spinning() -> Vec<(IVec3, f32)> {
    with(|k| k.world.iter().map(|(p, s)| (*p, *s)).collect())
}

/// Крутящиеся блоки Create на телах на клиенте: тело, клетка, состояние, скорость.
pub fn client_body_spinning() -> Vec<(u64, IVec3, String, f32)> {
    with(|k| {
        k.bodies
            .iter()
            .filter_map(|(&(body, cell), &speed)| Some((body, cell, k.blocks.get(&(body, cell))?.clone(), speed)))
            .collect()
    })
}

/// Скорость клетки тела на клиенте (0 — стоит).
pub fn body_speed(body: u64, cell: IVec3) -> f32 {
    with(|k| k.bodies.get(&(body, cell)).copied().unwrap_or(0.0))
}

/// Поворот модели блокстейта (градусы x, y), которым модель «вверх» (лопасти пропеллера)
/// смотрит в сторону `facing`.
pub fn facing_turns_up(axis: usize, dir: i32) -> (i32, i32) {
    match (axis, dir) {
        (1, 1) => (0, 0),
        (1, _) => (180, 0),
        (2, -1) => (90, 0),
        (0, 1) => (90, 90),
        (2, _) => (90, 180),
        _ => (90, 270),
    }
}

/// То же для модели «на юг» (полувал мотора).
/// Поворот модели шкива лифта (сделана смотрящей на север) к `facing`, как в его blockstate.
pub fn elevator_turn(facing: u8) -> i32 {
    match FACINGS[facing as usize] {
        "east" => 90,
        "south" => 180,
        "west" => 270,
        _ => 0,
    }
}

pub fn facing_turns_south(axis: usize, dir: i32) -> (i32, i32) {
    match (axis, dir) {
        (2, 1) => (0, 0),
        (2, _) => (0, 180),
        (0, 1) => (0, 270),
        (0, _) => (0, 90),
        (1, 1) => (90, 0),
        _ => (270, 0),
    }
}

/// Отдельная модель, которую display-сущность блока тела дорисовывает поверх модели блока.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpinPart {
    /// Модель (`create:block/shaft_half`, лопасти пропеллера, части ремня).
    pub model: &'static str,
    /// Поворот модели в клетке (матрица 3×3 по строкам, вокруг центра клетки).
    pub orient: [[f32; 3]; 3],
    /// Ось вращения (0 — X, 1 — Y, 2 — Z) через центр клетки и угол сейчас (градусы
    /// против часовой стрелки с положительного конца оси).
    pub axis: usize,
    pub angle: f32,
    /// Поворот модели в её собственных координатах до `orient` (ручка сборщика):
    /// ось (0 — X), угол в градусах и точка, через которую проходит ось (в блоках).
    pub local: Option<(usize, f32, [f32; 3])>,
    /// Поворот после `orient`, до `local` (головки спидометра по граням): ось, угол, точка.
    pub outer: Option<(usize, f32, [f32; 3])>,
    /// Сдвиг детали в клетке (голова пресса), в блоках, до вращения по `axis`.
    pub shift: [f32; 3],
}

/// Что дорисовать display-сущности кинетического блока тела.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct DisplaySpin {
    /// Крутить всю модель блока (вал, шестерня): ось и угол.
    pub whole: Option<(usize, f32)>,
    /// Отдельные модели поверх неподвижной модели блока.
    pub parts: Vec<SpinPart>,
    /// Не рисовать саму модель блока (её рисует только блок-сущность: большое колесо).
    pub hide_base: bool,
}

/// Головка циферблата: спидометр или стрессометр.
pub fn gauge_head(stress: bool) -> &'static str {
    if stress { "create:block/gauge/stressometer/head" } else { "create:block/gauge/speedometer/head" }
}

/// Шестерня без вала (рисуется внутри корпуса).
pub fn cog_model(large: bool) -> &'static str {
    if large { "create:block/large_cogwheel_shaftless" } else { "create:block/cogwheel_shaftless" }
}

/// Поворот блокстейта (x, y) модели «по оси Y» на ось `axis`.
pub fn axis_turns(axis: usize) -> (i32, i32) {
    match axis {
        0 => (90, 90),
        2 => (90, 180),
        _ => (0, 0),
    }
}

/// Поворот блокстейта (x, y) как деталь без вращения.
pub(crate) fn spin_part(model: &'static str, turns: (i32, i32), axis: usize, angle: f32) -> SpinPart {
    part(model, turns, axis, angle)
}

fn part(model: &'static str, turns: (i32, i32), axis: usize, angle: f32) -> SpinPart {
    SpinPart { model, orient: turn_matrix(turns.0, turns.1), axis, angle, local: None, outer: None, shift: [0.0; 3] }
}

/// Блок Create на теле в мировой точке `p`: тело, клетка, состояние.
pub fn body_block_at(p: rapier3d_f64::glamx::DVec3) -> Option<(u64, IVec3, String)> {
    with(|k| {
        let mut ids: Vec<u64> = k.blocks.keys().map(|c| c.0).collect();
        ids.sort_unstable();
        ids.dedup();
        for b in ids {
            let Some(pose) = crate::client::body_pose(b) else { continue };
            let cell = pose.to_local(p).floor().as_ivec3();
            if let Some(s) = k.blocks.get(&(b, cell)) {
                return Some((b, cell, s.clone()));
            }
        }
        None
    })
}

/// Предметы, которые блок тела рисует поверх модели (фильтр активатора, как
/// `DeployerRenderer`): id и матрица в координатах клетки (по столбцам, для glam).
pub fn display_items(name: &str, get: impl Fn(&str) -> Option<String>, center: [f32; 3]) -> Vec<(String, [f32; 16])> {
    if name != "create:deployer" && name != crate::controls::ID {
        return Vec::new();
    }
    let (camera, _) = crate::look::camera();
    let p = rapier3d_f64::glamx::DVec3::new(center[0] as f64, center[1] as f64, center[2] as f64) + rapier3d_f64::glamx::DVec3::from_array(camera);
    let Some(cell) = body_cell_near(p) else { return Vec::new() };
    let Some(id) = with(|k| k.extras.get(&cell).cloned()) else { return Vec::new() };
    if name == crate::controls::ID {
        let state = format!("{name}[facing={}]", get("facing").unwrap_or_default());
        return crate::controls::filter_matrix(cell, &state).map(|m| vec![(id, m)]).unwrap_or_default();
    }
    let Some((fa, fd)) = get("facing").as_deref().and_then(facing_axis) else { return Vec::new() };
    let along = get("axis_along_first").as_deref() == Some("true");
    // Ось вала: `axis_along_first` — первая из двух осей, поперечных руке.
    let others: Vec<usize> = (0..3).filter(|&i| i != fa).collect();
    let shaft = if along { others[0] } else { others[1] };
    let a = 3 - fa - shaft;
    let f = (unit(fa) * fd).as_vec3();
    let mut out = Vec::new();
    for side in [unit(a), -unit(a)] {
        let at = rapier3d_f64::glamx::Vec3::splat(0.5) + side.as_vec3() * (0.5 + 0.5 / 16.0) - f * (2.0 / 16.0);
        let rot = if side.x != 0 {
            rapier3d_f64::glamx::Mat4::from_rotation_y(90f32.to_radians())
        } else if side.y != 0 {
            rapier3d_f64::glamx::Mat4::from_rotation_x(90f32.to_radians())
        } else {
            rapier3d_f64::glamx::Mat4::IDENTITY
        };
        let m = rapier3d_f64::glamx::Mat4::from_translation(at) * rot * rapier3d_f64::glamx::Mat4::from_scale(rapier3d_f64::glamx::Vec3::splat(0.25));
        out.push((id.clone(), m.to_cols_array()));
    }
    out
}

/// Тело и клетка блока Create на теле, чей центр (в мире) ближе 0.3 к `p`.
fn body_cell_near(p: rapier3d_f64::glamx::DVec3) -> Option<(u64, IVec3)> {
    if let Some(d) = crate::client::drawing() {
        return Some(d);
    }
    with(|k| {
        let mut best: Option<(f64, u64, IVec3)> = None;
        for &(body, cell) in k.blocks.keys() {
            let Some(pose) = crate::client::body_pose(body) else { continue };
            let d = pose.to_world(cell.as_dvec3() + 0.5).distance(p);
            if d < 0.3 && best.is_none_or(|b| d < b.0) {
                best = Some((d, body, cell));
            }
        }
        best.map(|b| (b.1, b.2))
    })
}

/// Скорость и клетка кинетического блока тела, чей центр (в мире) ближе 0.3 к `p`.
#[allow(dead_code)]
fn body_spin_near(p: rapier3d_f64::glamx::DVec3) -> (f32, IVec3) {
    with(|k| {
        let mut best: Option<(f64, f32, IVec3)> = None;
        for (&(body, cell), &speed) in &k.bodies {
            let Some(pose) = crate::client::body_pose(body) else { continue };
            let d = pose.to_world(cell.as_dvec3() + 0.5).distance(p);
            if d < 0.3 && best.is_none_or(|b| d < b.0) {
                best = Some((d, speed, cell));
            }
        }
        best.map_or((0.0, IVec3::ZERO), |b| (b.1, b.2))
    })
}

/// Угол лопастей вентилятора: в 5 раз быстрее вала, но не медленнее 80 и не быстрее 1280
/// об/мин (как у Create).
pub fn fan_blade_speed(speed: f32) -> f32 {
    let s = speed * 5.0;
    if s > 0.0 {
        s.clamp(80.0, 1280.0)
    } else if s < 0.0 {
        s.clamp(-1280.0, -80.0)
    } else {
        0.0
    }
}

/// Display-сущность рисует блок `name` со свойствами `get`, центр которого сейчас в
/// `center` (относительно камеры кадра): крутится ли он и как. None — не кинетический блок.
pub fn display_spin(name: &str, get: impl Fn(&str) -> Option<String>, center: [f32; 3]) -> Option<DisplaySpin> {
    // Ручка вентиля: модель целиком рисует её блок-сущность (`draw.block`), без рукояти
    // ручки и своего вращения (тела ручки не поддерживают).
    if crate::valve::is_handle(name) {
        return None;
    }
    let (camera, partial) = crate::look::camera();
    let p = rapier3d_f64::glamx::DVec3::new(center[0] as f64, center[1] as f64, center[2] as f64) + rapier3d_f64::glamx::DVec3::from_array(camera);
    if name == ASSEMBLER {
        let key = body_block_near(ASSEMBLER, p).unwrap_or((u64::MAX, IVec3::ZERO));
        let turns = lever_turns(get("face").as_deref().unwrap_or("floor"), get("facing").as_deref().unwrap_or("north"));
        let mut lever = part(LEVER_MODEL, turns, 0, 0.0);
        lever.local = Some((0, crate::assembler::client::angle(key, partial), LEVER_PIVOT));
        return Some(DisplaySpin { hide_base: false, whole: None, parts: vec![lever] });
    }
    // Контроллер штуковины на теле: кнопка и индикатор по `disabled`.
    if name == crate::controls::ID {
        let state = format!("{name}[facing={}]", get("facing").unwrap_or_default());
        let turns = (0, crate::controls::blockstate_y(&state));
        let mut button = part(crate::controls::BUTTON, turns, 0, 0.0);
        let mut ind = if get("disabled").as_deref() == Some("true") { 4 } else { 0 };
        if let Some((body, cell)) = crate::client::drawing() {
            let (shift, valid) = crate::controls::movement(body, cell, &state, partial);
            button.shift = shift;
            if let Some(stage) = valid { ind = stage; }
        }
        return Some(DisplaySpin { hide_base: false, whole: None, parts: vec![button, part(crate::controls::INDICATORS[ind], turns, 0, 0.0)] });
    }
    // Липучка на теле: головка (выдвинута — на 4/16 вперёд).
    if name == crate::sticker::ID {
        let (a, d) = facing_axis(&get("facing")?)?;
        let mut head = part(crate::sticker::HEAD, facing_turns_up(a, d), 0, 0.0);
        if get("extended").as_deref() == Some("true") {
            head.shift = (unit(a).as_vec3() * d as f32 * 0.25).to_array();
        }
        return Some(DisplaySpin { hide_base: false, whole: None, parts: vec![head] });
    }
    if matches!(name,crate::transport::PSI|crate::pfi::PFI|crate::pfi::PEI) {
        // Интерфейс хранилища на теле: средняя часть и голова (втянуты).
        let (a, d) = facing_axis(&get("facing")?)?;
        let t = facing_turns_up(a, d);
        // Выдвигается навстречу неподвижному интерфейсу, пока они состыкованы.
        let liquid=name!=crate::transport::PSI;
        let ext=if liquid {crate::pfi::body_extension(p,clock(partial))} else {crate::transport::body_psi_extension(p)};
        let (middle,lit,head)=if liquid {crate::pfi::models(name).into()}
            else {(crate::transport::PSI_MIDDLE,crate::transport::PSI_MIDDLE_POWERED,crate::transport::PSI_TOP)};
        let fv = unit(a).as_vec3() * d as f32;
        let mut mid = part(if ext > 0.0 { lit } else { middle }, t, 0, 0.0);
        mid.shift = (fv * ext * 0.5).to_array();
        let mut top = part(head, t, 0, 0.0);
        top.shift = (fv * ext).to_array();
        return Some(DisplaySpin { hide_base: false, whole: None, parts: vec![mid, top] });
    }
    let mut s = String::from(name);
    let props: Vec<String> =
        ["axis", "facing", "reversed", "rpm", "slope", "part", "casing", "powered", "axis_along_first", "extension", "state", "top_shaft", "bottom_shaft"].iter().filter_map(|k| get(k).map(|v| format!("{k}={v}"))).collect();
    s.push('[');
    s.push_str(&props.join(","));
    s.push(']');
    let node = parse(&s)?;
    let near = body_cell_near(p);
    let (body, cell) = near.unwrap_or((0, IVec3::ZERO));
    let speed = near.map_or(0.0, |(b, c)| body_speed(b, c));
    let t = clock(partial);
    let angle_at = |rpm: f32, ph: f32| (t * rpm as f64 * 0.3).rem_euclid(360.0) as f32 + ph;
    let angle = angle_at(speed, phase(node.kind, node.axis, cell));
    let spin = match node.kind {
        // Детали блока аддона рисует его блок-сущность на участке тела.
        Kind::Addon(_) => return None,
        Kind::Shaft | Kind::Cog | Kind::LargeCog | Kind::GantryShaft => DisplaySpin { hide_base: false, whole: Some((node.axis, angle)), parts: Vec::new() },
        Kind::Motor => DisplaySpin {
            hide_base: false,
            whole: None,
            parts: vec![part("create:block/shaft_half", facing_turns_south(node.axis, node.dir), node.axis, angle)],
        },
        Kind::Propeller { andesite } => {
            let model = propeller_model(andesite, node.reversed);
            DisplaySpin { hide_base: false, whole: None, parts: vec![part(model, facing_turns_up(node.axis, node.dir), node.axis, angle)] }
        }
        Kind::Gearbox => {
            let mut parts = Vec::new();
            for d in gearbox_ports(&node) {
                let (axis, sign) = axis_sign(d);
                let a = angle_at(speed * port_factor(&node, d) as f32, phase(Kind::Shaft, axis, cell));
                parts.push(part("create:block/shaft_half", facing_turns_south(axis, sign), axis, a));
            }
            DisplaySpin { hide_base: false, whole: None, parts }
        }
        Kind::Fan => {
            let back = facing_turns_south(node.axis, -node.dir);
            DisplaySpin {
                hide_base: false,
                whole: None,
                parts: vec![
                    part("create:block/shaft_half", back, node.axis, angle),
                    part(FAN_PROPELLER, back, node.axis, angle_at(fan_blade_speed(speed), 0.0)),
                ],
            }
        }
        Kind::Belt(b) => {
            let mut parts: Vec<SpinPart> = belt_parts(&b)
                .into_iter()
                .map(|(model, orient, _, _)| SpinPart { model, orient, axis: 0, angle: 0.0, local: None, outer: None, shift: [0.0; 3] })
                .collect();
            if b.has_pulley() {
                parts.push(SpinPart { model: BELT_PULLEY, orient: belt_pulley_orient(&b), axis: node.axis, angle, local: None, outer: None, shift: [0.0; 3] });
            }
            DisplaySpin { hide_base: false, whole: None, parts }
        }
        Kind::Crank => {
            // Ручка крутится вся, с рукоятью.
            let a = angle_at(speed, 0.0);
            let handle = part("create:block/hand_crank/handle", facing_turns_south(node.axis, -node.dir), node.axis, a);
            DisplaySpin { hide_base: false, whole: Some((node.axis, a)), parts: vec![handle] }
        }
        Kind::Turntable => DisplaySpin { hide_base: false, whole: Some((1, angle_at(speed, 0.0))), parts: Vec::new() },
        Kind::Chain { .. } => {
            let a = angle_at(speed, phase(Kind::Shaft, node.axis, cell));
            let parts = [1, -1].map(|sg| part("create:block/shaft_half", facing_turns_south(node.axis, sg), node.axis, a)).into();
            DisplaySpin { hide_base: false, whole: None, parts }
        }
        Kind::WaterWheel { large } => {
            let a = angle_at(speed, 0.0);
            let (model, turns) = if large {
                let ext = get("extension").as_deref() == Some("true");
                (crate::wheelwood::model(None, true, ext), facing_turns_up(node.axis, 1))
            } else {
                (crate::wheelwood::model(None, false, false), facing_turns_up(node.axis, node.dir))
            };
            DisplaySpin { hide_base: large, whole: None, parts: vec![part(model, turns, node.axis, a)] }
        }
        Kind::Split(k) => {
            // Половины валов: как у соседа по оси, иначе по сигналу.
            let mut parts = Vec::new();
            for sg in [1, -1] {
                let d = unit(node.axis) * sg;
                let nb = (body != 0).then(|| client_block(body, cell + d)).flatten().and_then(|s| parse(&s));
                let linked = nb.and_then(|nb| link(cell, &node, cell + d, &nb)).filter(|r| *r != 0.0);
                let rpm = match linked {
                    Some(r) => body_speed(body, cell + d) / r as f32,
                    None if !node.reversed => speed,
                    None => match k {
                        Split::Gearshift => -speed,
                        Split::Sequenced => speed * node.rpm as f32,
                        Split::Clutch => 0.0,
                        Split::Encased { .. } => speed,
                    },
                };
                let a = angle_at(rpm, phase(Kind::Shaft, node.axis, cell));
                parts.push(part("create:block/shaft_half", facing_turns_south(node.axis, sg), node.axis, a));
            }
            DisplaySpin { hide_base: false, whole: None, parts }
        }
        Kind::WheelMount { .. } => {
            // WheelMountRenderer: половина вала сзади; само колесо рисует src/wheel.rs.
            let a = angle_at(speed, phase(Kind::Shaft, node.axis, cell));
            DisplaySpin { hide_base: false, whole: None, parts: vec![part("create:block/shaft_half", facing_turns_south(node.axis, -node.dir), node.axis, a)] }
        }
        Kind::Winch { .. } => {
            let a = angle_at(speed, phase(Kind::Shaft, node.axis, cell));
            let parts: Vec<SpinPart> = [1, -1].map(|sg| part("create:block/shaft_half", facing_turns_south(node.axis, sg), node.axis, a)).into();
            DisplaySpin { hide_base: false, whole: None, parts }
        }
        Kind::Gauge { valve: true, .. } => {
            let a = angle_at(speed, phase(Kind::Shaft, node.axis, cell));
            let parts: Vec<SpinPart> = [1, -1].map(|sg| part("create:block/shaft_half", facing_turns_south(node.axis, sg), node.axis, a)).into();
            DisplaySpin { hide_base: false, whole: None, parts }
        }
        Kind::Gauge { facing, stress, .. } => {
            let a = angle_at(speed, phase(Kind::Shaft, node.axis, cell));
            let mut parts: Vec<SpinPart> = [1, -1].map(|sg| part("create:block/shaft_half", facing_turns_south(node.axis, sg), node.axis, a)).into();
            let fv = crate::machines::facing_vec(FACINGS[facing as usize]).unwrap_or(IVec3::Y);
            let progress = crate::machines::gauge_dial((body, cell), stress, partial);
            let pivot = 5.75 / 16.0;
            for (face, yrot) in [(IVec3::Z, 0.0f32), (IVec3::NEG_X, 90.0), (IVec3::NEG_Z, 180.0), (IVec3::X, 270.0)] {
                let fa = axis_sign(face).0;
                if face == -fv || fa == node.axis || (node.axis == 1 && face != fv) {
                    continue;
                }
                let outer = Some((1, -yrot - 90.0, [0.5; 3]));
                let mut dial = part("create:block/gauge/dial", (0, 0), 0, 0.0);
                dial.outer = outer;
                dial.local = Some((0, -90.0 * progress, [0.5, pivot, pivot]));
                let mut head = part(gauge_head(stress), (0, 0), 0, 0.0);
                head.outer = outer;
                parts.push(dial);
                parts.push(head);
            }
            DisplaySpin { hide_base: false, whole: None, parts }
        }
        Kind::EncasedCog { large, top, bottom, .. } => {
            let mut parts = vec![part(cog_model(large), axis_turns(node.axis), node.axis, angle)];
            for (on, sg) in [(top, 1), (bottom, -1)] {
                if on {
                    parts.push(part("create:block/shaft_half", facing_turns_south(node.axis, sg), node.axis, angle));
                }
            }
            DisplaySpin { hide_base: false, whole: None, parts }
        }
        // Колесо — модель блокстейта (`neoforge:obj`), вал — отдельной деталью (`FlywheelRenderer`).
        Kind::Board { .. } | Kind::Crafter { .. } => DisplaySpin { hide_base: false, whole: None, parts: vec![part("create:block/cogwheel_shaftless", facing_turns_up(node.axis, node.dir), node.axis, angle)] },
        Kind::Pump { .. } => DisplaySpin { hide_base: false, whole: None, parts: vec![part("create:block/mechanical_pump/cog", facing_turns_south(node.axis, node.dir), node.axis, angle)] },
        Kind::Flywheel => DisplaySpin { hide_base: false, whole: Some((node.axis, angle)), parts: vec![part("create:block/shaft", axis_turns(node.axis), node.axis, angle)] },
        // ChainConveyorRenderer: вал крутится, колесо стоит (цепи на телах не рисуются).
        Kind::ChainConveyor => DisplaySpin {
            hide_base: false,
            whole: None,
            parts: vec![part(crate::chainconv::SHAFT_MODEL, (0, 0), 1, angle_at(speed, phase(Kind::Shaft, 1, cell))), part(crate::chainconv::WHEEL_MODEL, (0, 0), 1, 0.0)],
        },
        Kind::SpeedController => {
            let a = angle_at(speed, phase(Kind::Shaft, node.axis, cell));
            let parts = [1, -1].map(|sg| part("create:block/shaft_half", facing_turns_south(node.axis, sg), node.axis, a)).into();
            DisplaySpin { hide_base: false, whole: None, parts }
        }
        Kind::Hose { .. } => {
            // `HosePulleyRenderer`: вал целиком (`shaft(getShaftAxis)`), катушка не вращается.
            let a = angle_at(speed, phase(Kind::Shaft, node.axis, cell));
            let mut parts: Vec<SpinPart> = [1, -1].map(|sg| part("create:block/shaft_half", facing_turns_south(node.axis, sg), node.axis, a)).into();
            parts.push(part(crate::hose::COIL, crate::hose::coil_turns(node.axis), 0, 0.0));
            DisplaySpin { hide_base: false, whole: None, parts }
        }
        Kind::Elevator { facing } => {
            let a = angle_at(speed, phase(Kind::Shaft, node.axis, cell));
            let mut parts: Vec<SpinPart> = [1, -1].map(|sg| part("create:block/shaft_half", facing_turns_south(node.axis, sg), node.axis, a)).into();
            parts.push(part("create:block/elevator_pulley/rope_coil", (0, elevator_turn(facing)), 0, 0.0));
            DisplaySpin { hide_base: false, whole: None, parts }
        }
        Kind::Piston { .. } | Kind::Pulley | Kind::Gantry { .. } => {
            let a = angle_at(speed, phase(Kind::Shaft, node.axis, cell));
            let mut parts: Vec<SpinPart> = [1, -1].map(|sg| part("create:block/shaft_half", facing_turns_south(node.axis, sg), node.axis, a)).into();
            // Шестерни каретки (`GantryCarriageRenderer`): в постройке стоят.
            if let Kind::Gantry { facing } = node.kind {
                parts.push(SpinPart { orient: gantry_wheels_orient(facing, node.reversed), ..part(crate::create::GANTRY_WHEELS, (0, 0), 0, 0.0) });
            }
            if node.kind == Kind::Pulley {
                parts.push(part(PULLEY_COIL, pulley_coil_turns(node.axis), node.axis, a));
            }
            // Канат шкива на теле: от шкива до магнита (в сетке тела, вниз по её Y).
            if node.kind == Kind::Pulley
                && let Some(drop) = near.and_then(|(b, c)| pulley_drop_on(b, c))
            {
                let mut y = -(drop as f32) + 0.5;
                while y < -0.01 {
                    let mut rope = part("create:block/rope_pulley/rope", (0, 0), 0, 0.0);
                    rope.shift = [0.0, y, 0.0];
                    parts.push(rope);
                    y += 1.0;
                }
            } else if node.kind == Kind::Pulley {
                parts.push(part("create:block/rope_pulley/rope_half_magnet", (0, 0), 0, 0.0));
            }
            DisplaySpin { hide_base: false, whole: None, parts }
        }
        Kind::Bearing { .. } | Kind::Clock => {
            let windmill = node.kind == (Kind::Bearing { windmill: true });
            let a = angle_at(speed, phase(Kind::Shaft, node.axis, cell));
            let shaft = part("create:block/shaft_half", facing_turns_south(node.axis, -node.dir), node.axis, a);
            let model = if windmill { BEARING_TOP_WOODEN } else { BEARING_TOP };
            let (own, at) = resolve(body, cell);
            let turn = if own != 0 && node.kind == (Kind::Bearing { windmill: false }) && !bearing_running(own, at) {
                steady_top(own, at, node.axis, node.dir)
            } else {
                bearing_angle(body, cell, node.axis, node.dir)
            };
            let top = part(model, facing_turns_up(node.axis, node.dir), node.axis, turn);
            DisplaySpin { hide_base: false, whole: None, parts: vec![shaft, top] }
        }
        Kind::Drill => {
            let a = angle_at(speed, phase(Kind::Shaft, node.axis, cell));
            DisplaySpin { hide_base: false, whole: None, parts: vec![part(DRILL_HEAD, facing_turns_south(node.axis, node.dir), node.axis, a)] }
        }
        Kind::Saw { facing } => {
            let a = angle_at(speed, phase(Kind::Shaft, node.axis, cell));
            let (model, turns) = saw_blade(facing, node.reversed, speed);
            let mut parts = if saw_vertical(facing) {
                [1, -1].map(|sg| part("create:block/shaft_half", facing_turns_south(node.axis, sg), node.axis, a)).into()
            } else {
                vec![part("create:block/shaft_half", facing_turns_south(node.axis, -node.dir), node.axis, a)]
            };
            parts.push(part(model, turns, 0, 0.0));
            DisplaySpin { hide_base: false, whole: None, parts }
        }
        Kind::Roller => {
            let yaw = horizontal_turn(node.axis, node.dir);
            let frame = part(crate::roller::FRAME, (0, yaw), 0, 0.0);
            let mut wheel = part(crate::roller::WHEEL, (0, yaw + 90), 0, 0.0);
            wheel.shift = (unit(node.axis).as_vec3() * (node.dir as f32 * 9.0 / 16.0) - rapier3d_f64::glamx::Vec3::Y * 0.75).to_array();
            let rotation = with(|k| {
                let Some(&(prev, cur, since)) = k.rollers.get(&(body, cell)) else { return 0. };
                let fraction = (t - since as f64).clamp(0., 1.) as f32;
                prev + ((cur - prev + 180.).rem_euclid(360.) - 180.) * fraction
            });
            wheel.local = Some((2, rotation, [0.5; 3]));
            DisplaySpin { hide_base: false, whole: None, parts: vec![frame, wheel] }
        }
        Kind::Harvester => {
            // HarvesterRenderer: колесо крутится вокруг оси поперёк хода со скоростью хода.
            let mut blade = part(HARVESTER_BLADE, (0, horizontal_turn(node.axis, node.dir)), 0, 0.0);
            blade.local = Some((0, -angle_at(speed, 0.0), HARVESTER_PIVOT));
            DisplaySpin { hide_base: false, whole: None, parts: vec![blade] }
        }
        Kind::Plough => DisplaySpin { hide_base: false, whole: None, parts: Vec::new() },
        Kind::Deployer { facing } => {
            let a = angle_at(speed, phase(Kind::Shaft, node.axis, cell));
            DisplaySpin { hide_base: false, whole: None, parts: crate::deployer::body_parts(&node, facing, a, p) }
        }
        Kind::Cuckoo => {
            let a = angle_at(speed, phase(Kind::Shaft, node.axis, cell));
            let mut parts = vec![part("create:block/shaft_half", facing_turns_south(node.axis, -node.dir), node.axis, a)];
            parts.extend(cuckoo_parts((body, cell), node.axis, node.dir, speed, partial));
            DisplaySpin { hide_base: false, whole: None, parts }
        }
        Kind::Mixer => {
            // Шестерня крутится; головка поднята, вертится вдвое медленнее (`MechanicalMixerRenderer`).
            let mut pole = part("create:block/mechanical_mixer/pole", (0, 0), 0, 0.0);
            pole.shift = [0.0, -7.0 / 16.0, 0.0];
            let mut head = part("create:block/mechanical_mixer/head", (0, 0), 1, angle_at(speed / 2.0, 0.0));
            head.shift = [0.0, -7.0 / 16.0, 0.0];
            DisplaySpin { hide_base: false, whole: None, parts: vec![part("create:block/cogwheel_shaftless", (0, 0), 1, angle), pole, head] }
        }
        Kind::Millstone => DisplaySpin { hide_base: false, whole: None, parts: vec![part("create:block/millstone/inner", (0, 0), 1, angle)] },
        // Баллон на теле не поддерживается (как и прочие новые блоки): только корпус.
        Kind::Backtank { .. } => DisplaySpin::default(),
        Kind::CrushingWheel => DisplaySpin { hide_base: false, whole: Some((node.axis, angle)), parts: Vec::new() },
        Kind::Arm => DisplaySpin { hide_base: false, whole: None, parts: Vec::new() },
        Kind::Ejector { .. } => {
            let a = angle_at(speed, phase(Kind::Shaft, node.axis, cell));
            let mut parts: Vec<SpinPart> = [1, -1].map(|sg| part("create:block/shaft_half", facing_turns_south(node.axis, sg), node.axis, a)).into();
            parts.push(part(crate::ejector::LID, (0, horizontal_turn(if node.axis == 0 { 2 } else { 0 }, node.dir)), 0, 0.0));
            DisplaySpin { hide_base: false, whole: None, parts }
        }
        Kind::Press => {
            let a = angle_at(speed, phase(Kind::Shaft, node.axis, cell));
            let mut parts: Vec<SpinPart> = [1, -1].map(|sg| part("create:block/shaft_half", facing_turns_south(node.axis, sg), node.axis, a)).into();
            let mut head = part("create:block/mechanical_press/head", facing_turns_south(node.axis, node.dir), 0, 0.0);
            head.shift = [0.0, -crate::machines::head_offset((body, cell), partial), 0.0];
            parts.push(head);
            DisplaySpin { hide_base: false, whole: None, parts }
        }
    };
    Some(spin)
}

pub const FAN_PROPELLER: &str = "create:block/encased_fan/propeller";
pub const DRILL_HEAD: &str = "create:block/mechanical_drill/head";
pub const HARVESTER_BLADE: &str = "create:block/mechanical_harvester/blade";
/// Ось колеса комбайна (`HarvesterRenderer.PIVOT`: 0, 6, 9 пикселей), в блоках.
pub const HARVESTER_PIVOT: [f32; 3] = [0.5, 6.0 / 16.0, 9.0 / 16.0];

/// Поворот блокстейта `y` горизонтального блока, смотрящего `dir` по оси `axis` (модель —
/// на север).
pub fn horizontal_turn(axis: usize, dir: i32) -> i32 {
    match (axis, dir) {
        (0, 1) => 90,
        (2, 1) => 180,
        (0, _) => 270,
        _ => 0,
    }
}

// ───────────────────────── часы с кукушкой ─────────────────────────

/// Время суток уровня на клиенте (для часов с кукушкой).
static DAY_TIME: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
/// Последнее положение стрелок часов (часы стоят — стрелки тоже): (тело, клетка) → (часовая,
/// минутная).
static CUCKOO_HANDS: Mutex<Option<HashMap<(u64, IVec3), (f32, f32)>>> = Mutex::new(None);

pub fn day_time() -> i64 {
    DAY_TIME.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_day_time(t: i64) {
    DAY_TIME.store(t, std::sync::atomic::Ordering::Relaxed);
}

/// Что показывают часы (`CuckooClockBlockEntity.tick` + `CuckooClockRenderer`): углы
/// часовой и минутной стрелок, угол дверец, сдвиг фигурки (свинья — true, крипер — false).
pub struct CuckooView {
    pub hour: f32,
    pub minute: f32,
    pub door: f32,
    pub figure: Option<(bool, f32)>,
}

pub fn cuckoo_view(key: (u64, IVec3), speed: f32, partial: f32) -> CuckooView {
    let day = DAY_TIME.load(std::sync::atomic::Ordering::Relaxed).rem_euclid(24000);
    let mut g = CUCKOO_HANDS.lock().unwrap_or_else(|e| e.into_inner());
    let hands = g.get_or_insert_with(HashMap::new);
    if hands.len() > 4096 {
        hands.clear();
    }
    // Stationary clocks use their ticked BE chasers instead. Key zero is
    // reserved for world renders; it must not mutate the moving-body cache.
    let (hour, minute) = if key.0 == 0 {
        (0., 0.)
    } else if speed != 0.0 {
        let hours = (day / 1000 + 6) % 24;
        let minutes = (day % 1000) * 60 / 1000;
        let v = ((360 / 12 * (hours % 12)) as f32, (360 / 60 * minutes) as f32);
        hands.insert(key, v);
        v
    } else {
        hands.get(&key).copied().unwrap_or((0.0, 0.0))
    };
    // Полдень — свинья, 18:32–18:35 — крипер; анимация 100 тиков.
    let (pig, start) = if (6000..6100).contains(&day) { (true, 6000) } else { (false, 12534) };
    let value = day as f32 - start as f32 + partial;
    let animating = speed != 0.0 && (0.0..=100.0).contains(&value);
    let mut door = 0.0f32;
    if animating {
        let step = 15.0;
        let mut phase = 30.0;
        while phase <= 60.0 {
            let local = value - phase;
            if local < -5.0 {
            } else if local < 0.0 {
                door = 135.0 * ((value - (phase - 5.0)) / 5.0);
            } else if local < 5.0 {
                door = 135.0;
            } else if local < 10.0 {
                door = 135.0 + (0.0 - 135.0) * ((value - (phase + 5.0)) / 5.0);
            }
            phase += step;
        }
    }
    let figure = animating.then(|| (pig, -(door / 135.0) * 0.5 + 10.0 / 16.0));
    CuckooView { hour, minute, door, figure }
}

/// Поворот `y` деталей часов: их модели сделаны циферблатом на запад.
pub fn cuckoo_part_turn(axis: usize, dir: i32) -> i32 {
    (horizontal_turn(axis, dir) + 90) % 360
}

/// Стрелки, дверцы и фигурка часов на теле.
fn cuckoo_parts(key: (u64, IVec3), axis: usize, dir: i32, speed: f32, partial: f32) -> Vec<SpinPart> {
    let v = cuckoo_view(key, speed, partial);
    let y = cuckoo_part_turn(axis, dir);
    let mut out = Vec::new();
    for (model, angle) in [("create:block/cuckoo_clock/hour_hand", v.hour), ("create:block/cuckoo_clock/minute_hand", v.minute)] {
        let mut p = part(model, (0, y), 0, 0.0);
        p.local = Some((0, angle, [2.0 / 16.0, 6.0 / 16.0, 0.5]));
        out.push(p);
    }
    for (model, left) in [("create:block/cuckoo_clock/left_door", true), ("create:block/cuckoo_clock/right_door", false)] {
        let mut p = part(model, (0, y), 0, 0.0);
        p.local = Some((1, if left { -v.door } else { v.door }, [2.0 / 16.0, 0.0, if left { 6.0 / 16.0 } else { 10.0 / 16.0 }]));
        out.push(p);
    }
    if let Some((pig, off)) = v.figure {
        let model = if pig { "create:block/cuckoo_clock/pig" } else { "create:block/cuckoo_clock/creeper" };
        let mut p = part(model, (0, y), 0, 0.0);
        let m = turn_matrix(0, y);
        p.shift = [m[0][0] * off, m[1][0] * off, m[2][0] * off];
        out.push(p);
    }
    out
}

pub fn saw_vertical(facing: u8) -> bool {
    matches!(FACINGS[facing as usize], "up" | "down")
}

/// Полотно пилы (`SawRenderer.renderBlade`): модель по скорости и её поворот (x, y).
pub fn saw_blade(facing: u8, along: bool, speed: f32) -> (&'static str, (i32, i32)) {
    let state = if speed > 0.0 { "active" } else if speed < 0.0 { "reversed" } else { "inactive" };
    let f = FACINGS[facing as usize];
    if saw_vertical(facing) {
        let model = match state {
            "active" => "create:block/mechanical_saw/blade_vertical_active",
            "reversed" => "create:block/mechanical_saw/blade_vertical_reversed",
            _ => "create:block/mechanical_saw/blade_vertical_inactive",
        };
        // `CachedBuffers.partialFacing`: модель лежит плашмя, к грани её поднимает поворот по X
        // (вверх — на 90°, вниз — на 270°); вдоль первой оси — ещё 90° вокруг вертикали.
        (model, (if f == "down" { 270 } else { 90 }, if along { 270 } else { 0 }))
    } else {
        let model = match state {
            "active" => "create:block/mechanical_saw/blade_horizontal_active",
            "reversed" => "create:block/mechanical_saw/blade_horizontal_reversed",
            _ => "create:block/mechanical_saw/blade_horizontal_inactive",
        };
        let (a, d) = facing_axis(f).unwrap_or((2, 1));
        (model, facing_turns_south(a, d))
    }
}
pub const PULLEY_COIL: &str = "create:block/rope_pulley/rope_coil";

/// Поворот катушки шкива как у блока (`rope_pulley.json`: ось x — y 90).
pub fn pulley_coil_turns(axis: usize) -> (i32, i32) {
    (0, if axis == 0 { 90 } else { 0 })
}
pub const BEARING_TOP: &str = "create:block/bearing/top";
pub const BEARING_TOP_WOODEN: &str = "create:block/bearing/top_wooden";
pub const BELT_PULLEY: &str = "create:block/belt_pulley";

pub fn propeller_model(andesite: bool, reversed: bool) -> &'static str {
    match (andesite, reversed) {
        (false, false) => "aeronautics:block/wooden_propeller/propeller",
        (false, true) => "aeronautics:block/wooden_propeller/propeller_reversed",
        (true, false) => "aeronautics:block/andesite_propeller/propeller",
        (true, true) => "aeronautics:block/andesite_propeller/propeller_reversed",
    }
}

/// Ось и знак единичного вектора.
pub fn axis_sign(d: IVec3) -> (usize, i32) {
    (0..3).find(|&i| d[i] != 0).map_or((1, 1), |i| (i, d[i].signum()))
}

/// Стороны, в которые у коробки передач выходят валы.
pub fn gearbox_ports(n: &Node) -> Vec<IVec3> {
    (0..3).filter(|&a| a != n.axis).flat_map(|a| [unit(a), -unit(a)]).collect()
}

/// Поворот вокруг оси (0 — X, 1 — Y, 2 — Z) на `deg` градусов против часовой стрелки с
/// положительного конца оси, матрицей 3×3 по строкам.
pub fn rot(axis: usize, deg: f32) -> [[f32; 3]; 3] {
    let (s, c) = deg.to_radians().sin_cos();
    match axis {
        0 => [[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]],
        1 => [[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]],
        _ => [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]],
    }
}

pub fn mat_mul(a: [[f32; 3]; 3], b: [[f32; 3]; 3]) -> [[f32; 3]; 3] {
    let mut m = [[0.0f32; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            m[i][j] = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    m
}

/// Угол Create `horizontalAngle`: юг 0, восток 90, север 180, запад 270.
fn horizontal_angle(facing: u8) -> f32 {
    match facing {
        2 => 0.0,
        1 => 90.0,
        0 => 180.0,
        _ => 270.0,
    }
}

/// Повороты частей ремня, как в `BeltRenderer` Create (первый — внешний): Y на угол
/// `facing` (+180 у поднимающегося, +270 у бокового), затем Z на 90 у бокового, затем X на
/// 90 у вертикального и бокового.
pub fn belt_steps(b: &Belt) -> Vec<(usize, f32)> {
    let sideways = b.slope == Slope::Sideways;
    let yaw = horizontal_angle(b.facing) + if b.slope == Slope::Upward { 180.0 } else { 0.0 } + if sideways { 270.0 } else { 0.0 };
    let roll = if sideways { 90.0 } else { 0.0 };
    let pitch = if !b.diagonal() && b.slope != Slope::Horizontal { 90.0 } else { 0.0 };
    vec![(1, yaw), (2, roll), (0, pitch)]
}

/// Повороты шкива ремня (модель вдоль Y), как в `BeltRenderer`: ось шкива — ось вращения.
pub fn belt_pulley_steps(b: &Belt) -> Vec<(usize, f32)> {
    let axis = b.rotation_axis();
    let mut v = Vec::new();
    if axis == 0 {
        v.push((1, 90.0));
    }
    if axis == 1 {
        v.push((0, 90.0));
    }
    v.push((0, 90.0));
    v
}

/// Повороты блокстейта (x, y): сначала y, потом x, оба по часовой стрелке.
pub fn turn_steps(turns: (i32, i32)) -> Vec<(usize, f32)> {
    vec![(1, -(turns.1 as f32)), (0, -(turns.0 as f32))]
}

/// Матрица последовательности поворотов (первый — внешний).
pub fn steps_matrix(steps: &[(usize, f32)]) -> [[f32; 3]; 3] {
    steps.iter().fold([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], |m, &(a, d)| mat_mul(m, rot(a, d)))
}

pub fn belt_orient(b: &Belt) -> [[f32; 3]; 3] {
    steps_matrix(&belt_steps(b))
}

pub fn belt_pulley_orient(b: &Belt) -> [[f32; 3]; 3] {
    steps_matrix(&belt_pulley_steps(b))
}

/// Части ремня сегмента `b`: (модель, поворот, низ ли это, исходный спрайт → прокручиваемый).
/// Наклонные — одна модель; прочие — верх и низ ленты.
pub fn belt_parts(b: &Belt) -> Vec<(&'static str, [[f32; 3]; 3], bool, (&'static str, &'static str))> {
    let o = belt_orient(b);
    let (mut start, mut end) = (b.part == Part::Start, b.part == Part::End);
    let (_, sign) = b.facing_axis();
    if b.slope == Slope::Downward || (b.slope == Slope::Vertical && sign > 0) {
        std::mem::swap(&mut start, &mut end);
    }
    if b.diagonal() {
        let m = if start {
            "create:block/belt/diagonal_start"
        } else if end {
            "create:block/belt/diagonal_end"
        } else {
            "create:block/belt/diagonal_middle"
        };
        return vec![(m, o, false, ("create:block/belt_diagonal", "create:block/belt_diagonal_scroll"))];
    }
    let (bottom, top) = if start {
        ("create:block/belt/start_bottom", "create:block/belt/start")
    } else if end {
        ("create:block/belt/end_bottom", "create:block/belt/end")
    } else {
        ("create:block/belt/middle_bottom", "create:block/belt/middle")
    };
    vec![
        (bottom, o, true, ("create:block/belt_offset", "create:block/belt_scroll")),
        (top, o, false, ("create:block/belt", "create:block/belt_scroll")),
    ]
}

/// Сдвиг прокрутки ленты (в долях прокручиваемого спрайта), как в `BeltRenderer` Create.
pub fn belt_scroll(b: &Belt, speed: f32, time: f64, bottom: bool) -> f32 {
    let (axis, sign) = b.facing_axis();
    let along_x = axis == 0;
    let sideways = b.slope == Slope::Sideways;
    let downward = b.slope == Slope::Downward;
    let diagonal = b.diagonal();
    let mut s = speed as f64;
    let time = time * sign as f64;
    if (diagonal && (downward ^ along_x)) || (!sideways && !diagonal && along_x) || (sideways && sign < 0) {
        s = -s;
    }
    let mut scroll = s * time / (31.5 * 16.0) + if bottom { 0.5 } else { 0.0 };
    scroll -= scroll.floor();
    let mult = if diagonal { 3.0 / 8.0 } else { 0.5 };
    (scroll * mult) as f32
}

/// Отдельные модели, которые рисует мод (регистрируются в `standalone_models`).
/// Кроме деталей — целые модели блоков для призраков подсказки установки.
pub const EXTRA_MODELS: &[&str] = &[
    "create:block/peculiar_bell",
    "create:block/controls/train/cover",
    "create:block/controls/train/lever",
    "create:block/haunted_bell",
    "create:block/track_signal/indicator_on","create:block/track_signal/indicator_off","create:block/track_overlay/signal","create:block/track_overlay/signal_dual","create:block/track_overlay/observer",

    "physblock:block/target_hint/station", "physblock:block/target_hint/signal", "physblock:block/target_hint/observer",
    "physblock:block/train_visual/andesite_door_fold_left",
    "physblock:block/train_visual/andesite_door_fold_right",
    "physblock:block/train_visual/bogey_drive",
    "physblock:block/train_visual/bogey_drive_belt",
    "physblock:block/train_visual/bogey_drive_piston",
    "physblock:block/train_visual/bogey_drive_wheel",
    "physblock:block/train_visual/bogey_drive_wheel_pin",
    "physblock:block/train_visual/bogey_frame",
    "physblock:block/train_visual/bogey_wheel",
    "physblock:block/train_visual/brass_door_block_bottom",
    "physblock:block/train_visual/brass_door_block_top",
    "physblock:block/train_visual/copper_door_fold_left",
    "physblock:block/train_visual/copper_door_fold_right",
    "physblock:block/train_visual/framed_glass_door_block_bottom",
    "physblock:block/train_visual/framed_glass_door_block_top",
    "physblock:block/train_visual/shaft",
    "physblock:block/train_visual/train_door_block_bottom",
    "physblock:block/train_visual/train_door_block_top",
    "create:block/track_station/flag_off","create:block/track_station/flag_on","create:block/track_station/flag_assemble","create:block/track_overlay/station","create:block/track_overlay/assembling",
    "create:block/track/bogey/coupling_head","create:block/track/bogey/coupling_cable","create:block/rope_pulley/rope_half_magnet",
    "create:block/track/bogey/bogey_frame","create:block/track/bogey/bogey_wheel","create:block/track/bogey/bogey_drive","create:block/track/bogey/bogey_drive_belt","create:block/track/bogey/bogey_drive_piston","create:block/track/bogey/bogey_drive_wheel","create:block/track/bogey/bogey_drive_wheel_pin",
    "create:block/track/tie","create:block/track/segment_left","create:block/track/segment_right",
    "create:block/metal_girder/segment_top","create:block/metal_girder/segment_middle","create:block/metal_girder/segment_bottom",
    "create:block/andesite_door/fold_left",
    "create:block/andesite_door/fold_right",
    "create:block/copper_door/fold_left",
    "create:block/copper_door/fold_right",
    "create:block/brass_door/block_bottom",
    "create:block/brass_door/block_top",
    "create:block/framed_glass_door/block_bottom",
    "create:block/framed_glass_door/block_top",
    "create:block/train_door/block_bottom",
    "create:block/train_door/block_top",
    crate::crafter::ARROW, crate::crafter::BELT, crate::crafter::FRAME, crate::crafter::LID,
    "create:block/sticker/head",
    "create:block/contraption_controls/button",
    "create:block/contraption_controls/indicator_0",
    "create:block/contraption_controls/indicator_1",
    "create:block/contraption_controls/indicator_2",
    "create:block/contraption_controls/indicator_3",
    "create:block/contraption_controls/indicator_4",
    "create:block/contraption_controls/indicator_5",
    "create:block/contraption_controls/indicator_6",
    "create:block/contraption_controls/indicator_7",
    crate::valve::POINTER, crate::pfi::MIDDLE, crate::pfi::MIDDLE_POWERED, crate::pfi::TOP,
    // Концы труб (`AllPartialModels.PIPE_ATTACHMENTS`): pipes.rs.
    "create:block/fluid_pipe/rim/down", "create:block/fluid_pipe/rim/up", "create:block/fluid_pipe/rim/north", "create:block/fluid_pipe/rim/south", "create:block/fluid_pipe/rim/west", "create:block/fluid_pipe/rim/east", "create:block/fluid_pipe/rim_connector/down", "create:block/fluid_pipe/rim_connector/up", "create:block/fluid_pipe/rim_connector/north", "create:block/fluid_pipe/rim_connector/south", "create:block/fluid_pipe/rim_connector/west", "create:block/fluid_pipe/rim_connector/east", "create:block/fluid_pipe/drain/down", "create:block/fluid_pipe/drain/up", "create:block/fluid_pipe/drain/north", "create:block/fluid_pipe/drain/south", "create:block/fluid_pipe/drain/west", "create:block/fluid_pipe/drain/east", "create:block/fluid_pipe/connection/down", "create:block/fluid_pipe/connection/up", "create:block/fluid_pipe/connection/north", "create:block/fluid_pipe/connection/south", "create:block/fluid_pipe/connection/west", "create:block/fluid_pipe/connection/east",
    crate::engine::PISTON, crate::engine::LINKAGE, crate::engine::CONNECTOR,
    crate::steam::GAUGE, crate::steam::DIAL,
    crate::whistle::MOUTHS[0], crate::whistle::MOUTHS[1], crate::whistle::MOUTHS[2],
    "create:block/cogwheel_shaftless",
    "create:block/display_link/tube",
    "create:block/display_link/glow",
    "create:block/blaze_burner/blaze/inert",
    "create:block/blaze_burner/blaze/idle",
    "create:block/blaze_burner/blaze/active",
    "create:block/blaze_burner/blaze/super",
    "create:block/blaze_burner/blaze/super_active",
    "create:block/blaze_burner/goggles",
    "create:block/blaze_burner/goggles_small",
    crate::burner::TRAIN_HAT,
    crate::addons::crafts::LIQUID_HAT,
    crate::addons::crafts::LIQUID_HAT_CANS,
    "create:block/blaze_burner/flame",
    "create:block/blaze_burner/rods_small",
    "create:block/blaze_burner/rods_large",
    "create:block/blaze_burner/superheated_rods_small",
    "create:block/blaze_burner/superheated_rods_large",
    "create:entity/logistics_hat",
    "create:item/linked_controller/item",
    "create:item/linked_controller/powered",
    "create:item/linked_controller/button",
    "create:block/factory_gauge/panel",
    "create:block/factory_gauge/panel_with_bulb",
    "create:block/factory_gauge/panel_restocker",
    "create:block/factory_gauge/panel_restocker_with_bulb",
    "create:block/factory_gauge/bulb_light",
    "create:block/factory_gauge/bulb_red",
    crate::shop::PRICE_SIDE, crate::shop::PRICE_TOP,
    crate::placard::PLUNGER, crate::placard::DOME,
    crate::tunnel::FLAP_MODEL,
    crate::beltcase::MODELS[0],
    crate::beltcase::MODELS[1],
    crate::beltcase::MODELS[2],
    crate::beltcase::MODELS[3],
    crate::beltcase::MODELS[4],
    crate::beltcase::MODELS[5],
    crate::beltcase::MODELS[6],
    crate::beltcase::MODELS[7],
    crate::beltcase::MODELS[8],
    crate::beltcase::MODELS[9],
    crate::beltcase::MODELS[10],
    crate::beltcase::MODELS[11],
    crate::beltcase::MODELS[12],
    crate::beltcase::MODELS[13],
    crate::beltcase::MODELS[14],
    crate::beltcase::MODELS[15],
    crate::chainconv::SHAFT_MODEL,
    crate::chainconv::WHEEL_MODEL,
    crate::chainconv::GUARD_MODEL,
    "create:block/toolbox/lid/white",
    "create:block/toolbox/lid/orange",
    "create:block/toolbox/lid/magenta",
    "create:block/toolbox/lid/light_blue",
    "create:block/toolbox/lid/yellow",
    "create:block/toolbox/lid/lime",
    "create:block/toolbox/lid/pink",
    "create:block/toolbox/lid/gray",
    "create:block/toolbox/lid/light_gray",
    "create:block/toolbox/lid/cyan",
    "create:block/toolbox/lid/purple",
    "create:block/toolbox/lid/blue",
    "create:block/toolbox/lid/brown",
    "create:block/toolbox/lid/green",
    "create:block/toolbox/lid/red",
    "create:block/toolbox/lid/black",
    "create:block/toolbox/drawer",
    "create:block/schematicannon/connector",
    "create:block/schematicannon/pipe",
    crate::blueprint::MODELS[0],
    crate::blueprint::MODELS[1],
    crate::blueprint::MODELS[2],
    crate::simulated::diagram::MODELS[0],
    crate::simulated::diagram::MODELS[1],
    crate::simulated::diagram::MODELS[2],
    crate::frogport::MODELS[0],
    crate::frogport::MODELS[1],
    crate::frogport::MODELS[2],
    crate::frogport::MODELS[3],
    crate::frogport::MODELS[4],
    crate::packager::MODELS[0],
    crate::packager::MODELS[1],
    crate::packager::MODELS[2],
    crate::packager::MODELS[3],
    crate::stocklink::MODELS[0],
    crate::stocklink::MODELS[1],
    crate::transport::FUNNEL_FLAP,
    crate::transport::BELT_FUNNEL_FLAP,
    crate::pkgentity::MODELS[0],
    crate::pkgentity::MODELS[1],
    crate::pkgentity::MODELS[2],
    crate::pkgentity::MODELS[3],
    crate::pkgentity::MODELS[4],
    crate::pkgentity::MODELS[5],
    crate::pkgentity::MODELS[6],
    crate::pkgentity::MODELS[7],
    crate::pkgentity::MODELS[8],
    crate::pkgentity::MODELS[9],
    crate::pkgentity::MODELS[10],
    crate::pkgentity::MODELS[11],
    crate::pkgentity::MODELS[12],
    crate::pkgentity::MODELS[13],
    crate::pkgentity::MODELS[14],
    crate::pkgentity::MODELS[15],
    crate::pkgentity::MODELS[16],
    crate::pkgentity::MODELS[17],
    crate::redstone::LEVER_HANDLE,
    "offroad:block/wheel_mount/diode_left",
    "offroad:block/wheel_mount/diode_right",
    "offroad:block/wheel_mount/tele_outer",
    "offroad:block/wheel_mount/tele_inner",
    "offroad:block/wheel_mount/mount",
    "offroad:block/wheel_mount/spring_upper",
    "offroad:block/wheel_mount/spring_middle",
    "offroad:block/wheel_mount/spring_lower",
    "offroad:item/small_tire/item",
    "offroad:item/tire/item",
    "offroad:item/large_tire/item",
    "offroad:item/monstrous_tire/item",
    "simulated:block/rope_winch/rope_coil",
    "simulated:block/rope/rope",
    "simulated:block/rope/knot",
    "simulated:block/rope_connector/knot",
    "create:block/cogwheel_shaftless",
    "create:block/mechanical_mixer/pole",
    "create:block/mechanical_mixer/head",
    "create:block/millstone/inner",
    "create:block/weighted_ejector/top",
    "create:block/mechanical_arm/base",
    "create:block/mechanical_arm/lower_body",
    "create:block/mechanical_arm/upper_body",
    "create:block/mechanical_arm/claw_base",
    "create:block/mechanical_arm/claw_base_goggles",
    "create:block/mechanical_arm/lower_claw_grip",
    "create:block/mechanical_arm/upper_claw_grip",
    "create:block/mechanical_arm/cog",
    // Своя модель-ссылка: чтобы прокручиваемые текстуры ремня Create попали в атлас блоков.
    "physblock:block/belt_scroll_sprites",
    "create:block/shaft_half",
    "create:block/deployer/pole",
    "create:block/deployer/hand_pointing",
    "create:block/deployer/hand_punching",
    "create:block/deployer/hand_holding",
    "create:block/symmetry_effect/plane",
    "create:block/symmetry_effect/crossplane",
    "create:block/symmetry_effect/tripleplane",
    "create:item/potato_cannon/item",
    "create:item/potato_cannon/cog",
    "create:item/handheld_worldshaper/item",
    "create:item/handheld_worldshaper/core",
    "create:item/handheld_worldshaper/core_glow",
    "create:item/handheld_worldshaper/accelerator",
    "create:block/copper_backtank/block_shaft_input",
    "create:block/copper_backtank/block_cogs",
    "create:block/netherite_backtank/block_shaft_input",
    "create:block/netherite_backtank/block_cogs",
    "create:block/copper_backtank/block",
    "create:block/netherite_backtank/block",
    "create:item/extendo_grip/item",
    "create:item/extendo_grip/cog",
    "create:item/extendo_grip/thin_short",
    "create:item/extendo_grip/wide_short",
    "create:item/extendo_grip/thin_long",
    "create:item/extendo_grip/wide_long",
    "create:block/portable_storage_interface/block_middle",
    "create:block/portable_storage_interface/block_middle_powered",
    "create:block/portable_storage_interface/block_top",
    "create:block/rope_pulley/rope",
    "create:block/rope_pulley/rope_coil",
    "create:block/elevator_pulley/rope_coil",
    "create:block/hose_pulley/hose_coil",
    "create:block/hose_pulley/rope",
    "create:block/hose_pulley/rope_half",
    "create:block/hose_pulley/pulley_magnet",
    "create:block/hose_pulley/rope_half_magnet",
    "create:block/elevator_pulley/rope",
    "create:block/elevator_pulley/rope_half",
    "create:block/elevator_pulley/pulley_magnet",
    DRILL_HEAD,
    HARVESTER_BLADE,
    crate::roller::BASE,
    crate::roller::FRAME,
    crate::roller::WHEEL,
    "create:block/cuckoo_clock/hour_hand",
    "create:block/cuckoo_clock/minute_hand",
    "create:block/cuckoo_clock/left_door",
    "create:block/cuckoo_clock/right_door",
    "create:block/cuckoo_clock/pig",
    "create:block/cuckoo_clock/creeper",
    "create:block/mechanical_saw/blade_vertical_active",
    "create:block/mechanical_saw/blade_vertical_reversed",
    "create:block/mechanical_saw/blade_vertical_inactive",
    "create:block/mechanical_saw/blade_horizontal_active",
    "create:block/mechanical_saw/blade_horizontal_reversed",
    "create:block/mechanical_saw/blade_horizontal_inactive",
    "create:block/gantry_carriage/wheels",
    "create:block/piston_extension_pole",
    "create:block/gantry_shaft/block_middle",
    FAN_PROPELLER,
    BELT_PULLEY,
    "create:block/belt/start",
    "create:block/belt/middle",
    "create:block/belt/end",
    "create:block/belt/start_bottom",
    "create:block/belt/middle_bottom",
    "create:block/belt/end_bottom",
    "create:block/belt/diagonal_start",
    "create:block/belt/diagonal_middle",
    "create:block/belt/diagonal_end",
    "create:block/gearbox/block",
    "create:block/hand_crank/handle",
    "create:block/gauge/dial",
    "create:block/gauge/speedometer/head",
    "create:block/gauge/stressometer/head",
    "create:block/large_cogwheel_shaftless",
    "create:block/cogwheel_shaft",
    "create:block/rotation_speed_controller/bracket",
    "create:block/mechanical_pump/cog",
    "create:block/spout/top",
    "create:block/spout/middle",
    "create:block/spout/bottom",
    "create:block/mechanical_press/head",
    "create:block/water_wheel/wheel",
    "create:block/large_water_wheel/block",
    "create:block/large_water_wheel/block_extension",
    "create:block/encased_fan/block",
    "aeronautics:block/wooden_propeller/propeller",
    "aeronautics:block/wooden_propeller/propeller_reversed",
    "aeronautics:block/andesite_propeller/propeller",
    "aeronautics:block/andesite_propeller/propeller_reversed",
    LEVER_MODEL,
    BEARING_TOP,
    BEARING_TOP_WOODEN,
    crate::createui::SAIL_MODEL,
    crate::createui::SAIL_FRAME_MODEL,
    "create:block/shaft",
    "create:block/cogwheel",
    "create:block/large_cogwheel",
    "create:block/crushing_wheel/block",
    "create:block/flywheel/block",
    "create:block/creative_motor/block",
    "create:block/creative_motor/block_vertical",
    "aeronautics:block/wooden_propeller/block",
    "aeronautics:block/andesite_propeller/block",
];

// ───────────────────────── физический сборщик ─────────────────────────

pub const ASSEMBLER: &str = "simulated:physics_assembler";
pub const LEVER_MODEL: &str = "simulated:block/physics_assembler/lever";
/// Ось ручки — через низ рычага, поперёк щёк сборщика (ось X модели).
pub const LEVER_PIVOT: [f32; 3] = [0.5, 0.4375, 0.5];
/// Поворот ручки сборщика (градусы x, y, как в блокстейте): `PhysicsAssemblerRenderer.transform`.
pub fn lever_turns(face: &str, facing: &str) -> (i32, i32) {
    let y = match facing {
        "north" => 180,
        "east" => 270,
        "west" => 90,
        _ => 0,
    };
    match face {
        "wall" => (270, y),
        "ceiling" => (180, y),
        _ => (0, y),
    }
}

// ───────────────────────── модели блоков ─────────────────────────

/// Модели блока в состоянии `n`: (модель, поворот x и y блокстейта). Первая — неподвижный
/// корпус (или весь блок), остальные — его вращающиеся детали в покое.
pub fn models(n: &Node) -> Vec<(&'static str, (i32, i32))> {
    let axis_turns = match n.axis {
        0 => (90, 90),
        2 => (90, 180),
        _ => (0, 0),
    };
    match n.kind {
        Kind::Shaft => vec![("create:block/shaft", axis_turns)],
        Kind::Cog => vec![("create:block/cogwheel", axis_turns)],
        Kind::LargeCog => vec![("create:block/large_cogwheel", axis_turns)],
        Kind::Motor => {
            let body = match (n.axis, n.dir) {
                (1, 1) => ("create:block/creative_motor/block_vertical", (0, 0)),
                (1, _) => ("create:block/creative_motor/block_vertical", (180, 0)),
                _ => ("create:block/creative_motor/block", facing_turns_south(n.axis, n.dir)),
            };
            vec![body, ("create:block/shaft_half", facing_turns_south(n.axis, n.dir))]
        }
        Kind::Propeller { andesite } => {
            let t = facing_turns_up(n.axis, n.dir);
            let (body, blades) = match (andesite, n.reversed) {
                (false, false) => ("aeronautics:block/wooden_propeller/block", "aeronautics:block/wooden_propeller/propeller"),
                (false, true) => ("aeronautics:block/wooden_propeller/block", "aeronautics:block/wooden_propeller/propeller_reversed"),
                (true, false) => ("aeronautics:block/andesite_propeller/block", "aeronautics:block/andesite_propeller/propeller"),
                (true, true) => ("aeronautics:block/andesite_propeller/block", "aeronautics:block/andesite_propeller/propeller_reversed"),
            };
            vec![(body, t), (blades, t)]
        }
        Kind::Gearbox => vec![("create:block/gearbox/block", axis_turns)],
        Kind::Fan => vec![("create:block/encased_fan/block", facing_turns_up(n.axis, n.dir))],
        Kind::Belt(_) | Kind::Crank | Kind::Chain { .. } | Kind::WaterWheel { .. } | Kind::Press | Kind::Split(_) | Kind::Turntable | Kind::Gauge { .. } | Kind::Bearing { .. } | Kind::Clock | Kind::Piston { .. } | Kind::Pulley | Kind::GantryShaft | Kind::Gantry { .. } | Kind::Elevator { .. } | Kind::Hose { .. } | Kind::Drill | Kind::Saw { .. } | Kind::Deployer { .. } | Kind::Harvester | Kind::Roller | Kind::Plough | Kind::Cuckoo | Kind::Mixer | Kind::Millstone | Kind::CrushingWheel | Kind::Arm | Kind::Ejector { .. } | Kind::EncasedCog { .. } | Kind::SpeedController | Kind::Flywheel | Kind::Pump { .. } | Kind::Board { .. } | Kind::Crafter { .. } | Kind::Winch { .. } | Kind::WheelMount { .. } | Kind::ChainConveyor | Kind::Backtank { .. } | Kind::Addon(_) => Vec::new(),
    }
}

/// Поворот блокстейта (x, y) матрицей 3×3 по строкам: сначала x, потом y, оба по часовой
/// стрелке, если смотреть с положительного конца оси (как в блокстейтах).
/// Поворот шестерён каретки в клетке (`GantryCarriageRenderer.renderSafe`: Y по
/// `horizontalAngle(facing)`, X по вертикали facing, Y на 90° по `AXIS_ALONG_FIRST_COORDINATE`).
pub fn gantry_wheels_orient(facing: u8, along: bool) -> [[f32; 3]; 3] {
    let f = FACINGS[facing as usize];
    let h = match f {
        "north" => 180,
        "west" => -90,
        "east" => 90,
        _ => 0,
    };
    let x = match f {
        "up" => 0,
        "down" => 180,
        _ => 90,
    };
    let fa = facing_axis(f).map_or(1, |(a, _)| a);
    let y2 = if along ^ (fa == 0) { 0 } else { 90 };
    mat_mul(mat_mul(turn_matrix(0, -h), turn_matrix(-x, 0)), turn_matrix(0, -y2))
}

pub fn turn_matrix(x: i32, y: i32) -> [[f32; 3]; 3] {
    let (sx, cx) = (-(x as f32)).to_radians().sin_cos();
    let (sy, cy) = (-(y as f32)).to_radians().sin_cos();
    let rx = [[1.0, 0.0, 0.0], [0.0, cx, -sx], [0.0, sx, cx]];
    let ry = [[cy, 0.0, sy], [0.0, 1.0, 0.0], [-sy, 0.0, cy]];
    let mut m = [[0.0f32; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            m[i][j] = (0..3).map(|k| ry[i][k] * rx[k][j]).sum();
        }
    }
    m
}

/// Строка состояния блока узла `n` (для установки): `create:shaft[axis=x]`.
pub fn state_string(n: &Node) -> String {
    let axes = ["x", "y", "z"];
    let facing = |axis: usize, dir: i32| match (axis, dir > 0) {
        (0, true) => "east",
        (0, false) => "west",
        (1, true) => "up",
        (1, false) => "down",
        (_, true) => "south",
        (_, false) => "north",
    };
    match n.kind {
        // Запись состояния знает только сам аддон.
        Kind::Addon(_) => String::new(),
        Kind::Shaft => format!("create:shaft[axis={}]", axes[n.axis]),
        Kind::Cog => format!("create:cogwheel[axis={}]", axes[n.axis]),
        Kind::LargeCog => format!("create:large_cogwheel[axis={}]", axes[n.axis]),
        Kind::Motor => format!("create:creative_motor[facing={},rpm={}]", facing(n.axis, n.dir), rpm_name(n.rpm)),
        Kind::Propeller { andesite } => format!(
            "aeronautics:{}_propeller[facing={},reversed={}]",
            if andesite { "andesite" } else { "wooden" },
            facing(n.axis, n.dir),
            n.reversed
        ),
        Kind::Gearbox => format!("create:gearbox[axis={}]", axes[n.axis]),
        Kind::Fan => format!("create:encased_fan[facing={}]", facing(n.axis, n.dir)),
        Kind::Belt(b) => b.state_string(),
        Kind::Crank => format!("create:hand_crank[facing={},waterlogged=false]", facing(n.axis, n.dir)),
        Kind::Chain { gearshift, part, first } => {
            let part = CHAIN_PARTS.iter().find(|p| p.1 == part).map_or("none", |p| p.0);
            if gearshift {
                format!("create:adjustable_chain_gearshift[axis={},axis_along_first={first},part={part},powered=false]", axes[n.axis])
            } else {
                format!("create:encased_chain_drive[axis={},axis_along_first={first},part={part}]", axes[n.axis])
            }
        }
        Kind::WaterWheel { large: false } => format!("create:water_wheel[facing={}]", facing(n.axis, n.dir)),
        Kind::WaterWheel { large: true } => format!("create:large_water_wheel[axis={},extension=false]", axes[n.axis]),
        Kind::Press => format!("create:mechanical_press[facing={}]", facing(n.axis, n.dir)),
        Kind::Bearing { windmill } => format!("create:{}_bearing[facing={}]", if windmill { "windmill" } else { "mechanical" }, facing(n.axis, n.dir)),
        Kind::Clock => format!("create:clockwork_bearing[facing={}]", facing(n.axis, n.dir)),
        Kind::Piston { sticky, facing: f } => format!(
            "create:{}mechanical_piston[axis_along_first={},facing={},state=retracted]",
            if sticky { "sticky_" } else { "" },
            n.reversed,
            FACINGS[f as usize]
        ),
        Kind::Pulley => format!("create:rope_pulley[axis={}]", axes[n.axis]),
        Kind::Elevator { facing: f } => format!("create:elevator_pulley[facing={}]", FACINGS[f as usize]),
        Kind::Hose { facing: f } => format!("{}[facing={}]", crate::fluids::HOSE, FACINGS[f as usize]),
        Kind::Drill => format!("create:mechanical_drill[facing={},waterlogged=false]", facing(n.axis, n.dir)),
        Kind::Roller => format!("create:mechanical_roller[facing={},waterlogged=false]", facing(n.axis, n.dir)),
        Kind::Harvester => format!("create:mechanical_harvester[facing={},waterlogged=false]", facing(n.axis, n.dir)),
        Kind::Plough => format!("create:mechanical_plough[facing={},waterlogged=false]", facing(n.axis, n.dir)),
        Kind::Cuckoo => format!("create:cuckoo_clock[facing={}]", facing(n.axis, n.dir)),
        Kind::Mixer => "create:mechanical_mixer".to_owned(),
        Kind::Millstone => "create:millstone".to_owned(),
        Kind::Backtank { netherite, facing } => format!(
            "{}[facing={},waterlogged=false]",
            if netherite { crate::backtank::NETHERITE } else { crate::backtank::COPPER },
            FACINGS[facing as usize]
        ),
        Kind::CrushingWheel => format!("create:crushing_wheel[axis={}]", ["x", "y", "z"][n.axis]),
        Kind::Arm => "create:mechanical_arm".to_owned(),
        Kind::Ejector { facing } => format!("create:weighted_ejector[facing={},waterlogged=false]", FACINGS[facing as usize]),
        Kind::Deployer { facing: f } => format!("create:deployer[axis_along_first={},facing={}]", n.reversed, FACINGS[f as usize]),
        Kind::Saw { facing: f } => format!("create:mechanical_saw[axis_along_first={},facing={},flipped=false]", n.reversed, FACINGS[f as usize]),
        Kind::GantryShaft => format!("create:gantry_shaft[facing={},part=single,powered={}]", facing(n.axis, n.dir), n.reversed),
        Kind::Gantry { facing: f } => format!("create:gantry_carriage[axis_along_first={},facing={}]", n.reversed, FACINGS[f as usize]),
        Kind::Split(k) => {
            let powered = if n.reversed { "true" } else { "false" };
            match k {
                Split::Encased { casing } => format!("{}_encased_shaft[axis={}]", casing_name(casing), axes[n.axis]),
                Split::Gearshift => format!("create:gearshift[axis={},powered={powered}]", axes[n.axis]),
                Split::Sequenced => format!("create:sequenced_gearshift[axis={},state=0,vertical={}]", if n.axis == 2 { "z" } else { "x" }, n.axis == 1),
                Split::Clutch => format!("create:clutch[axis={},powered={powered}]", axes[n.axis]),
            }
        }
        Kind::Turntable => "create:turntable".to_owned(),
        Kind::Gauge { facing, along, valve: true, .. } => {
            format!("{}[axis_along_first={along},enabled=false,facing={},waterlogged=false]", crate::fluids::VALVE, FACINGS[facing as usize])
        }
        Kind::Gauge { facing, along, stress, .. } => {
            format!("create:{}[axis_along_first={along},facing={}]", if stress { "stressometer" } else { "speedometer" }, FACINGS[facing as usize])
        }
        Kind::EncasedCog { large, casing, top, bottom } => format!(
            "{}_encased_{}cogwheel[axis={},bottom_shaft={bottom},top_shaft={top}]",
            casing_name(casing),
            if large { "large_" } else { "" },
            axes[n.axis]
        ),
        Kind::SpeedController => format!("create:rotation_speed_controller[axis={},rpm={}]", axes[n.axis], rpm_name(n.rpm)),
        Kind::Flywheel => format!("create:flywheel[axis={}]", axes[n.axis]),
        Kind::ChainConveyor => "create:chain_conveyor".to_owned(),
        Kind::Pump { facing } => format!("create:mechanical_pump[facing={},waterlogged=false]", FACINGS[facing as usize]),
        Kind::Crafter { facing } => format!("create:mechanical_crafter[facing={},pointing=up]", FACINGS[facing as usize]),
        Kind::Board { facing } => format!("create:display_board[down=false,facing={},up=false,waterlogged=false]", FACINGS[facing as usize]),
        Kind::WheelMount { facing } => format!("offroad:wheel_mount[facing={}]", FACINGS[facing as usize]),
        Kind::Winch { facing, along } => format!("simulated:rope_winch[axis_along_first={along},facing={}]", FACINGS[facing as usize]),
    }
}

/// Вид блока по его имени (без свойств).
pub fn kind_of(block: &str) -> Option<Kind> {
    Some(match block {
        "create:shaft" => Kind::Shaft,
        "create:cogwheel" => Kind::Cog,
        "create:large_cogwheel" => Kind::LargeCog,
        "create:creative_motor" => Kind::Motor,
        "aeronautics:wooden_propeller" => Kind::Propeller { andesite: false },
        "aeronautics:andesite_propeller" => Kind::Propeller { andesite: true },
        "create:gearbox" => Kind::Gearbox,
        "create:encased_fan" => Kind::Fan,
        _ => return None,
    })
}

// ───────────────────────── подсказка установки ─────────────────────────

/// Что стоит в клетке, по мнению помощника установки.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cell {
    /// Можно ставить (воздух, трава, вода).
    Free,
    /// Кинетический блок.
    Node(Node),
    /// Занято чем-то другим.
    Blocked,
}

fn is_cog(k: Kind) -> bool {
    matches!(k, Kind::Cog | Kind::LargeCog)
}

/// Блок вида `kind` на оси `axis`, чей вал смотрит в сторону `toward` (мотор — своим
/// валом, пропеллер — ступицей).
fn oriented(kind: Kind, axis: usize, toward: i32) -> Node {
    let dir = match kind {
        Kind::Motor => toward,
        Kind::Propeller { .. } => -toward,
        _ => 0,
    };
    Node { kind, axis, dir, reversed: false, rpm: 16 }
}

/// Подсказка установки, как у Create: игрок держит блок вида `held` и смотрит на
/// кинетический блок `target` в `at`, попав лучом в точку `hit` (мировые координаты).
/// Ответ — куда и в каком положении поставить блок, чтобы он сцепился с целью: вал
/// продолжает линию валов до первой свободной клетки, шестерня встаёт рядом с шестернёй
/// «зуб в паз», мотор и пропеллер — на конец вала, смотря как надо. Шестерня к шестерне —
/// как в Create, по взгляду: смотришь в плоскую грань колеса (`face` вдоль его оси) —
/// новая встаёт на той же оси, сцепившись валами; в бок — рядом, зубьями. None — некуда.
pub fn place_helper(held: Kind, at: IVec3, target: &Node, hit: [f64; 3], face: [i32; 3], cell: impl Fn(IVec3) -> Cell) -> Option<(IVec3, Node)> {
    // Подсказка Create есть только у валов, шестерён и того, что ставится на вал; помпа —
    // малая шестерня без вала (`PumpBlock implements ICogWheel`): к ней — только зубьями.
    let helped = |k: Kind| matches!(k, Kind::Shaft | Kind::Cog | Kind::LargeCog | Kind::Motor | Kind::Propeller { .. });
    let pump = matches!(target.kind, Kind::Pump { .. });
    // Блок с наружной шестернёй ведёт себя так же.
    let outer = outer_node(target).filter(|n| small_cog(n.kind) || large_cog(n.kind));
    let pump = pump || outer.is_some();
    let target = outer.as_ref().unwrap_or(target);
    if !helped(held) || !(helped(target.kind) || pump) {
        return None;
    }
    let center = at.as_dvec3() + 0.5;
    let hit = rapier3d_f64::glamx::DVec3::from_array(hit);
    let mut best: Option<(f64, IVec3, Node)> = None;
    let mut offer = |score: f64, q: IVec3, n: Node| {
        if best.as_ref().is_none_or(|b| score < b.0) {
            best = Some((score, q, n));
        }
    };
    // По оси: на конец линии валов (или на сам вал шестерни, мотора, пропеллера).
    let on_axle_face = face[target.axis] != 0;
    let radial = is_cog(held) && (pump || is_cog(target.kind) && !on_axle_face);
    if !radial {
        let a = unit(target.axis);
        for sign in [1, -1] {
            let d = a * sign;
            if !port(target, d) {
                continue;
            }
            let (mut prev, mut prev_node, mut q) = (at, *target, at + d);
            let mut steps = 0;
            // Вал по валу — до конца линии.
            while target.kind == Kind::Shaft && steps < 32 {
                match cell(q) {
                    Cell::Node(n) if n.kind == Kind::Shaft && n.axis == target.axis => {
                        prev = q;
                        prev_node = n;
                        q += d;
                        steps += 1;
                    }
                    _ => break,
                }
            }
            if cell(q) != Cell::Free {
                continue;
            }
            let b = oriented(held, target.axis, -sign);
            if link(prev, &prev_node, q, &b).is_none() {
                continue;
            }
            let face = center + d.as_dvec3() * 0.5;
            offer(face.distance(hit), q, b);
        }
    }
    // Шестерня к шестерне: рядом в плоскости колеса (большие — по диагонали и поперёк).
    if radial {
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let d = IVec3::new(dx, dy, dz);
                    // Вдоль оси шестерни — не зацепление, а вал к валу.
                    if d == IVec3::ZERO || d.abs() == unit(target.axis) {
                        continue;
                    }
                    let q = at + d;
                    if cell(q) != Cell::Free {
                        continue;
                    }
                    for axis in 0..3 {
                        let b = Node { kind: held, axis, dir: 0, reversed: false, rpm: 0 };
                        if link(at, target, q, &b).is_some() {
                            offer((q.as_dvec3() + 0.5).distance(hit), q, b);
                        }
                    }
                }
            }
        }
    }
    best.map(|(_, q, n)| (q, n))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(s: &str) -> Node {
        parse(s).unwrap()
    }

    #[test]
    fn states_parse() {
        let m = n("create:creative_motor[facing=west,rpm=n32]");
        assert_eq!((m.kind, m.axis, m.dir, m.rpm), (Kind::Motor, 0, -1, -32));
        assert_eq!(n("create:shaft[axis=z,waterlogged=false]").axis, 2);
        let p = n("aeronautics:wooden_propeller[facing=down,reversed=true]");
        assert_eq!((p.axis, p.dir, p.reversed), (1, -1, true));
        assert!(parse("minecraft:stone").is_none());
    }

    #[test]
    fn a_motor_turns_a_line_of_shafts_and_cogs() {
        let mut nodes = HashMap::new();
        // Мотор на востоке смотрит на запад, дальше валы по X до шестерни.
        nodes.insert(IVec3::new(3, 0, 0), n("create:creative_motor[facing=west,rpm=p16]"));
        nodes.insert(IVec3::new(2, 0, 0), n("create:shaft[axis=x]"));
        nodes.insert(IVec3::new(1, 0, 0), n("create:shaft[axis=x]"));
        nodes.insert(IVec3::new(0, 0, 0), n("create:cogwheel[axis=x]"));
        // Соседняя шестерня в плоскости колеса — в обратную сторону.
        nodes.insert(IVec3::new(0, 1, 0), n("create:cogwheel[axis=x]"));
        // Большая по диагонали от малой — вдвое медленнее.
        nodes.insert(IVec3::new(0, 2, 1), n("create:large_cogwheel[axis=x]"));
        // Вал поперёк — не связан.
        nodes.insert(IVec3::new(0, 0, 1), n("create:shaft[axis=y]"));
        let s = solve(&nodes);
        assert_eq!(s[&IVec3::new(2, 0, 0)], -16.0);
        assert_eq!(s[&IVec3::new(0, 0, 0)], -16.0);
        assert_eq!(s[&IVec3::new(0, 1, 0)], 16.0);
        assert_eq!(s[&IVec3::new(0, 2, 1)], -8.0);
        assert!(!s.contains_key(&IVec3::new(0, 0, 1)));
    }

    #[test]
    fn faster_motor_leads_and_slower_adds_capacity() {
        let nodes = HashMap::from([
            (IVec3::ZERO, n("create:creative_motor[facing=east,rpm=p16]")),
            (IVec3::X, n("create:shaft[axis=x]")),
            (IVec3::X * 2, n("create:creative_motor[facing=west,rpm=n32]")),
        ]);
        let (speeds, nets, broken) = solve_breaking(&nodes, &HashMap::new(), &HashMap::new(), &HashMap::new());
        assert!(broken.is_empty());
        assert_eq!(speeds.len(), 3);
        assert!(speeds.values().all(|s| *s == 32.0));
        assert_eq!(nets.len(), 1);
        assert_eq!(nets[0].stress.capacity, 16384.0 * 48.0);
    }

    #[test]
    fn slower_source_catches_up_through_cogs() {
        // 16 об/мин через большую шестерню дают 32 — больше, чем 24 у второго мотора.
        let nodes = HashMap::from([
            (IVec3::ZERO, n("create:creative_motor[facing=east,rpm=p16]")),
            (IVec3::X, n("create:large_cogwheel[axis=x]")),
            (IVec3::new(1, 1, 1), n("create:cogwheel[axis=x]")),
            (IVec3::new(2, 1, 1), n("create:creative_motor[facing=west,rpm=p24]")),
        ]);
        let (speeds, _, broken) = solve_breaking(&nodes, &HashMap::new(), &HashMap::new(), &HashMap::new());
        assert!(broken.is_empty());
        assert_eq!(speeds[&IVec3::ZERO], 16.0);
        assert_eq!(speeds[&IVec3::new(2, 1, 1)], -32.0);
    }

    #[test]
    fn opposite_motor_breaks_the_added_block() {
        let (a, b, c) = (IVec3::ZERO, IVec3::X, IVec3::X * 2);
        let nodes = HashMap::from([
            (a, n("create:creative_motor[facing=east,rpm=p16]")),
            (b, n("create:shaft[axis=x]")),
            (c, n("create:creative_motor[facing=west,rpm=p32]")),
        ]);
        // Последним поставлен `added`: ломается он, остальное крутится.
        for added in [a, b, c] {
            let mut known = nodes.clone();
            known.remove(&added);
            let (speeds, _, broken) = solve_breaking(&nodes, &HashMap::new(), &HashMap::new(), &known);
            assert_eq!(broken, vec![added]);
            assert_eq!(speeds.len(), 2);
        }
        // Согласованная сеть не ломается и в следующих тиках.
        let mut same = nodes.clone();
        same.insert(c, n("create:creative_motor[facing=west,rpm=n16]"));
        assert!(solve_breaking(&same, &HashMap::new(), &HashMap::new(), &same).2.is_empty());
        assert_eq!(solve(&same).len(), 3);
    }

    #[test]
    fn too_fast_breaks_the_driving_block() {
        let big = IVec3::X;
        let nodes = HashMap::from([
            (IVec3::ZERO, n("create:creative_motor[facing=east,rpm=p256]")),
            (big, n("create:large_cogwheel[axis=x]")),
            (IVec3::new(1, 1, 1), n("create:cogwheel[axis=x]")),
        ]);
        let mut known = nodes.clone();
        known.remove(&IVec3::new(1, 1, 1));
        let broken = solve_breaking(&nodes, &HashMap::new(), &HashMap::new(), &known).2;
        assert_eq!(broken, vec![IVec3::new(1, 1, 1)]);
        known.remove(&big);
        known.insert(IVec3::new(1, 1, 1), nodes[&IVec3::new(1, 1, 1)]);
        assert_eq!(solve_breaking(&nodes, &HashMap::new(), &HashMap::new(), &known).2, vec![big]);
    }

    /// Случайные сети, собранные по блоку за тик: ломается только добавленный блок или его
    /// соседи по сети в тот же тик, а в следующих тиках сеть стоит на месте.
    #[test]
    fn settled_networks_never_break_by_themselves() {
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        let mut rand = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 20) as usize % n
        };
        let kinds = [
            "create:shaft[axis=x]", "create:shaft[axis=y]", "create:shaft[axis=z]",
            "create:cogwheel[axis=x]", "create:cogwheel[axis=y]", "create:cogwheel[axis=z]",
            "create:large_cogwheel[axis=x]", "create:large_cogwheel[axis=y]", "create:large_cogwheel[axis=z]",
            "create:gearshift[axis=x,powered=true]", "create:gearshift[axis=y,powered=false]", "create:clutch[axis=x,powered=true]",
            "create:clutch[axis=z,powered=false]", "create:gearbox[axis=x]", "create:gearbox[axis=y]",
            "create:rotation_speed_controller[axis=x]",
            "create:creative_motor[facing=east,rpm=p16]", "create:creative_motor[facing=west,rpm=n32]",
            "create:creative_motor[facing=up,rpm=p64]", "create:creative_motor[facing=south,rpm=n24]",
        ];
        let (none, engines) = (HashMap::new(), HashMap::new());
        let mut broke = 0;
        for _ in 0..300 {
            let mut world: HashMap<IVec3, Node> = HashMap::new();
            let mut known = HashMap::new();
            for _ in 0..60 {
                let p = IVec3::new(rand(4) as i32, rand(4) as i32, rand(4) as i32);
                if rand(6) == 0 {
                    world.remove(&p);
                } else if let Some(node) = parse(kinds[rand(kinds.len())]) {
                    world.insert(p, node);
                }
                let (speeds, nets, broken) = solve_breaking(&world, &none, &engines, &known);
                broke += broken.len();
                for b in broken {
                    world.remove(&b);
                }
                assert!(speeds.values().all(|s| s.abs() <= max_rpm()));
                known = world.clone();
                let (again, same, broken) = solve_breaking(&world, &none, &engines, &known);
                assert!(broken.is_empty(), "{broken:?} в {world:?}");
                assert_eq!(nets.len(), same.len());
                assert_eq!(speeds.len(), again.len());
                for (p, s) in &speeds {
                    assert!((s - again[p]).abs() <= s.abs() * 1e-3, "{p}: {s} → {}", again[p]);
                }
            }
        }
        assert!(broke > 0);
    }

    #[test]
    fn large_cogs_turn_the_corner() {
        let a = n("create:large_cogwheel[axis=x]");
        let b = n("create:large_cogwheel[axis=y]");
        assert_eq!(link(IVec3::ZERO, &a, IVec3::new(1, 1, 0), &b), Some(1.0));
        assert_eq!(link(IVec3::ZERO, &a, IVec3::new(-1, 1, 0), &b), Some(-1.0));
        assert_eq!(link(IVec3::ZERO, &a, IVec3::new(1, 1, 1), &b), None);
    }

    #[test]
    fn propellers_push_against_their_airflow() {
        let p = n("aeronautics:wooden_propeller[facing=up,reversed=false]");
        assert_eq!((thrust(&p, 100.0, 0.0), thrust(&p, -100.0, 0.0)), (-100.0, 100.0));
        for block in ["wooden", "andesite"] {
            assert_eq!(thrust(&n(&format!("aeronautics:{block}_propeller[facing=up,reversed=true]")), 100.0, 0.0), 100.0);
        }
        // Летит так же быстро, как гонит воздух, — тяги нет.
        // The settings are floats.
        assert!(thrust(&p, 100.0, -10.0).abs() < 1e-4);
        assert!((thrust(&p, 100.0, -5.0) + 50.0).abs() < 1e-4);
    }

    #[test]
    fn shaft_on_shaft_extends_the_line() {
        let shaft = n("create:shaft[axis=x]");
        let world = |q: IVec3| match q.x {
            0..=2 if q.y == 0 && q.z == 0 => Cell::Node(shaft),
            _ => Cell::Free,
        };
        // Попали в восточный торец вала в x = 0: продолжение — за последним валом линии.
        let (q, b) = place_helper(Kind::Shaft, IVec3::ZERO, &shaft, [0.95, 0.5, 0.5], [1, 0, 0], world).unwrap();
        assert_eq!((q, b.axis), (IVec3::new(3, 0, 0), 0));
        // В западный — с другой стороны.
        let (q, _) = place_helper(Kind::Shaft, IVec3::ZERO, &shaft, [0.05, 0.5, 0.5], [-1, 0, 0], world).unwrap();
        assert_eq!(q, IVec3::new(-1, 0, 0));
    }

    #[test]
    fn cogs_mesh_and_motors_face_the_shaft() {
        let cog = n("create:cogwheel[axis=y]");
        let free = |_: IVec3| Cell::Free;
        // Шестерня к шестерне в бок колеса — рядом, зубьями.
        let (q, b) = place_helper(Kind::Cog, IVec3::ZERO, &cog, [1.0, 0.5, 0.6], [1, 0, 0], free).unwrap();
        assert_eq!((q, b.kind, b.axis), (IVec3::new(1, 0, 0), Kind::Cog, 1));
        // В плоскую грань — на той же оси, валами.
        let (q, b) = place_helper(Kind::Cog, IVec3::ZERO, &cog, [0.9, 1.0, 0.5], [0, 1, 0], free).unwrap();
        assert_eq!((q, b.axis), (IVec3::new(0, 1, 0), 1));
        // Большая к малой — по диагонали, ось та же.
        let (q, b) = place_helper(Kind::LargeCog, IVec3::ZERO, &cog, [0.95, 0.6, 1.0], [0, 0, 1], free).unwrap();
        assert_eq!((q, b.axis), (IVec3::new(1, 0, 1), 1));
        assert!(link(IVec3::ZERO, &cog, q, &b).is_some());
        // Большая к большой — поперёк.
        let large = n("create:large_cogwheel[axis=y]");
        let (q, b) = place_helper(Kind::LargeCog, IVec3::ZERO, &large, [1.0, 0.95, 0.5], [1, 0, 0], free).unwrap();
        assert_ne!(b.axis, 1);
        assert!(link(IVec3::ZERO, &large, q, &b).is_some());
        // Мотор на конец вала смотрит валом на него.
        let shaft = n("create:shaft[axis=z]");
        let (q, m) = place_helper(Kind::Motor, IVec3::ZERO, &shaft, [0.5, 0.5, 0.95], [0, 0, 1], free).unwrap();
        assert_eq!((q, m.axis, m.dir), (IVec3::new(0, 0, 1), 2, -1));
        assert!(state_string(&m).starts_with("create:creative_motor[facing=north"));
        // Пропеллер — ступицей к валу.
        let (q, p) = place_helper(Kind::Propeller { andesite: false }, IVec3::ZERO, &shaft, [0.5, 0.5, 0.05], [0, 0, -1], free).unwrap();
        assert_eq!((q, p.dir), (IVec3::new(0, 0, -1), -1));
        assert!(link(IVec3::ZERO, &shaft, q, &p).is_some());
        // Занято — некуда.
        assert!(place_helper(Kind::Shaft, IVec3::ZERO, &shaft, [0.5, 0.5, 0.95], [0, 0, 1], |_| Cell::Blocked).is_none());
        // Помпа: шестерня — рядом зубьями, даже глядя в торец; вал к помпе не подсказывается.
        let pump = parse("create:mechanical_pump[facing=north,waterlogged=false]").unwrap();
        let (q, b) = place_helper(Kind::Cog, IVec3::ZERO, &pump, [0.5, 0.95, 0.0], [0, 0, -1], free).unwrap();
        assert!(link(IVec3::ZERO, &pump, q, &b).is_some() && q.z == 0, "{q:?}");
        assert!(place_helper(Kind::Shaft, IVec3::ZERO, &pump, [0.5, 0.5, 0.0], [0, 0, -1], free).is_none());
    }

    #[test]
    fn hose_connects_opposite_shaft_and_pipe_on_each_side() {
        for shaft in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
            let place = |motor, pipe| crate::hose::placement(IVec3::X, &|d| d == motor, &|d| d == pipe);
            let state = place(shaft, IVec3::ZERO);
            assert_eq!(state, place(IVec3::ZERO, -shaft));
            assert_eq!(state, place(shaft, shaft));
            let node = n(&state);
            assert_eq!(state_string(&node), state);
            assert_eq!(impact(node.kind), 4.0);
            for side in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z, IVec3::Y, IVec3::NEG_Y] {
                assert_eq!(port(&node, side), side == shaft);
                assert_eq!(crate::fluids::attaches(&state, side), side == shaft);
            }
        }
    }

    #[test]
    fn blockstate_turns_match_the_game() {
        let apply = |m: [[f32; 3]; 3], v: [f32; 3]| -> [i32; 3] {
            let r: Vec<i32> = (0..3).map(|i| (0..3).map(|k| m[i][k] * v[k]).sum::<f32>().round() as i32).collect();
            [r[0], r[1], r[2]]
        };
        // x = 90: верх смотрит на север (−Z); y = 90: север — на восток (+X).
        assert_eq!(apply(turn_matrix(90, 0), [0.0, 1.0, 0.0]), [0, 0, -1]);
        assert_eq!(apply(turn_matrix(0, 90), [0.0, 0.0, -1.0]), [1, 0, 0]);
        // Вал по X — модель «вверх», повёрнутая (90, 90).
        assert_eq!(apply(turn_matrix(90, 90), [0.0, 1.0, 0.0]).map(i32::abs), [1, 0, 0]);
        assert_eq!(phase(Kind::Shaft, 0, IVec3::new(5, 2, 4)), phase(Kind::Cog, 0, IVec3::new(6, 2, 4)));
    }
}

#[cfg(test)]
mod speed_controller_tests {
    use super::*;

    fn n(s: &str) -> Node {
        parse(s).unwrap()
    }

    #[test]
    fn cogwheel_above_drives_the_controller_shaft() {
        let c = IVec3::ZERO;
        // Большая шестерня над регулятором (ось поперёк) с мотором на её валу.
        let nodes = HashMap::from([
            (c, n("create:rotation_speed_controller[axis=x,rpm=p64]")),
            (c + IVec3::X, n("create:shaft[axis=x]")),
            (c + IVec3::Y, n("create:large_cogwheel[axis=z]")),
            (c + IVec3::new(0, 1, 1), n("create:creative_motor[facing=north,rpm=p16]")),
        ]);
        let v = solve(&nodes);
        assert_eq!(v[&(c + IVec3::Y)].abs(), 16.0);
        assert_eq!((v[&c], v[&(c + IVec3::X)]), (64.0, 64.0));
    }

    #[test]
    fn controller_shaft_drives_the_cogwheel() {
        let c = IVec3::ZERO;
        let nodes = HashMap::from([
            (c, n("create:rotation_speed_controller[axis=x,rpm=n32]")),
            (c + IVec3::X, n("create:creative_motor[facing=west,rpm=p16]")),
            (c + IVec3::Y, n("create:large_cogwheel[axis=z]")),
            (c + IVec3::new(0, 1, 1), n("create:shaft[axis=z]")),
        ]);
        let v = solve(&nodes);
        assert_eq!(v[&c].abs(), 16.0);
        assert_eq!((v[&(c + IVec3::Y)], v[&(c + IVec3::new(0, 1, 1))]), (-32.0, -32.0));
    }
}
