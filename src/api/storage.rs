//! Предметы в соседних хранилищах: сундуках, депо, ремнях, чашах, ящиках любых модов.
//!
//! Чтобы наоборот, воронки, шлюзы и трубы Create работали с блоком аддона, ему достаточно
//! обычного хранилища Horizon: `r.block_container` или возможности `ITEMS`/`FLUIDS`.

use super::{State, Table};
use mod_api::{Direction, ITEMS, ItemStack, LevelRef, OnBlockPlacedByEvent, Registrar, ServerHost};
use rapier3d_f64::glamx::IVec3;

static SILOS: Table<()> = Table::new();

/// Блок `block` — стоячее хранилище: как `create:item_vault`, но длиной вверх (сечение до 3×3, высота до
/// трёх ширин). Место в конструкции пишется в свойства `width`, `col` (по z), `row` (по x), `part`
/// (`single`, `start` — низ, `middle`, `end`) и `large`; слоты и общий инвентарь заводит physblock.
pub fn silo(r: &mut dyn Registrar, block: &str) {
    SILOS.set(block, ());
    crate::vault::add(r, block);
}

pub(crate) fn is_silo(block: &str) -> bool {
    SILOS.get(block).is_some()
}

type Targets = fn(&State<'_>) -> Vec<Direction>;
static WINDOWS: Table<Targets> = Table::new();

/// Блок `block` отдаёт не свои предметы, а хранилище соседа: `targets` — с каких сторон оно сейчас видно.
/// Упаковщик узнаёт по этому, чей это склад, и не работает с переносным интерфейсом сквозь такой блок.
pub fn window(block: &str, targets: Targets) {
    WINDOWS.set(block, targets);
}

/// Шаги к хранилищам, которые видны сквозь блок `state`.
pub(crate) fn seen_through(state: &str) -> Vec<IVec3> {
    let Some(targets) = WINDOWS.get(crate::kinetics::block_of(state)) else { return Vec::new() };
    targets(&State::new(state)).into_iter().map(super::vec_of).collect()
}

/// Сторона, где у только что поставленного блока есть хранилище; первой проверяется та, куда игрок смотрит
/// сильнее всего. Соседей, на которых `skip` ответит `true`, не считает. Звать в `on_block_placed_by`.
pub fn beside(host: &mut dyn ServerHost, level: LevelRef, e: &OnBlockPlacedByEvent<'_>, skip: impl Fn(&State<'_>) -> bool) -> Option<Direction> {
    let pos = IVec3::from_array(e.pos);
    let [yaw, pitch] = e.placer?.entity().rotation(&*host)?;
    let replaced = IVec3::from_array(e.click.map(|v| v.floor() as i32)) == pos;
    crate::packager::nearest_looking(yaw, pitch, crate::packager::face_vec(e.face), replaced).into_iter().find_map(|d| {
        let state = crate::transport::state_at(&*host, level, pos + d);
        (!skip(&State::new(&state)) && level.capability(host, &ITEMS, (pos + d).to_array(), None).is_some()).then(|| crate::packager::direction(d))
    })
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_open_only_while_attached() {
        window("test:port", |s| s.facing().filter(|_| s.is("attached")).into_iter().collect());
        assert_eq!(seen_through("test:port[attached=true,facing=west]"), [IVec3::NEG_X]);
        assert!(seen_through("test:port[attached=false,facing=west]").is_empty() && seen_through("test:chest").is_empty());
    }
}
