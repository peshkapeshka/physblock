//! Окошко значения на гранях блока: режим со значком или число (`ScrollValueBehaviour`).
//!
//! Значение хранится в свойстве состояния блока; доска настроек, прокрутка и проверка на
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
