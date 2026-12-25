//! Окошко значения на гранях блока: режим со значком или число (`ScrollValueBehaviour`).
//!
//! Режимы хранятся в свойстве состояния блока, числа с большим размахом ([`Amount`]) — в
//! данных блок-сущности; доска настроек, прокрутка и проверка на
//! сервере — те же, что у блоков Create.

use super::Table;
use crate::bearing::ModeSet;

static BLOCKS: Table<ModeSet> = Table::new();

/// Что выбирается в окошке.
pub struct Modes {
    title: String,
    property: String,
    values: Vec<(String, String)>,
    icons: Vec<[u8; 2]>,
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

impl Modes {
    /// Режимы со значками: свойство `property` блока, `title` — ключ перевода подписи.
    pub fn icons(property: &str, title: &str) -> Modes {
        Modes { title: title.to_owned(), property: property.to_owned(), values: Vec::new(), icons: Vec::new() }
    }

    /// Ещё режим: значение свойства, ключ перевода и клетка значка (столбец, строка) в
    /// `create:textures/gui/icons.png` — по 16 пикселей.
    pub fn mode(mut self, value: &str, name: &str, icon: [u8; 2]) -> Modes {
        self.values.push((value.to_owned(), name.to_owned()));
        self.icons.push(icon);
        self
    }

    /// Число: значения свойства в порядке возрастания; в окошке видно порядковый номер с 1.
    /// Для `level` от 1 до 8 это и есть само значение.
    pub fn number<T: ToString>(property: &str, title: &str, values: impl IntoIterator<Item = T>) -> Modes {
        let values = values.into_iter().map(|v| (v.to_string(), String::new())).collect();
        Modes { title: title.to_owned(), property: property.to_owned(), values, icons: Vec::new() }
    }

    /// Показать окошко на боковых гранях блока (не на концах вала и не на лице).
    pub fn register(self, block: &str) {
        if self.values.is_empty() {
            return;
        }
        let values: Vec<(&'static str, &'static str)> = self.values.into_iter().map(|(a, b)| (leak(a), leak(b))).collect();
        BLOCKS.set(block, ModeSet { title: leak(self.title), prop: leak(self.property), values: values.leak(), icons: self.icons.leak() });
    }
}

pub(crate) fn set(block: &str) -> Option<&'static ModeSet> {
    BLOCKS.get(block)
}

/// Нарисовать окошко, если блок рисует аддон, а не `KineticBlock`: звать в
/// `block_entity_submit`.
pub fn render(draw: &mut dyn mod_api::BlockEntityDrawContext, pos: [i32; 3]) {
    crate::createui::submit_box(draw, rapier3d_f64::glamx::IVec3::from_array(pos));
}

static AMOUNTS: Table<Amount> = Table::new();

/// Где окошко на грани: `slot(состояние, грань, точка прицела в клетке)` — грань и середина
/// окошка в клетке блока; None — на этой грани его нет.
pub type Slot = fn(&super::State<'_>, [i32; 3], [f64; 3]) -> Option<([i32; 3], [f64; 3])>;

/// Число от `min` до `max` в данных блок-сущности (`ScrollValueBehaviour` со своим шагом).
pub struct Amount {
    /// Ключ `Tag::Int` в данных блока; клиент должен получать его в `block_entity_update_tag`.
    pub key: &'static str,
    /// Свой ключ у разных граней, если чисел у блока несколько; грань — та, что ответил `slot`.
    pub side_key: Option<fn(&super::State<'_>, [i32; 3]) -> &'static str>,
    /// Ключи перевода: подпись, название ряда и вид числа («%s м³»).
    pub title: &'static str,
    pub row: &'static str,
    /// Ещё ряд сверху: выбранное в нём хранится с минусом.
    pub above: Option<&'static str>,
    pub format: &'static str,
    pub min: i32,
    pub max: i32,
    /// Одно деление доски; отметки — через десять.
    pub step: i32,
    /// Значение, пока игрок ничего не выбрал.
    pub default: i32,
    /// Имя настройки в буфере обмена (`getClipboardKey`), обычно `"Settings"`.
    pub clipboard: &'static str,
    pub slot: Slot,
}

impl Amount {
    pub fn register(self, block: &str) {
        AMOUNTS.set(block, self);
    }

    pub(crate) fn clamp(&self, v: i32) -> i32 {
        if self.above.is_some() && v < 0 { -(-v).clamp(self.min, self.max) } else { v.clamp(self.min, self.max) }
    }

    pub(crate) fn key_at(&self, state: &str, face: [i32; 3]) -> &'static str {
        self.side_key.map_or(self.key, |f| f(&super::State::new(state), face))
    }

    /// Ряд и столбец доски для значения и обратно.
    pub(crate) fn cell(&self, v: i32) -> (i32, i32) {
        (i32::from(self.above.is_some() && v >= 0), v.abs() / self.step)
    }

    pub(crate) fn value(&self, (row, column): (i32, i32)) -> i32 {
        let v = (column * self.step).clamp(self.min, self.max);
        if self.above.is_some() && row == 0 { -v } else { v }
    }
}

pub(crate) fn amount(block: &str) -> Option<&'static Amount> {
    AMOUNTS.get(block)
}

pub(crate) fn stored(data: &mod_api::Compound, a: &Amount, key: &str) -> i32 {
    match data.get(&key.into()) {
        Some(mod_api::Tag::Int(v)) => a.clamp(*v),
        _ => a.default,
    }
}

impl std::fmt::Debug for Amount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Amount({} {}..={})", self.key, self.min, self.max)
    }
}
