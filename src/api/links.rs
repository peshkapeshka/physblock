//! Свои приёмники редстоун-связи Create: частоты, окошки, буфер обмена и сигнал — как у
//! `create:redstone_link`, а силу по расположению передатчиков считает аддон.

use super::State;
use super::Table;
use mod_api::{BlockEntityTypeKey, Registrar};

/// Передатчик с той же парой частот.
#[derive(Clone, Copy, Debug)]
pub struct Source {
    /// Откуда он слышен: от середины приёмника, в осях его клетки (на постройке — в её осях).
    pub offset: [f64; 3],
    /// Сила, 1…15.
    pub power: i32,
}

/// Что слышит приёмник в этом тике.
pub struct Heard<'a> {
    pub dimension: &'a str,
    pub pos: [i32; 3],
    pub state: State<'a>,
    /// На любом расстоянии: предел проверяет сам приёмник.
    pub sources: &'a [Source],
}

pub(crate) type Strength = Box<dyn Fn(&Heard<'_>) -> i32 + Send + Sync>;

static RECEIVERS: Table<Strength> = Table::new();

static SYNCED: std::sync::RwLock<Vec<&'static str>> = std::sync::RwLock::new(Vec::new());

/// Ключи данных блок-сущности приёмника, нужные клиенту. Свой `block_entity_update_tag` у него не
/// сработает: игра берёт один ответ, и его даёт связь.
pub fn sync(keys: &[&'static str]) {
    SYNCED.write().unwrap_or_else(|e| e.into_inner()).extend_from_slice(keys);
}

pub(crate) fn synced(nbt: &mod_api::Compound, out: &mut mod_api::Compound) {
    for key in SYNCED.read().unwrap_or_else(|e| e.into_inner()).iter() {
        if let Some(v) = nbt.get(&(*key).into()) {
            out.insert((*key).into(), v.clone());
        }
    }
}

/// Предел дальности связи из настроек, в блоках.
pub fn range() -> f64 {
    f64::from(crate::cfg::LINK_RANGE.get())
}

/// Блок `block` с блок-сущностью `kind` — приёмник: `strength` каждый тик отвечает силой сигнала.
/// Блоку нужны свойства `facing` (от опоры) и `powered`.
pub fn receiver(r: &mut dyn Registrar, block: &str, kind: &BlockEntityTypeKey, strength: impl Fn(&Heard<'_>) -> i32 + Send + Sync + 'static) {
    RECEIVERS.set(block, Box::new(strength));
    crate::redlink::attach(r, kind);
}

/// Клиент: попал ли клик по окошку частоты, то есть заберёт ли его сама связь.
pub fn takes_click(host: &dyn mod_api::ClientHost, click: &mod_api::BlockClick<'_>) -> bool {
    crate::redlink::client_takes_click(host, click)
}

pub(crate) fn of(block: &str) -> Option<&'static Strength> {
    RECEIVERS.get(block)
}
