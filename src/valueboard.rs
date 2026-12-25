//! Доска значений Create, окошко значения на блоке и подсказка к нему.
//!
//! Create (MIT) — ValueSettingsScreen, ValueSettingsBoard, ValueSettingsFormatter,
//! ValueSettingsClient (подсказка), ScrollValueRenderer, FilteringRenderer (количество),
//! ValueBox (TextValueBox, IconValueBox, ItemValueBox),
//! ValueBoxTransform, CenteredSideValueBoxTransform, DirectionalExtenderScrollOptionSlot,
//! CartAssemblerValueBoxTransform, BrassTunnelModeSlot, BrassDiodeScrollSlot, MotorValueBox,
//! SteamEngineValueBox (поворот); координаты текстур — AllGuiTextures и AllIcons.
//! Сами текстуры берутся из jar.

use mod_api::{BlockEntityDrawContext, DrawContext};
use rapier3d_f64::glamx::{DVec3, IVec3, Vec3};

const TEX: &str = "create:gui/value_settings";
pub(crate) const ICONS: &str = "create:gui/icons";
const INK: u32 = 0xFF_442000;
const PALE: u32 = 0xFF_DDDDDD;

/// `ValueSettingsBoard`: ряды значений `0..=max` с отметками через `step`.
pub(crate) struct Spec {
    pub title: String,
    /// Подпись ряда и жирная ли она.
    pub rows: Vec<(String, bool)>,
    pub max: i32,
    pub step: i32,
    /// `ScrollOptionSettingsFormatter`: клетки значков в `create:gui/icons`; пусто — числа.
    pub icons: &'static [[u8; 2]],
    pub tip: String,
}

/// Раскладка доски (`init`); `x`, `y` — `guiLeft`, `guiTop`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Layout {
    icon: bool,
    mile: i32,
    scale: i32,
    label: i32,
    bar: i32,
    width: i32,
    height: i32,
    max: i32,
    step: i32,
    rows: i32,
    /// `fattestLabel`.
    fattest: i32,
    pub x: i32,
    pub y: i32,
}

impl Layout {
    /// `text` — ширина строки в пикселях, `option` — подписи режимов.
    pub fn new(s: &Spec, options: &[String], text: impl Fn(&str) -> i32) -> Self {
        let icon = !s.icons.is_empty();
        let mile = if icon { 8 } else { 4 };
        let scale = if s.max > 128 { 1 } else { 2 };
        // Жирные буквы шире на пиксель.
        let label = s.rows.iter().map(|(t, bold)| text(t) + if *bold { t.chars().count() as i32 } else { 0 }).max().unwrap_or(0);
        let label = if icon { -18 } else { label };
        let bar = (s.max + 1) * scale + 1 + (s.max / s.step + 1) * mile;
        let fattest = options.iter().map(|t| text(t)).fold(text(&s.title).max(text(&s.tip)), i32::max);
        let rows = s.rows.len() as i32;
        Layout { icon, mile, scale, label, bar, width: label + 14 + bar + 10, height: rows * 11, max: s.max, step: s.step, rows, fattest, x: 0, y: 0 }
    }

    /// `getCoordinateOfValue`.
    pub fn at(&self, row: i32, column: i32) -> [f32; 2] {
        let mut x = (self.x + ((column.max(1) - 1) / self.step) * self.mile + column * self.scale) as f32 + 1.5;
        x += (self.label + 18) as f32;
        if column % self.step == 0 {
            x += (self.mile / 2) as f32;
        }
        if column > 0 {
            x += self.mile as f32;
        }
        [x, self.y as f32 + (row as f32 + 0.5) * 11.0 - 0.5]
    }

    /// `getClosestCoordinate`: ближайшие ряд и столбец; `milestones` (Shift) — только отметки.
    pub fn closest(&self, mouse: [f32; 2], milestones: bool) -> (i32, i32) {
        let mouse = mouse.map(|m| m.trunc());
        let nearest = |n: i32, diff: &dyn Fn(i32) -> f32| {
            let (mut best, mut i) = (f32::MAX, 0);
            while i < n {
                let d = diff(i);
                if best < d {
                    break;
                }
                best = d;
                i += 1;
            }
            i - 1
        };
        let row = nearest(self.rows, &|r| (self.at(r, 0)[1] - mouse[1]).abs());
        let k = if milestones { self.step } else { 1 };
        let column = nearest(self.max + 1, &|c| (self.at(row, c * k)[0] - mouse[0]).abs());
        (row, (column * k).min(self.max))
    }

