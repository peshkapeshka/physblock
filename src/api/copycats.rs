//! Копикеты: блоки, которые принимают вид положенного в них материала.
//!
//! Материал, его возврат, прочность, свет, звук и рисование — общие с копикетами Create.
//! От блока нужно одно: из каких кусков материала он собран.

use super::{Axis, State, Table};
use mod_api::Direction;

static BLOCKS: Table<Copycat> = Table::new();

type Test<T> = Box<dyn Fn(&State<'_>, Direction, [f64; 3]) -> T + Send + Sync>;

/// Брусок, вырезанный из материала и поставленный на своё место. Размеры — в шестнадцатых долях блока.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub(crate) lo: [f32; 3],
    pub(crate) hi: [f32; 3],
    pub(crate) offset: [f32; 3],
    /// Грани, которых нет: по биту на сторону в порядке `Direction::ALL`.
    pub(crate) omit: u8,
}

pub(crate) fn bit(side: Direction) -> u8 {
    1 << Direction::ALL.iter().position(|&d| d == side).unwrap_or(0)
}

impl Piece {
    /// Брусок `size`, вырезанный из материала от угла `from` и стоящий углом в `at`.
    pub fn new(at: [f32; 3], size: [f32; 3], from: [f32; 3]) -> Piece {
        Piece {
            lo: from.map(|v| v / 16.0),
            hi: std::array::from_fn(|i| (from[i] + size[i]) / 16.0),
            offset: std::array::from_fn(|i| (at[i] - from[i]) / 16.0),
            omit: 0,
        }
    }

    /// Не рисовать эти грани: ими брусок прижат к соседнему.
    pub fn skip(mut self, sides: &[Direction]) -> Piece {
        self.omit |= sides.iter().fold(0, |all, &d| all | bit(d));
        self
    }

    /// Повернуть вокруг вертикали на четверти оборота: `1` переводит юг на запад, как `Direction.toYRot`.
    pub fn turned(self, quarters: u32) -> Piece {
        (0..quarters % 4).fold(self, |p, _| {
            let point = |v: [f32; 3]| [1.0 - v[2], v[1], v[0]];
            p.moved(point, |v| [-v[2], v[1], v[0]], |d| match d {
                Direction::South => Direction::West,
                Direction::West => Direction::North,
                Direction::North => Direction::East,
                Direction::East => Direction::South,
                d => d,
            })
        })
    }

    /// Где стоит брусок: два угла `[x, y, z, x, y, z]` в шестнадцатых долях.
    pub fn placed(&self) -> [f32; 6] {
        std::array::from_fn(|i| (if i < 3 { self.lo[i] } else { self.hi[i - 3] } + self.offset[i % 3]) * 16.0)
    }

    /// Отразить сверху вниз.
    pub fn flipped(self) -> Piece {
        self.moved(|v| [v[0], 1.0 - v[1], v[2]], |v| [v[0], -v[1], v[2]], |d| match d {
            Direction::Up => Direction::Down,
            Direction::Down => Direction::Up,
            d => d,
        })
    }

    fn moved(self, point: impl Fn([f32; 3]) -> [f32; 3], shift: impl Fn([f32; 3]) -> [f32; 3], side: impl Fn(Direction) -> Direction) -> Piece {
        let (a, b) = (point(self.lo), point(self.hi));
        Piece {
            lo: std::array::from_fn(|i| a[i].min(b[i])),
            hi: std::array::from_fn(|i| a[i].max(b[i])),
            offset: shift(self.offset),
            omit: Direction::ALL.into_iter().filter(|&d| self.omit & bit(d) != 0).fold(0, |all, d| all | bit(side(d))),
        }
    }
}

/// Куда встаёт следующий такой же блок, если кликнуть им по уже стоящему.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Assist {
    /// На ближайшую к клику свободную сторону, кроме этой оси. Клик без Shift забирается всегда, даже если места нет.
    Around(Axis),
    /// Вдоль оси: в конец ряда таких же блоков с той же осью.
    Along(Axis),
}

