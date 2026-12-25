//! ScheduleScreen and ModularGuiLine offsets from Create 6.0.10-280 (MIT).
use super::{Condition, Edit, Entry, Instr, MAX_OR};

pub(super) type Rect = [f32; 4];
pub(super) const CARD_WIDTH: f32 = 195.;
pub(super) const HEADER: f32 = 22.;
pub(super) const CONTENT_START: f32 = 51.;
pub(super) const CONDITIONS_RIGHT: f32 = 204.;

#[derive(Clone, Copy)]
pub(super) struct Sheet {
    pub x: f32,
    pub y: f32,
}
impl Sheet {
    pub fn new([w, h]: [f32; 2]) -> Self {
        Self {
            x: ((w - 256.) * 0.5).floor().max(0.),
            y: ((h - 226.) * 0.5).floor().max(0.),
        }
    }
    pub fn rect(self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        [self.x + x, self.y + y, w, h]
    }
    pub fn viewport(self) -> Rect {
        self.rect(16., 16., 220., 173.)
    }
    pub fn type_field(self) -> Rect {
        self.rect(56., 65., 143., 16.)
    }
    pub fn ghost(self, i: usize) -> Rect {
        self.rect(53. + 20. * i as f32, 87., 18., 18.)
    }
    /// Поле пункта назначения; список открывается на `topPos + 105`.
    pub fn suggestions(self) -> Rect {
        self.rect(77. + 4., 95., 117., 10.)
    }
    pub fn inventory(self, slot: u32) -> Rect {
        let row = if slot < 9 { 3 } else { (slot - 9) / 9 };
        self.rect(
            45. + 18. * (slot % 9) as f32,
            139. + 18. * row as f32 + if slot < 9 { 4. } else { 0. },
            18.,
            18.,
        )
    }
}
pub(super) fn hit([x, y]: [f32; 2], [a, b, w, h]: Rect) -> bool {
    x >= a && y >= b && x < a + w && y < b + h
}
pub(super) fn intersect(a: Rect, b: Rect) -> Option<Rect> {
    let x = a[0].max(b[0]);
    let y = a[1].max(b[1]);
    let w = (a[0] + a[2]).min(b[0] + b[2]) - x;
    let h = (a[1] + a[3]).min(b[1] + b[3]) - y;
    (w > 0. && h > 0.).then_some([x, y, w, h])
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum FieldKind {
    Text,
    Integer,
    Value,
    ReadOnly,
}
#[derive(Clone, Copy, Debug)]
pub(super) struct Field {
    pub i: usize,
    pub x: f32,
    pub width: f32,
    pub kind: FieldKind,
}
impl Field {
    pub fn rect(self, s: Sheet) -> Rect {
        s.rect(77. + self.x, 87., self.width, 18.)
    }
}
const fn field(i: usize, x: f32, width: f32, kind: FieldKind) -> Field {
    Field { i, x, width, kind }
}

pub(super) fn fields(edit: &Edit) -> &'static [Field] {
    use FieldKind::*;
    const NAME: &[Field] = &[field(0, 0., 121., Text)];
    const THROTTLE: &[Field] = &[field(0, 0., 50., Value)];
    const AMOUNT: &[Field] = &[field(0, 0., 31., Value), field(1, 36., 85., Value)];
    const TIME: &[Field] = &[
        field(0, 0., 16., Value),
        field(1, 18., 16., Value),
        field(2, 52., 62., Value),
    ];
    // Original order is [operator, count, unit]; i selects the actual
    // Rust condition value, not the screen column.
    const ITEM: &[Field] = &[
        field(1, 0., 24., Value),
        field(0, 29., 41., Integer),
        field(2, 71., 50., Value),
    ];
    const FLUID: &[Field] = &[
        field(1, 0., 24., Value),
        field(0, 29., 41., Integer),
        field(2, 71., 50., ReadOnly),
    ];
    const LINK: &[Field] = &[field(0, 20., 101., Value)];
    match edit {
        Edit::Instruction(_, Instr::Go(_) | Instr::Title(_) | Instr::Fetch(_)) => NAME,
        Edit::Instruction(_, Instr::Throttle(_)) => THROTTLE,
        Edit::Condition(
            _,
            _,
            _,
            Condition::Delay(..) | Condition::Idle(..) | Condition::Passengers(..),
        ) => AMOUNT,
        Edit::Condition(_, _, _, Condition::Time(..)) => TIME,
        Edit::Condition(_, _, _, Condition::Item(..)) => ITEM,
        Edit::Condition(_, _, _, Condition::Fluid(..)) => FLUID,
        Edit::Condition(_, _, _, Condition::Link(..)) => LINK,
        _ => &[],
    }
}

pub(super) fn height(e: &Entry) -> f32 {
    HEADER
        + if e.instr.travels() {
            24. + 18. * e.conditions.iter().map(Vec::len).max().unwrap_or(0) as f32
        } else {
            4.
        }
}
pub(super) fn add_top(entries: &[Entry]) -> f32 {
    if entries.is_empty() {
        25.
    } else {
        24. + entries.iter().map(|e| height(e) + 10.).sum::<f32>()
    }
}
pub(super) fn max_vertical(entries: &[Entry]) -> f32 {
    (add_top(entries) + 16. - 189.).max(0.)
}

pub(super) fn field_width(text: f32, has_item: bool, min: f32) -> f32 {
    (text.ceil() + if has_item { 36. } else { 16. }).clamp(min, 150.)
}
/// The arrow can also reveal the trailing add control when even one long
/// translated condition uses all available space.
pub(super) fn columns(widths: &[f32]) -> Vec<f32> {
    let mut offsets = vec![0.];
    let mut end = 0.;
    for &w in widths {
        end += w + 10.;
        offsets.push(end);
    }
    let plus = if widths.len() < MAX_OR { 16. } else { 0. };
    let max = (end + plus - (CONDITIONS_RIGHT - CONTENT_START)).max(0.);
    for offset in &mut offsets {
        *offset = offset.min(max);
    }
    offsets.dedup();
    offsets
}
