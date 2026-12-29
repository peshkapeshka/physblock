//! Чертежи Create: папки, настройки и цена блоков аддона.

use super::{State, Table};

static RULES: Table<Rules> = Table::new();

/// Разрешить папки внутри `schematics`, не глубже `depth`: стол показывает чертежи из них как `папка/имя.nbt`,
/// а перо с черновиком сохраняет туда по имени с `/`. Зовите из `register` — на сервере и у клиента.
pub fn folders(depth: usize) {
    crate::schematic_io::allow_folders(depth);
}

type Cost = Box<dyn Fn(&State<'_>) -> Vec<(String, u32)> + Send + Sync>;

/// Что чертёж хранит из данных блока и сколько предметов берёт за него пушка. Частоты связи, материал копикета и
/// `ScrollValue` хранятся и без этого; содержимое хранить нельзя — пушка раздавала бы его даром.
#[derive(Default)]
pub struct Rules {
    keep: Vec<String>,
    filters: Vec<String>,
    cost: Option<Cost>,
}

impl Rules {
    pub fn new() -> Rules {
        Rules::default()
    }

    /// Настройка блока под этим ключом данных — только не предметы.
    pub fn keep(mut self, key: &str) -> Rules {
        self.keep.push(key.to_owned());
        self
    }

    /// Окошко фильтра под этим ключом. Списочные фильтры — настоящие предметы, они не сохраняются.
    pub fn filter(mut self, key: &str) -> Rules {
        self.filters.push(key.to_owned());
        self
    }

    /// Предметы и их число вместо одного предмета самого блока (`ItemRequirement`). Материал копикета прибавится сам.
    pub fn cost(mut self, rule: impl Fn(&State<'_>) -> Vec<(String, u32)> + Send + Sync + 'static) -> Rules {
        self.cost = Some(Box::new(rule));
        self
    }

    pub fn register(self, block: &str) {
        RULES.set(block, self);
    }
}

pub(crate) fn keeps(block: &str, key: &str) -> bool {
    RULES.get(block).is_some_and(|r| r.keep.iter().any(|k| k == key))
}

pub(crate) fn filters(block: &str, key: &str) -> bool {
    RULES.get(block).is_some_and(|r| r.filters.iter().any(|k| k == key))
}

pub(crate) fn cost(state: &str) -> Option<Vec<(String, u32)>> {
    let rule = RULES.get(crate::kinetics::block_of(state))?.cost.as_ref()?;
    Some(rule(&State::new(state)))
}
