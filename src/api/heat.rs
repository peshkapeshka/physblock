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

/// Разогревает ли предмет горелку всполоха (карта данных `create:superheated_blaze_burner_fuels`).
pub fn superheats(host: &dyn mod_api::Host, stack: &mod_api::ItemStack) -> bool {
    crate::burner::superheats(host, stack)
}

static CONSUMERS: Table<()> = Table::new();

/// Блок на баке берёт пар, как паровой двигатель: котёл работает и делит пар и на него.
pub fn steam_consumer(block: &str) {
    CONSUMERS.set(block, ());
}

pub(crate) fn consumes(state: &str) -> bool {
    CONSUMERS.get(crate::kinetics::block_of(state)).is_some()
}

/// Какую долю полной мощности котёл с баком в клетке `tank` даёт каждому потребителю, 0…1.
pub fn boiler_efficiency(host: &dyn mod_api::ServerHost, level: mod_api::LevelRef, tank: [i32; 3]) -> f64 {
    let dim = host.dimension().to_owned();
    f64::from(crate::steam::efficiency(host, &dim, level, rapier3d_f64::glamx::IVec3::from_array(tank)).clamp(0.0, 1.0))
}

/// Нижний угол котла, которому принадлежит бак в клетке `tank`: у клеток одного котла он общий.
pub fn boiler_base(host: &dyn mod_api::Host, level: mod_api::LevelRef, tank: [i32; 3]) -> Option<[i32; 3]> {
    crate::fluids::tank_base_at(host, level, rapier3d_f64::glamx::IVec3::from_array(tank)).map(|p| p.to_array())
}
