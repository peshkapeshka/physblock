//! Окошко значения на гранях блока: режим со значком или число (`ScrollValueBehaviour`).
//!
//! Режимы хранятся в свойстве состояния блока, числа с большим размахом ([`Amount`]) — в
//! данных блок-сущности; доска настроек, прокрутка и проверка на
//! сервере — те же, что у блоков Create.

use super::Table;
use crate::bearing::ModeSet;

static BLOCKS: Table<ModeSet> = Table::new();
static SHIFTS: Table<f64> = Table::new();

/// Что выбирается в окошке.
pub struct Modes {
    title: String,
    property: String,
    values: Vec<(String, String)>,
    icons: Vec<[u8; 2]>,
    shift: f64,
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

impl Modes {
    /// Режимы со значками: свойство `property` блока, `title` — ключ перевода подписи.
    pub fn icons(property: &str, title: &str) -> Modes {
        Modes { title: title.to_owned(), property: property.to_owned(), values: Vec::new(), icons: Vec::new(), shift: 0.0 }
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
        Modes { title: title.to_owned(), property: property.to_owned(), values, icons: Vec::new(), shift: 0.0 }
    }

    /// Сдвинуть окошко от середины грани к лицу блока (`facing`) на столько пикселей; меньше нуля —
    /// назад. Верх значка тогда тоже смотрит к лицу.
    pub fn towards_front(mut self, pixels: f64) -> Modes {
        self.shift = pixels / 16.0;
        self
    }

    /// Показать окошко на боковых гранях блока (не на концах вала и не на лице).
    pub fn register(self, block: &str) {
        if self.values.is_empty() {
            return;
        }
        if self.shift != 0.0 {
            SHIFTS.set(block, self.shift);
        }
        let values: Vec<(&'static str, &'static str)> = self.values.into_iter().map(|(a, b)| (leak(a), leak(b))).collect();
        BLOCKS.set(block, ModeSet { title: leak(self.title), prop: leak(self.property), values: values.leak(), icons: self.icons.leak() });
    }
}

/// Сдвиг окошка блока вдоль `facing`, в блоках.
pub(crate) fn shift(block: &str) -> Option<f64> {
    SHIFTS.get(block).copied()
}

pub(crate) fn set(block: &str) -> Option<&'static ModeSet> {
    BLOCKS.get(block)
}

/// Нарисовать окошко, если блок рисует аддон, а не `KineticBlock`: звать в
/// `block_entity_submit`.
pub fn render(draw: &mut dyn mod_api::BlockEntityDrawContext, pos: [i32; 3]) {
    crate::createui::submit_box(draw, rapier3d_f64::glamx::IVec3::from_array(pos));
}

static AMOUNTS: Table<Number> = Table::new();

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
    pub max: Limit,
    /// Одно деление доски; отметки — через десять.
    pub step: i32,
    /// Значение, пока игрок ничего не выбрал.
    pub default: i32,
    /// Имя настройки в буфере обмена (`getClipboardKey`), обычно `"Settings"`.
    pub clipboard: &'static str,
    pub slot: Slot,
}

/// Предел числа: постоянный или из настроек сервера.
#[derive(Clone, Copy)]
pub enum Limit {
    Fixed(i32),
    Set(crate::cfg::Int),
}

impl Amount {
    pub(crate) fn top(&self) -> i32 {
        match self.max {
            Limit::Fixed(v) => v,
            Limit::Set(v) => v.get(),
        }
        .max(self.min)
    }

    pub fn register(self, block: &str) {
        AMOUNTS.set(block, self.into());
    }

    /// То же, но подпись числа — и в окошке, и на доске — пишет `text`: для шкалы, где видно не само число.
    pub fn register_shown(self, block: &str, text: fn(i32) -> String) {
        AMOUNTS.set(block, Number { set: self, time: None, text: Some(text) });
    }

    pub(crate) fn clamp(&self, v: i32) -> i32 {
        if self.above.is_some() && v < 0 { -(-v).clamp(self.min, self.top()) } else { v.clamp(self.min, self.top()) }
    }

    pub(crate) fn key_at(&self, state: &str, face: [i32; 3]) -> &'static str {
        self.side_key.map_or(self.key, |f| f(&super::State::new(state), face))
    }

    /// Ряд и столбец доски для значения и обратно.
    pub(crate) fn cell(&self, v: i32) -> (i32, i32) {
        (i32::from(self.above.is_some() && v >= 0), v.abs() / self.step)
    }

    pub(crate) fn value(&self, (row, column): (i32, i32)) -> i32 {
        let v = (column * self.step).clamp(self.min, self.top());
        if self.above.is_some() && row == 0 { -v } else { v }
    }
}

/// Промежуток времени в тиках с доской «тики, секунды, минуты», как у латунных диодов Create
/// (`BrassDiodeScrollValueBehaviour`). Блоку нужно свойство `facing`: надпись лежит вдоль него.
pub struct Interval {
    /// Ключ `Tag::Int` в данных блока; клиент должен получать его в `block_entity_update_tag`.
    pub key: &'static str,
    pub title: &'static str,
    pub min: i32,
    pub max: i32,
    pub default: i32,
    /// До скольких тиков окошко пишет тики, а не секунды; у Create — 59.
    pub ticks: i32,
    /// Ключ перевода вместо нуля.
    pub zero: Option<fn(&super::State<'_>) -> &'static str>,
    /// Короткий клик по окошку; без него он ничего не делает.
    pub click: Option<Click>,
    /// Копирует ли буфер обмена свойство `inverted`.
    pub inverts: bool,
    /// Середина окошка на верхней грани, в клетке блока.
    pub center: [f64; 3],
}

/// Что делает короткий клик игрока по окошку.
pub type Click = fn(&mut dyn mod_api::ServerHost, mod_api::LevelRef, [i32; 3], mod_api::PlayerRef);

pub(crate) struct Time {
    ticks: i32,
    pub(crate) zero: Option<fn(&super::State<'_>) -> &'static str>,
    pub(crate) click: Option<Click>,
    pub(crate) inverts: bool,
    pub(crate) center: [f64; 3],
    /// Окошко не на верхней грани, а там, где скажет `slot` блока.
    pub(crate) sided: bool,
}

impl Interval {
    /// Окошко в `center` на верхней грани.
    pub fn register(self, block: &str) {
        self.set(block, None);
    }

