//! Паруса аддонов: блок работает крылом постройки, как парус Create.
//! Ветряной подшипник считает его наравне с ними.

use super::{State, Table};
use mod_api::Direction;

/// Крыло. Силы — на 1 м/с скорости при давлении у моря.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sail {
    /// Куда смотрит плоскость паруса.
    pub normal: Direction,
    /// Подъёмная сила вдоль нормали; у парусов Create 0.475.
    pub lift: f64,
    /// Сопротивление движению вдоль нормали; у парусов Create 0.75.
    pub drag: f64,
}

type Of = Box<dyn Fn(&State<'_>) -> Option<Sail> + Send + Sync>;

static SAILS: Table<Of> = Table::new();

/// Блок `block` — парус; `None` — в этом состоянии нет.
pub fn register(block: &str, sail: impl Fn(&State<'_>) -> Option<Sail> + Send + Sync + 'static) {
    SAILS.set(block, Box::new(sail));
}

pub(crate) fn of(state: &str) -> Option<Sail> {
    SAILS.get(crate::kinetics::block_of(state))?(&State::new(state))
}