    /// `mouseScrolled`: столбец после поворота колеса.
    pub fn scrolled(&self, column: i32, up: bool, shift: bool) -> i32 {
        let by = if shift { self.step } else { 1 };
        (column + if up { by } else { -by }).clamp(0, self.max)
    }

    fn additional(&self) -> i32 {
        if self.icon { 46 } else { 33 }
    }
    fn tip_offset(&self) -> i32 {
        (self.fattest + 10 - (self.width + 13)).max(0) / 2
    }
    fn background(&self) -> i32 {
        (self.width + 13).max(self.fattest + 10)
    }

    /// Create сам ставит курсор на текущее значение. Horizon двигать курсор не даёт, поэтому
    /// доска встаёт так, чтобы значение оказалось под курсором, но не выходит за экран.
    pub fn place(&mut self, mouse: [f32; 2], cell: (i32, i32), screen: [f32; 2]) {
        (self.x, self.y) = (0, 0);
        let p = self.at(cell.0, cell.1);
        let left = 11 + self.tip_offset();
        let right = screen[0] as i32 - (self.background() - left);
        let bottom = screen[1] as i32 - (self.height + self.additional() - 16);
        self.x = ((mouse[0] - p[0]).round() as i32).min(right).max(left);
        self.y = ((mouse[1] - p[1]).round() as i32).min(bottom).max(18);
    }
}

fn blit(draw: &mut dyn DrawContext, uv: [i32; 2], size: [i32; 2], at: [i32; 2]) {
    stretch(draw, [uv[0], uv[1], size[0], size[1]], [at[0], at[1], size[0], size[1]]);
}

fn stretch(draw: &mut dyn DrawContext, src: [i32; 4], dst: [i32; 4]) {
    if dst[2] > 0 && dst[3] > 0 {
        draw.sprite(TEX, src.map(|v| v as f32), dst.map(|v| v as f32), None);
    }
}

/// `UIRenderHelper.drawCropped`; шире текстуры (256) она повторяется.
fn cropped(draw: &mut dyn DrawContext, uv: [i32; 2], dst: [i32; 4]) {
    let mut done = 0;
    while done < dst[2] {
        let u = (uv[0] + done) % 256;
        let w = (dst[2] - done).min(256 - u);
        blit(draw, [u, uv[1]], [w, dst[3]], [dst[0] + done, dst[1]]);
        done += w;
    }
}

/// `renderBrassFrame`.
fn frame(draw: &mut dyn DrawContext, x: i32, y: i32, w: i32, h: i32) {
    blit(draw, [65, 9], [4, 4], [x, y]);
    blit(draw, [70, 9], [4, 4], [x + w - 4, y]);
    blit(draw, [65, 19], [4, 4], [x, y + h - 4]);
    blit(draw, [70, 19], [4, 4], [x + w - 4, y + h - 4]);
    if h > 8 {
        stretch(draw, [65, 14, 3, 4], [x, y + 4, 3, h - 8]);
        stretch(draw, [71, 14, 3, 4], [x + w - 3, y + 4, 3, h - 8]);
    }
    if w > 8 {
        cropped(draw, [0, 24], [x + 4, y, w - 8, 3]);
        cropped(draw, [0, 27], [x + 4, y + h - 3, w - 8, 3]);
    }
}

fn text(draw: &mut dyn DrawContext, s: &str, x: i32, y: i32, color: u32) {
    draw.text(s, [x as f32, y as f32], color, false);
}