    /// Окошко на гранях, которые выберет `slot`, как у [`Amount`]; `center` не нужен.
    pub fn register_at(self, block: &str, slot: Slot) {
        self.set(block, Some(slot));
    }

    fn set(self, block: &str, slot: Option<Slot>) {
        let Interval { key, title, min, max, default, ticks, zero, click, inverts, center } = self;
        let set = Amount { key, side_key: None, title, row: "", above: None, format: "%s", min, max: Limit::Fixed(max), step: 1, default, clipboard: "Timings", slot: slot.unwrap_or(|_, _, _| None) };
        AMOUNTS.set(block, Number { set, time: Some(Time { ticks, zero, click, inverts, center, sided: slot.is_some() }), text: None });
    }
}

/// Число в окошке аддона: обычное или промежуток времени.
pub struct Number {
    set: Amount,
    pub(crate) time: Option<Time>,
    /// Подпись вместо самого числа.
    pub(crate) text: Option<fn(i32) -> String>,
}

/// Свои числа у разных граней; None — на этой грани числа нет, может быть режим ([`Modes`]).
pub type Sides = fn(&super::State<'_>, [i32; 3]) -> Option<&'static Number>;

static SIDES: Table<Sides> = Table::new();

pub fn on_sides(block: &str, number: Sides) {
    SIDES.set(block, number);
}

impl From<Amount> for Number {
    fn from(set: Amount) -> Number {
        Number { set, time: None, text: None }
    }
}

impl std::ops::Deref for Number {
    type Target = Amount;

    fn deref(&self) -> &Amount {
        &self.set
    }
}

impl std::fmt::Debug for Number {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.set.fmt(f)
    }
}

impl Number {
    /// Ряд и столбец доски для значения и обратно.
    pub(crate) fn cell(&self, v: i32) -> (i32, i32) {
        if self.time.is_some() { crate::redstone::value_settings(v) } else { self.set.cell(v) }
    }

    pub(crate) fn value(&self, (row, column): (i32, i32)) -> i32 {
        if self.time.is_none() {
            return self.set.value((row, column));
        }
        let ticks = match row {
            0 => column,
            1 => column.max(1) * 20,
            _ => column.max(1) * 60 * 20,
        };
        self.clamp(ticks)
    }

    /// Промежуток, как его пишет окошко на блоке; None — вместо него слово из `zero`.
    pub(crate) fn short(&self, time: &Time, v: i32) -> Option<String> {
        if v == 0 && time.zero.is_some() {
            return None;
        }
        Some(if v <= time.ticks {
            format!("{v}t")
        } else if v < 20 * 60 {
            format!("{}s", v / 20)
        } else {
            format!("{}m", v / 20 / 60)
        })
    }

    /// То же на доске.
    pub(crate) fn chosen(&self, time: &Time, (row, column): (i32, i32)) -> Option<String> {
        match row {
            0 if column == 0 && time.zero.is_some() => None,
            0 => Some(format!("{}t", column.max(self.min))),
            1 => Some(format!("0:{:02}", column.max(1))),
            _ => Some(format!("{}:00", column.max(1))),
        }
    }
}

pub(crate) fn amount(block: &str) -> Option<&'static Number> {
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
        write!(f, "Amount({} {}..={})", self.key, self.min, self.top())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(min: i32, ticks: i32, zero: bool) -> Number {
        let set = Amount { key: "K", side_key: None, title: "", row: "", above: None, format: "%s", min, max: Limit::Fixed(72_000), step: 1, default: 10, clipboard: "Timings", slot: |_, _, _| None };
        let word: fn(&crate::api::State<'_>) -> &'static str = |_| "copy";
        Number { set, time: Some(Time { ticks, zero: zero.then_some(word), click: None, inverts: true, center: [0.5; 3], sided: false }), text: None }
    }

    #[test]
    fn intervals_read_like_the_brass_diodes() {
        let n = number(2, 19, false);
        let t = n.time.as_ref().unwrap();
        assert_eq!([(0, 0), (0, 60), (1, 0), (1, 7), (2, 60)].map(|c| n.value(c)), [2, 60, 20, 140, 72_000]);
        assert_eq!([2, 60, 61, 1201].map(|v| n.cell(v)), [(0, 2), (0, 60), (1, 3), (2, 1)]);
        assert_eq!(n.short(t, 19).as_deref(), Some("19t"));
        assert_eq!(n.short(t, 20).as_deref(), Some("1s"));
        assert_eq!(n.chosen(t, (0, 0)).as_deref(), Some("2t"));
        assert_eq!(n.chosen(t, (1, 5)).as_deref(), Some("0:05"));
    }

    #[test]
    fn zero_becomes_a_word() {
        let n = number(0, 60, true);
        let t = n.time.as_ref().unwrap();
        assert_eq!(n.value((0, 0)), 0);
        assert_eq!(n.value((1, 0)), 20);
        assert_eq!((n.short(t, 0), n.chosen(t, (0, 0))), (None, None));
        assert_eq!(n.short(t, 60).as_deref(), Some("60t"));
        assert_eq!(n.chosen(t, (1, 0)).as_deref(), Some("0:01"));
    }
}
