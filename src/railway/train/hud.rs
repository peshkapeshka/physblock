//! Create 6.0.10 (MIT): TrainHUD, TrainHUDUpdatePacket, TrainPromptPacket.
//! The speed strip mirrors measured motion; scrolling changes actual throttle
//! only while the sender still owns the authenticated physical control lease.
use super::*;
use mod_api::{DrawContext, GuiDraw, PayloadCodec, Text, ToClient};
use mod_api::{client::hud_layout::PoseOp, text::{TextContent,TextStyle}};
const MIN: f64 = 1. / 18.;
const STEPS: f64 = 18.;
const W: f32 = 182.;
const TEX: &str = "create:gui/widgets";
const SCALE: f64 = 100_000.;

#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub(crate) struct Status {
    lease: i64,
    body: i64,
    speed: f64,
    throttle: f64,
    fuel: bool,
    front_x: i32,
    front_z: i32,
    inverted: bool,
    prompt_num: u8,
    progress: u8,
    prompt: String,
}
pub(crate) static PACKET: OnceLock<ToClient<Status>> = OnceLock::new();

#[derive(Default)]
struct Hud {
    real: Option<Status>,
    visible_speed: f32,
    visible_throttle: f32,
    edit: Option<(i64, f64)>,
    prompt_width: f32,
    prompt: PromptMemory,
    since: u8,
}
static HUD: LazyLock<Mutex<Hud>> = LazyLock::new(Default::default);
pub(crate) fn receive(m: Status) {
    if !m.speed.is_finite() || !(0.05..=1.).contains(&m.throttle) {
        return;
    }
    let mut h = HUD.lock().unwrap();
    if h.real.as_ref().is_none_or(|p| p.lease != m.lease) {
        *h = Hud {
            visible_throttle: m.throttle as f32,
            ..Hud::default()
        };
    }
    if h.edit
        .is_some_and(|(session, want)| session != m.lease || (m.throttle - want).abs() < 1e-5)
    {
        h.edit = None;
    }
    h.prompt.observe(&m);
    h.real = Some(m);
    h.since = 0;
}
pub(crate) fn clear() {
    *HUD.lock().unwrap() = Hud::default();
}
fn quantized(speed: f64, fueled: bool) -> f32 {
    let max = top_speed(fueled);
    (((speed.abs() / (manual() * max) + 0.05).clamp(0., 1.) * STEPS).floor() / STEPS) as f32
}
fn step(x: f64, d: f64) -> f64 {
    (x + d.signum() / STEPS).clamp(MIN, 1.)
}
pub(crate) fn scroll(h: &mut dyn ClientHost, amount: f64) -> bool {
    if !amount.is_finite() || amount == 0. {
        return false;
    }
    let Some((session, _)) = controls::client_lease() else {
        return false;
    };
    let changed = {
        let mut ui = HUD.lock().unwrap();
        let Some(m) = ui.real.as_ref().filter(|m| m.lease == session) else {
            return false;
        };
        let prev = ui
            .edit
            .filter(|e| e.0 == session)
            .map_or(m.throttle, |e| e.1);
        let next = step(prev, amount);
        ui.edit = Some((session, next));
        next
    };
    if let Some(tok) = createui::TO_SERVER_UI.get() {
        let mut msg = createui::UiMsg::at(createui::UI_TRAIN_THROTTLE, IVec3::ZERO);
        msg.body = session;
        msg.value = (changed * SCALE).round() as i32;
        let _ = tok.send(h, &msg);
    }
    true
}
pub(crate) fn apply(
    p: PlayerRef,
    session: i64,
    value: i32,
) {
    let mut db = db();
    let Some((dim, layer, id)) = db.iter_mut().find_map(|(dim, l)| {
        let id = l.trains.values().find(|t| t.driver.is_some_and(|d| controls::peer(d, p) && d.lease == session))?.id;
        Some((dim, l, id))
    }) else {
        return;
    };
    let Some(t) = layer.trains.get_mut(&id) else { return };
    // Пульт и место машиниста каждый тик сверяет `controls::check`.
    if !(5556..=100000).contains(&value)
        || journal::frozen(dim, id)
        || t.derailed
        || t.driver.is_none_or(|d| !d.received)
    {
        return;
    }
    t.throttle = f64::from(value) / SCALE;
    layer.saved_dirty = true;
}
pub(crate) fn send(h: &mut dyn ServerHost, dim: &str, p: PlayerRef) {
    let Some(tok) = PACKET.get() else {
        return;
    };
    let wr = {
        let table = db();
        let Some((home, t, d)) = controls::driven(&table, dim, p) else {
            return;
        };
        let Some(body) = controls::cabin(dim, home, t, d) else { return };
        // Станции поезда известны в его измерении.
        let dim = home;
        if t.derailed || journal::frozen(dim, t.id) {
            return;
        }
        let (prompt_num, prompt, progress) = if let Some(id) = t.station {
            let mode = if d.input & controls::SPACE != 0 {
                1
            } else if controls::drive(d).0 != 0. {
                3
            } else {
                0
            };
            (mode, network::station_label(dim, id).unwrap_or_default(), 0)
        } else if let Some(m) = t.manual_dock.filter(|m| m.held(Some(d), t.destination)) {
            (4, String::new(), remaining(m.distance, m.initial))
        } else if let Some(id) = t.look_ahead {
            (2, network::station_label(dim, id).unwrap_or_default(), 0)
        } else {
            (0, String::new(), 0)
        };
        let front = -t.front;
        Status {
            lease: d.lease,
            body: body as i64,
            speed: t.speed,
            throttle: t.throttle,
            fuel: t.fuel > 0,
            front_x: front.x,
            front_z: front.z,
            inverted: d.reverse,
            prompt_num,
            progress,
            prompt,
        }
    };
    let _ = tok.send(h, p, &wr);
}
fn remaining(now: f64, start: f64) -> u8 {
    if !now.is_finite() || start <= 0. || !start.is_finite() {
        return 0;
    }
    let f = now / start;
    ((1. - (1. - f).powi(2)).clamp(0., 1.) * 30.) as u8
}
#[derive(Clone, Debug, PartialEq)]
enum Prompt {
    Arrived(String),
    Approach(String),
    Departure(String),
    Progress(u8),
}
impl Prompt {
    fn from_status(m: &Status) -> Option<Self> {
        if m.prompt_num == 4 {
            return Some(Self::Progress(m.progress.min(30)));
        }
        if m.prompt.trim().is_empty() {
            return None;
        }
        let station = m
            .prompt
            .chars()
            .filter(|c| !c.is_control())
            .collect::<String>();
        if station.trim().is_empty() {
            return None;
        }
        Some(match m.prompt_num {
            1 => Self::Arrived(station),
            2 => Self::Approach(station),
            3 => Self::Departure(station),
            _ => return None,
        })
    }
    fn styled(text: &str, color: u32) -> Text {
        let mut style = TextStyle::default();
        style.color = Some(format!("#{color:06X}"));
        Text::literal(text).with_style(style)
    }
    fn component(&self, jump: impl FnOnce() -> Text) -> (Text, bool) {
        let (key, fallback, arguments) = match self {
            Self::Arrived(s) => (
                "create.train.arrived_at",
                "Arrived at %s",
                vec![Self::styled(s, 0x704630)],
            ),
            Self::Approach(s) => (
                "create.contraption.controls.approach_station",
                "Hold %1$s to approach %2$s",
                vec![jump(), Text::literal(s)],
            ),
            Self::Departure(s) => (
                "create.train.departing_from",
                "Departing from %s",
                vec![Self::styled(s, 0x704630)],
            ),
            Self::Progress(n) => {
                let n = (*n).min(30);
                let done = Self::styled(&"|".repeat(30 - usize::from(n)), bar_color(n) & 0xFFFFFF);
                return (
                    done.append(Self::styled(&"|".repeat(usize::from(n)), 0x544d45)),
                    true,
                );
            }
        };
        (
            Text::new(TextContent::Translatable {
                key: key.into(),
                fallback: Some(fallback.into()),
                arguments,
            }),
            false,
        )
    }
}
fn jump_label(h: &dyn ClientHost) -> Text {
    let key = Text::new(TextContent::Keybind("key.jump".into()));
    h.text_string(&key)
        .ok()
        .filter(|s| !s.trim().is_empty() && s != "key.jump")
        .map_or(key, Text::literal)
}
#[derive(Default)]
struct PromptMemory {
    input: Option<Prompt>,
    keep_alive: u8,
}
impl PromptMemory {
    fn observe(&mut self, m: &Status) {
        if let Some(input) = Prompt::from_status(m) {
            self.input = Some(input);
            self.keep_alive = 30;
        }
    }
    fn tick(&mut self) {
        if self.keep_alive == 0 {
            self.input = None;
        } else {
            self.keep_alive -= 1;
        }
    }
}
fn bar_color(progress: u8) -> u32 {
    let p = f32::from(progress.min(30)) / 30.;
    let mix = |green: f32, yellow: f32| (green + (yellow - green) * p) as u32;
    0xff000000
        | mix(0x52 as f32, 0xff as f32) << 16
        | mix(0x99 as f32, 0xc2 as f32) << 8
        | mix(0x15 as f32, 0x44 as f32)
}
pub(crate) fn tick(h: &dyn ClientHost) {
    let active = controls::client_lease();
    let mut ui = HUD.lock().unwrap();
    ui.since = ui.since.saturating_add(1);
    ui.prompt.tick();
    let Some((_, _)) = active else {
        return;
    };
    let Some(m) = ui
        .real
        .as_ref()
        .filter(|m| active.is_some_and(|a| a.0 == m.lease))
        .cloned()
    else {
        return;
    };
    let target = quantized(m.speed, m.fuel);
    ui.visible_speed += (target - ui.visible_speed) * 0.5;
    let throttle = ui.edit.map_or(m.throttle, |t| t.1) as f32;
    ui.visible_throttle += (throttle - ui.visible_throttle) * 0.75;
    let width = ui
        .prompt
        .input
        .as_ref()
        .and_then(|p| h.text_width(&p.component(|| jump_label(h)).0).ok())
        .filter(|w| *w > 0)
        .map_or(0., |w| w as f32 + 17.);

    ui.prompt_width += (width - ui.prompt_width) * 0.5;
}
fn direction_frame(track: DVec3, look: DVec3, inverted: bool, keys: u8) -> u8 {
    let yaw = track.z.atan2(track.x).to_degrees() + 180.;
    let camera = (-look.x).atan2(look.z).to_degrees();
    let reversing = keys & controls::BACK != 0;
    let inverted = inverted ^ reversing;
    let shortest = (yaw - camera + 180.).rem_euclid(360.) - 180.;
    let mut angle = shortest + if inverted { -90. } else { 90. };
    if angle.abs() < 60. {
        angle = 0.;
    }
    let steer =
        f64::from(i8::from(keys & controls::RIGHT != 0) - i8::from(keys & controls::LEFT != 0))
            * 45.;
    angle += if reversing { -steer } else { steer };
    ((angle / 22.5 + 0.5).floor() as i32).rem_euclid(16) as u8
}
pub(crate) fn render(h: &dyn ClientHost, d: &mut dyn DrawContext, hidden: bool) {
    if hidden
        || h.local_player()
            .is_none_or(|p| p.is_spectator(h) != Some(false))
    {
        return;
    }
    let Some((session, keys)) = controls::client_lease() else {
        return;
    };
    let ui = HUD.lock().unwrap();
    if ui.since > 30 {
        return;
    }
    let Some(m) = ui.real.as_ref().filter(|m| m.lease == session) else {
        return;
    };
    let [w, hpx] = d.size();
    let x = w * 0.5 - 91.;
    let y = hpx - 29.;
    d.sprite(TEX, [0., 200., 186., 7.], [x - 2., y + 1., 186., 7.], None);
    d.sprite(TEX, [0., 190., W, 5.], [x, y, W, 5.], None);
    let speed = (ui.visible_speed.clamp(0., 1.) * W).floor();
    if speed > 0. {
        d.sprite(TEX, [0., 185., speed, 5.], [x, y, speed, 5.], None);
    }
    let cap = (ui.visible_throttle.clamp(0., 1.) * W).floor();
    if W - cap > 0. {
        d.sprite(
            TEX,
            [cap, 195., W - cap, 5.],
            [x + cap, y, W - cap, 5.],
            None,
        );
    }
    d.sprite(
        TEX,
        [0., 209., 6., 9.],
        [x + cap.max(1.) - 3., y - 2., 6., 9.],
        None,
    );
    d.sprite(
        TEX,
        [77., 165., 28., 20.],
        [x + 77., y - 20., 28., 20.],
        None,
    );
    if let Some(pose) = crate::client::frame_pose(m.body as u64, 1.)
        && let Some(look) = h
            .local_player()
            .and_then(|p| p.entity().view_vector(h))
            .map(v3)
    {
        let track = pose.rotation * DVec3::new(m.front_x as f64, 0., m.front_z as f64);
        let frame = direction_frame(track, look, m.inverted, keys);
        const R: f32 = 0.925 * 0.75 * 12.;
        d.sprite(
            "ponder:gui/placement_indicator",
            [0., 16. * f32::from(frame), 16., 16.],
            [x + 91. - R, y - 9. - R, 2. * R, 2. * R],
            None,
        );
    }
    let line = ui.prompt.input.as_ref().and_then(|p| {
        let (form, shadow) = p.component(|| jump_label(h));
        let width = h.text_width(&form).ok().filter(|w| *w > 0)? as f32;
        Some((form, width, shadow))
    });
    draw_prompt(d, w, y, ui.prompt_width, line);
}

