//! Гаечный ключ: поворот, снятие и своё действие.

use super::{State, Table};
use mod_api::{Direction, LevelRef, PlayerRef, ServerHost};

static BLOCKS: Table<Option<Action>> = Table::new();

type Action = Box<dyn Fn(&mut dyn ServerHost, &WrenchUse<'_>) -> bool + Send + Sync>;

static PARTS: Table<Detach> = Table::new();

type Detach = Box<dyn Fn(&mut dyn ServerHost, &WrenchUse<'_>) + Send + Sync>;

/// Клик ключом по блоку.
pub struct WrenchUse<'a> {
    pub level: LevelRef,
    pub player: PlayerRef,
    pub pos: [i32; 3],
    pub face: Direction,
    pub state: State<'a>,
}

/// Ключ крутит блок (свойства `axis` и `facing`, у блоков с `target` — `floor`, `wall`, `ceiling` — и его), а с Shift снимает его в инвентарь.
/// `KineticBlock` включает это сам.
pub fn allow(block: &str) {
    if BLOCKS.get(block).is_none() {
        BLOCKS.set(block, None);
    }
}

/// Своё действие ключа без Shift. Ответ `true` — сделано, поворачивать не надо.
pub fn on_use(block: &str, action: impl Fn(&mut dyn ServerHost, &WrenchUse<'_>) -> bool + Send + Sync + 'static) {
    BLOCKS.set(block, Some(Box::new(action)));
}

/// На блоке сидит деталь: ключ снимает её — `action` отдаёт её игроку и ставит блок без неё, звук тоже за ней.
/// С Shift ключ потом забирает и то, что осталось.
pub fn detach(block: &str, action: impl Fn(&mut dyn ServerHost, &WrenchUse<'_>) + Send + Sync + 'static) {
    PARTS.set(block, Box::new(action));
}

pub(crate) fn allowed(block: &str) -> bool {
    BLOCKS.get(block).is_some() || PARTS.get(block).is_some()
}

pub(crate) fn detached(host: &mut dyn ServerHost, level: LevelRef, player: PlayerRef, pos: [i32; 3], face: Direction, state: &str) -> bool {
    let action = PARTS.get(crate::kinetics::block_of(state));
    action.map(|f| f(host, &WrenchUse { level, player, pos, face, state: State::new(state) })).is_some()
}

pub(crate) fn used(host: &mut dyn ServerHost, level: LevelRef, player: PlayerRef, pos: [i32; 3], face: Direction, state: &str) -> bool {
    let action = BLOCKS.get(crate::kinetics::block_of(state)).and_then(|a| a.as_ref());
    action.is_some_and(|f| f(host, &WrenchUse { level, player, pos, face, state: State::new(state) }))
}
