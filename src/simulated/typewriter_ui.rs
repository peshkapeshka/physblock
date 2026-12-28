//! `LinkedTypewriterScreen` with its `KeyEditorScreen` and `EntryModifierScreen`. The menu with the
//! two frequency slots and the player's inventory is `filters`/`filterui` (window kind 7).

use super::typewriter::{self, Entry};
use super::*;
use mod_api::{DrawContext, ItemStack, SoundPlay, Text};

const MAIN: &str = "simulated:gui/linked_typewriter/linked_typewriter";
const LIST: &str = "simulated:gui/linked_typewriter/linked_typewriter_keys";
const TOOLTIP: &str = "simulated:widgets/item_background";
/// The first window; the list of keys is [238, 195], forty higher.
pub(crate) const SIZE: [f32; 2] = [246.0, 127.0];
const LIST_SIZE: [f32; 2] = [238.0, 195.0];
const ROW: f32 = 33.0;
const I_ADD: Icon = ("create:gui/icons", [0.0, 0.0]);
const I_TRASH: Icon = ("create:gui/icons", [16.0, 0.0]);
const I_CONFIRM: Icon = ("create:gui/icons", [0.0, 16.0]);
const I_EDIT: Icon = ("simulated:gui/icons", [0.0, 16.0]);
const I_LIST: Icon = ("simulated:gui/icons", [16.0, 16.0]);

