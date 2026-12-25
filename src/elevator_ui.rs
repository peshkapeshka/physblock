//! Окно контакта лифта (`ElevatorContactScreen`, `DoorControl.createWidget`,
//! `SelectionScrollInput` из Create, MIT, см. THIRD_PARTY_NOTICES.md).
//! Правки уходят серверу только по кнопке подтверждения или Enter.
use std::sync::{Mutex, MutexGuard};

use mod_api::{ClientHost, DrawContext, Text, text::TextStyle};

use crate::address::Address;
use crate::createui::{MOD_ID, UI_ELEVATOR, UiMsg};
use crate::{IVec3, elevator};

const TEX: &str = "create:gui/display_link";
/// `AllGuiTextures.ELEVATOR_CONTACT`.
const BG: [f32; 4] = [20.0, 172.0, 233.0, 82.0];
const DOORS: [&str; 6] = ["all", "north", "east", "south", "west", "none"];

struct Screen {
    pos: IVec3,
    short: Address,
    long: Address,
    doors: usize,
    origin: [f32; 2],
    down: bool,
}

#[derive(Default)]
struct Ui {
    pending: Option<IVec3>,
    screen: Option<Screen>,
    out: Vec<UiMsg>,
    close: bool,
}

static UI: Mutex<Option<Ui>> = Mutex::new(None);

fn ui() -> MutexGuard<'static, Option<Ui>> {
    let mut g = UI.lock().unwrap_or_else(|e| e.into_inner());
    g.get_or_insert_with(Ui::default);
    g
}

fn with<T>(f: impl FnOnce(&mut Ui) -> T) -> T {
    f(ui().get_or_insert_with(Ui::default))
}

/// Клик по контакту на клиенте (`displayScreen`).
pub(crate) fn open(pos: IVec3) {
    with(|u| u.pending = Some(pos));
}

pub(crate) fn clear() {
    *ui() = None;
}

/// Окно закрыто игрой: правки пропадают, как в Create.
pub(crate) fn closing() {
    with(|u| u.screen = None);
}

fn ours(host: &dyn ClientHost) -> bool {
    host.mod_screen() == Some(MOD_ID) && with(|u| u.screen.is_some())
}

pub(crate) fn tick(host: &mut dyn ClientHost) {
    if let Some(pos) = with(|u| u.pending.take())
        && let Some(level) = host.local_player().and_then(|p| p.entity().level(&*host))
    {
        let data = host.block_entity(level, pos.to_array()).and_then(|b| b.data(&*host)).unwrap_or_default();
        let (short, long) = elevator::names_in(&data);
        let mut short = Address::with_max(&short, 4);
        short.focused = true;
        short.select_all();
        let s = Screen { pos, short, long: Address::with_max(&long, 30), doors: crate::railway::train::doors::mode(&data).min(5), origin: [0.0; 2], down: false };
        if host.mod_screen_open(MOD_ID) {
            with(|u| u.screen = Some(s));
        }
    }
    if with(|u| u.screen.is_some()) && host.mod_screen() != Some(MOD_ID) {
        closing();
    }
    if with(|u| std::mem::take(&mut u.close)) && host.mod_screen() == Some(MOD_ID) {
        host.mod_screen_close(MOD_ID);
    }
    let out = with(|u| std::mem::take(&mut u.out));
    if let Some(token) = crate::createui::TO_SERVER_UI.get() {
        for m in &out {
            let _ = token.send(host, m);
        }
    }
}

/// `confirm`: `ElevatorContactEditPacket` и закрыть.
fn confirm() {
    with(|u| {
        let Some(s) = u.screen.take() else { return };
        let mut m = UiMsg::at(UI_ELEVATOR, s.pos);
        m.state = format!("{}{}{}", s.short.value, elevator::SEP, s.long.value);
        m.a = s.doors as _;
        u.out.push(m);
        u.close = true;
    });
}

fn tr(host: &dyn ClientHost, key: &str) -> String {
    let key = format!("create.{key}");
    host.translate(&key).unwrap_or(key)
}

fn item(host: &dyn ClientHost, id: &str) -> Option<mod_api::ItemKey> {
    mod_api::Identifier::parse(id).ok().and_then(|i| host.item_key(&i))
}

