//! Нагрев: какие блоки греют чашу над собой, как горелка всполоха.

use super::{State, Table};

/// Нагрев в ступенях горелки всполоха.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Heat {
    None,
    /// Тлеет: рецептам этого мало, котлу хватает на пассивный нагрев.
    Smouldering,
    /// Обычный огонь: рецепты `heated`.
    Kindled,
    /// Разогретый (торт всполоха): рецепты `superheated`.
    Seething,
}

impl Heat {
    /// Ступень горелки (`burner::HEAT`): между обычным огнём и разогретым у неё есть ещё затухание.
    pub(crate) fn level(self) -> u8 {
        [0, 1, 3, 4][self as usize]
    }
}

static BLOCKS: Table<Box<dyn Fn(&State<'_>) -> Heat + Send + Sync>> = Table::new();

/// Блок греет то, что стоит на нём.
pub fn source(block: &str, heat: impl Fn(&State<'_>) -> Heat + Send + Sync + 'static) {
    BLOCKS.set(block, Box::new(heat));
}

pub(crate) fn of(state: &str) -> Option<Heat> {
    let f = BLOCKS.get(crate::kinetics::block_of(state))?;
    Some(f(&State::new(state)))
}
