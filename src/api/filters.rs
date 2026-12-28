//! Окошко фильтра на гранях блока аддона (`FilteringBehaviour`): клик кладёт в него образец
//! предмета, предметы-фильтры Create забираются из руки и возвращаются.

use super::{State, Table};
use mod_api::{BlockEntityDrawContext, ClientHost, Compound, Host, ItemStack, LevelRef, ServerHost, Tag};
use rapier3d_f64::glamx::{DVec3, IVec3};

/// Ключ фильтра в данных блок-сущности; клиент должен получать его в `block_entity_update_tag`.
pub const KEY: &str = "PbFilter";

/// Окошко на одной грани.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub face: [i32; 3],
    /// Середина окошка в клетке блока.
    pub center: [f64; 3],
    /// Поворот предмета в плоскости грани, градусы.
    pub turn: f32,
}

/// Фильтр блока: где его окошки и какие предметы он берёт.
pub struct Slot {
    pub places: fn(&State<'_>) -> Vec<Place>,
    pub accepts: fn(&dyn Host, &ItemStack) -> bool,
}

/// Свойство предмета для фильтра атрибутов Create.
#[derive(Clone, Copy)]
pub struct Attribute {
    /// Что предлагает образец: по значению на строку.
    pub values: fn(&dyn Host, &ItemStack) -> Vec<String>,
    /// Подходит ли предмет под выбранное значение.
    pub applies: fn(&dyn Host, &ItemStack, &str) -> bool,
}

static ATTRIBUTES: std::sync::RwLock<Vec<(String, Attribute)>> = std::sync::RwLock::new(Vec::new());

/// Добавить свойство `mymod:max_damage` в конец списка. Подписи — `create.item_attributes.max_damage`
/// и `….inverted`, значение встаёт на место `%1$s`.
pub fn attribute(id: &str, a: Attribute) {
    let mut all = ATTRIBUTES.write().unwrap_or_else(|e| e.into_inner());
    all.retain(|(k, _)| k != id);
    all.push((id.to_owned(), a));
}
pub(crate) fn attributes() -> Vec<(String, Attribute)> {
    ATTRIBUTES.read().unwrap_or_else(|e| e.into_inner()).clone()
}

static BLOCKS: Table<Slot> = Table::new();

type Keys = fn(&State<'_>, [i32; 3]) -> &'static str;
static KEYS: Table<Keys> = Table::new();

/// У разных граней блока свои фильтры: `key` — под каким ключом данных лежит фильтр этой грани.
/// Без этого все окошки показывают один фильтр под [`KEY`].
pub fn sided(block: &str, key: Keys) {
    KEYS.set(block, key);
}

/// Ключ фильтра на грани `face`.
pub(crate) fn key(state: &str, face: [i32; 3]) -> &'static str {
    KEYS.get(crate::kinetics::block_of(state)).map_or(KEY, |k| k(&State::new(state), face))
}

impl Slot {
    pub fn register(self, block: &str) {
        BLOCKS.set(block, self);
    }
}

pub(crate) fn has(block: &str) -> bool {
    BLOCKS.get(block).is_some()
}

pub(crate) fn accepts(host: &dyn Host, block: &str, item: &ItemStack) -> bool {
    BLOCKS.get(block).is_none_or(|s| (s.accepts)(host, item))
}

/// Окошко под прицелом: грань `face`, точка `at` в клетке.
pub(crate) fn aimed(state: &str, face: [i32; 3], at: DVec3) -> Option<Place> {
    let slot = BLOCKS.get(crate::kinetics::block_of(state))?;
    (slot.places)(&State::new(state)).into_iter().find(|p| p.face == face && at.distance(DVec3::from_array(p.center)) < 0.25)
}

/// Предмет в окошке.
pub fn item(host: &dyn Host, data: &Compound) -> Option<ItemStack> {
    item_under(host, data, KEY)
}

/// То же под своим ключом (см. [`sided`]).
pub fn item_under(host: &dyn Host, data: &Compound, key: &str) -> Option<ItemStack> {
    crate::hatch::filter_in(host, data, key)
}

/// Проходит ли предмет через фильтр; пустой пропускает всё.
pub fn test(host: &dyn ServerHost, level: LevelRef, filter: Option<&ItemStack>, stack: &ItemStack) -> bool {
    crate::filters::test(host, level, filter, stack)
}

/// Есть ли предмет в теге `tag`.
pub fn in_tag(host: &dyn Host, item: &ItemStack, tag: &str) -> bool {
    crate::filters::in_tag(host, item, tag)
}

/// Жидкость в предмете: ведре, бутылке, баке.
pub fn fluid(host: &dyn Host, item: &ItemStack) -> Option<String> {
    crate::fluids::emptying(host, item).map(|(kind, _, _)| kind.id().to_string())
}

/// Данные окошка для `block_entity_update_tag`.
pub fn saved(data: &Compound) -> Option<(&'static str, Tag)> {
    data.get(&KEY.into()).map(|t| (KEY, t.clone()))
}

/// Блок сломан: предмет-фильтр выпадает, образец обычного предмета — нет.
pub fn drop(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], data: &Compound) {
    drop_under(host, level, pos, data, KEY);
}