type Icon = (&'static str, [f32; 2]);

/// `setRows`: widths and GLFW codes.
const ROWS: [&[(f32, i32)]; 5] = [
    &[(14., 96), (14., 49), (14., 50), (14., 51), (14., 52), (14., 53), (14., 54), (14., 55), (14., 56), (14., 57), (14., 48), (14., 45), (14., 61), (26., 259), (14., 261)],
    &[(20., 258), (14., 81), (14., 87), (14., 69), (14., 82), (14., 84), (14., 89), (14., 85), (14., 73), (14., 79), (14., 80), (14., 91), (14., 93), (20., 92), (14., 266)],
    &[(26., 280), (14., 65), (14., 83), (14., 68), (14., 70), (14., 71), (14., 72), (14., 74), (14., 75), (14., 76), (14., 59), (14., 39), (28., 257), (14., 267)],
    &[(32., 340), (14., 90), (14., 88), (14., 67), (14., 86), (14., 66), (14., 78), (14., 77), (14., 44), (14., 46), (14., 47), (22., 344), (14., 265), (14., 269)],
    &[(18., 341), (14., 343), (14., 342), (88., 32), (14., 346), (14., 348), (18., 345), (14., 263), (14., 264), (14., 262)],
];

/// GLFW codes by the names the game gives the keys.
const NAMES: [(&str, i32); 76] = [
    ("space", 32), ("apostrophe", 39), ("comma", 44), ("minus", 45), ("period", 46), ("slash", 47), ("semicolon", 59), ("equal", 61),
    ("left.bracket", 91), ("backslash", 92), ("right.bracket", 93), ("grave.accent", 96), ("world.1", 161), ("world.2", 162),
    ("escape", 256), ("enter", 257), ("tab", 258), ("backspace", 259), ("insert", 260), ("delete", 261), ("right", 262), ("left", 263),
    ("down", 264), ("up", 265), ("page.up", 266), ("page.down", 267), ("home", 268), ("end", 269), ("caps.lock", 280), ("scroll.lock", 281),
    ("num.lock", 282), ("print.screen", 283), ("pause", 284), ("f1", 290), ("f2", 291), ("f3", 292), ("f4", 293), ("f5", 294), ("f6", 295),
    ("f7", 296), ("f8", 297), ("f9", 298), ("f10", 299), ("f11", 300), ("f12", 301), ("keypad.0", 320), ("keypad.1", 321), ("keypad.2", 322),
    ("keypad.3", 323), ("keypad.4", 324), ("keypad.5", 325), ("keypad.6", 326), ("keypad.7", 327), ("keypad.8", 328), ("keypad.9", 329),
    ("keypad.decimal", 330), ("keypad.divide", 331), ("keypad.multiply", 332), ("keypad.subtract", 333), ("keypad.add", 334),
    ("keypad.enter", 335), ("keypad.equal", 336), ("left.shift", 340), ("left.control", 341), ("left.alt", 342), ("left.win", 343),
    ("right.shift", 344), ("right.control", 345), ("right.alt", 346), ("right.win", 347), ("menu", 348), ("f13", 302), ("f14", 303),
    ("f15", 304), ("f16", 305), ("f17", 306),
];

pub(super) fn code_of(key: &str) -> Option<i32> {
    let name = key.strip_prefix("key.keyboard.")?;
    match name.as_bytes() {
        [c] if c.is_ascii_alphanumeric() => Some(i32::from(c.to_ascii_uppercase())),
        _ => NAMES.iter().find(|(n, _)| *n == name).map(|(_, c)| *c),
    }
}

/// `InputConstants.getKey(code, -1).getDisplayName()`.
pub(super) fn key_text(host: &dyn ClientHost, code: i32) -> String {
    if let Some(c) = u8::try_from(code).ok().filter(u8::is_ascii_alphanumeric) {
        return char::from(c).to_string();
    }
    match NAMES.iter().find(|(_, c)| *c == code) {
        // GLFW names the digits of the keypad like the others.
        Some((n, 320..=329)) => n.replace("keypad.", ""),
        Some((n, _)) => tr(host, &format!("key.keyboard.{n}")),
        None => tr(host, "key.keyboard.unknown"),
    }
}

fn tr(host: &dyn ClientHost, key: &str) -> String {
    host.translate(key).unwrap_or_else(|| key.to_owned())
}

/// A button that asks to be clicked twice (`ConfirmationWidgetBase`).
#[derive(Clone, Copy, PartialEq)]
enum Sure {
    All,
    Key,
}

#[derive(Default)]
struct Screen {
    pos: IVec3,
    entries: Vec<Entry>,
    list: bool,
    scroll: f32,
    shown: (f32, f32),
    /// The code of the key that is changed; -1 for none yet.
    editing: Option<i32>,
    /// `PromptWidget.bindingActive`.
    binding: bool,
    sure: Option<Sure>,
    down: bool,
    /// When it last ticked, in milliseconds.
    ticked: u64,
}

static SCREEN: Mutex<Option<Screen>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Option<Screen>) -> R) -> R {
    f(&mut SCREEN.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(super) fn clear() {
    with(|s| *s = None);
}

/// The server opened the menu of the typewriter at `at` ("x y z").
pub(crate) fn open(host: &dyn ClientHost, at: &str) {
    let p: Vec<i32> = at.split(' ').filter_map(|v| v.parse().ok()).collect();
    if let [x, y, z] = p[..] {
        let pos = IVec3::new(x, y, z);
        let entries = typewriter::keys_at(host, pos);
        with(|s| *s = Some(Screen { pos, entries, ..Screen::default() }));
    }
}

pub(crate) fn editing() -> bool {
    with(|s| s.as_ref().is_some_and(|s| s.editing.is_some()))
}

/// `onClose`: what is still being changed counts. The keys to save, as the server reads them.
pub(crate) fn close(host: &dyn ClientHost, ghosts: [Option<ItemStack>; 2]) -> Vec<u8> {
    typewriter::window_closed();
    let Some(mut s) = with(Option::take) else { return Vec::new() };
    finish(&mut s, ghosts);
    let mut data = Compound::new();
    data.insert("Keys".into(), typewriter::save_keys(host, &s.entries));
    Tag::Compound(data).to_network_bytes().unwrap_or_default()
}

/// `finishModifications`.
fn finish(s: &mut Screen, items: [Option<ItemStack>; 2]) {
    if let Some(code) = s.editing.take().filter(|c| *c != -1) {
        typewriter::put_key(&mut s.entries, Entry { code, items });
    }
    s.binding = false;
}

pub(super) fn tick(now: u64) {
    with(|s| if let Some(s) = s {
        s.ticked = now;
        s.shown = (s.shown.1, s.shown.1 + (s.scroll - s.shown.1) * 0.8);
        s.scroll = s.scroll.clamp(0.0, limit(s.entries.len()));
    });
}

fn limit(entries: usize) -> f32 {
    entries.saturating_sub(4) as f32 * ROW
}

pub(crate) fn scroll(dy: f64) {
    with(|s| if let Some(s) = s.as_mut().filter(|s| s.list && s.editing.is_none() && dy != 0.0) {
        s.scroll = (s.scroll - dy.signum() as f32 * 19.0).clamp(0.0, limit(s.entries.len()));
    });
}

fn inside(m: [f32; 2], at: [f32; 2], size: [f32; 2]) -> bool {
    m[0] >= at[0] && m[0] < at[0] + size[0] && m[1] >= at[1] && m[1] < at[1] + size[1]
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    /// The bin of the first window and of the list.
    DropAll,
    Close,
    ToList,
    ToKeys,
    Add,
    Key(i32),
    Edit(usize),
    Drop(usize),
    Prompt,
    Done,
    DropKey,
}

/// The buttons of 18 pixels with their icons, in the order they are asked.
fn buttons(s: &Screen, o: [f32; 2], partial: f32) -> Vec<(Hit, [f32; 2], Icon)> {
    let mut out = Vec::new();
    if s.editing.is_some() {
        let (x, y) = (o[0] + 11.0 + 212.0, o[1] - 31.0 + 31.0);
        out.push((Hit::Done, [x - 56.0, y], I_CONFIRM));
        out.push((Hit::DropKey, [x - 33.0, y], I_TRASH));
    }
    if s.list {
        let y = o[1] - 40.0 + LIST_SIZE[1] - 24.0;
        out.push((Hit::Add, [o[0] + LIST_SIZE[0] - 54.0, y], I_ADD));
        out.push((Hit::ToKeys, [o[0] + LIST_SIZE[0] - 25.0, y], I_CONFIRM));
        out.push((Hit::DropAll, [o[0] + 8.0, y], I_TRASH));
        for i in 0..s.entries.len() {
            let y = (row(s, o, i, partial) + 6.0).trunc();
            out.push((Hit::Edit(i), [o[0] + 12.0 + 167.0, y], I_EDIT));
            out.push((Hit::Drop(i), [o[0] + 12.0 + 190.0, y], I_TRASH));
        }
    } else {
        let y = o[1] + SIZE[1] - 24.0;
        out.push((Hit::DropAll, [o[0] + 8.0, y], I_TRASH));
        out.push((Hit::Close, [o[0] + SIZE[0] - 33.0, y], I_CONFIRM));
        out.push((Hit::ToList, [o[0] + SIZE[0] - 62.0, y], I_LIST));
    }
    out
}

/// Where row `i` of the list is.
fn row(s: &Screen, o: [f32; 2], i: usize, partial: f32) -> f32 {
    o[1] - 15.0 - (s.shown.0 + (s.shown.1 - s.shown.0) * partial) + i as f32 * ROW
}

/// The part of the list that shows, from top to bottom.
fn shows(o: [f32; 2]) -> [f32; 2] {
    [o[1] - 20.0, o[1] - 40.0 + LIST_SIZE[1] - 35.0]
}

fn hit(s: &Screen, o: [f32; 2], m: [f32; 2]) -> Option<Hit> {
    let modal = s.editing.is_some();
    let [top, bottom] = shows(o);
    for (h, at, _) in buttons(s, o, 1.0) {
        let listed = matches!(h, Hit::Edit(_) | Hit::Drop(_));
        if inside(m, at, [18.0; 2]) && (!listed || m[1] >= top && m[1] < bottom) && (!modal || matches!(h, Hit::Done | Hit::DropKey)) {
            return Some(h);
        }
    }
    if modal {
        return inside(m, [o[0] + 30.0, o[1] + 1.0], [68.0, 16.0]).then_some(Hit::Prompt);
    }
    if s.list {
        return None;
    }
    key_under(o, m).map(|(code, ..)| Hit::Key(code))
}

/// The drawn key under the pointer: its code, place and width.
fn key_under(o: [f32; 2], m: [f32; 2]) -> Option<(i32, [f32; 2], f32)> {
    each_key(o).into_iter().find(|(_, at, w)| inside(m, *at, [*w, 14.0]))
}

fn each_key(o: [f32; 2]) -> Vec<(i32, [f32; 2], f32)> {
    let mut out = Vec::new();
    for (r, keys) in ROWS.iter().enumerate() {
        let mut x = o[0] + 8.0;
        for (w, code) in *keys {
            out.push((*code, [x, o[1] + 21.0 + 14.0 * r as f32], *w));
            x += w;
        }
    }
    out
}

/// What the menu must do after a click.
#[derive(Default)]
pub(crate) struct Answer {
    /// The click was ours, the slots do not get it.
    pub taken: bool,
    /// New contents of the two slots.
    pub slots: Option<[Option<ItemStack>; 2]>,
    pub close: bool,
}

pub(crate) fn release() {
    with(|s| if let Some(s) = s {
        s.down = false;
    });
}

pub(crate) fn press(host: &dyn ClientHost, o: [f32; 2], m: [f32; 2], button: i32, ghosts: [Option<ItemStack>; 2]) -> Answer {
    let mut a = Answer::default();
    with(|s| {
        let Some(s) = s else { return };
        a.taken = s.editing.is_none();
        if button != 0 {
            return;
        }
        s.down = true;
        let found = hit(s, o, m);
        if !matches!(found, Some(Hit::DropAll | Hit::DropKey)) {
            s.sure = None;
        }
        let Some(found) = found else { return };
        a.taken = true;
        let _ = host.play_local_sound(&SoundPlay::ui("minecraft:ui.button.click").with_volume(0.25), 0);
        match found {
            Hit::Close => a.close = true,
            Hit::ToList => (s.list, s.scroll, s.shown) = (true, 0.0, (0.0, 0.0)),
            Hit::ToKeys => s.list = false,
            Hit::Prompt => s.binding = !s.binding,
            Hit::Done => {
                finish(s, ghosts);
                a.slots = Some([None, None]);
            }
            Hit::DropAll if s.sure == Some(Sure::All) => {
                s.entries.clear();
                s.sure = None;
            }
            Hit::DropAll => s.sure = Some(Sure::All),
            Hit::DropKey if s.sure == Some(Sure::Key) => {
                (s.editing, s.binding, s.sure) = (None, false, None);
                a.slots = Some([None, None]);
            }
            Hit::DropKey => s.sure = Some(Sure::Key),
            Hit::Drop(i) => {
                s.entries.remove(i);
            }
            Hit::Add => {
                s.editing = Some(-1);
                a.slots = Some([None, None]);
            }
            Hit::Edit(i) => {
                let e = s.entries.remove(i);
                s.editing = Some(e.code);
                a.slots = Some(e.items);
            }
            Hit::Key(code) => {
                let i = s.entries.iter().position(|e| e.code == code);
                s.editing = Some(code);
                a.slots = Some(i.map(|i| s.entries.remove(i).items).unwrap_or_default());
            }
        }
    });
    a
}

/// `PromptWidget.keyPressed`. True if the key was for the prompt.
pub(crate) fn key(key: &str) -> bool {
    with(|s| {
        let Some(s) = s.as_mut().filter(|s| s.binding && s.editing.is_some()) else { return false };
        s.binding = false;
        s.editing = Some(code_of(key).unwrap_or(-1));
        true
    })
}

/// Everything under the slots.
pub(crate) fn draw(host: &dyn ClientHost, draw: &mut dyn DrawContext, o: [f32; 2], m: [f32; 2]) {
    let mut tip = None;
    with(|s| {
        let Some(s) = s else { return };
        let [w, h] = draw.size();
        let partial = (host.millis().saturating_sub(s.ticked) as f32 / 50.0).min(1.0);
        if s.list {
            list(host, draw, s, o, m, partial);
        } else {
            draw.sprite(MAIN, [0.0, 0.0, SIZE[0], SIZE[1]], [o[0], o[1], SIZE[0], SIZE[1]], None);
            let title = tr(host, "block.simulated.linked_typewriter");
            draw.text(&title, [o[0] + 123.0 - (draw.text_width(&title) / 2.0).trunc(), o[1] + 4.0], 0xFF59_2424, false);
            if s.editing.is_none()
                && let Some(item) = mod_api::Identifier::parse(typewriter::ID).ok().and_then(|id| host.item_key(&id))
            {
                draw.item(item, [o[0] + SIZE[0] - 8.0, o[1] + SIZE[1] - 40.0], 64.0);
            }
            keys(draw, s, o, m);
        }
        for (hit, at, icon) in buttons(s, o, partial) {
            if matches!(hit, Hit::Edit(_) | Hit::Drop(_) | Hit::Done | Hit::DropKey) {
                continue;
            }
            icon_button(draw, s, at, icon, m, s.editing.is_none());
            if hit == Hit::DropAll && s.sure == Some(Sure::All) && s.editing.is_none() && inside(m, at, [18.0; 2]) {
                tip = Some("simulated.linked_typewriter.confirm_delete_all");
            }
        }
        if !s.list && s.editing.is_none() && let Some((code, at, width)) = key_under(o, m) {
            hover(host, draw, s, code, at, width);
        }
        let Some(code) = s.editing else { return };
        draw.fill_gradient([0.0, 0.0, w, h], 0xC010_1010, 0xD010_1010);
        let (x, y) = (o[0] + 11.0, o[1] - 31.0);
        draw.sprite(MAIN, [0.0, 145.0, 214.0, 80.0], [x, y, 214.0, 80.0], None);
        for (hit, at, icon) in buttons(s, o, partial) {
            if matches!(hit, Hit::Done | Hit::DropKey) {
                icon_button(draw, s, at, icon, m, true);
                if hit == Hit::DropKey && s.sure == Some(Sure::Key) && inside(m, at, [18.0; 2]) {
                    tip = Some("simulated.linked_typewriter.delete.key");
                }
            }
        }
        let text = if s.binding {
            tr(host, "simulated.linked_typewriter.bind_screen_prompt")
        } else if code == -1 {
            tr(host, "simulated.linked_typewriter.bind_new_key")
        } else {
            key_text(host, code)
        };
        draw.text(&text, [x + 22.0, y + 36.0], 0xFFFF_FFFF, true);
    });
    if let Some(tip) = tip {
        let mut red = mod_api::text::TextStyle::default();
        red.color = Some("#FF0000".to_owned());
        let _ = draw.gui_tooltip(&[Text::literal(tr(host, tip)).with_style(red)], m);
    }
}

/// `IconButton`.
fn icon_button(draw: &mut dyn DrawContext, s: &Screen, at: [f32; 2], icon: Icon, m: [f32; 2], active: bool) {
    let over = inside(m, at, [18.0; 2]);
    let src = if !active { 90.0 } else if !over { 0.0 } else if s.down { 36.0 } else { 18.0 };
    draw.sprite("create:gui/widgets", [src, 0.0, 18.0, 18.0], [at[0], at[1], 18.0, 18.0], None);
    draw.sprite(icon.0, [icon.1[0], icon.1[1], 16.0, 16.0], [at[0] + 1.0, at[1] + 1.0, 16.0, 16.0], None);
}

/// `KeyWidget.renderWidget` for the whole keyboard.
fn keys(draw: &mut dyn DrawContext, s: &Screen, o: [f32; 2], m: [f32; 2]) {
    for (code, at, width) in each_key(o) {
        let bound = s.entries.iter().any(|e| e.code == code);
        let u = if bound { 60.0 } else { 73.0 };
        let y = at[1] + if s.editing.is_none() && inside(m, at, [width, 14.0]) { 2.0 } else { 0.0 };
        draw.sprite(MAIN, [u, 127.0, 6.0, 14.0], [at[0], y, 6.0, 14.0], None);
        for i in 0..((width - 12.0) / 2.0) as i32 {
            draw.sprite(MAIN, [u + 6.0, 127.0, 2.0, 14.0], [at[0] + 6.0 + 2.0 * i as f32, y, 2.0, 14.0], None);
        }
        draw.sprite(MAIN, [u + 8.0, 127.0, 6.0, 14.0], [at[0] + width - 6.0, y, 6.0, 14.0], None);
        let arrow = match code {
            265 => 0.0,
            263 => 16.0,
            264 => 32.0,
            262 => 48.0,
            _ => continue,
        };
        let tint = if bound { 0xFF72_4731 } else { 0xFF51_2018 };
        draw.sprite("simulated:gui/icons", [arrow, 32.0, 16.0, 16.0], [at[0] + 3.0, y + 4.0, 16.0, 16.0], Some(tint));
    }
}

/// `KeyWidget.renderHover`: the key's name and its two frequencies above it.
fn hover(host: &dyn ClientHost, draw: &mut dyn DrawContext, s: &Screen, code: i32, at: [f32; 2], width: f32) {
    let half = |v: f32| (v / 2.0).trunc();
    let name = key_text(host, code);
    let text = draw.text_width(&name).trunc();
    let (w, h) = ((text + 8.0).max(42.0), 41.0);
    let (left, top) = (at[0] + half(width) - half(w), at[1] - h - 8.0);
    nine(draw, [left, top, w, h]);
    draw.sprite(MAIN, [36.0, 127.0, 18.0, 11.0], [at[0] + half(width) - 9.0, at[1] - 10.0, 18.0, 11.0], None);
    let x = at[0] + half(width) - 18.0;
    draw.sprite(MAIN, [0.0, 127.0, 36.0, 18.0], [x, top + 4.0, 36.0, 18.0], None);
    if let Some(e) = s.entries.iter().find(|e| e.code == code) {
        for (item, dx) in e.items.iter().zip([1.0, 19.0]) {
            if let Some(i) = item {
                draw.item_stack(i, [x + dx, top + 5.0], 16.0);
            }
        }
    }
    draw.text(&name, [at[0] + half(width) - half(text), at[1] - 19.0], 0xFF00_0000, false);
}

/// The sprite of 6 by 6 with a border of 2, its parts repeated.
fn nine(draw: &mut dyn DrawContext, [x, y, w, h]: [f32; 4]) {
    let parts = |from: f32, size: f32| [(0.0, from, 2.0), (2.0, from + 2.0, size - 4.0), (4.0, from + size - 2.0, 2.0)];
    for (v, top, height) in parts(y, h) {
        for (u, left, width) in parts(x, w) {
            draw.sprite(TOOLTIP, [u, v, 2.0, 2.0], [left, top, width, height], None);
        }
    }
}

/// `KeyEditorScreen`: one row for each key.
fn list(host: &dyn ClientHost, draw: &mut dyn DrawContext, s: &Screen, o: [f32; 2], m: [f32; 2], partial: f32) {
    draw.sprite(LIST, [0.0, 0.0, LIST_SIZE[0], LIST_SIZE[1]], [o[0], o[1] - 40.0, LIST_SIZE[0], LIST_SIZE[1]], None);
    let [top, bottom] = shows(o);
    let [w, _] = draw.size();
    let clipped = draw.push_clip([0.0, top, w, bottom - top]).is_ok();
    let m = if s.editing.is_none() { m } else { [-1.0; 2] };
    for (i, e) in s.entries.iter().enumerate() {
        let (x, y) = (o[0] + 12.0, row(s, o, i, partial));
        if y > bottom || y + 30.0 < top {
            continue;
        }
        draw.sprite(LIST, [0.0, 225.0, 214.0, 30.0], [x, y, 214.0, 30.0], None);
        draw.text(&key_text(host, e.code), [x + 9.0, y + 11.0], 0xFFFF_FFFF, true);
        if s.editing.is_none() {
            for (item, dx) in e.items.iter().zip([82.0, 100.0]) {
                if let Some(item) = item {
                    draw.item_stack(item, [x + dx, y + 7.0], 16.0);
                }
            }
        }
    }
    for (hit, at, icon) in buttons(s, o, partial) {
        if matches!(hit, Hit::Edit(_) | Hit::Drop(_)) {
            icon_button(draw, s, at, icon, m, s.editing.is_none());
        }
    }
    if clipped {
        let _ = draw.pop_clip();
    }
    draw.fill_gradient([o[0] + 7.0, o[1] - 20.0, 224.0, 10.0], 0x7700_0000, 0);
    draw.fill_gradient([o[0] + 7.0, o[1] + 110.0, 224.0, 10.0], 0, 0x7700_0000);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_drawn_key_has_a_name() {
        for (code, ..) in each_key([0.0; 2]) {
            let named = u8::try_from(code).is_ok_and(|c| c.is_ascii_alphanumeric()) || NAMES.iter().any(|(_, c)| *c == code);
            assert!(named, "{code}");
        }
        assert_eq!((code_of("key.keyboard.w"), code_of("key.keyboard.left.shift"), code_of("key.mouse.left")), (Some(87), Some(340), None));
    }

    #[test]
    fn rows_fill_the_window() {
        let ends: Vec<f32> = ROWS.iter().map(|r| r.iter().map(|k| k.0).sum()).collect();
        assert_eq!(ends, [222.0; 5]);
    }

    #[test]
    fn a_key_is_changed_and_dropped() {
        let entry = |code| Entry { code, items: [None, None] };
        let mut s = Screen { entries: vec![entry(65), entry(66)], ..Screen::default() };
        let o = [100.0, 100.0];
        assert_eq!(hit(&s, o, [109.0, 122.0]), Some(Hit::Key(96)));
        s.editing = Some(s.entries.remove(0).code);
        assert_eq!(hit(&s, o, [109.0, 122.0]), None);
        assert_eq!(hit(&s, o, [131.0, 102.0]), Some(Hit::Prompt));
        finish(&mut s, [None, None]);
        assert_eq!(s.entries.iter().map(|e| e.code).collect::<Vec<_>>(), [66, 65]);
        s.list = true;
        assert_eq!(hit(&s, o, [100.0 + 12.0 + 190.0 + 5.0, 100.0 - 15.0 + 10.0]), Some(Hit::Drop(0)));
        assert_eq!(limit(6), 66.0);
    }
}