/// Один копикет.
pub struct Copycat {
    pub(crate) pieces: Box<dyn Fn(&State<'_>, &mut dyn FnMut(Piece)) + Send + Sync>,
    pub(crate) covered: Box<dyn Fn(&State<'_>, Direction) -> bool + Send + Sync>,
    pub(crate) assist: Option<Box<dyn Fn(&State<'_>) -> Assist + Send + Sync>>,
    pub(crate) grow: Option<Test<Option<String>>>,
    pub(crate) shed: Option<Test<Option<String>>>,
}

impl Copycat {
    /// `pieces(состояние, поставить)` перечисляет куски, из которых собран блок.
    pub fn new(pieces: impl Fn(&State<'_>, &mut dyn FnMut(Piece)) + Send + Sync + 'static) -> Copycat {
        Copycat { pieces: Box::new(pieces), covered: Box::new(|_, _| false), assist: None, grow: None, shed: None }
    }

    /// На каких сторонах блок касается края клетки так, что сплошной сосед закрывает его грани. Без этого грани видны всегда.
    pub fn covered(mut self, test: impl Fn(&State<'_>, Direction) -> bool + Send + Sync + 'static) -> Copycat {
        self.covered = Box::new(test);
        self
    }

    /// Помощь при установке: см. [`Assist`].
    pub fn assist(mut self, rule: impl Fn(&State<'_>) -> Assist + Send + Sync + 'static) -> Copycat {
        self.assist = Some(Box::new(rule));
        self
    }

    /// Второй такой же предмет в ту же клетку, как у плит. `rule(состояние, грань клика, точка клика от угла клетки)`
    /// отвечает новым состоянием или `None`, если добавить некуда. Материал при этом остаётся.
    pub fn grow(mut self, rule: impl Fn(&State<'_>, Direction, [f64; 3]) -> Option<String> + Send + Sync + 'static) -> Copycat {
        self.grow = Some(Box::new(rule));
        self
    }

    /// Ключ с Shift снимает не весь блок, а часть: ответ — состояние без неё, `None` — снять целиком.
    /// За часть игроку возвращается один предмет блока. Доводы те же, что у `grow`.
    pub fn shed(mut self, rule: impl Fn(&State<'_>, Direction, [f64; 3]) -> Option<String> + Send + Sync + 'static) -> Copycat {
        self.shed = Some(Box::new(rule));
        self
    }
}

/// Объявить копикеты. `kind` — имя их общей блок-сущности.
///
/// Состояние при установке выбирает `state_for_placement` вашей детали; модель блока в `blockstates` оставьте пустой,
/// а в описании блока укажите `occludes: false`, `requires_tool: true` и `dynamic_light: true`.
pub fn register(r: &mut dyn mod_api::Registrar, kind: &str, blocks: Vec<(&str, Copycat)>) {
    let ids: Vec<&str> = blocks.iter().map(|(id, _)| *id).collect();
    crate::copycats::attach(r, kind, &ids);
    for (id, copycat) in blocks {
        BLOCKS.set(id, copycat);
    }
}

/// Другой предмет, который ставит копикет: материал из второй руки ляжет в него сразу, как у обычного.
pub fn item(r: &mut dyn mod_api::Registrar, item: &str) {
    crate::copycats::attach_item(r, item);
}

pub(crate) fn of(state: &str) -> Option<&'static Copycat> {
    BLOCKS.get(crate::kinetics::block_of(state))
}

#[cfg(test)]
pub(crate) fn declare(block: &str) {
    BLOCKS.set(block, Copycat::new(|_, _| {}));
}

#[cfg(test)]
mod tests {
    use super::*;
    use Direction::*;

    #[test]
    fn a_piece_turns_and_flips_with_its_cut_and_its_missing_faces() {
        // Нижний кусок у северной стены, вырезанный у юго-западного угла материала.
        let p = Piece::new([2.0, 0.0, 0.0], [4.0, 2.0, 1.0], [0.0, 0.0, 15.0]).skip(&[South, Up]);
        assert_eq!(p.placed(), [2.0, 0.0, 0.0, 6.0, 2.0, 1.0]);
        let east = p.turned(1);
        assert_eq!(east.placed(), [15.0, 0.0, 2.0, 16.0, 2.0, 6.0]);
        assert_eq!((east.lo, east.omit), ([0.0, 0.0, 0.0], bit(West) | bit(Up)));
        let high = p.flipped();
        assert_eq!(high.placed(), [2.0, 14.0, 0.0, 6.0, 16.0, 1.0]);
        assert_eq!(high.omit, bit(South) | bit(Down));
        assert_eq!(p.turned(4), p);
        assert_eq!(p.turned(3).turned(1), p);
        assert_eq!(p.flipped().flipped(), p);
    }

    #[test]
    fn a_registered_block_is_a_copycat() {
        BLOCKS.set("t:tile", Copycat::new(|_, put| put(Piece::new([0.0; 3], [16.0; 3], [0.0; 3]))).covered(|s, _| s.is("full")));
        assert!(crate::copycats::is_copycat("t:tile[full=true]") && !crate::copycats::is_copycat("t:other"));
        let tile = of("t:tile[full=true]").unwrap();
        let mut seen = 0;
        (tile.pieces)(&State::new("t:tile"), &mut |_| seen += 1);
        assert_eq!(seen, 1);
        assert!((tile.covered)(&State::new("t:tile[full=true]"), Up) && !(tile.covered)(&State::new("t:tile[full=false]"), Up));
    }
}