/// То же под своим ключом (см. [`sided`]).
pub fn drop_under(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], data: &Compound, key: &str) {
    let filter = item_under(&*host, data, key);
    crate::valuesettings::drop_filter(host, level, IVec3::from_array(pos), filter);
}

/// Повороты предмета, лежащего лицом на юг, к грани: вокруг вертикали и вокруг `x`.
fn toward(face: [i32; 3]) -> (f32, f32) {
    match face {
        [0, 1, 0] => (180.0, 90.0),
        [0, -1, 0] => (180.0, 270.0),
        [0, 0, 1] => (180.0, 0.0),
        [1, 0, 0] => (270.0, 0.0),
        [-1, 0, 0] => (90.0, 0.0),
        _ => (0.0, 0.0),
    }
}

/// Нарисовать предмет во всех окошках блока: звать в `block_entity_submit`.
pub fn render(host: &dyn ClientHost, draw: &mut dyn BlockEntityDrawContext, pos: [i32; 3], state: &State<'_>, data: &Compound) {
    let Some(slot) = BLOCKS.get(state.id()) else { return };
    if !crate::createui::filter_near(host, pos) {
        return;
    }
    for p in (slot.places)(state) {
        let key = KEYS.get(state.id()).map_or(KEY, |k| k(state, p.face));
        let Some(stack) = item_under(host, data, key) else { continue };
        let id = stack.item().id(host).to_string();
        let solid = crate::beltinv::item_is_3d(host, &id, stack.item());
        let (y, x) = toward(p.face);
        draw.push();
        draw.translate(p.center.map(|v| v as f32));
        draw.rotate_about([0.0, 1.0, 0.0], y, [0.0; 3]);
        draw.rotate_about([1.0, 0.0, 0.0], x, [0.0; 3]);
        draw.rotate_about([0.0, 0.0, 1.0], p.turn, [0.0; 3]);
        // Масштаб окошка 0.5, плоские предметы ещё вдвое меньше.
        let k = 0.5 * (if solid { 1.0 } else { 0.5 } + 1.0 / 64.0);
        draw.scale([k; 3]);
        draw.translate([0.0, 0.0, if solid { 0.0 } else { -0.15 } + crate::transport::custom_z_offset(&id)]);
        draw.item(&stack, mod_api::ItemDisplayContext::Fixed, None, 0);
        draw.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_is_caught_only_on_its_own_face() {
        Slot { places: |_| vec![Place { face: [0, 1, 0], center: [0.5, 15.5 / 16.0, 0.5], turn: 0.0 }], accepts: |_, _| true }.register("test:filtered");
        let at = |face, p| aimed("test:filtered[facing=up]", face, DVec3::from_array(p)).is_some();
        assert!(at([0, 1, 0], [0.6, 1.0, 0.45]));
        assert!(!at([0, 1, 0], [0.9, 1.0, 0.5]));
        assert!(!at([0, -1, 0], [0.5, 0.0, 0.5]));
        assert!(has("test:filtered") && !has("test:other"));
    }

    #[test]
    fn faces_may_keep_their_own_filters() {
        sided("test:two", |_, face| if face[1] < 0 { "Below" } else { KEY });
        assert_eq!([key("test:two", [0, -1, 0]), key("test:two", [0, 1, 0]), key("test:one", [0, -1, 0])], ["Below", KEY, KEY]);
    }
}
