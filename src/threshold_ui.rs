//! Create (MIT): ThresholdSwitchScreen, ConfigureThresholdSwitchPacket, ScrollInput,
//! SelectionScrollInput, AllGuiTextures, AllIcons и IconButton.
use super::*;
use crate::createui::{MOD_ID, UI_THRESHOLD, UiMsg};
use crate::detector::{Kind, Switch};
use mod_api::{DrawContext, Text};

#[derive(Default)]
struct Ui {
    open: Option<IVec3>,
    view: Option<View>,
    out: Vec<UiMsg>,
    close: bool,
}
struct View {
    p: IVec3,
    st: Switch,
    at: [f32; 2],
    dirty: i32,
    down: bool,
}
static UI: LazyLock<Mutex<Ui>> = LazyLock::new(|| Mutex::new(Ui::default()));
fn ui() -> std::sync::MutexGuard<'static, Ui> {
    UI.lock().unwrap_or_else(|e| e.into_inner())
}
pub(crate) fn clear() {
    *ui() = Ui::default();
}
pub(crate) fn open(p: IVec3) {
    ui().open = Some(p)
}

/// `AbstractSimiWidget.HEADER_RGB`.
const HEADER: &str = "#5391E1";

impl View {
    fn packet(&self) -> UiMsg {
        let mut m = UiMsg::at(UI_THRESHOLD, self.p);
        m.a = self.st.low;
        m.b = self.st.high;
        m.c = self.st.stacks as i32;
        m.value = self.st.inverted as i32;
        m
    }
    fn step(&self) -> i32 {
        match self.st.reading.kind {
            Kind::Fluid => 1000,
            Kind::Items if self.st.stacks => 64,
            _ => 1,
        }
    }
    fn normalize(&mut self, upper: bool) {
        let s = self.step();
        let r = self.st.reading;
        if r.kind == Kind::Unsupported || r.max - r.min < s {
            return;
        }
        let a = &mut self.st;
        a.low = (a.low / s * s).clamp(r.min, r.max - s);
        a.high = (a.high / s * s).clamp(r.min + s, r.max);
        if a.low >= a.high {
            if upper { a.low = a.high - s } else { a.high = a.low + s }
        }
    }
    /// `ThresholdSwitchBlockEntity.format`; `n` — в штуках или мБ.
    fn format(&self, host: &dyn ClientHost, n: i32) -> String {
        let suffix = match self.st.reading.kind {
            Kind::Unsupported => return String::new(),
            Kind::Fluid => "buckets",
            Kind::Rope => return host.translate("simulated.gui.threshold_switch.rope_winch_length").unwrap_or_default().replace("%1$s", &n.to_string()),
            Kind::Pulley => return arg(host, "gui.threshold_switch.pulley_y_level", &[&n.to_string()]),
            Kind::Items if self.st.stacks => "stacks",
            Kind::Items => "items",
        };
        format!("{} {}", n / self.step(), tr(host, &format!("schedule.condition.threshold.{suffix}")))
    }
}

fn tr(host: &dyn ClientHost, key: &str) -> String {
    let key = format!("create.{key}");
    host.translate(&key).unwrap_or(key)
}
fn arg(host: &dyn ClientHost, key: &str, args: &[&str]) -> String {
    let mut s = tr(host, key);
    for (i, a) in args.iter().enumerate() {
        s = s.replace(&format!("%{}$s", i + 1), a);
    }
    s
}
fn paint(text: String, color: &str) -> Text {
    Text::literal(text).with_style(crate::package::color(color))
}
fn hint(host: &dyn ClientHost, key: &str) -> Text {
    let mut style = crate::package::color("dark_gray");
    style.italic = Some(true);
    Text::literal(tr(host, &format!("gui.scrollInput.{key}"))).with_style(style)
}

fn read(host: &dyn ClientHost, p: IVec3) -> Option<(Switch, String)> {
    let level = host.local_player()?.entity().level(host)?;
    let s = transport::state_at(host, level, p);
    if kinetics::block_of(&s) != detector::SWITCH {
        return None;
    }
    let be = host.block_entity(level, p.to_array())?;
    let target = transport::state_at(host, level, p + detector::target(&s));
    Some((Switch::read(&be.data(host).unwrap_or_default()), kinetics::block_of(&target).to_owned()))
}
pub(crate) fn closing() {
    let mut u = ui();
    if let Some(v) = u.view.take() {
        u.out.push(v.packet())
    }
}
pub(crate) fn tick(host: &mut dyn ClientHost) {
    let p = ui().open.take();
    if let Some(p) = p
        && let Some((st, _)) = read(host, p)
        && host.mod_screen_open(MOD_ID)
    {
        let mut v = View { p, st, at: [0.; 2], dirty: -1, down: false };
        v.normalize(true);
        ui().view = Some(v);
    }
    let p = ui().view.as_ref().map(|v| v.p);
    if let Some(p) = p {
        let state = read(host, p);
        let close = {
            let mut u = ui();
            std::mem::take(&mut u.close)
        };
        if close || state.is_none() || host.mod_screen() != Some(MOD_ID) {
            closing();
            if host.mod_screen() == Some(MOD_ID) {
                host.mod_screen_close(MOD_ID);
            }
        } else if let Some((st, _)) = state {
            let mut u = ui();
            if let Some(v) = &mut u.view {
                v.st.reading = st.reading;
                v.st.powered = st.powered;
                v.normalize(true);
                if v.dirty >= 0 {
                    v.dirty += 1;
                }
                if v.dirty >= 20 {
                    v.dirty = -1;
                    let m = v.packet();
                    u.out.push(m);
                }
            }
        }
    }
    let out = std::mem::take(&mut ui().out);
    if let Some(tok) = createui::TO_SERVER_UI.get() {
        for m in out {
            let _ = tok.send(host, &m);
        }
    }
}

