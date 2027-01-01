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

/// Find a loaded level by dimension id (`"minecraft:overworld"`, etc.).
pub fn level_of(host: &dyn mod_api::Host, dim: &str) -> Option<mod_api::LevelRef> {
    crate::level_of(host, dim)
}

/// Play a sound on the server at `at` (handles body-plot coordinates automatically).
pub fn play_sound(
    host: &mut dyn mod_api::ServerHost,
    level: mod_api::LevelRef,
    sound: &str,
    at: [f64; 3],
    source: mod_api::SoundSource,
    volume: f32,
    pitch: f32,
) {
    crate::sounds::play(host, level, sound, at, source, volume, pitch);
}

/// Register a Create-style rotated pillar block part for `id`.
pub fn register_pillar(r: &mut dyn mod_api::Registrar, id: &str) {
    crate::decor::register_pillar(r, id);
}

/// Whether `pos` in `level` currently contains water (for waterlogged placement).
pub fn placed_in_water(level: &dyn mod_api::LevelHost, pos: [i32; 3]) -> bool {
    crate::fluids::placed_in_water(level, IVec3::from_array(pos))
}

fn png_paeth(a: u8, b: u8, c: u8) -> u8 {
    let (a, b, c) = (i32::from(a), i32::from(b), i32::from(c));
    let p = a + b - c;
    let (pa, pb, pc) = ((p - a).abs(), (p - b).abs(), (p - c).abs());
    if pa <= pb && pa <= pc { a as u8 } else if pb <= pc { b as u8 } else { c as u8 }
}

/// Decode a PNG image into `(width, height, rgba_bytes)`.
pub fn decode_png(png: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    use std::io::Read;
    let (mut at, mut data, mut head) = (8, vec![], None);
    let (mut palette, mut clear) = (vec![], vec![]);
    while let Some(size) = png.get(at..at + 4) {
        let n = u32::from_be_bytes(size.try_into().ok()?) as usize;
        let body = png.get(at + 8..at + 8 + n)?;
        match png.get(at + 4..at + 8)? {
            b"IHDR" => {
                let sz = |i: usize| u32::from_be_bytes([body[i], body[i + 1], body[i + 2], body[i + 3]]) as usize;
                if body[12] != 0 {
                    return None;
                }
                let (bits, kind) = (usize::from(body[8]), body[9]);
                let channels = match (bits, kind) {
                    (8, 0) => 1,
                    (8, 2) => 3,
                    (1 | 2 | 4 | 8, 3) => 1,
                    (8, 4) => 2,
                    (8, 6) => 4,
                    _ => return None,
                };
                head = Some((sz(0), sz(4), channels, bits, kind));
            }
            b"IDAT" => data.extend_from_slice(body),
            b"PLTE" => palette = body.to_vec(),
            b"tRNS" => clear = body.to_vec(),
            _ => {}
        }
        at += 12 + n;
    }
    let (w, h, step, bits, kind) = head.filter(|(w, h, ..)| (1..=512).contains(w) && (1..=512).contains(h))?;
    let wide = (w * step * bits).div_ceil(8);
    let mut raw = vec![];
    flate2::read::ZlibDecoder::new(&*data).take(((wide + 1) * h) as u64).read_to_end(&mut raw).ok()?;
    let mut last = vec![0u8; wide];
    let mut out = vec![];
    for line in raw.chunks_exact(wide + 1) {
        let mut row = line[1..].to_vec();
        for i in 0..row.len() {
            let left = if i >= step { row[i - step] } else { 0 };
            let corner = if i >= step { last[i - step] } else { 0 };
            row[i] = row[i].wrapping_add(match line[0] {
                1 => left,
                2 => last[i],
                3 => ((u16::from(left) + u16::from(last[i])) / 2) as u8,
                4 => png_paeth(left, last[i], corner),
                _ => 0,
            });
        }
        for x in 0..w {
            let p = &row[(x * step * bits / 8)..];
            out.extend(match kind {
                0 => [p[0], p[0], p[0], 255],
                2 => [p[0], p[1], p[2], 255],
                3 => {
                    let i = usize::from(p[0] >> (8 - bits - x * bits % 8) & (0xFF_u8 >> (8 - bits)));
                    let c = palette.get(i * 3..i * 3 + 3)?;
                    [c[0], c[1], c[2], clear.get(i).copied().unwrap_or(255)]
                }
                4 => [p[0], p[0], p[0], p[1]],
                _ => [p[0], p[1], p[2], p[3]],
            });
        }
        last = row;
    }
    (out.len() == w * h * 4).then_some((w, h, out))
}

