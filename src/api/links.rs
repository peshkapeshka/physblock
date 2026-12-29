//! Свои приёмники и передатчики редстоун-связи Create: частоты, окошки, буфер обмена и сигнал — как у
//! `create:redstone_link`. Приёмнику силу по расположению передатчиков считает аддон, передатчику — по
//! состоянию и данным его блока.

use super::State;
use super::Table;
use mod_api::{BlockEntityTypeKey, Registrar};
use std::sync::Arc;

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

/// Окошко частоты на блоке.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    /// Середина, в долях клетки.
    pub center: [f64; 3],
    /// Как повёрнут предмет в нём: вокруг вертикали, затем вокруг X, в градусах.
    pub turn: [f32; 2],
}

/// Что известно передатчику в этом тике.
pub struct Sending<'a> {
    pub state: State<'a>,
    pub nbt: &'a mod_api::Compound,
}

#[derive(Clone)]
pub(crate) struct Transmitter {
    windows: Arc<dyn Fn(&State<'_>) -> Option<[Window; 2]> + Send + Sync>,
    power: Arc<dyn Fn(&Sending<'_>) -> Option<i32> + Send + Sync>,
}

impl Transmitter {
    pub(crate) fn windows(&self, state: &str) -> Option<[Window; 2]> {
        (self.windows)(&State::new(state))
    }

    pub(crate) fn power(&self, state: &str, nbt: &mod_api::Compound) -> Option<i32> {
        (self.power)(&Sending { state: State::new(state), nbt }).map(|p| p.clamp(0, 15))
    }
}

static TRANSMITTERS: Table<Transmitter> = Table::new();

/// Блоки `blocks` с блок-сущностью `kind` — передатчики. `windows` — первое и второе окошко, `None` — они
/// закрыты: не видны и не нажимаются. `power` каждый тик отвечает силой 0…15, `None` — прежняя.
/// Состояние блока связь не трогает. Зовите раньше своих частей этого вида: клик по окошку — её.
pub fn transmitter(
    r: &mut dyn Registrar,
    blocks: &[&str],
    kind: &BlockEntityTypeKey,
    windows: impl Fn(&State<'_>) -> Option<[Window; 2]> + Send + Sync + 'static,
    power: impl Fn(&Sending<'_>) -> Option<i32> + Send + Sync + 'static,
) {
    let transmitter = Transmitter { windows: Arc::new(windows), power: Arc::new(power) };
    for block in blocks {
        TRANSMITTERS.set(block, transmitter.clone());
    }
    crate::redlink::attach(r, kind);
}

pub(crate) fn sender(block: &str) -> Option<&'static Transmitter> {
    TRANSMITTERS.get(block)
}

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

static WILDCARDS: std::sync::RwLock<Vec<String>> = std::sync::RwLock::new(Vec::new());

/// Предмет `item` в окошке связи подходит к любой частоте. Две подстановки сразу связывают только с такими же
/// двумя: пара «что угодно» иначе слышала бы весь мир.
pub fn wildcard(item: &str) {
    WILDCARDS.write().unwrap_or_else(|e| e.into_inner()).push(item.to_owned());
}

pub(crate) fn is_wildcard(item: &str) -> bool {
    WILDCARDS.read().unwrap_or_else(|e| e.into_inner()).iter().any(|i| i == item)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_transmitter_answers_by_state_and_hides_its_windows() {
        let window = Window { center: [0.5; 3], turn: [0.0; 2] };
        TRANSMITTERS.set("t:button", Transmitter {
            windows: Arc::new(move |s| (s.get("locked") != Some("true")).then_some([window; 2])),
            power: Arc::new(|s| match s.state.get("powered") {
                Some("true") => Some(99),
                Some(_) => Some(0),
                None => None,
            }),
        });
        let t = sender("t:button").unwrap();
        let nbt = mod_api::Compound::new();
        assert_eq!(t.windows("t:button[locked=false]"), Some([window; 2]));
        assert_eq!(t.windows("t:button[locked=true]"), None);
        assert_eq!(t.power("t:button[powered=true]", &nbt), Some(15));
        assert_eq!(t.power("t:button[powered=false]", &nbt), Some(0));
        assert_eq!(t.power("t:button", &nbt), None);
        assert!(sender("t:other").is_none());
    }
}
