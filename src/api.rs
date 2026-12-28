//! API для аддонов: всё, что другой нативный мод может попросить у physblock.
//!
//! Аддон объявляет зависимость в своём `horizon-mod.toml` (`[dependencies] physblock = "…"`) и зовёт
//! `physblock::api::…` прямо из Rust. Остальные модули мода закрыты и могут меняться как угодно;
//! здесь — обещанное наружу. Полное описание с примерами — `docs/addons/`.
//!
//! Правила этого модуля:
//! * наружу не выходят типы других крейтов, кроме `mod_api`: аддон не обязан держать ту же `glam`;
//! * клетки — `[i32; 3]`, точки — `[f64; 3]`, стороны — `mod_api::Direction`;
//! * регистрировать всё нужно в `register` аддона (до загрузки мира), повторная запись того же
//!   блока заменяет прежнюю.
//!
//! Скорость считается, как в Create: об/мин вокруг **положительного** конца оси (восток, верх, юг).

pub mod airflow;
pub mod arm;
pub mod armor;
pub mod bearings;
pub mod bodies;
pub mod chutes;
pub mod clicks;
pub mod clipboard;
pub mod contraptions;
pub mod copycats;
pub mod display;
pub mod draw;
pub mod encasing;
pub mod filters;
pub mod fluids;
pub mod goggles;
pub mod heat;
pub mod hold;
pub mod kinetics;
pub mod levers;
pub mod links;
pub mod materials;
pub mod potato;
pub mod rays;
pub mod sails;
pub mod schematics;
pub mod sequencer;
pub mod storage;
pub mod threshold;
pub mod values;
pub mod wheels;
pub mod wrench;

/// Можно ли поставить блок на место этого, как на воздух, воду или траву.
pub fn replaceable(block: &str) -> bool {
    crate::createui::replaceable(block)
}

/// Всё нужное одной строкой: `use physblock::api::prelude::*;`.
pub mod prelude {
    pub use super::arm::ArmPoint;
    pub use super::contraptions::{Actor, ActorContext, BlockRules};
    pub use super::goggles::{Target, Tooltip};
    pub use super::heat::Heat;
    pub use super::kinetics::{Cog, KineticBlock, Network, Part, Shape};
    pub use super::values::Modes;
    pub use super::{Axis, State};
}

use crate::kinetics as net;
use mod_api::Direction;
use rapier3d_f64::glamx::IVec3;
use std::collections::HashMap;
use std::sync::{LazyLock, RwLock};

/// Номер этого API. Растёт, когда меняется уже существующее; новое добавляется без роста.
pub const VERSION: u32 = 1;

/// Ось блока.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    pub(crate) fn index(self) -> usize {
        self as usize
    }

    /// Ось стороны: `east` и `west` — `X`.
    pub fn of(side: Direction) -> Axis {
        match side {
            Direction::East | Direction::West => Axis::X,
            Direction::Up | Direction::Down => Axis::Y,
            _ => Axis::Z,
        }
    }

    /// Имя, как в состоянии блока: `x`, `y`, `z`.
    pub fn name(self) -> &'static str {
        ["x", "y", "z"][self.index()]
    }
}

/// Состояние блока: имя и свойства.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State<'a>(&'a str);

impl<'a> State<'a> {
    /// Из записи вида `mymod:mill[facing=north,powered=false]`.
    pub fn new(text: &'a str) -> State<'a> {
        State(text)
    }

    /// Вся запись.
    pub fn as_str(&self) -> &'a str {
        self.0
    }

    /// Имя блока: `mymod:mill`.
    pub fn id(&self) -> &'a str {
        net::block_of(self.0)
    }

    /// Значение свойства.
    pub fn get(&self, name: &str) -> Option<&'a str> {
        net::prop(self.0, name)
    }

    /// Свойство `true`/`false`; нет такого — `false`.
    pub fn is(&self, name: &str) -> bool {
        self.get(name) == Some("true")
    }

    /// Числовое свойство.
    pub fn number(&self, name: &str) -> Option<i32> {
        self.get(name)?.parse().ok()
    }

    /// Сторона из свойства `facing`.
    pub fn facing(&self) -> Option<Direction> {
        side_named(self.get("facing")?)
    }

    /// Ось из свойства `axis`, а без него — ось `facing`.
    pub fn axis(&self) -> Option<Axis> {
        match self.get("axis") {
            Some("x") => Some(Axis::X),
            Some("y") => Some(Axis::Y),
            Some("z") => Some(Axis::Z),
            _ => self.facing().map(Axis::of),
        }
    }

    /// То же состояние с другим значением свойства.
    pub fn with(&self, name: &str, value: &str) -> String {
        crate::plotsrv::with_prop(self.0, name, value)
    }
}

