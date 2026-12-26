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

static ITEMS: std::sync::RwLock<Vec<String>> = std::sync::RwLock::new(Vec::new());

/// Клик этим предметом по блоку постройки — обычный клик игры, со своим `use_on`. Предметам аддона это
/// не нужно; зовите для ванильных, которым вы добавили действие.
pub fn item(item: &str) {
    ITEMS.write().unwrap_or_else(|e| e.into_inner()).push(item.to_owned());
}

static CALM: std::sync::RwLock<Vec<(String, bool)>> = std::sync::RwLock::new(Vec::new());

/// Этим предметом блоки построек не ломают (`canAttackBlock` → `false`): левая кнопка достаётся вам.
/// `any_hand` — и тогда, когда он в другой руке.
pub fn no_mining(item: &str, any_hand: bool) {
    CALM.write().unwrap_or_else(|e| e.into_inner()).push((item.to_owned(), any_hand));
}

/// Ломают ли постройки игрок с этими предметами в главной и другой руке.
pub(crate) fn mines(main: &str, off: &str) -> bool {
    !CALM.read().unwrap_or_else(|e| e.into_inner()).iter().any(|(i, any)| i == main || *any && i == off)
}

pub(crate) fn acts(item: &str) -> bool {
    ITEMS.read().unwrap_or_else(|e| e.into_inner()).iter().any(|i| i == item)
}

pub(crate) fn taken(state: &str, held: &str) -> bool {
    !held.is_empty() && BLOCKS.get(crate::kinetics::block_of(state)).is_some_and(|t| t(&State::new(state), held))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calm_items_do_not_mine() {
        no_mining("t:gun", false);
        no_mining("t:staff", true);
        assert!(mines("", "") && mines("minecraft:stone", "t:gun"));
        assert!(!mines("t:gun", "") && !mines("t:staff", "") && !mines("minecraft:stone", "t:staff"));
    }
}
