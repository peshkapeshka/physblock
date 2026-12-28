//! Подшипники аддонов: physblock собирает постройку перед блоком и держит её на шарнире, а
//! скорость, наклон оси и остановку каждый тик решает аддон.
//!
//! Блок с `facing` должен быть описан и как [`super::kinetics::KineticBlock`] (вал сзади).

use super::{State, Table};
use mod_api::ServerHost;
use rapier3d_f64::glamx::{DQuat, IVec3};

/// Точка, вокруг которой наклоняется ось: столько от середины блока вдоль `facing`.
pub const PIVOT: f64 = 0.25;

/// Блок собранной постройки.
#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    /// Клетка относительно первой клетки перед подшипником, как при сборке.
    pub offset: [i32; 3],
    /// Состояние блока.
    pub state: String,
    /// Парус (`create:windmill_sails`, в том числе в панели-подражателе).
    pub sail: bool,
}

/// Один тик собранного подшипника.
pub struct Turning<'a> {
    pub dimension: &'a str,
    pub pos: [i32; 3],
    pub state: State<'a>,
    /// Скорость вала, об/мин вокруг положительного конца оси.
    pub shaft: f64,
    /// Угол постройки вокруг положительного конца оси, градусы от −180 до 180.
    pub angle: f64,
    /// Игрок попросил разобрать. Остаётся `true`, пока постройка не встанет блоками.
    pub stop: bool,
    /// Ответ: насколько повернуть за этот тик, градусы вокруг положительного конца оси.
    pub turn: f64,
    /// Ответ: поворот оси относительно блока, кватернион `[x, y, z, w]` в осях сетки.
    pub tilt: [f64; 4],
    /// Ответ: довернуть до ближайших 90° и поставить блоками.
    pub release: bool,
    /// Ответ: вместе с `release` — сразу поставить блоки так, как они стояли до сборки.
    pub reset: bool,
    /// Ответ: вместе с `release` — встать на ближайшие 90° сразу, как подшипник Create.
    pub at_once: bool,
    pub(crate) body: u64,
    pub(crate) cells: &'a dyn Fn() -> Vec<Cell>,
}

impl Turning<'_> {
    /// Блоки постройки. Обходит её всю: лучше звать раз после сборки.
    pub fn cells(&self) -> Vec<Cell> {
        (self.cells)()
    }
}

type Tick = Box<dyn Fn(&mut Turning<'_>) + Send + Sync>;

pub(crate) struct Def {
    pub min_sails: usize,
    pub tick: Tick,
}

static BLOCKS: Table<Def> = Table::new();
static IDLE: Table<()> = Table::new();

type Test = fn(&[String]) -> Result<(), &'static str>;
static NEEDS: Table<Test> = Table::new();

/// Собрать только постройку, чьи блоки (их состояния) подходят; иначе — ключ перевода с причиной.
pub fn requires(block: &str, test: Test) {
    NEEDS.set(block, test);
}

pub(crate) fn suits(block: &str, states: &[String]) -> Result<(), &'static str> {
    NEEDS.get(block).map_or(Ok(()), |test| test(states))
}

static BY_HAND: Table<()> = Table::new();

/// Собирается только от ПКМ и [`assemble`], не от вращения.
pub fn by_hand(block: &str) {
    BY_HAND.set(block, ());
}

pub(crate) fn only_by_hand(block: &str) -> bool {
    BY_HAND.get(block).is_some()
}

/// Сервер: собрать постройку, если она ещё не собрана.
pub fn assemble(host: &dyn ServerHost, pos: [i32; 3]) {
    crate::bearing::start(host.dimension(), IVec3::from_array(pos));
}

/// Свёрла, пилы, плуги и косилки на постройке этого подшипника не работают.
pub fn idle_actors(block: &str) {
    IDLE.set(block, ());
}

pub(crate) fn idles(block: &str) -> bool {
    IDLE.get(block).is_some()
}

/// Один тик собранного следящего подшипника ([`register_swivel`]).
pub struct Swivel<'a> {
    pub dimension: &'a str,
    pub pos: [i32; 3],
    pub state: State<'a>,
    /// Скорость наружной шестерни, об/мин вокруг положительного конца оси.
    pub cog: f64,
    /// Угол постройки вокруг положительного конца оси, градусы от −180 до 180.
    pub angle: f64,
}

/// Как подшипник держит постройку в этом тике.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grip {
    /// Крутится свободно; `friction` — трение, кпг·м²/с.
    Free { friction: f64 },
    /// Держит угол и доворачивает его на `turn` градусов за тик. Пружина и вязкость — на
    /// единицу момента инерции, 1/с² и 1/с.
    Hold { turn: f64, stiffness: f64, damping: f64 },
}

type Swing = Box<dyn Fn(&Swivel<'_>) -> Grip + Send + Sync>;

pub(crate) struct SwivelDef {
    pub plate: String,
    pub tick: Swing,
}

static SWIVELS: Table<SwivelDef> = Table::new();
static PLATES: Table<()> = Table::new();

/// Следящий подшипник: собирается от наружной шестерни
/// ([`super::kinetics::KineticBlock::outer_cog`] с отношением 0) или ПКМ, держит угол и передаёт
/// вал насквозь — блоку `plate` на постройке, в которую он ставит его сам. Без вращения не
/// разбирается; снесённый отпускает постройку. Блоку нужны свойства `facing` и `assembled`,
/// пластине — `facing`; вал собранного — только сзади, пластины — спереди.
pub fn register_swivel(block: &str, plate: &str, tick: impl Fn(&Swivel<'_>) -> Grip + Send + Sync + 'static) {
    SWIVELS.set(block, SwivelDef { plate: plate.to_owned(), tick: Box::new(tick) });
    PLATES.set(plate, ());
}

pub(crate) fn swivel(block: &str) -> Option<&'static SwivelDef> {
    SWIVELS.get(block)
}

pub(crate) fn is_plate(block: &str) -> bool {
    PLATES.get(block).is_some()
}

/// Сделать блок подшипником. С меньшим числом парусов, чем `min_sails`, он не соберётся.
pub fn register(block: &str, min_sails: usize, tick: impl Fn(&mut Turning<'_>) + Send + Sync + 'static) {
    BLOCKS.set(block, Def { min_sails, tick: Box::new(tick) });
}

pub(crate) fn of(block: &str) -> Option<&'static Def> {
    BLOCKS.get(block)
}

/// Сервер: собрать постройку, а собранную — остановить (ПКМ пустой рукой). У следящего
/// подшипника `pos` может быть и клеткой пластины.
pub fn toggle(host: &dyn ServerHost, pos: [i32; 3], player: u128) {
    crate::bearing::request(host.dimension(), IVec3::from_array(pos), player, false);
}

/// Клиент: собран ли подшипник и как повёрнута его постройка относительно блока —
/// кватернион `[x, y, z, w]` в осях сетки, уже с наклоном оси.
pub fn client_rotation(pos: [i32; 3]) -> Option<[f64; 4]> {
    let (body, cell) = crate::kinetics::client_key(IVec3::from_array(pos));
    let child = crate::kinetics::bearing_child(body, cell)?;
    let parent = if body == 0 { DQuat::IDENTITY } else { crate::client::body_pose(body)?.rotation };
    Some((parent.inverse() * crate::client::body_pose(child)?.rotation).to_array())
}

/// Client bearing plate rotation angle in degrees.
pub fn angle(body: u64, pos: [i32; 3], axis: usize, dir: i32) -> f32 {
    crate::kinetics::bearing_angle(body, IVec3::from_array(pos), axis, dir)
}
