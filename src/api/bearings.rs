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

/// Сделать блок подшипником. С меньшим числом парусов, чем `min_sails`, он не соберётся.
pub fn register(block: &str, min_sails: usize, tick: impl Fn(&mut Turning<'_>) + Send + Sync + 'static) {
    BLOCKS.set(block, Def { min_sails, tick: Box::new(tick) });
}

pub(crate) fn of(block: &str) -> Option<&'static Def> {
    BLOCKS.get(block)
}

/// Сервер: собрать постройку, а собранную — остановить (ПКМ пустой рукой).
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
