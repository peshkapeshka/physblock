//! Свои аналоговые рычаги: сила 0…15 правой кнопкой, ручка, индикатор и подсказка очков — как у
//! `create:analog_lever`.

use mod_api::{BlockEntityTypeKey, Compound, Registrar, Tag};
use std::sync::RwLock;

static BLOCKS: RwLock<Vec<String>> = RwLock::new(Vec::new());

/// Блок `block` с блок-сущностью `kind` — аналоговый рычаг. Ему нужны `face`, `facing` и `powered`: возьмите
/// шаблон `minecraft:lever`. В отличие от рычага Create, `powered` меняется вместе с сигналом, через 15 тиков
/// после последнего клика.
pub fn analog(r: &mut dyn Registrar, block: &str, kind: &BlockEntityTypeKey) {
    BLOCKS.write().unwrap_or_else(|e| e.into_inner()).push(block.to_owned());
    crate::redstone::attach_lever(r, kind);
}

/// Сила, которую рычаг уже отдаёт, по данным его блока; `None` — его ещё крутят.
pub fn settled(nbt: &Compound) -> Option<i32> {
    let int = |key: &str| match nbt.get(&key.into()) {
        Some(Tag::Int(v)) => *v,
        _ => 0,
    };
    (int(crate::redstone::KEY_CHANGE) <= 0).then(|| int(crate::redstone::KEY_STATE).clamp(0, 15))
}

pub(crate) fn is(block: &str) -> bool {
    BLOCKS.read().unwrap_or_else(|e| e.into_inner()).iter().any(|b| b == block)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turning_lever_is_not_settled() {
        let mut nbt = Compound::new();
        assert_eq!(settled(&nbt), Some(0));
        nbt.insert("State".into(), Tag::Int(7));
        nbt.insert("ChangeTimer".into(), Tag::Int(3));
        assert_eq!(settled(&nbt), None);
        nbt.insert("ChangeTimer".into(), Tag::Int(0));
        assert_eq!(settled(&nbt), Some(7));
    }
}
