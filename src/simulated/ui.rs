//! `AltitudeSensorScreen` and `ModulatingLinkedReceiverScreen`.

use super::*;
use crate::address::Address;
use crate::createui::{self, MOD_ID, UI_SIM, UiMsg};
use mod_api::{DrawContext, SoundPlay, Text, text::TextStyle};

const BAR: f32 = 200.0;
const SIZE: [f32; 2] = [182.0, 99.0];
const BAND: f32 = 119.0;
/// `SimColors`.
const WOODEN_BROWN: u32 = 0xFF8E_6F49;
const OFF_WHITE: u32 = 0xFFDD_DDDD;
const LEFT: usize = 0;
const RIGHT: usize = 1;

enum Kind {
    /// Low and high signal height, what they look like, and which one is held.
    Altitude { value: [f32; 2], old: [f32; 2], now: [f32; 2], held: Option<usize>, step: i32, room: (i32, i32) },
    /// Ranges, ticks since the last change, the nearest transmitter.
    Ranges { range: [i32; 2], idle: Option<u32>, near: f64, down: bool, sounded: bool },
    /// `NameplateScreen`: the line, the plate's colour and that of its text.
    Name { line: Address, plate: String, color: u32 },
}

struct View {
    pos: IVec3,
    kind: Kind,
    origin: [f32; 2],
    ticks: u32,
}

#[derive(Default)]
struct Ui {
    open: Option<IVec3>,
    view: Option<View>,
    out: Vec<UiMsg>,
    close: bool,
}

static UI: LazyLock<Mutex<Ui>> = LazyLock::new(Default::default);

fn state() -> std::sync::MutexGuard<'static, Ui> {
    UI.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn open(pos: IVec3) {
    state().open = Some(pos);
}

/// Send a message with the next tick.
pub(super) fn send(m: UiMsg) {
    state().out.push(m);
}

pub(super) fn clear() {
    *state() = Ui::default();
}

fn message(v: &View) -> UiMsg {
    let mut m = UiMsg::at(UI_SIM, v.pos);
    match &v.kind {
        Kind::Altitude { value, .. } => m.state = format!("{} {}", value[RIGHT], value[LEFT]),
        Kind::Ranges { range, .. } => (m.a, m.b) = (range[0], range[1]),
        Kind::Name { line, .. } => m.state = line.value.clone(),
    }
    m
}

pub(crate) fn closing() {
    diagram_ui::closing();
    let mut u = state();
    if let Some(v) = u.view.take() {
        u.out.push(message(&v));
    }
}

fn load(host: &dyn ClientHost, pos: IVec3) -> Option<Kind> {
    let level = host.local_player()?.entity().level(host)?;
    let s = super::state_at(host, level, pos)?;
    let data = host.block_entity(level, pos.to_array())?.data(host).unwrap_or_default();
    match kinetics::block_of(&s) {
        ALTITUDE => {
            let value = [float(&data, sensors::LOW, 0.0), float(&data, sensors::HIGH, 1.0)];
            Some(Kind::Altitude { value, old: value, now: value, held: None, step: 0, room: level.height(host).unwrap_or((-64, 384)) })
        }
        MODULATING => {
            let (min, max, near) = receivers::shown(&data);
            Some(Kind::Ranges { range: [min, max], idle: None, near, down: false, sounded: false })
        }
        b if nameplate::is_plate(b) => {
            let mut line = Address::with_max(&nameplate::text(&data), 128);
            line.focused = true;
            Some(Kind::Name { line, plate: b.strip_prefix("simulated:")?.to_owned(), color: nameplate::dark(&data) })
        }
        _ => None,
    }
}