pub(crate) fn styled(s: impl Into<String>, color: &str, italic: bool) -> Text {
    let mut t = TextStyle::default();
    t.color = Some(color.to_owned());
    if italic {
        t.italic = Some(true);
    }
    Text::literal(s).with_style(t)
}

fn over(m: [f32; 2], x: f32, y: f32, w: f32, h: f32) -> bool {
    m[0] >= x && m[0] < x + w && m[1] >= y && m[1] < y + h
}

/// Край короткого поля: по середине, пустое — с 34.
fn short_x(width: f32) -> f32 {
    if width == 0.0 { 34.0 } else { 36.0 - (width / 2.0).floor() }
}

/// Куда смотрит игрок (`cameraEntity.getDirection`).
fn player_facing(host: &dyn ClientHost) -> usize {
    let yaw = host.local_player().and_then(|p| p.entity().rotation(host)).map_or(0.0, |r| r[0]);
    match crate::nixie::horizontal_of(yaw) {
        d if d == IVec3::NEG_Z => 1,
        d if d == IVec3::X => 2,
        d if d == IVec3::Z => 3,
        _ => 4,
    }
}

/// Подсказка `DoorControl.createWidget`.
pub(crate) fn door_tip(host: &dyn ClientHost, doors: usize) -> Vec<Text> {
    let short = |i: usize| tr(host, &format!("contraption.door_control.{}.short", DOORS[i]));
    let mut tip = Vec::new();
    tip.push(styled(tr(host, "contraption.door_control"), "#5391E1", false));
    for (i, d) in DOORS.iter().enumerate() {
        let name = tr(host, &format!("contraption.door_control.{d}"));
        tip.push(if i == doors { styled(format!("-> {name}"), "white", false) } else { styled(format!("> {name}"), "gray", false) });
    }
    let facing = tr(host, "contraption.door_control.player_facing").replace("%1$s", &short(player_facing(host))).replace("%s", &short(player_facing(host)));
    tip.push(styled(facing, "#96B7E0", false));
    tip.push(styled(tr(host, "gui.scrollInput.scrollToSelect"), "dark_gray", true));
    tip
}

pub(crate) fn render(host: &dyn ClientHost, draw: &mut dyn DrawContext, m: [f32; 2]) {
    if !ours(host) {
        return;
    }
    let size = draw.size();
    let (x, y) = (((size[0] - BG[2] - 30.0) / 2.0).floor(), ((size[1] - BG[3]) / 2.0).floor());
    draw.fill_gradient([0.0, 0.0, size[0], size[1]], 0xC0_101010, 0xD0_101010);
    draw.sprite(TEX, BG, [x, y, BG[2], BG[3]], None);
    let title = tr(host, "elevator_contact.title");
    draw.text(&title, [x + 112.0 - (draw.text_width(&title) / 2.0).floor(), y + 6.0], 0xFF_2F3738, false);
    let Some((doors, down)) = with(|u| {
        let s = u.screen.as_mut()?;
        s.origin = [x, y];
        let sx = short_x(draw.text_width(&s.short.value));
        s.short.draw(draw, [x + sx, y + 30.0], 33.0, 0xFFFFFFFF, true);
        s.long.draw(draw, [x + 63.0, y + 30.0], 140.0, 0xFFFFFFFF, true);
        Some((s.doors, s.down))
    }) else {
        return;
    };
    let short = |i: usize| tr(host, &format!("contraption.door_control.{}.short", DOORS[i]));
    draw.text(&short(doors), [x + 62.0, y + 63.0], 0xFFFFFFFF, true);
    if let Some(k) = item(host, "create:train_door") {
        draw.item(k, [x + 37.0, y + 58.0], 16.0);
    }
    let (bx, by) = (x + 200.0, y + 58.0);
    let hover = over(m, bx, by, 18.0, 18.0);
    let u = if hover && down { 36.0 } else if hover { 18.0 } else { 0.0 };
    draw.sprite("create:gui/widgets", [u, 0.0, 18.0, 18.0], [bx, by, 18.0, 18.0], None);
    draw.sprite("create:gui/icons", [0.0, 16.0, 16.0, 16.0], [bx + 1.0, by + 1.0, 16.0, 16.0], None);
    // Предмет контакта ×5 справа от окна.
    if let Some(k) = item(host, "create:elevator_contact") {
        draw.item(k, [x + BG[2] + 6.0, y + BG[3] - 56.0], 80.0);
    }
    let edit = || styled(tr(host, "gui.schedule.lmb_edit"), "dark_gray", true);
    let mut tip = Vec::new();
    if over(m, x + 21.0, y + 23.0, 30.0, 18.0) {
        tip = vec![styled(tr(host, "elevator_contact.floor_identifier"), "#5391E1", false), edit()];
    } else if over(m, x + 57.0, y + 23.0, 147.0, 18.0) {
        tip = vec![
            styled(tr(host, "elevator_contact.floor_description"), "#5391E1", false),
            styled(tr(host, "crafting_blueprint.optional"), "gray", false),
            edit(),
        ];
    } else if over(m, x + 58.0, y + 57.0, 53.0, 16.0) {
        tip = door_tip(host, doors);
    }
    if !tip.is_empty() {
        let _ = draw.gui_tooltip(&tip, m);
    }
}