/// `renderBackground` и `renderWindow`. `ticks` — сколько тиков доска открыта, `cell` —
/// выбранные ряд и столбец, `cursor` — подпись выбранного.
pub(crate) fn render(draw: &mut dyn DrawContext, s: &Spec, l: &Layout, ticks: f32, cell: (i32, i32), cursor: &str) {
    let size = draw.size();
    let dark = (80.0 * (ticks / 20.0).min(1.0)) as u32;
    draw.fill([0.0, 0.0, size[0], size[1]], dark << 24 | 0x101010);

    let width = |draw: &dyn DrawContext, t: &str| draw.text_width(t).round() as i32;
    let (x, y) = (l.x, l.y);
    let bg = l.background();
    let fade = (bg as f32 * (ticks / 4.0).clamp(0.0, 1.0)) as i32;
    let start = (bg - fade) / 2 - l.tip_offset();
    let add = l.additional();
    let outer = [80, 9, 1, 1];
    stretch(draw, outer, [x - 11 + start, y - 17, fade, l.height + add]);
    stretch(draw, outer, [x - 10 + start, y - 18, fade - 2, 1]);
    stretch(draw, outer, [x - 10 + start, y - 17 + l.height + add, fade - 2, 1]);
    let middle = x - 11 - l.tip_offset() + bg / 2;
    if fade > l.fattest {
        let (a, b) = (width(draw, &s.title), width(draw, &s.tip));
        text(draw, &s.title, middle - a / 2, y - 14, PALE);
        text(draw, &s.tip, middle - b / 2, y + l.height + add - 27, PALE);
    }

    frame(draw, x + l.label + 14, y - 3, l.bar + 8, l.height + 5);
    stretch(draw, [75, 9, 1, 1], [x + l.label + 17, y, l.bar + 2, l.height - 1]);
    for (i, (label, bold)) in s.rows.iter().enumerate() {
        let y = y + i as i32 * 11;
        let bar = x + l.label + 18;
        if !l.icon {
            cropped(draw, [0, 31], [x - 4, y, l.label + 8, 11]);
            let mut w = 0;
            while w < l.bar {
                cropped(draw, [7, 0], [bar + w, y + 1, 248.min(l.bar - w), 8]);
                w += 248;
            }
            if *bold {
                // Жирный шрифт: та же буква ещё раз на пиксель правее.
                let mut at = x;
                for c in label.chars() {
                    let c = c.to_string();
                    text(draw, &c, at, y + 1, INK);
                    text(draw, &c, at + 1, y + 1, INK);
                    at += width(draw, &c) + 1;
                }
            } else {
                text(draw, label, x, y + 1, INK);
            }
        }
        for k in 0..=l.max / l.step {
            let at = [bar + k * (l.mile + l.step * l.scale), y + 1];
            if l.icon { blit(draw, [75, 14], [13, 8], at) } else { blit(draw, [0, 0], [7, 8], at) }
        }
    }
    if !l.icon {
        frame(draw, x - 7, y - 3, l.label + 14, l.height + 5);
    }
    if ticks < 1.0 {
        return;
    }

    let p = l.at(cell.0, cell.1);
    let tw = width(draw, cursor);
    let w = (if l.icon { 16 } else { tw }) / 2 * 2 + 3;
    let (cx, cy) = (p[0] as i32 - w / 2, p[1] as i32 - 7);
    if let Some(&[u, v]) = s.icons.get(cell.1 as usize) {
        blit(draw, [0, 44], [22, 20], [cx - 2, cy - 3]);
        let src = [u as f32 * 16.0, v as f32 * 16.0, 16.0, 16.0];
        draw.sprite(ICONS, src, [(cx + 1) as f32, (cy - 1) as f32, 16.0, 16.0], Some(INK));
        if fade > l.fattest {
            text(draw, cursor, x - 11 - l.tip_offset() + (bg - tw) / 2, y + l.height + add - 40, 0xFF_FBDC7D);
        }
        return;
    }
    blit(draw, [0, 9], [3, 14], [cx - 3, cy]);
    cropped(draw, [4, 9], [cx, cy, w, 14]);
    blit(draw, [61, 9], [3, 14], [cx + w, cy]);
    text(draw, cursor, cx + 2, cy + 3, INK);
}

// ───────────────────────── подсказка (ValueSettingsClient) ─────────────────────────

/// Подсказка внизу экрана: разгон, показ и угасание.
#[derive(Default)]
pub(crate) struct Hover {
    warmup: i32,
    ticks: i32,
    pub lines: Vec<(String, u32)>,
}

impl Hover {
    /// `tick`; `aimed` — окошко под прицелом и экран закрыт (`showHoverTip`).
    pub fn tick(&mut self, aimed: bool) {
        self.warmup = (self.warmup - 1).max(0);
        self.ticks = (self.ticks - 1).max(0);
        if !aimed {
            return;
        }
        if self.warmup < 6 {
            self.warmup += 2;
            return;
        }
        self.warmup += 1;
        self.ticks = if self.ticks == 0 { 11 } else { self.ticks.max(6) };
    }

    pub fn alpha(&self) -> f32 {
        if self.ticks > 5 { (11 - self.ticks) as f32 / 5.0 } else { (self.ticks as f32 / 5.0).min(1.0) }
    }

    pub fn render(&self, draw: &mut dyn DrawContext) {
        let a = (self.alpha() * 255.0) as u32;
        // Почти прозрачный текст Minecraft рисует непрозрачным — пропускаем.
        if a < 4 {
            return;
        }
        let size = draw.size();
        let mut y = (size[1] as i32 - 75 - self.lines.len() as i32 * 12) as f32;
        for (t, c) in &self.lines {
            let w = draw.text_width(t).round() as i32;
            draw.text(t, [(size[0] as i32 / 2 - w / 2) as f32, y], a << 24 | (c & 0xFF_FFFF), true);
            y += 12.0;
        }
    }
}