pub(super) fn tick(host: &mut dyn ClientHost) {
    let asked = state().open.take();
    if let Some(pos) = asked
        && let Some(kind) = load(&*host, pos)
        && host.mod_screen_open(MOD_ID)
    {
        state().view = Some(View { pos, kind, origin: [0.0; 2], ticks: 0 });
    }
    let watched = state().view.as_ref().map(|v| v.pos);
    let fresh = watched.and_then(|p| load(&*host, p));
    let close = {
        let mut u = state();
        let mut send = None;
        if let Some(v) = &mut u.view {
            v.ticks += 1;
            match &mut v.kind {
                Kind::Altitude { value, old, now, .. } => {
                    *old = *now;
                    for i in 0..2 {
                        now[i] += (value[i] - now[i]) * 0.85;
                    }
                }
                Kind::Ranges { idle, near, sounded, .. } => {
                    *sounded = false;
                    if let Some(Kind::Ranges { near: n, .. }) = fresh {
                        *near = n;
                    }
                    *idle = idle.map(|i| i + 1);
                }
                Kind::Name { .. } => {}
            }
            if matches!(v.kind, Kind::Ranges { idle: Some(20..), .. }) {
                send = Some(message(v));
                if let Kind::Ranges { idle, .. } = &mut v.kind {
                    *idle = None;
                }
            }
        }
        u.out.extend(send);
        std::mem::take(&mut u.close)
    };
    if watched.is_some() && (close || host.mod_screen() != Some(MOD_ID)) {
        closing();
        if close && host.mod_screen() == Some(MOD_ID) {
            host.mod_screen_close(MOD_ID);
        }
    }
    let out = std::mem::take(&mut state().out);
    if let Some(token) = createui::TO_SERVER_UI.get() {
        for m in out {
            let _ = token.send(host, &m);
        }
    }
}

fn inside(m: [f32; 2], at: [f32; 2], size: [f32; 2]) -> bool {
    m[0] >= at[0] && m[0] < at[0] + size[0] && m[1] >= at[1] && m[1] < at[1] + size[1]
}

/// Where a handle of the altitude window is.
fn grabby(origin: [f32; 2], side: usize, value: f32) -> [f32; 2] {
    let x = if side == LEFT { 3.0 } else { 28.0 } - 6.0;
    [origin[0] + x, origin[1] + 3.0 - 8.0 + ((1.0 - value) * BAR).trunc()]
}

/// The scroll field of the ranges under the pointer.
fn field(origin: [f32; 2], m: [f32; 2]) -> Option<usize> {
    [55.0, 132.0].iter().position(|x| inside(m, [origin[0] + x, origin[1] + 47.0], [26.0, 16.0]))
}

fn confirm(origin: [f32; 2]) -> [f32; 2] {
    [origin[0] + SIZE[0] - 33.0, origin[1] + SIZE[1] - 24.0]
}

/// `ScrollInput.mouseScrolled` with a shift step of ten, and the two pushing each other.
fn scrolled(range: &mut [i32; 2], i: usize, up: bool, shift: bool) -> bool {
    let old = range[i];
    let mut v = old + if up { 1 } else { -1 } * if shift { 10 } else { 1 };
    if shift {
        v -= v % 10;
    }
    range[i] = v.clamp(1, receivers::LIMIT);
    if i == 0 {
        range[1] = range[1].max(range[0]);
    } else {
        range[0] = range[0].min(range[1]);
    }
    range[i] != old
}

pub(crate) fn scroll(host: &dyn ClientHost, m: [f32; 2], dy: f64) -> bool {
    let mut u = state();
    let Some(v) = &mut u.view else { return false };
    let origin = v.origin;
    if let Kind::Ranges { range, idle, sounded, .. } = &mut v.kind
        && dy != 0.0
        && let Some(i) = field(origin, m)
    {
        let shift = host.is_key_down("key.keyboard.left.shift") || host.is_key_down("key.keyboard.right.shift");
        if scrolled(range, i, dy > 0.0, shift) {
            *idle = Some(0);
            if !std::mem::replace(sounded, true) {
                let pitch = 1.5 + 0.1 * (range[i] - 1) as f32 / receivers::LIMIT as f32;
                let _ = host.play_local_sound(&SoundPlay::ui("create:scroll_value").with_volume(0.25).with_pitch(pitch), 0);
            }
        }
    }
    true
}

pub(crate) fn mouse(host: &dyn ClientHost, m: [f32; 2], button: i32, up: bool) -> bool {
    if diagram_ui::mouse(host, m, button, !up) {
        return true;
    }
    let mut u = state();
    let Some(v) = &mut u.view else { return false };
    let origin = v.origin;
    let mut done = false;
    match &mut v.kind {
        Kind::Altitude { now, held, .. } => {
            *held = if up { None } else { [LEFT, RIGHT].into_iter().find(|&i| inside(m, grabby(origin, i, now[i]), [26.0, 16.0])) };
        }
        Kind::Ranges { down, .. } if button == 0 => {
            *down = !up;
            done = !up && inside(m, confirm(origin), [18.0; 2]);
        }
        Kind::Name { .. } => done = !up && button == 0 && inside(m, origin, [200.0, 20.0]),
        Kind::Ranges { .. } => {}
    }
    if done {
        u.close = true;
        let _ = host.play_local_sound(&SoundPlay::ui("minecraft:ui.button.click"), 0);
    }
    true
}

