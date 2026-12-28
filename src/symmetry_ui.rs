//! Create 6.0.10 (MIT): SymmetryWandScreen, AllGuiTextures.WAND_OF_SYMMETRY, ConfigureSymmetryWandPacket.
//! The pictures are the original jar's.
use super::*;
use crate::symmetry::{self as wand, Kind, Mirror};
use mod_api::{DrawContext, ItemStack};

const SIZE: [f32; 2] = [188.0, 101.0];

#[derive(Default)]
struct Ui {
    pending: Option<View>,
    view: Option<View>,
    out: Option<crate::createui::UiMsg>,
    close: bool,
}

struct View {
    /// Index in `Kind::SHOWN`.
    kind: usize,
    way: usize,
    hand: Hand,
    name: Option<String>,
    origin: [f32; 2],
    down: bool,
}

static UI: LazyLock<Mutex<Ui>> = LazyLock::new(Default::default);
fn ui() -> std::sync::MutexGuard<'static, Ui> {
    UI.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn clear() {
    *ui() = Ui::default();
}

pub fn open(stack: &ItemStack, hand: Hand) {
    let m = Mirror::read(stack);
    let kind = Kind::SHOWN.iter().position(|k| *k == m.kind).unwrap_or(0);
    let name = match crate::package::own(stack, "minecraft:custom_name") {
        Some(mod_api::Tag::String(s)) => Some(s.to_string_lossy()),
        _ => None,
    };
    ui().pending = Some(View { kind, way: m.way, hand, name, origin: [0.0; 2], down: false });
}

/// `removed`.
pub fn closing() {
    let mut u = ui();
    if let Some(v) = u.view.take() {
        let mut m = crate::createui::UiMsg::at(crate::createui::UI_SYMMETRY, IVec3::ZERO);
        m.a = v.kind as i32;
        m.b = v.way as i32;
        m.value = i32::from(v.hand == Hand::Off);
        u.out = Some(m);
    }
}

pub fn tick(h: &mut dyn ClientHost) {
    let v = ui().pending.take();
    if let Some(v) = v
        && h.mod_screen_open(crate::createui::MOD_ID)
    {
        ui().view = Some(v);
    }
    let close = std::mem::take(&mut ui().close);
    if close || h.mod_screen() != Some(crate::createui::MOD_ID) {
        closing();
        if close && h.mod_screen() == Some(crate::createui::MOD_ID) {
            h.mod_screen_close(crate::createui::MOD_ID);
        }
    }
    let out = ui().out.take();
    if let (Some(m), Some(tx)) = (out, crate::createui::TO_SERVER_UI.get()) {
        let _ = tx.send(h, &m);
    }
}

fn inside(v: &View, m: [f32; 2], [x, y, w, h]: [f32; 4]) -> bool {
    let (x, y) = (v.origin[0] + x, v.origin[1] + y);
    m[0] >= x && m[0] < x + w && m[1] >= y && m[1] < y + h
}

const TYPE: [f32; 4] = [45.0, 21.0, 109.0, 18.0];
const ALIGN: [f32; 4] = [45.0, 43.0, 109.0, 18.0];
const CONFIRM: [f32; 4] = [SIZE[0] - 33.0, SIZE[1] - 24.0, 18.0, 18.0];
/// From tools/gen_symmetry.py.
const MIRROR_AT: [f32; 2] = [22.34, 24.1];
const WAND_AT: [f32; 2] = [189.27, 46.97];

pub fn mouse(h: &dyn ClientHost, m: [f32; 2], b: i32, up: bool) -> bool {
    let mut u = ui();
    let Some(v) = u.view.as_mut() else { return false };
    if b == 0 {
        v.down = !up;
        if !up && inside(v, m, CONFIRM) {
            u.close = true;
            let _ = h.play_local_sound(&mod_api::SoundPlay::ui("minecraft:ui.button.click"), 0);
        }
    }
    true
}

