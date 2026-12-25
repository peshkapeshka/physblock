//! Предметы в соседних хранилищах: сундуках, депо, ремнях, чашах, ящиках любых модов.
//!
//! Чтобы наоборот, воронки, шлюзы и трубы Create работали с блоком аддона, ему достаточно
//! обычного хранилища Horizon: `r.block_container` или возможности `ITEMS`/`FLUIDS`.

use mod_api::{Direction, ItemStack, LevelRef, ServerHost};
use rapier3d_f64::glamx::IVec3;

/// Положить предмет в блок `pos` через грань `side`. Ответ — что не влезло.
pub fn insert(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], side: Option<Direction>, stack: ItemStack) -> Option<ItemStack> {
    crate::transport::insert_at(host, level, IVec3::from_array(pos), side, stack)
}

/// Сколько штук влезет; ничего не меняет.
pub fn room(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], side: Option<Direction>, stack: &ItemStack) -> u32 {
    crate::transport::accepts(host, level, IVec3::from_array(pos), side, stack)
}

/// Взять до `max` штук первого предмета, который подходит под `wanted`.
pub fn extract(
    host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], side: Option<Direction>, max: u32,
    wanted: impl Fn(&dyn ServerHost, &ItemStack) -> bool,
) -> Option<ItemStack> {
    crate::transport::extract_at(host, level, IVec3::from_array(pos), side, max, &wanted)
}