fn inside(at: [f32; 2], m: [f32; 2], x: f32, y: f32, w: f32, h: f32) -> bool {
    (x..x + w).contains(&(m[0] - at[0])) && (y..y + h).contains(&(m[1] - at[1]))
}
pub(crate) fn mouse(host: &dyn ClientHost, m: [f32; 2], button: i32, up: bool) -> bool {
    let mut u = ui();
    let Some(v) = &mut u.view else { return false };
    if button != 0 {
        return true;
    }
    v.down = !up;
    if up {
        return true;
    }
    if inside(v.at, m, 120., 79., 18., 18.) {
        v.st.inverted = !v.st.inverted;
        let msg = v.packet();
        u.out.push(msg);
    } else if inside(v.at, m, 149., 79., 18., 18.) {
        u.close = true;
    } else {
        return true;
    }
    let _ = host.play_local_sound(&mod_api::SoundPlay::ui("minecraft:ui.button.click"), 0);
    true
}
pub(crate) fn scroll(host: &dyn ClientHost, m: [f32; 2], dy: f64) -> bool {
    let mut u = ui();
    let Some(v) = &mut u.view else { return false };
    let items = v.st.reading.kind == Kind::Items;
    let w = if items { 48. } else { 103. };
    let shift = host.is_key_down("key.keyboard.left.shift") || host.is_key_down("key.keyboard.right.shift");
    let delta = dy.signum() as i32 * v.step() * if shift { 10 } else { 1 };
    let top = inside(v.at, m, 48., 23., w, 18.);
    if dy == 0. || v.st.reading.kind == Kind::Unsupported {
        return true;
    }
    if items && inside(v.at, m, 100., 23., 52., 42.) {
        v.st.stacks = dy < 0.;
    } else if top {
        v.st.high = v.st.high.saturating_add(delta)
    } else if inside(v.at, m, 48., 47., w, 18.) {
        v.st.low = v.st.low.saturating_add(delta)
    } else {
        return true;
    }
    v.normalize(top);
    v.dirty = 0;
    let _ = host.play_local_sound(&mod_api::SoundPlay::ui("create:scroll_value").with_volume(0.25).with_pitch(1.5), 0);
    true
}
pub(crate) fn key(k: &str) -> bool {
    let mut u = ui();
    if u.view.is_none() || k == "key.keyboard.escape" {
        return false;
    }
    if k == "key.keyboard.e" {
        u.close = true;
    }
    true
}

