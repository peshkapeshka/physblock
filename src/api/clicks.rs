//! Клики предметом, которые забирает блок аддона.
//!
//! `use_item_on` решает на сервере, а клиент тем временем предсказывает установку блока из
//! руки. Чтобы блок не мигал, клиенту надо заранее знать, что клик заберёт сервер.

use super::{State, Table};

type Test = Box<dyn Fn(&State<'_>, &str) -> bool + Send + Sync>;

static BLOCKS: Table<Test> = Table::new();

/// Клик по `block` предметом заберёт ваш `use_item_on`, если `test(состояние, имя предмета)`.
pub fn takes(block: &str, test: impl Fn(&State<'_>, &str) -> bool + Send + Sync + 'static) {
    BLOCKS.set(block, Box::new(test));
}

pub(crate) fn taken(state: &str, held: &str) -> bool {
    !held.is_empty() && BLOCKS.get(crate::kinetics::block_of(state)).is_some_and(|t| t(&State::new(state), held))
}
