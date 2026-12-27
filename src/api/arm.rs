//! Механическая рука: блок аддона как точка, откуда она берёт и куда кладёт.
//!
//! Сами предметы рука передаёт через хранилище `ITEMS` блока (кладёт сверху) либо через [`feed`].

use super::{State, Table};
use mod_api::{ItemStack, LevelRef, ServerHost};
use rapier3d_f64::glamx::DVec3;

/// Точка для руки.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArmPoint {
    deposit_only: bool,
    target: [f64; 3],
    direction: [f64; 3],
}

impl ArmPoint {
    /// Рука берёт и кладёт; клешня спускается к середине верхней грани.
    pub fn top() -> ArmPoint {
        ArmPoint { deposit_only: false, target: [0.5, 1.0, 0.5], direction: [0.0, -1.0, 0.0] }
    }

    /// Только класть.
    pub fn deposit_only(mut self) -> ArmPoint {
        self.deposit_only = true;
        self
    }

    /// Куда целится клешня — от угла блока, в блоках.
    pub fn target(mut self, point: [f64; 3]) -> ArmPoint {
        self.target = point;
        self
    }

    /// Куда смотрит клешня (единичный вектор).
    pub fn direction(mut self, direction: [f64; 3]) -> ArmPoint {
        self.direction = direction;
        self
    }
}

static BLOCKS: Table<Box<dyn Fn(&State<'_>) -> Option<ArmPoint> + Send + Sync>> = Table::new();

/// Руку можно нацелить на этот блок. None — в таком состоянии нельзя.
pub fn point(block: &str, point: impl Fn(&State<'_>) -> Option<ArmPoint> + Send + Sync + 'static) {
    BLOCKS.set(block, Box::new(point));
}

/// Приём одного предмета: клетка, предмет, `true` — только проверить. Ответ — не взят (`None`) или что
/// осталось в клешне.
type Feed = Box<dyn Fn(&mut dyn ServerHost, LevelRef, [i32; 3], &ItemStack, bool) -> Option<Option<ItemStack>> + Send + Sync>;

static FEEDS: Table<Feed> = Table::new();

/// Рука отдаёт предмет блоку, у которого нет хранилища, — как клик этим предметом. Берёт по одной штуке;
/// остаток, который вернёт функция, рука понесёт дальше.
pub fn feed(
    block: &str,
    take: impl Fn(&mut dyn ServerHost, LevelRef, [i32; 3], &ItemStack, bool) -> Option<Option<ItemStack>> + Send + Sync + 'static,
) {
    FEEDS.set(block, Box::new(take));
}

/// None — у блока нет своего приёма.
pub(crate) fn fed(host: &mut dyn ServerHost, level: LevelRef, block: &str, pos: [i32; 3], stack: &ItemStack, simulate: bool) -> Option<Option<Option<ItemStack>>> {
    let take = FEEDS.get(block)?;
    Some(take(host, level, pos, stack, simulate))
}

pub(crate) fn of(state: &str) -> Option<(bool, DVec3, DVec3)> {
    let p = BLOCKS.get(crate::kinetics::block_of(state))?(&State::new(state))?;
    Some((p.deposit_only, DVec3::from_array(p.target), DVec3::from_array(p.direction)))
}