pub(crate) fn typed(host: &dyn ClientHost, c: char) -> bool {
    let mut u = state();
    let Some(v) = &mut u.view else { return false };
    if let Kind::Name { line, .. } = &mut v.kind {
        let old = line.clone();
        line.typed(c);
        keep_short(host, line, old);
    }
    true
}

/// A line is as wide as 122 pixels at most.
fn keep_short(host: &dyn ClientHost, line: &mut Address, old: Address) {
    if host.text_width(&Text::literal(line.value.as_str())).unwrap_or_default() > 122 {
        *line = old;
    }
}

pub(crate) fn key(host: &dyn ClientHost, k: &str, mods: u32) -> bool {
    if k == "key.keyboard.e" && diagram_ui::close() {
        return true;
    }
    let mut u = state();
    if u.view.is_none() || k == "key.keyboard.escape" {
        return false;
    }
    if let Some(View { kind: Kind::Name { line, .. }, .. }) = &mut u.view {
        if !matches!(k, "key.keyboard.enter" | "key.keyboard.keypad.enter" | "key.keyboard.down") {
            let old = line.clone();
            line.key(host, k, mods);
            keep_short(host, line, old);
        }
        return true;
    }
    if k == "key.keyboard.e" {
        u.close = true;
    }
    true
}

/// `updateValues`: the held handle goes to `at`; with Ctrl the other keeps its distance.
fn drag(value: &mut [f32; 2], held: usize, at: f32, both: bool) -> bool {
    let change = if both { at - value[held] } else { 0.0 };
    if value.iter().any(|v| !(0.0..=1.0).contains(&(v + change))) {
        return false;
    }
    value[held] = at;
    value[1 - held] += change;
    true
}