// ───────────────────────── окошко на блоке (ValueBox) ─────────────────────────

/// Что показывает окошко: число (`TextValueBox`) или значок (`IconValueBox`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Content {
    Text(String),
    Icon([u8; 2]),
}

/// Окошко на грани `face` блока `pos`, на которую смотрит игрок.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Shown {
    pub pos: IVec3,
    pub face: IVec3,
    /// Середина в клетке блока.
    pub center: DVec3,
    pub up: IVec3,
    pub content: Content,
    /// Прицел попал в само окошко — вокруг него рамка.
    pub hit: bool,
    /// `getOverrideColor`.
    pub color: Option<u32>,
}

/// Куда смотрит верх надписи окошка по умолчанию (`Sided.rotate`).
pub(crate) fn default_up(face: IVec3) -> IVec3 {
    match face.y {
        1 => IVec3::NEG_Z,
        -1 => IVec3::Z,
        _ => IVec3::Y,
    }
}

pub(crate) fn submit(draw: &mut dyn BlockEntityDrawContext, b: &Shown) {
    let (n, up) = (b.face.as_vec3(), b.up.as_vec3());
    let right = up.cross(n);
    let c = b.center.as_vec3();
    // Квадрат со стороной `side`, поднятый над окошком на `out`.
    let quad = |side: f32, out: f32| {
        let (o, r, u) = (c + n * out, right * side / 2.0, up * side / 2.0);
        [o - r + u, o - r - u, o + r - u, o + r + u].map(|p| p.to_array())
    };
    let cell = |[u, v]: [u8; 2]| [u as f32, v as f32, u as f32 + 1.0, v as f32 + 1.0];
    draw.still();
    if b.hit {
        // `VALUE_BOX_HOVER_6PX`.
        draw.quad(ICONS, quad(1.005, 0.5 / 16.0 * 1.005), cell([2, 8]), 0xFFFFFF);
    }
    match &b.content {
        Content::Icon(i) => {
            draw.quad(ICONS, quad(0.25, 5.0 / 128.0), cell(*i), b.color.unwrap_or(0xFFFFFF));
        }
        Content::Text(t) => {
            let t = mod_api::Text::literal(t.as_str());
            let w = draw.text_width(&t).unwrap_or(0.0).round() as i32;
            if w <= 0 {
                return;
            }
            let ([x, y], k) = text_place(w);
            draw.push();
            draw.translate((c + n * (5.0 / 128.0)).to_array());
            // Наружу — +Z, вправо — +X, вверх — +Y.
            let (yaw, pitch) = match b.face.y {
                1 => (crate::transport::horizontal_angle(-b.up), -90.0),
                -1 => (crate::transport::horizontal_angle(b.up), 90.0),
                _ => (crate::transport::horizontal_angle(b.face), 0.0),
            };
            draw.rotate_about([0.0, 1.0, 0.0], yaw, [0.0; 3]);
            draw.rotate_about([1.0, 0.0, 0.0], pitch, [0.0; 3]);
            if b.face.y == 0 && b.up != IVec3::Y {
                let r = Vec3::Y.cross(n);
                draw.rotate_about([0.0, 0.0, 1.0], (-up.dot(r)).atan2(up.y).to_degrees(), [0.0; 3]);
            }
            draw.scale([3.0 / 128.0, -3.0 / 128.0, 1.0 / 128.0]);
            draw.translate([x, y, 0.0]);
            draw.scale([k, k, 1.0]);
            let _ = draw.text(&t, [0.0, 0.0], b.color.unwrap_or(0xEDEDED), true, b.color.is_none().then_some(0x333333));
            draw.pop();
        }
    }
}

/// Количество у предмета фильтра (`ItemValueBox.renderContents`); поза — окошко без масштаба.
pub(crate) fn submit_count(draw: &mut dyn BlockEntityDrawContext, label: &str, is_filter: bool, block3d: bool) {
    let t = mod_api::Text::literal(label);
    let w = draw.text_width(&t).unwrap_or(0.0);
    let shift = if is_filter { [-5.0, 8.0, 0.0] } else { [-7.0, 10.0, if block3d { 10.25 } else { 0.0 }] };
    let star = if label == "*" { [-1.0, 3.0] } else { [0.0; 2] };
    draw.push();
    draw.scale([-1.0 / 128.0; 3]);
    draw.translate([17.5 - w + shift[0] + star[0], -5.0 + shift[1] + star[1], 7.0 + shift[2]]);
    draw.scale([1.5; 3]);
    let _ = draw.text(&t, [0.0, 0.0], if is_filter { 0xFFFFFF } else { 0xEDEDED }, true, Some(0x333333));
    draw.pop();
}