/// Use the same styled component/font for measurement and painting. The
/// 256px source texture limits a source rectangle, not the displayed panel.
/// On an unusually narrow GUI only, fit the text under a native pose scale.
fn draw_prompt(
    d: &mut dyn DrawContext,
    window: f32,
    baseline: f32,
    animated: f32,
    line: Option<(Text, f32, bool)>,
) {
    let cap = (window - 12.).max(0.);
    let pw = animated.floor().min(cap);
    if pw <= 1. {
        return;
    }
    let center = (window / 2.).floor();
    let px = center - pw / 2.;
    let py = baseline - 27.;
    let src_width = pw.min(256.);
    d.sprite(TEX, [8., 209., 3., 16.], [px - 3., py, 3., 16.], None);
    d.sprite(TEX, [11., 209., 3., 16.], [px + pw, py, 3., 16.], None);
    d.sprite(
        TEX,
        [128. - src_width * 0.5, 230., src_width, 16.],
        [px, py, pw, 16.],
        None,
    );
    if let Some((text, width, shadow)) = line {
        let scale = ((cap - 17.).max(1.) / width).min(1.);
        let measured = width * scale;
        // Keep the original few-frame reveal, but evaluate it *after* fitting
        // an oversized label to the same visible panel that draws the glyphs.
        if measured < pw - 10. {
            let x = center - measured / 2.;
            let y = py + 4. + (1. - scale) * 4.;
            let color = 0xff544d45;
            let _ = d.gui_paint(&[
                GuiDraw::Push(vec![PoseOp::Translate(x, y), PoseOp::Scale(scale, scale)]),
                GuiDraw::Text {
                    text,
                    x: 0,
                    y: 0,
                    color,
                    shadow,
                },
                GuiDraw::Pop,
            ]);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn status(mode: u8, name: &str) -> Status {
        Status {
            lease: 9,
            body: 11,
            speed: 0.5,
            throttle: 1.,
            fuel: false,
            front_x: 1,
            front_z: 0,
            inverted: false,
            prompt_num: mode,
            progress: 15,
            prompt: name.into(),
        }
    }

    #[test]
    fn native_prompt_retains_real_binding_and_persists_across_idle_packets() {
        let m = status(2, "Сортировочная платформа");
        let mut cache = PromptMemory::default();
        cache.observe(&m);
        let display = cache
            .input
            .as_ref()
            .unwrap()
            .component(|| Text::literal("F8"))
            .0;
        let TextContent::Translatable {
            key,
            fallback,
            arguments,
        } = display.content
        else {
            panic!()
        };
        assert_eq!(key, "create.contraption.controls.approach_station");
        assert!(fallback.is_some());
        assert_eq!(arguments[0].content, TextContent::Literal("F8".into()));
        assert_eq!(arguments[1].content, TextContent::Literal(m.prompt.clone()));
        for _ in 0..30 {
            cache.observe(&status(0, ""));
            cache.tick();
            assert!(cache.input.is_some());
        }
        cache.tick();
        assert!(cache.input.is_none());
        cache.observe(&status(4, ""));
        let (_, shadow) = cache.input.as_ref().unwrap().component(|| unreachable!());
        assert!(shadow);
    }

    #[derive(Default)]
    struct DrawFixture {
        quads: Vec<([f32; 4], [f32; 4])>,
        typed: Vec<GuiDraw>,
    }
    impl DrawContext for DrawFixture {
        fn sprite(&mut self, name: &str, src: [f32; 4], dst: [f32; 4], _: Option<u32>) -> bool {
            assert_eq!(name, TEX);
            self.quads.push((src, dst));
            true
        }
        fn gui_paint(&mut self, draws: &[GuiDraw]) -> Result<(), mod_api::TextFormError> {
            self.typed.extend_from_slice(draws);
            Ok(())
        }
    }

    #[test]
    fn long_native_prompt_is_actually_submitted_without_leaving_an_empty_panel() {
        for (gui_w, text_w, expect_full) in
            [(800., 321., true), (300., 321., false), (350., 139., true)]
        {
            let mut frame = DrawFixture::default();
            let line = Text::literal("Удерживайте F8 для прибытия на Сортировочная");
            draw_prompt(
                &mut frame,
                gui_w,
                180.,
                text_w + 17.,
                Some((line.clone(), text_w, false)),
            );
            assert_eq!(frame.quads.len(), 3);
            let (src, dest) = frame.quads[2];
            assert!(src[0] >= 0. && src[0] + src[2] <= 256.);
            assert!(dest[0] >= 0. && dest[0] + dest[2] <= gui_w);
            let [
                GuiDraw::Push(ops),
                GuiDraw::Text {
                    text,
                    color,
                    shadow,
                    ..
                },
                GuiDraw::Pop,
            ] = frame.typed.as_slice()
            else {
                panic!("prompt painted no text")
            };
            assert_eq!(text, &line);
            assert_eq!(*color, 0xff544d45);
            assert!(!shadow);
            let [PoseOp::Translate(x, _), PoseOp::Scale(sx, sy)] = ops.as_slice() else {
                panic!()
            };
            assert_eq!(sx, sy);
            assert_eq!(*sx == 1., expect_full);
            assert!((x + text_w * sx * 0.5 - (gui_w / 2.).floor()).abs() < 1e-4);
        }
    }
    #[test]
    fn manual_berthing_bar_uses_original_quadratic_progress_and_colors() {
        assert_eq!(remaining(500., 500.), 30);
        assert_eq!(remaining(250., 500.), 22);
        assert_eq!(remaining(0., 500.), 0);
        assert_eq!(bar_color(0), 0xff529915);
        assert_eq!(bar_color(30), 0xffffc244);
    }
    #[test]
    fn compass_selects_the_original_ponder_atlas_frame() {
        assert_eq!(direction_frame(DVec3::NEG_Z, DVec3::NEG_Z, false, 0), 0);
        assert_eq!(
            direction_frame(DVec3::NEG_Z, DVec3::NEG_Z, false, controls::RIGHT),
            2
        );
        assert_eq!(
            direction_frame(DVec3::NEG_Z, DVec3::NEG_Z, false, controls::LEFT),
            14
        );
        assert_eq!(direction_frame(DVec3::NEG_Z, DVec3::Z, true, 0), 0);
    }
    #[test]
    fn throttle_and_speed_display_follow_original_step_limits() {
        assert_eq!(quantized(0., false), 0.);
        assert_eq!(quantized(10., false), 1.);
        assert!(quantized(0.6, false) > quantized(0.6, true));
        assert_eq!(step(MIN, -1.), MIN);
        assert_eq!(step(1., 1.), 1.);
        assert!((step(0.5, 1.) - 0.5 - MIN).abs() < 1e-12);
    }
}