/// Противоположная сторона.
pub fn opposite(side: Direction) -> Direction {
    match side {
        Direction::Down => Direction::Up,
        Direction::Up => Direction::Down,
        Direction::North => Direction::South,
        Direction::South => Direction::North,
        Direction::West => Direction::East,
        Direction::East => Direction::West,
    }
}

fn side_named(name: &str) -> Option<Direction> {
    Some(match name {
        "down" => Direction::Down,
        "up" => Direction::Up,
        "north" => Direction::North,
        "south" => Direction::South,
        "west" => Direction::West,
        "east" => Direction::East,
        _ => return None,
    })
}

pub(crate) fn vec_of(side: Direction) -> IVec3 {
    match side {
        Direction::Down => IVec3::NEG_Y,
        Direction::Up => IVec3::Y,
        Direction::North => IVec3::NEG_Z,
        Direction::South => IVec3::Z,
        Direction::West => IVec3::NEG_X,
        Direction::East => IVec3::X,
    }
}

/// Таблица «блок → что о нём сказал аддон». Записи живут до конца игры, поэтому их раздаём
/// ссылками без блокировки на время вызова кода аддона.
pub(crate) struct Table<T: 'static>(LazyLock<RwLock<HashMap<&'static str, &'static T>>>);

impl<T: Send + Sync> Table<T> {
    pub(crate) const fn new() -> Table<T> {
        Table(LazyLock::new(Default::default))
    }

    pub(crate) fn set(&self, block: &str, value: T) {
        let key: &'static str = Box::leak(block.to_owned().into_boxed_str());
        self.0.write().unwrap_or_else(|e| e.into_inner()).insert(key, Box::leak(Box::new(value)));
        OURS.write().unwrap_or_else(|e| e.into_inner()).insert(key);
    }

    pub(crate) fn get(&self, block: &str) -> Option<&'static T> {
        self.0.read().unwrap_or_else(|e| e.into_inner()).get(block).copied()
    }

    pub(crate) fn ids(&self) -> Vec<&'static str> {
        self.0.read().unwrap_or_else(|e| e.into_inner()).keys().copied().collect()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.read().unwrap_or_else(|e| e.into_inner()).is_empty()
    }
}

/// Все блоки, о которых аддоны что-нибудь сообщили.
static OURS: LazyLock<RwLock<std::collections::HashSet<&'static str>>> = LazyLock::new(Default::default);

/// Блок Create (или его аддонов, перенесённых сюда) либо блок аддона, который пользуется API.
pub(crate) fn known(state: &str) -> bool {
    ["create:", "aeronautics:", "simulated:", "offroad:"].iter().any(|ns| state.starts_with(ns))
        || !state.starts_with("minecraft:") && OURS.read().unwrap_or_else(|e| e.into_inner()).contains(net::block_of(state))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_reads_properties() {
        let s = State::new("mymod:mill[facing=west,level=3,powered=true]");
        assert_eq!((s.id(), s.facing(), s.axis()), ("mymod:mill", Some(Direction::West), Some(Axis::X)));
        assert_eq!((s.number("level"), s.is("powered"), s.is("lit")), (Some(3), true, false));
        assert_eq!(State::new(&s.with("level", "4")).number("level"), Some(4));
        assert_eq!(State::new("mymod:mill").axis(), None);
    }

    #[test]
    fn known_blocks_are_declared_ones() {
        wrench::allow("apitest:known");
        assert!(known("apitest:known[axis=x]") && known("create:shaft[axis=x]"));
        assert!(!known("apitest:other") && !known("minecraft:stone"));
    }

    #[test]
    fn heat_arm_and_boxes_reach_the_machines() {
        heat::source("apitest:heater", |s| if s.is("lit") { heat::Heat::Seething } else { heat::Heat::Smouldering });
        assert_eq!(heat::of("apitest:heater[lit=true]").map(heat::Heat::level), Some(4));
        assert_eq!(heat::of("minecraft:fire"), None);
        arm::point("apitest:box", |s| (!s.is("closed")).then(|| arm::ArmPoint::top().deposit_only()));
        assert!(arm::of("apitest:box[closed=true]").is_none() && arm::of("apitest:box[closed=false]").unwrap().0);
        values::Modes::number("gear", "apitest.gear", 1..=8).register("apitest:geared");
        assert_eq!(crate::bearing::mode_of("apitest:geared[gear=5]").map(|m| m.1), Some(4));
    }
}