/// `TextValueBox.renderContents`: сдвиг и масштаб надписи шириной `w`.
fn text_place(w: i32) -> ([f32; 2], f32) {
    let single = w < 10;
    let k = 9.0 / w as f32 / if single { 2.0 } else { 1.0 };
    let margin = (w - 9) as f32 / 2.0;
    let (dx, dy) = if single { ((w / 2) as f32, -margin) } else { (0.0, margin) };
    ([-4.0 + dx * k, -3.75 + dy * k], k)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(max: i32, step: i32, rows: &[&str], icons: &'static [[u8; 2]]) -> Spec {
        Spec { title: "t".into(), rows: rows.iter().map(|r| ((*r).into(), false)).collect(), max, step, icons, tip: "tip".into() }
    }
    fn lay(s: &Spec) -> Layout {
        Layout::new(s, &[], |t| t.chars().count() as i32 * 6)
    }

    /// Каждое значение каждого ряда выбирается ровно своей точкой, в том числе по целым пикселям.
    #[test]
    fn every_value_is_picked_at_its_own_coordinate() {
        static ICON: [[u8; 2]; 3] = [[0, 0]; 3];
        for s in [
            spec(256, 32, &["a", "b"], &[]),
            spec(180, 45, &["a", "b"], &[]),
            spec(99, 16, &["a", "b"], &[]),
            spec(60, 10, &["a", "b", "c"], &[]),
            spec(15, 1, &["a"], &[]),
            spec(2, 1, &["a"], &ICON),
        ] {
            let mut l = lay(&s);
            l.place([300.0, 170.0], (0, 0), [900.0, 500.0]);
            for row in 0..s.rows.len() as i32 {
                for c in 0..=s.max {
                    assert_eq!(l.closest(l.at(row, c), false), (row, c), "max {}", s.max);
                }
            }
        }
    }

    #[test]
    fn coordinates_follow_create() {
        // Мотор: шкала по 1 пикселю, отметка каждые 32, ширина подписи 6.
        let l = lay(&spec(256, 32, &["a", "b"], &[]));
        assert_eq!((l.bar, l.width, l.height), (257 + 1 + 36, 6 + 14 + 294 + 10, 22));
        assert_eq!(l.at(0, 0), [1.5 + 24.0 + 2.0, 5.0]);
        assert_eq!(l.at(1, 1), [2.5 + 24.0 + 4.0, 16.0]);
        assert_eq!(l.at(0, 32), [33.5 + 24.0 + 2.0 + 4.0, 5.0]);
        assert_eq!(l.at(0, 33), [34.5 + 24.0 + 4.0 + 4.0, 5.0]);
    }

    #[test]
    fn shift_keeps_to_marks_and_scroll_stops_at_the_ends() {
        let l = lay(&spec(99, 16, &["a", "b"], &[]));
        assert_eq!(l.closest(l.at(1, 30), true), (1, 32));
        assert_eq!(l.closest([9000.0, 0.0], true), (0, 99));
        assert_eq!(l.scrolled(90, true, true), 99);
        assert_eq!(l.scrolled(1, false, true), 0);
        assert_eq!(l.scrolled(5, true, false), 6);
    }

    #[test]
    fn board_stays_on_screen() {
        let mut l = lay(&spec(256, 32, &["a", "b"], &[]));
        for m in [[0.0, 0.0], [427.0, 240.0], [213.0, 120.0]] {
            l.place(m, (1, 256), [427.0, 240.0]);
            assert!(l.x >= 11 && l.x - 11 + l.background() <= 427, "{l:?}");
            assert!(l.y >= 18 && l.y - 16 + l.height + 33 <= 240, "{l:?}");
        }
    }

    #[test]
    fn hover_tip_warms_up_and_fades() {
        let mut h = Hover::default();
        for _ in 0..5 {
            h.tick(true);
        }
        assert_eq!(h.ticks, 0);
        for _ in 0..12 {
            h.tick(true);
        }
        assert_eq!(h.alpha(), 1.0);
        for _ in 0..6 {
            h.tick(false);
        }
        assert_eq!(h.alpha(), 0.0);
    }

    #[test]
    fn text_fills_the_box() {
        // Надпись шириной 18: по ширине ровно 9 единиц, по высоте — посередине.
        let ([x, y], k) = text_place(18);
        assert_eq!((x, k), (-4.0, 0.5));
        assert_eq!(y, -3.75 + 4.5 * 0.5);
    }
}