pub(crate) fn render(host: &dyn ClientHost, draw: &mut dyn DrawContext, m: [f32; 2]) {
    diagram_ui::render(host, draw, m);
    let mut u = state();
    let Some(v) = &mut u.view else { return };
    let [w, h] = draw.size();
    let ticks = v.ticks;
    match &mut v.kind {
        Kind::Altitude { value, old, now, held, step, room } => {
            v.origin = [(w / 2.0).trunc() - 21.0, (h / 2.0).trunc() - 103.0];
            if let Some(i) = *held {
                let at = (1.0 - (m[1] - v.origin[1] - 3.0) / BAR).clamp(0.0, 1.0);
                let both = host.is_key_down("key.keyboard.left.control") || host.is_key_down("key.keyboard.right.control");
                if at != value[i] && drag(value, i, at, both) && *step != (at * 15.0) as i32 {
                    *step = (at * 15.0) as i32;
                    let _ = host.play_local_sound(&SoundPlay::ui("minecraft:block.lever.click").with_volume(0.2).with_pitch(0.25 + at * 0.5), 0);
                }
            }
            let _ = old;
            altitude(host, draw, m, v.origin, ticks, *value, *now, *held, *room);
        }
        Kind::Ranges { range, near, down, .. } => {
            v.origin = [((w - SIZE[0]) / 2.0).trunc() - 20.0, ((h - SIZE[1]) / 2.0).trunc()];
            ranges(host, draw, m, v.origin, *range, *near, *down);
        }
        Kind::Name { line, plate, color } => {
            v.origin = [(w / 2.0).trunc() - 100.0, (h / 4.0).trunc() + 144.0];
            name(host, draw, m, v.origin, ticks, line, plate, *color);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn altitude(host: &dyn ClientHost, draw: &mut dyn DrawContext, m: [f32; 2], o: [f32; 2], ticks: u32, value: [f32; 2], now: [f32; 2], held: Option<usize>, room: (i32, i32)) {
    const IMAGE: &str = "simulated:gui/altitude_sensor";
    let [w, h] = draw.size();
    let dim = (80.0 * (ticks as f32 / 20.0).min(1.0)) as u32 * 0x100_0000 | 0x10_1010;
    draw.fill_gradient([0.0, 0.0, w, h], dim, dim);
    draw.sprite(IMAGE, [0.0, 0.0, 42.0, 206.0], [o[0], o[1], 42.0, 206.0], None);
    let (x, y) = ((w / 2.0).trunc() - 5.0, (h / 2.0).trunc() - 100.0);
    let [low, high] = now.map(|v| (v * BAR).trunc());
    if value[LEFT] > value[RIGHT] {
        draw.sprite(IMAGE, [48.0, BAR - high, 10.0, high], [x, y + BAR - high, 10.0, high], None);
    } else {
        draw.sprite(IMAGE, [48.0, 0.0, 10.0, BAR - high], [x, y, 10.0, BAR - high], None);
    }
    // From full at the height of the full signal to nothing at the other; the original's texture is
    // upside down here, which a plain gradient bar does not show.
    let (from, to) = (BAR - high, BAR - low);
    let rows = (to - from).abs() as i32;
    for i in 0..rows {
        let row = if to > from { from + i as f32 } else { from - 1.0 - i as f32 };
        let alpha = ((1.0 - (i as f32 + 0.5) / rows as f32) * 255.0) as u32;
        draw.sprite(IMAGE, [48.0, row, 10.0, 1.0], [x, y + row, 10.0, 1.0], Some(alpha << 24 | 0xFF_FFFF));
    }
    for i in [LEFT, RIGHT] {
        let at = grabby(o, i, now[i]);
        draw.sprite(IMAGE, [64.0, 0.0, 26.0, 16.0], [at[0], at[1], 26.0, 16.0], None);
    }
    for (i, middle) in [(LEFT, 7.0), (RIGHT, 35.0)] {
        let at = grabby(o, i, now[i]);
        let text = ((room.0 as f32 + value[i] * room.1 as f32) as i32).to_string();
        let lit = held == Some(i) || inside(m, at, [26.0, 16.0]);
        let left = o[0] + middle - (draw.text_width(&text) / 2.0).trunc();
        draw.text(&text, [left, at[1] + 4.0], if lit { OFF_WHITE } else { WOODEN_BROWN }, true);
    }
    let title = host.translate("simulated.gui.altitude_sensor.title").unwrap_or_default();
    let width = draw.text_width(&title);
    draw.text(&title, [o[0] - (width / 2.0).trunc() * 2.0 - 10.0, (h / 2.0).trunc() - 9.0], OFF_WHITE, true);
}

/// `distanceGuiOffset`.
fn offset(v: f64) -> f32 {
    (f64::from(BAND) * (v - 1.0) * 275.0 / (255.0 * (19.0 + v))).round() as f32
}

#[allow(clippy::too_many_arguments)]
fn name(host: &dyn ClientHost, draw: &mut dyn DrawContext, m: [f32; 2], button: [f32; 2], ticks: u32, line: &Address, plate: &str, color: u32) {
    let [w, h] = draw.size();
    let color = 0xFF00_0000 | color;
    draw.fill_gradient([0.0, 0.0, w, h], 0xC010_1010, 0xD010_1010);
    let title = host.translate("simulated.nameplate.edit").unwrap_or_default();
    let width = draw.text_width(&title);
    draw.text(&title, [(w / 2.0).trunc() - (width / 2.0).trunc(), 40.0], 0xFFFF_FFFF, true);
    // Eight tiles of 16 by 10 texels, two and a half times as large.
    let image = format!("simulated:block/nameplate/{plate}");
    let (x, y) = (w / 2.0, h / 2.0 - 26.0);
    for i in 0..8 {
        let u = [0.0, 8.0, 16.0][usize::from(i > 0) + usize::from(i == 7)];
        draw.sprite(&image, [u, 12.0, 16.0, 10.0], [x - 160.0 + 40.0 * i as f32, y - 5.75, 40.0, 25.0], None);
    }
    let left = x - 2.0 * (draw.text_width(&line.value) / 2.0).trunc();
    let to = |draw: &dyn DrawContext, i: usize| left + 2.0 * draw.text_width(&line.value[..i]);
    let (cursor, anchor) = line.marks();
    let (at, from) = (to(draw, cursor), to(draw, anchor));
    if cursor != anchor {
        draw.fill([at.min(from), y - 2.0, (at - from).abs(), 18.0], 0xFF00_00FF);
    }
    draw.text_scaled(&line.value, [left, y], color, false, 2.0);
    if ticks / 6 % 2 == 0 {
        if cursor == line.value.len() {
            draw.text_scaled("_", [at, y], color, false, 2.0);
        } else {
            draw.fill([at, y - 2.0, 2.0, 18.0], color);
        }
    }
    let sprite = if inside(m, button, [200.0, 20.0]) { "widget/button_highlighted" } else { "widget/button" };
    draw.sprite(sprite, [0.0, 0.0, 200.0, 20.0], [button[0], button[1], 200.0, 20.0], None);
    let done = host.translate("gui.done").unwrap_or_default();
    let width = draw.text_width(&done);
    draw.text(&done, [button[0] + 100.0 - (width / 2.0).trunc(), button[1] + 6.0], 0xFFFF_FFFF, true);
}

fn styled(s: String, color: &str, italic: bool) -> Text {
    let mut t = TextStyle::default();
    t.color = Some(color.to_owned());
    t.italic = Some(italic);
    Text::literal(s).with_style(t)
}

fn ranges(host: &dyn ClientHost, draw: &mut dyn DrawContext, m: [f32; 2], o: [f32; 2], range: [i32; 2], near: f64, down: bool) {
    const IMAGE: &str = "simulated:gui/modulating_linked_receiver";
    let [w, h] = draw.size();
    let tr = |k: &str| host.translate(&format!("simulated.gui.modulating_linked_receiver.{k}")).unwrap_or_default();
    draw.fill_gradient([0.0, 0.0, w, h], 0xC010_1010, 0xD010_1010);
    let (x, y) = (o[0], o[1]);
    draw.sprite(IMAGE, [0.0, 0.0, SIZE[0], SIZE[1]], [x, y, SIZE[0], SIZE[1]], None);
    let title = tr("title");
    draw.text(&title, [x + 87.0 - (draw.text_width(&title) / 2.0).trunc(), y + 4.0], 0xFF59_2424, false);
    for (i, (left, key)) in [(22.0, "min"), (99.0, "max")].into_iter().enumerate() {
        draw.text(&tr(key), [x + left, y + 51.0], 0xFFFF_FFEE, true);
        let text = range[i].to_string();
        draw.text(&text, [x + left + 46.0 - (draw.text_width(&text) / 2.0).trunc(), y + 51.0], 0xFFFF_FFEE, true);
    }
    let [min, max] = range.map(|r| offset(f64::from(r)));
    if min > 0.0 {
        draw.sprite(IMAGE, [0.0, 100.0, min, 16.0], [x + 38.0, y + 25.0, min, 16.0], None);
    }
    for i in 0..(max - min) as i32 {
        let at = min + i as f32;
        let alpha = ((1.0 - (i as f32 + 0.5) / (max - min)) * 255.0) as u32;
        draw.sprite(IMAGE, [at, 100.0, 1.0, 16.0], [x + 37.0 + at, y + 25.0, 1.0, 16.0], Some(alpha << 24 | 0xFF_FFFF));
    }
    for at in [min, max] {
        draw.sprite(IMAGE, [193.0, 4.0, 3.0, 20.0], [x + 37.0 + at, y + 23.0, 3.0, 20.0], None);
    }
    if near < f64::from(receivers::LIMIT) {
        draw.sprite(IMAGE, [188.0, 4.0, 4.0, 4.0], [x + 37.0 + offset(near.max(1.0)), y + 16.0, 4.0, 4.0], None);
    }
    let at = confirm(o);
    let over = inside(m, at, [18.0; 2]);
    let src = if !over { 0.0 } else if down { 36.0 } else { 18.0 };
    draw.sprite("create:gui/widgets", [src, 0.0, 18.0, 18.0], [at[0], at[1], 18.0, 18.0], None);
    draw.sprite("create:gui/icons", [0.0, 16.0, 16.0, 16.0], [at[0] + 1.0, at[1] + 1.0, 16.0, 16.0], None);
    if let Some(item) = mod_api::Identifier::parse(MODULATING).ok().and_then(|id| host.item_key(&id)) {
        draw.item(item, [x + SIZE[0] + 4.0, y + SIZE[1] - 48.0], 64.0);
    }
    if field(o, m).is_some() {
        let hint = |k: &str| styled(host.translate(&format!("create.gui.scrollInput.{k}")).unwrap_or_default(), "dark_gray", true);
        // Both are titled "minimum" in the original.
        let tip = [styled(tr("minimum_range"), "#5391E1", false), hint("scrollToModify"), hint("shiftScrollsFaster")];
        let _ = draw.gui_tooltip(&tip, m);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_and_ranges_move() {
        let mut v = [0.25, 0.75];
        assert!(drag(&mut v, LEFT, 0.5, true));
        assert_eq!(v, [0.5, 1.0]);
        assert!(!drag(&mut v, LEFT, 0.6, true));
        assert!(drag(&mut v, LEFT, 1.0, false));
        assert_eq!(v, [1.0, 1.0]);
        let mut r = [8, 64];
        assert!(scrolled(&mut r, 1, false, true));
        assert_eq!(r, [8, 50]);
        r = [8, 8];
        scrolled(&mut r, 0, true, false);
        assert_eq!(r, [9, 9]);
        assert_eq!([offset(1.0), offset(256.0)], [0.0, 119.0]);
    }
}