pub fn scroll(h: &dyn ClientHost, m: [f32; 2], dy: f64) -> bool {
    let mut u = ui();
    let Some(v) = u.view.as_mut() else { return false };
    let old = (v.kind, v.way);
    let turn = |n: usize, len: usize| (n as i32 - dy.signum() as i32).clamp(0, len as i32 - 1) as usize;
    if inside(v, m, TYPE) {
        v.kind = turn(v.kind, Kind::SHOWN.len());
        if v.kind != old.0 {
            v.way = 0;
        }
    } else if inside(v, m, ALIGN) {
        v.way = turn(v.way, Kind::SHOWN[v.kind].ways().len());
    }
    if old != (v.kind, v.way) {
        let _ = h.play_local_sound(&mod_api::SoundPlay::ui("create:scroll_value").with_volume(0.25), 0);
    }
    true
}

pub fn key(k: &str) -> bool {
    let mut u = ui();
    if u.view.is_none() || k == "key.keyboard.escape" {
        return false;
    }
    if k == "key.keyboard.e" {
        u.close = true;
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
    let x = ((w - SIZE[0]) * 0.5).floor() - 20.0;
    let y = ((ht - SIZE[1]) * 0.5).floor();
    v.origin = [x, y];
    d.fill_gradient([0.0, 0.0, w, ht], 0xc0101010, 0xd0101010);
    d.sprite("create:gui/curiosities", [0.0, 131.0, SIZE[0], SIZE[1]], [x, y, SIZE[0], SIZE[1]], None);
    let title = v.name.clone().unwrap_or_else(|| tr(h, "item.create.wand_of_symmetry"));
    d.text(&title, [x + ((SIZE[0] - d.text_width(&title)) / 2.0).floor(), y + 4.0], 0xff592424, false);

    let kind = Kind::SHOWN[v.kind];
    let kinds = ["plane", "doublePlane", "triplePlane"].map(|k| tr(h, &format!("create.symmetry.mirror.{k}")));
    let ways: Vec<_> = kind.ways().iter().map(|k| tr(h, &format!("create.orientation.{k}"))).collect();
    d.text(&kinds[v.kind], [x + 51.0, y + 28.0], 0xffffffff, true);
    d.text(&ways[v.way], [x + 51.0, y + 50.0], 0xffffffff, true);

    if let Some(item) = h.item_key(&mod_api::Identifier::parse(wand::ID).unwrap()) {
        // `renderBlock` and the big wand; how they lie is in the models (tools/gen_symmetry.py).
        let shown = ["plane_z", "plane_x", "cross_y", "cross_d", "triple"][(v.kind * 2 + v.way).min(4)];
        d.item_model(item, &format!("physblock:symmetry_gui/{shown}"), [x + MIRROR_AT[0], y + MIRROR_AT[1]], 16.0);
        d.item_model(item, "physblock:symmetry_gui/wand", [x + WAND_AT[0], y + WAND_AT[1]], 64.0);
    }

    let hover = inside(v, m, CONFIRM);
    let (cx, cy) = (x + CONFIRM[0], y + CONFIRM[1]);
    let look = if hover && v.down { 36.0 } else if hover { 18.0 } else { 0.0 };
    d.sprite("create:gui/widgets", [look, 0.0, 18.0, 18.0], [cx, cy, 18.0, 18.0], None);
    d.sprite("create:gui/icons", [0.0, 16.0, 16.0, 16.0], [cx + 1.0, cy + 1.0, 16.0, 16.0], None);

    let tip = if inside(v, m, TYPE) {
        crate::displaylink::select_tip(&tr(h, "create.gui.symmetryWand.mirrorType"), &kinds, v.kind as i32)
    } else if inside(v, m, ALIGN) {
        crate::displaylink::select_tip(&tr(h, "create.gui.symmetryWand.orientation"), &ways, v.way as i32)
    } else {
        return;
    };
    let _ = d.gui_tooltip(&tip, m);
}