pub(crate) fn mouse(host: &dyn ClientHost, m: [f32; 2], button: i32, released: bool) -> bool {
    if !ours(host) {
        return false;
    }
    let done = with(|u| {
        let Some(s) = u.screen.as_mut() else { return false };
        s.down = !released && button == 0;
        if released || button != 0 {
            return false;
        }
        let [x, y] = s.origin;
        if over(m, x + 200.0, y + 58.0, 18.0, 18.0) {
            return true;
        }
        let sx = x + short_x(host.text_width(&Text::literal(&s.short.value)).unwrap_or_default() as f32);
        let in_long = over(m, x + 63.0, y + 30.0, 140.0, 10.0);
        // Рамка короткого имени шире поля: клик по ней ставит курсор туда же.
        let in_short = !in_long && (over(m, sx, y + 30.0, 33.0, 10.0) || over(m, x + 22.0, y + 24.0, 28.0, 16.0));
        if in_long || in_short {
            let (hit, other, at) = if in_long { (&mut s.long, &mut s.short, x + 63.0) } else { (&mut s.short, &mut s.long, sx) };
            other.deselect();
            other.focused = false;
            hit.focused = true;
            hit.click(true, 0, m[0] - at, host);
        }
        false
    });
    if done {
        let s = mod_api::SoundPlay::ui("minecraft:ui.button.click").with_volume(0.25).with_pitch(1.0);
        let _ = host.play_local_sound(&s, 0);
        confirm();
    }
    true
}

pub(crate) fn scroll(host: &dyn ClientHost, m: [f32; 2], dy: f64) -> bool {
    if !ours(host) {
        return false;
    }
    let changed = with(|u| {
        let s = u.screen.as_mut()?;
        let [x, y] = s.origin;
        if dy == 0.0 || !over(m, x + 58.0, y + 57.0, 53.0, 16.0) {
            return None;
        }
        // `SelectionScrollInput` листает наоборот и не по кругу.
        let n = (s.doors as i32 - dy.signum() as i32).clamp(0, 5) as usize;
        (std::mem::replace(&mut s.doors, n) != n).then_some(n)
    });
    if let Some(n) = changed {
        let s = mod_api::SoundPlay::ui("create:scroll_value").with_volume(0.25).with_pitch(1.5 + 0.1 * n as f32 / 6.0);
        let _ = host.play_local_sound(&s, 0);
    }
    true
}

pub(crate) fn key(host: &dyn ClientHost, k: &str, mods: u32) -> bool {
    if !ours(host) || k == "key.keyboard.escape" {
        return false;
    }
    if matches!(k, "key.keyboard.enter" | "key.keyboard.keypad.enter") {
        confirm();
        return true;
    }
    with(|u| {
        let Some(s) = u.screen.as_mut() else { return };
        if k == "key.keyboard.tab" {
            // Переход между полями выделяет всё, как у `EditBox`.
            let to_long = s.short.focused;
            let (on, off) = if to_long { (&mut s.long, &mut s.short) } else { (&mut s.short, &mut s.long) };
            off.focused = false;
            on.focused = true;
            on.select_all();
        } else if s.short.focused {
            s.short.key(host, k, mods);
        } else {
            s.long.key(host, k, mods);
        }
    });
    true
}

pub(crate) fn typed(host: &dyn ClientHost, c: char) -> bool {
    ours(host)
        && with(|u| {
            u.screen.as_mut().is_some_and(|s| if s.short.focused { s.short.typed(c) } else { s.long.typed(c) })
        })
}
