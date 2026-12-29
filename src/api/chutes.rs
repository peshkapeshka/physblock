//! Жёлобы аддонов: ещё один прямой жёлоб Create со своей обшивкой и своим размером порции.

use super::Table;
use mod_api::Registrar;

pub(crate) struct Chute {
    pub amount: u32,
    pub casing: &'static str,
}

static BLOCKS: Table<Chute> = Table::new();

/// Блок `block` — такой же жёлоб, как `create:chute`: наклон, окно, пересечения, вентиляторы, ремни и
/// воронки, ключ и установка на бок другого жёлоба. За раз он берёт из хранилища до `amount`
/// предметов, а обшивает его блок `casing`. Свойства и формы блока — как в `create:chute`.
pub fn register(r: &mut dyn Registrar, block: &str, amount: u32, casing: &'static str) {
    declare(block, amount, casing);
    crate::chute::add(r, block);
}

pub(crate) fn declare(block: &str, amount: u32, casing: &'static str) {
    BLOCKS.set(block, Chute { amount, casing });
}

pub(crate) fn of(block: &str) -> Option<&'static Chute> {
    BLOCKS.get(block)
}