/// Map a `Direction` to its `mod_api::BlockFace`.
pub fn block_face(d: Direction) -> mod_api::BlockFace {
    crate::decor::block_face(vec_of(d))
}

/// Random float in `0.0..1.0`.
pub fn rand() -> f64 {
    crate::fx::rand()
}

/// Client render game time tick.
pub fn game_time(draw: &dyn mod_api::BlockEntityDrawContext) -> i64 {
    crate::create::game_time(draw)
}

/// Whether server entity `entity_id` is currently sneaking.
pub fn sneaking(host: &dyn mod_api::ServerHost, entity_id: i32) -> bool {
    crate::create::sneaking(host, entity_id)
}

/// Play a sound at `[x, y, z]` in dimension `dim` (handles body-plot coordinates).
pub fn play_at(host: &mut dyn mod_api::ServerHost, dim: &str, sound: &str, c: [f64; 3], volume: f32, pitch: f32) {
    crate::create::play_at(host, dim, sound, rapier3d_f64::glamx::DVec3::from_array(c), volume, pitch);
}

/// Standard Create pump placement state calculation.
pub fn pump_placement(level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
    crate::mech::pump_placement(level, e)
}

/// Standard Create pillar placement state string calculation.
pub fn pillar_placement(level: &dyn mod_api::LevelHost, e: &mod_api::StateForPlacementEvent<'_>) -> Option<String> {
    crate::mech::pillar(level, e)
}

/// Spawn dropped item entities for all stacks in `items` at `pos`.
pub fn drop_all(host: &mut dyn mod_api::ServerHost, level: mod_api::LevelRef, pos: [i32; 3], items: Vec<mod_api::ItemStack>) {
    crate::processing::drop_all(host, level, IVec3::from_array(pos), items);
}

/// Tick a millstone or rolling-mill block entity.
pub fn mill_tick(host: &mut dyn mod_api::ServerHost, dim: &str, level: mod_api::LevelRef, pos: [i32; 3], nbt: &mut mod_api::Compound, _rolls: bool) -> bool {
    crate::processing::mill_tick(host, dim, level, IVec3::from_array(pos), nbt)
}

/// Take output/input items from a millstone or rolling-mill on player click.
pub fn mill_take(host: &mut dyn mod_api::ServerHost, click: &mod_api::BlockClick<'_>) -> Option<mod_api::InteractionResult> {
    crate::processing::mill_take(host, click)
}

/// Drop contents when a millstone or rolling-mill is broken.
pub fn mill_destroyed(host: &mut dyn mod_api::ServerHost, dim: &str, level: mod_api::LevelRef, pos: [i32; 3]) {
    crate::processing::mill_destroyed(host, dim, level, IVec3::from_array(pos));
}

/// Settle pending transaction undo entries for `pos` in `dim`.
pub fn tx_settle(host: &mut dyn mod_api::ServerHost, dim: &str, pos: [i32; 3]) {
    crate::txundo::settle(host, dim, pos);
}

/// Record a transaction rollback closure for `pos` in `dim`.
pub fn tx_record<U: FnOnce() + Send + 'static>(
    host: &mut dyn mod_api::ServerHost,
    dim: &str,
    pos: [i32; 3],
    snapshot: impl FnOnce() -> Option<U>,
) {
    crate::txundo::record(host, dim, pos, snapshot);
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