pub(crate) fn render(host: &dyn ClientHost, draw: &mut dyn DrawContext, m: [f32; 2]) {
    let mut u = ui();
    let Some(v) = &mut u.view else { return };
    let size = draw.size();
    let x = ((size[0] - 182.) * 0.5).floor() - 20.;
    let y = ((size[1] - 103.) * 0.5).floor();
    v.at = [x, y];
    let st = v.st;
    let items = st.reading.kind == Kind::Items;
    let target = read(host, v.p).map(|t| t.1).unwrap_or_default();
    let icon = |id: &str| mod_api::Identifier::parse(id).ok().and_then(|id| host.item_key(&id));
    let bg = "create:gui/threshold_switch";
    draw.fill_gradient([0., 0., size[0], size[1]], 0xc0101010, 0xd0101010);
    draw.sprite(bg, [0., 0., 182., 103.], [x, y, 182., 103.], None);
    let title = tr(host, "gui.threshold_switch.title");
    draw.text(&title, [x + 91. - (draw.text_width(&title) / 2.).floor(), y + 4.], 0xff592424, false);
    let mut tip = Vec::new();
    let hover = |a, b, w, h| inside(v.at, m, a, b, w, h);
    for (upper, offset, n, sign) in [(true, 0., st.high, "≥"), (false, 24., st.low, "≤")] {
        draw.sprite(bg, [0., if items { 105. } else { 129. }, 115., 22.], [x + 44., y + 21. + offset, 115., 22.], None);
        let value = if items { format!("{}", n / v.step()) } else { v.format(host, n) };
        draw.text(&format!("{sign} {value}"), [x + 53., y + 28. + offset], 0xffffffff, true);
        if items {
            draw.text(&tr(host, if st.stacks { "schedule.condition.threshold.stacks" } else { "schedule.condition.threshold.items" }), [x + 105., y + 28. + offset], 0xffffffff, true);
        }
        if (st.inverted ^ st.powered) == upper {
            draw.sprite(bg, [0., 153., 24., 24.], [x + 20., y + 20. + offset, 24., 24.], None);
        }
        if let Some(key) = icon("minecraft:redstone_torch") {
            draw.item_model(
                key,
                if upper ^ st.inverted { "physblock:threshold_gui/torch_on" } else { "physblock:threshold_gui/torch_off" },
                // The middle of the block turned by -22.5 and 45 degrees; the second one is 26 lower.
                [x + 22., y + 19. + if upper { 0. } else { 26. }],
                20.,
            );
        }
        // Второй факел ниже на 26, а не на 24.
        if hover(23., if upper { 24. } else { 50. }, 16., 16.) && tip.is_empty() {
            let key = if upper ^ st.inverted { "power_on_when" } else { "power_off_when" };
            tip.push(paint(tr(host, &format!("gui.threshold_switch.{key}")), HEADER));
        }
        if hover(48., 23. + offset, if items { 48. } else { 103. }, 18.) && st.reading.kind != Kind::Unsupported {
            let key = if upper { "upper_threshold" } else { "lower_threshold" };
            tip = vec![paint(tr(host, &format!("gui.threshold_switch.{key}")), HEADER), hint(host, "scrollToModify"), hint(host, "shiftScrollsFaster")];
        }
    }
    if items && hover(100., 23., 52., 42.) {
        let options = ["items", "stacks"].map(|k| tr(host, &format!("schedule.condition.threshold.{k}")));
        tip = crate::displaylink::select_tip(&tr(host, "schedule.condition.threshold.item_measure"), &options, st.stacks as i32);
        tip.push(hint(host, "scrollToSelect"));
    }
    if let Some(key) = icon(detector::SWITCH) {
        draw.item(key, [x + 188., y + 47.], 80.);
    }
    let item = icon(&target).filter(|_| target != "minecraft:air");
    if let Some(key) = item.or_else(|| icon("minecraft:barrier")) {
        draw.item(key, [x + 13., y + 80.], 16.);
    }
    if hover(13., 80., 16., 16.) {
        if let Some(key) = item {
            if let Some(s) = mod_api::ItemStack::new(key, 1) {
                tip.push(Text::literal(host.hover_name(&s)));
            }
            let r = st.reading;
            if r.kind == Kind::Unsupported {
                tip.push(paint(tr(host, "gui.threshold_switch.incompatible"), "gray"));
            } else {
                tip.push(paint(arg(host, "gui.threshold_switch.currently", &[&v.format(host, r.count)]), "dark_aqua"));
                let max = v.format(host, r.max);
                tip.push(paint(
                    if r.min / v.step() == 0 {
                        arg(host, "gui.threshold_switch.range_max", &[&max])
                    } else {
                        arg(host, "gui.threshold_switch.range", &[&(r.min / v.step()).to_string(), &max])
                    },
                    "gray",
                ));
            }
        } else {
            tip.push(Text::literal(tr(host, "gui.threshold_switch.not_attached")));
        }
        tip.push(paint(tr(host, "display_link.view_compatible"), "dark_gray"));
    }
    for (dx, ix, iy) in [(120., 128., 64.), (149., 0., 16.)] {
        let h = hover(dx, 79., 18., 18.);
        let src = if h && v.down {
            36.
        } else if h {
            18.
        } else {
            0.
        };
        draw.sprite("create:gui/widgets", [src, 0., 18., 18.], [x + dx, y + 79., 18., 18.], None);
        draw.sprite("create:gui/icons", [ix, iy, 16., 16.], [x + dx + 1., y + 80., 16., 16.], None);
        if h && dx == 120. {
            tip.push(Text::literal(tr(host, "gui.threshold_switch.invert_signal")));
        }
    }
    if !tip.is_empty() {
        let _ = draw.gui_tooltip(&tip, m);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn thresholds_follow_step() {
        let mut v = View { p: IVec3::ZERO, st: Switch::read(&mod_api::Compound::new()), at: [0.; 2], dirty: -1, down: false };
        v.st.reading = detector::Reading { kind: Kind::Items, min: 0, count: 0, max: 1728 };
        v.st.stacks = true;
        v.st.low = 160;
        v.normalize(false);
        assert_eq!((v.st.low, v.st.high), (128, 192));
        v.st.reading.kind = Kind::Fluid;
        v.st.reading.max = 8000;
        v.normalize(true);
        assert_eq!((v.st.low, v.st.high), (0, 1000));
    }
}
