//! Create 6.0.10 (MIT) — WorldshaperScreen, ZapperScreen, AllGuiTextures, AllIcons,
//! ScrollInput, SelectionScrollInput, ConfigureWorldshaperPacket. Original jar artwork.
use super::*;
use crate::worldshaper::{self as ws, Config};
use mod_api::{DrawContext, ItemStack, Text};
#[derive(Default)]
struct Ui {
    pending: Option<View>,
    view: Option<View>,
    out: Option<crate::createui::UiMsg>,
    close: bool,
}
struct View {
    c: Config,
    hand: Hand,
    origin: [f32; 2],
    block: Option<String>,
    down: bool,
    flags: [bool; 2],
}
static UI: LazyLock<Mutex<Ui>> = LazyLock::new(Default::default);
fn ui() -> std::sync::MutexGuard<'static, Ui> {
    UI.lock().unwrap_or_else(|e| e.into_inner())
}
pub fn clear() {
    *ui() = Ui::default();
}
pub fn open(stack: &ItemStack, hand: Hand) {
    let c = Config::read(stack);
    ui().pending = Some(View {
        c,
        hand,
        origin: [0.; 2],
        block: ws::selected(stack),
        down: false,
        flags: [c.param[1] == 0, c.param[2] == 0],
    })
}
pub fn closing() {
    let mut u = ui();
    if let Some(mut v) = u.view.take() {
        if v.c.b >= 3 {
            v.c.param[1] = i32::from(!v.flags[0]);
            v.c.param[2] = i32::from(!v.flags[1]);
        }
        u.out = Some(v.c.send(v.hand));
    }
}
pub fn tick(h: &mut dyn ClientHost) {
    let v = ui().pending.take();
    if let Some(v) = v {
        if h.mod_screen_open(crate::createui::MOD_ID) {
            ui().view = Some(v)
        }
    }
    let close = std::mem::take(&mut ui().close);
    if close || h.mod_screen() != Some(crate::createui::MOD_ID) {
        closing();
        if close && h.mod_screen() == Some(crate::createui::MOD_ID) {
            h.mod_screen_close(crate::createui::MOD_ID);
        }
    }
    if let Some(m) = ui().out.take() {
        if let Some(tx) = crate::createui::TO_SERVER_UI.get() {
            let _ = tx.send(h, &m);
        }
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Button {
    Pattern(usize),
    Tool(usize),
    Option(usize),
    Flag(usize),
    Confirm,
}
fn buttons(v: &View) -> Vec<(Button, f32, f32, (usize, usize), bool)> {
    let mut b = Vec::new();
    for i in 0..6 {
        b.push((
            Button::Pattern(i),
            158. + 18. * (i % 3) as f32,
            21. + 18. * (i / 3) as f32,
            [(0, 6), (1, 6), (2, 6), (3, 6), (0, 7), (1, 7)][i],
            v.c.pattern == i,
        ));
    }
    for (i, &t) in v.c.tools().iter().enumerate() {
        b.push((
            Button::Tool(t),
            7. + 18. * i as f32,
            79.,
            (7 + t, 2),
            v.c.t == t,
        ));
    }
    if v.c.b < 3 {
        for i in 0..3 {
            b.push((
                Button::Option(i),
                136. + 18. * i as f32,
                79.,
                (4 + i, 2),
                v.c.placement == i,
            ));
        }
    } else {
        for i in 0..2 {
            b.push((
                Button::Flag(i),
                79. + 18. * i as f32,
                79.,
                (2 + i, 7),
                false,
            ));
        }
    }
    b.push((Button::Confirm, 201., 79., (0, 1), false));
    b
}
fn inside(m: [f32; 2], x: f32, y: f32, w: f32, h: f32) -> bool {
    m[0] >= x && m[0] < x + w && m[1] >= y && m[1] < y + h
}
fn hover(v: &View, m: [f32; 2]) -> Option<Button> {
    buttons(v)
        .into_iter()
        .find(|(_, x, y, _, _)| inside(m, *x + v.origin[0], *y + v.origin[1], 18., 18.))
        .map(|b| b.0)
}
pub fn mouse(h: &dyn ClientHost, m: [f32; 2], b: i32, up: bool) -> bool {
    let mut u = ui();
    let Some(v) = u.view.as_mut() else {
        return false;
    };
    if b == 0 {
        v.down = !up;
        if !up {
            if let Some(btn) = hover(v, m) {
                match btn {
                    Button::Pattern(i) => v.c.pattern = i,
                    Button::Tool(i) => v.c.t = i,
                    Button::Option(i) => v.c.placement = i,
                    Button::Flag(i) => v.flags[i] = !v.flags[i],
                    Button::Confirm => u.close = true,
                }
                let _ = h.play_local_sound(&mod_api::SoundPlay::ui("minecraft:ui.button.click"), 0);
            }
        }
    }
    true
}
pub fn scroll(h: &dyn ClientHost, m: [f32; 2], dy: f64) -> bool {
    let mut u = ui();
    let Some(v) = u.view.as_mut() else {
        return false;
    };
    let [x, y] = v.origin;
    let old = v.c;
    let delta = dy.signum() as i32;
    if inside(m, x + 56., y + 20., 77., 18.) {
        v.c.b = (v.c.b as i32 - delta).clamp(0, 4) as usize;
        v.c.normalize();
    }
    for i in 0..v.c.count() {
        if inside(m, x + 56. + 20. * i as f32, y + 40., 18., 18.) {
            let (lo, hi) = v.c.range(i);
            let shift = h.is_key_down("key.keyboard.left.shift")
                || h.is_key_down("key.keyboard.right.shift");
            let mut n = v.c.param[i] + delta * if shift { 5 } else { 1 };
            if shift {
                n -= n % 5;
            }
            v.c.param[i] = n.clamp(lo, hi);
        }
    }
    if old != v.c {
        let _ = h.play_local_sound(
            &mod_api::SoundPlay::ui("create:scroll_value").with_volume(0.25),
            0,
        );
    }
    true
}
pub fn key(k: &str) -> bool {
    let mut u = ui();
    if u.view.is_none() || k == "key.keyboard.escape" {
        return false;
    }
    if k == "key.keyboard.e" {
        u.close = true
    }
    true
}
fn tr(h: &dyn ClientHost, k: &str) -> String {
    h.translate(k).unwrap_or_else(|| k.into())
}
pub fn render(h: &dyn ClientHost, d: &mut dyn DrawContext, m: [f32; 2]) {
    let mut u = ui();
    let Some(v) = u.view.as_mut() else { return };
    let [w, ht] = d.size();
    let x = ((w - 234.) * 0.5).floor() - 10.;
    let y = ((ht - 103.) * 0.5).floor();
    v.origin = [x, y];
    d.fill_gradient([0., 0., w, ht], 0xc0101010, 0xd0101010);
    d.sprite(
        "create:gui/curiosities",
        [0., 0., 234., 103.],
        [x, y, 234., 103.],
        None,
    );
    let title = tr(h, "item.create.handheld_worldshaper");
    d.text(
        &title,
        [x + 117. - d.text_width(&title) / 2., y + 4.],
        0xff54214f,
        false,
    );
    let mut tip = None;
    let brush = tr(
        h,
        &format!("create.gui.terrainzapper.brush.{}", ws::BRUSHES[v.c.b]),
    );
    d.text(&brush, [x + 61., y + 25.], 0xffffffee, true);
    if inside(m, x + 56., y + 20., 77., 18.) {
        tip = Some("create.gui.terrainzapper.brush".into());
    }
    for i in 0..3 {
        let xx = x + 56. + 20. * i as f32;
        if i >= v.c.count() {
            d.sprite(
                "create:gui/curiosities",
                [238., 0., 18., 18.],
                [xx, y + 40., 18., 18.],
                None,
            );
        } else {
            let s = v.c.param[i].to_string();
            d.text(
                &s,
                [xx + 9. - d.text_width(&s) * 0.5, y + 45.],
                0xffffffee,
                true,
            );
            if inside(m, xx, y + 40., 18., 18.) {
                tip = Some(format!(
                    "create.generic.{}",
                    match (v.c.b, i) {
                        (1 | 2, 0) => "radius",
                        (3 | 4, _) => "range",
                        (_, 0) => "width",
                        (_, 1) => "height",
                        _ => "length",
                    }
                ));
            }
        }
    }
    d.text(
        &tr(h, "create.gui.terrainzapper.tool"),
        [x + 7., y + 69.],
        0xff767676,
        false,
    );
    if v.c.b < 3 {
        d.text(
            &tr(h, "create.gui.terrainzapper.placement"),
            [x + 136., y + 69.],
            0xff767676,
            false,
        );
    }
    if let Some(k) = h.item_key(&mod_api::Identifier::parse(ws::ID).unwrap()) {
        d.item(k, [x + 234., y + 55.], 64.);
    }
    if let Some(k) = v
        .block
        .as_ref()
        .and_then(|s| h.block_state_id(s))
        .and_then(|s| h.block_item(s.block()))
    {
        d.item(k, [x + 22., y + 32.], 20.);
    }
    for (btn, bx, by, (ix, iy), on) in buttons(v) {
        let (bx, by) = (x + bx, y + by);
        let hover = inside(m, bx, by, 18., 18.);
        d.sprite(
            "create:gui/widgets",
            [
                if on {
                    72.
                } else if hover && v.down {
                    36.
                } else if hover {
                    18.
                } else {
                    0.
                },
                0.,
                18.,
                18.,
            ],
            [bx, by, 18., 18.],
            None,
        );
        d.sprite(
            "create:gui/icons",
            [ix as f32 * 16., iy as f32 * 16., 16., 16.],
            [bx + 1., by + 1., 16., 16.],
            None,
        );
        if let Button::Flag(i) = btn {
            d.sprite(
                "create:gui/widgets",
                [if v.flags[i] { 36. } else { 0. }, 18., 18., 6.],
                [bx, by - 6., 18., 6.],
                None,
            );
        }
        if hover {
            tip = match btn {
                Button::Pattern(i) => Some(format!(
                    "create.gui.terrainzapper.pattern.{}",
                    ws::PATTERNS[i]
                )),
                Button::Tool(i) => Some(format!("create.gui.terrainzapper.tool.{}", ws::TOOLS[i])),
                Button::Option(i) => Some(format!(
                    "create.gui.terrainzapper.placement.{}",
                    ws::OPTS[i]
                )),
                Button::Flag(i) => Some(format!(
                    "create.gui.terrainzapper.{}",
                    ["searchDiagonal", "searchFuzzy"][i]
                )),
                Button::Confirm => None,
            };
        }
    }
    if let Some(key) = tip {
        let _ = d.gui_tooltip(&[Text::literal(tr(h, &key))], m);
    }
}
