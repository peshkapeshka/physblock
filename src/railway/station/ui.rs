//! Create (MIT): StationBlockEntity.tick/resolveFlagAngle, StationRenderer.renderFlag/transformFlag.
//! StationScreen, AbstractStationScreen, AssemblyScreen, StationEditPacket, TrainEditPacket,
//! TrainIconType, IconButton, WideIconButton and AllGuiTextures (Create MIT).
use super::super::train::Berth;
use super::*;
use crate::address::Address;
use mod_api::DrawContext;
#[derive(Default)]
struct Ui {
    pending: Option<IVec3>,
    open: Option<View>,
    out: Vec<createui::UiMsg>,
    close: bool,
    areas: HashMap<IVec3, (i64, Area)>,
    flags: HashMap<IVec3, (i64, StationFlag)>,
}
#[derive(Clone, Copy, Default)]
struct StationFlag {
    previous: f32,
    value: f32,
    raised: bool,
}
impl StationFlag {
    fn settled(self) -> bool {
        (self.previous - self.value).abs() < 1e-5 &&
            (self.value - u8::from(self.raised) as f32).abs() < 1e-5
    }
    fn tick(&mut self, want: bool) -> (bool, bool) {
        let old_target = self.raised;
        if !old_target || self.settled() { self.raised = want; }
        self.previous = self.value;
        self.value = (self.value + if self.raised { 0.1 } else { -0.1 }).clamp(0., 1.);
        (!old_target && self.raised, !old_target && (self.previous > 0.15) != (self.value > 0.15))
    }
    fn frame(self, partial: f32) -> f32 { self.previous + (self.value - self.previous) * partial }
}
fn train_present(nbt: &Compound) -> bool {
    match nbt.get(&"PbTrainPresent".into()) {
        Some(Tag::Byte(value)) => *value != 0,
        _ => matches!(nbt.get(&"PbArrivedTrain".into()), Some(Tag::String(old)) if !old.0.is_empty()),
    }
}
fn flag_orientation(signed: IVec3, delta: IVec3) -> (f32, bool) {
    let nearest = if signed.z.abs() >= signed.x.abs() {
        IVec3::Z * signed.z.signum()
    } else { IVec3::X * signed.x.signum() };
    (transport::horizontal_angle(nearest) - 90., delta.dot(IVec3::new(-nearest.z,0,nearest.x)) > 0)
}

/// Поезд в окне (`displayedTrain`, `trainPosition`, `leavingAnimation`).
struct Shown {
    berth: Berth,
    /// Поле названия поезда.
    name: Address,
    sent: String,
    position: f32,
    previous: f32,
    leaving: u32,
    /// Для плавности между тиками: окну доля тика не видна.
    ticked: std::time::Instant,
}
impl Shown {
    fn new(h: &dyn ClientHost, berth: Berth) -> Self {
        let name = if berth.name == super::super::train::UNNAMED {
            h.translate("create.train.unnamed").unwrap_or_else(|| berth.name.clone())
        } else {
            berth.name.clone()
        };
        let mut s = Self { berth, sent: name.clone(), name: Address::with_max(&name, 35), position: 0., previous: 0., leaving: 0, ticked: std::time::Instant::now() };
        s.position = s.place(15., 5.);
        s.previous = s.position;
        s
    }
    /// Место значка: на стоянке — посередине, в пути — левее.
    fn place(&self, scale: f32, slack: f32) -> f32 {
        let target = icon_target(&self.berth);
        let f = if self.berth.present { 0. } else { self.berth.distance as f32 / 8. / scale };
        target - (target + slack) * f
    }
    /// Тик показа; false — поезд уехал из окна.
    fn tick(&mut self, now: Option<&Berth>) -> bool {
        self.previous = self.position;
        self.ticked = std::time::Instant::now();
        if self.leaving > 0 {
            let f = 1. - self.leaving as f32 / 80.;
            let target = icon_target(&self.berth);
            self.position = target + f * f * f * (200. - target + 5.);
            self.leaving -= 1;
            return self.leaving > 0;
        }
        match now.filter(|b| b.id == self.berth.id) {
            None => self.leaving = 80,
            Some(b) => {
                self.berth = b.clone();
                self.position = self.place(30., icon_width(&self.berth));
            }
        }
        true
    }
}
const ENGINE: i32 = -1;
const FLIPPED_ENGINE: i32 = -2;
/// `TrainIconType.getIconOffset` и `getIconWidth`.
fn icon(length: i32) -> (f32, f32) {
    match length {
        FLIPPED_ENGINE => (0., 19.),
        ENGINE => (62., 19.),
        ..3 => (34., 7.),
        ..9 => (20., 13.),
        _ => (42., 19.),
    }
}
fn icon_width(b: &Berth) -> f32 {
    let last = b.spacing.len().saturating_sub(1);
    icon(ENGINE).1 + b.spacing.iter().enumerate().skip(1)
        .map(|(i, &n)| icon(if i == last && b.double_ended { FLIPPED_ENGINE } else { n }).1 + 1.)
        .sum::<f32>()
}
fn icon_target(b: &Berth) -> f32 {
    let w = icon_width(b);
    100. - (w / 2.).floor() - (w - 130.).max(0.)
}
/// `nameBoxX`: край поля, выровненного по середине окна.
fn name_x(width: f32, field: f32) -> f32 {
    100. - ((width.min(field) + 10.) / 2.).floor()
}
const NAME_W: f32 = 180.;
const TRAIN_W: f32 = 125.;

struct View {
    p: IVec3,
    name: Address,
    sent: String,
    at: [f32; 2],
    assembling: bool,
    rail: AssemblyRail,
    shown: Option<Shown>,
    held: bool,
    has_drawn: bool,
    door_mode: usize,
    door_sent: usize,
    fault: Option<(i32, String, Vec<String>)>,
}
static CACHE: LazyLock<Mutex<Ui>> = LazyLock::new(Default::default);
fn ui() -> std::sync::MutexGuard<'static, Ui> {
    CACHE.lock().unwrap_or_else(|x| x.into_inner())
}
pub(crate) fn clear() {
    *ui() = Ui::default()
}
pub(crate) fn click(h: &dyn ClientHost, p: IVec3, s: &str, held: &str, sneak: bool) -> bool {
    if block_of(s) == ID && crate::frogport::is_postbox(held) {
        // `PackagePortTargetSelectionHandler.onUse`: ящик привязывают, окно не открывается.
        return true;
    }
    if block_of(s) == ID && !sneak && held == "minecraft:filled_map" {
        return true;
    }
    if block_of(s) == ID && !sneak && held != "create:wrench" {
        ui().pending = Some(p);
        return true;
    }
    if block_of(s) == super::super::ID {
        let _ = h;
        return ui().areas.values().any(|(_, a)| a.index(p).is_some());
    }
    false
}
pub(super) fn refresh(h: &dyn ClientHost, p: IVec3, c: &Compound, t: i64, st: &str) {
    let assembly = prop(st, "assembling") == Some("true");
    let present = train_present(c);
    let (up, down) = {
        let mut u = ui();
        let (seen, f) = u.flags.entry(p).or_insert((t, StationFlag::default()));
        *seen = t;
        f.tick(assembly || present)
    };
    if up || down {
        let at = p.as_dvec3() + 0.5;
        // The original playAt(..., true) delays sounds beyond ten blocks.
        let delay = h.camera().map_or(0, |camera| {
            let d = (DVec3::from_array(camera.position) - at).length();
            if d > 10. { (d / 2.).floor() as u32 } else { 0 }
        });
        let play = |event, volume, pitch| {
            for (event, volume, pitch) in crate::sounds::parts(event, volume, pitch) {
                let sound = mod_api::SoundPlay::at(&event, mod_api::SoundSource::Blocks, at.to_array()).with_volume(volume).with_pitch(pitch);
                let _ = h.play_local_sound(&sound, delay);
            }
        };
        if up { play("create:contraption_disassemble", 1.0, 2.0); }
        if down {
            play("create:contraption_assemble", 0.75, 1.5);
        }
    }
    if !assembly {
        ui().areas.remove(&p);
        return;
    }
    let Some(l) = h.local_player().and_then(|p| p.entity().level(h)) else {
        return;
    };
    // Re-measure at 10Hz while assembling only. Rendering never scans blocks.
    if t % 2 == 0 || !ui().areas.contains_key(&p) {
        let a = Stop::read(p, c).and_then(|s| area(h, l, &s));
        if let Some(a) = a {
            ui().areas.insert(p, (t, a));
        } else {
            ui().areas.remove(&p);
        }
    }
}

/// One table defines the painting and input rectangle for each original widget.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Button {
    New,
    Assemble,
    /// `AssemblyScreenMixin`
    Sable,
    Disassemble,
    DropSchedule,
    Cancel,
    Done,
    Close,
}
impl Button {
    fn rect(self) -> [f32; 4] {
        match self {
            Self::New => [84., 65., 26., 18.],
            Self::Disassemble => [94., 65., 26., 18.],
            Self::DropSchedule => [73., 65., 18., 18.],
            // Loconautics moves both for its own button.
            Self::Assemble if loose() => [104., 154., 26., 18.],
            Self::Cancel if loose() => [83., 154., 18., 18.],
            Self::Sable => [54., 154., 26., 18.],
            Self::Assemble => [94., 154., 26., 18.],
            Self::Cancel => [73., 154., 18., 18.],
            Self::Done => [167., 103., 18., 18.],
            Self::Close => [167., 154., 18., 18.],
        }
    }
    fn over(self, x: f32, y: f32) -> bool {
        let [a, b, w, h] = self.rect();
        (a..a + w).contains(&x) && (b..b + h).contains(&y)
    }
    fn active(self, v: &View, bogeys: usize) -> bool {
        match self {
            Self::New => v.rail == AssemblyRail::Straight,
            Self::Disassemble => {
                v.rail == AssemblyRail::Straight
                    && v.shown.as_ref().is_some_and(|s| s.leaving == 0 && s.berth.present && s.berth.can_disassemble)
            }
            Self::DropSchedule => v.shown.as_ref().is_some_and(|s| s.berth.schedule.is_some()),
            Self::Sable => v.rail == AssemblyRail::Straight && bogeys > 0 && cfg::LOCO_SABLE_TRAINS.get(),
            Self::Assemble => v.rail == AssemblyRail::Straight && bogeys > 0 && (!loose() || cfg::LOCO_CREATE_TRAINS.get()),
            _ => true,
        }
    }
    fn op(self) -> Option<i32> {
        match self {
            Self::New => Some(1),
            Self::Cancel => Some(2),
            Self::Assemble => Some(4),
            Self::Disassemble => Some(5),
            Self::DropSchedule => Some(7),
            Self::Sable => Some(9),
            _ => None,
        }
    }
    fn icon(self) -> (&'static str, [f32; 4]) {
        match self {
            Self::New => ("create:gui/schedule_2", [14., 239., 24., 16.]),
            Self::Disassemble => ("create:gui/schedule_2", [39., 239., 24., 16.]),
            Self::Assemble => ("create:gui/schedule_2", [64., 239., 24., 16.]),
            Self::DropSchedule => ("create:gui/icons", [192., 48., 16., 16.]),
            Self::Sable => ("loconautics:gui/widget/sable_button", [0., 0., 24., 16.]),
            Self::Cancel => ("create:gui/icons", [128., 160., 16., 16.]),
            Self::Done => ("create:gui/icons", [0., 16., 16., 16.]),
            Self::Close => ("create:gui/icons", [64., 0., 16., 16.]),
        }
    }
    fn tips(self, v: &View) -> &'static [&'static str] {
        if matches!(self, Self::New | Self::Disassemble) {
            match v.rail {
                AssemblyRail::Curve => {
                    return &["station.no_assembly_curve", "station.no_assembly_curve_1"];
                }
                AssemblyRail::NonOrthogonal => {
                    return &[
                        "station.no_assembly_diagonal",
                        "station.no_assembly_diagonal_1",
                    ];
                }
                AssemblyRail::Unavailable => return &["track_target.invalid"],
                AssemblyRail::Straight if v.shown.as_ref().is_some_and(|s| s.berth.present && !s.berth.can_disassemble) => {
                    return &["station.train_not_aligned", "station.train_not_aligned_1"];
                }
                AssemblyRail::Straight => {}
            }
        }
        match self {
            Self::New => &["station.create_train"],
            Self::Disassemble => &["station.disassemble_train"],
            Self::DropSchedule => match v.shown.as_ref().and_then(|s| s.berth.schedule) {
                Some(true) => &["station.remove_auto_schedule"],
                Some(false) => &["station.remove_schedule"],
                None => &[],
            },
            Self::Sable if !cfg::LOCO_SABLE_TRAINS.get() => &["Assemble as Sable Train", "loconautics.station.disabled_by_config"],
            Self::Sable => &["Assemble as Sable Train"],
            Self::Assemble if loose() && !cfg::LOCO_CREATE_TRAINS.get() => &["station.assemble_train", "loconautics.station.disabled_by_config"],
            Self::Assemble => &["station.assemble_train"],
            Self::Cancel => &["station.cancel"],
            Self::Close | Self::Done => &["station.close"],
        }
    }
    /// Same sprite fragments as Create's IconButton and WideIconButton.
    fn paint(self, v: &View, bogeys: usize, mouse: [f32; 2], d: &mut dyn DrawContext) -> bool {
        let [x, y, w, h] = self.rect();
        let screen_x = v.at[0] + x;
        let screen_y = v.at[1] + y;
        let hover = self.over(mouse[0] - v.at[0], mouse[1] - v.at[1]);
        let skin = if !self.active(v, bogeys) {
            90.
        } else if hover && v.held {
            36.
        } else if hover {
            18.
        } else {
            0.
        };
        d.sprite(
            "create:gui/widgets",
            [skin, 0., 18., 18.],
            [screen_x, screen_y, 18., 18.],
            None,
        );
        if w > 18. {
            d.sprite(
                "create:gui/widgets",
                [skin + 1., 0., 17., 18.],
                [screen_x + 9., screen_y, 17., 18.],
                None,
            );
        }
        let (atlas, rect) = self.icon();
        d.sprite(
            atlas,
            rect,
            [screen_x + 1., screen_y + 1., rect[2], h - 2.],
            None,
        );
        hover
    }
}
/// Loconautics is there and offers its own kind of train.
fn loose() -> bool {
    crate::addons::loconautics::ADDON.on()
}
fn buttons(v: &View) -> &'static [Button] {
    if v.assembling && loose() {
        &[Button::Sable, Button::Cancel, Button::Assemble, Button::Close]
    } else if v.assembling {
        &[Button::Assemble, Button::Cancel, Button::Close]
    } else if v.shown.is_some() {
        &[Button::Disassemble, Button::DropSchedule, Button::Done]
    } else {
        &[Button::New, Button::Done]
    }
}

fn clicked(v: &View, count: usize, x: f32, y: f32) -> Option<Button> {
    v.has_drawn.then_some(())?;
    buttons(v)
        .iter()
        .copied()
        .find(|b| b.over(x, y) && b.active(v, count))
}
fn request(v: &View, op: i32) -> createui::UiMsg {
    let mut m = createui::UiMsg::at(EDIT, v.p);
    m.value = op;
    m
}
/// `syncStationName`.
fn sync_name(v: &mut View, out: &mut Vec<createui::UiMsg>) {
    if v.name.value == v.sent || v.name.value.trim().is_empty() {
        return;
    }
    let mut m = request(v, 3);
    m.state = v.name.value.clone();
    v.sent = v.name.value.clone();
    out.push(m);
}
/// `syncTrainNameAndColor`.
fn sync_train(v: &mut View, out: &mut Vec<createui::UiMsg>) {
    let mut m = request(v, 8);
    let Some(s) = v.shown.as_mut() else { return };
    if s.name.value == s.sent || s.name.value.trim().is_empty() {
        return;
    }
    m.state = format!("{:x}\u{1f}{}", s.berth.id, s.name.value);
    s.sent = s.name.value.clone();
    out.push(m);
}
/// `StationScreen.removed`: названия и режим дверей.
fn sync_all(v: &mut View, out: &mut Vec<createui::UiMsg>) {
    sync_name(v, out);
    sync_train(v, out);
    if v.door_mode != v.door_sent {
        let mut m = request(v, 6);
        m.a = v.door_mode as i32;
        v.door_sent = v.door_mode;
        out.push(m);
    }
}
pub(crate) fn closing() {
    let mut u = ui();
    if let Some(mut v) = u.open.take() {
        sync_all(&mut v, &mut u.out);
    }
}
pub(crate) fn tick(h: &mut dyn ClientHost) {
    let Some(l) = h.local_player().and_then(|p| p.entity().level(h)) else {
        return;
    };
    if let Some(t) = l.game_time(h) {
        let mut u = ui();
        u.areas.retain(|_, (last, _)| (t - *last).abs() <= 4);
        u.flags.retain(|_, (last, _)| (t - *last).abs() <= 4);
    }
    let p = ui().pending.take();
    if let Some(p) = p
        && let Some(stop) = read_stop(h, l, p)
        && block_of(&state_at(h, l, p)) == ID
        && h.mod_screen_open(createui::MOD_ID)
    {
        let s = state_at(h, l, p);
        let rail = assembly_rail(&state_at(h, l, stop.target), stop.curve.is_some());
        let data = h.block_entity(l, p.to_array()).and_then(|b| b.data(h)).unwrap_or_default();
        let door = super::super::train::doors::mode(&data).min(5);
        let shown = Berth::read(&data).map(|b| Shown::new(h, b));
        ui().open = Some(View {
            p,
            name: Address::with_max(&stop.name, 25),
            sent: stop.name,
            at: [0.; 2],
            assembling: prop(&s, "assembling") == Some("true"),
            rail,
            shown,
            held: false,
            has_drawn: false,
            door_mode: door,
            door_sent: door,
            fault: None,
        });
    }
    let p = ui().open.as_ref().map(|v| v.p);
    if let Some(p) = p {
        let s = state_at(h, l, p);
        if block_of(&s) != ID
            || h.mod_screen() != Some(createui::MOD_ID)
            || std::mem::take(&mut ui().close)
        {
            closing();
            if h.mod_screen() == Some(createui::MOD_ID) {
                h.mod_screen_close(createui::MOD_ID);
            }
        } else {
            let rail = read_stop(h, l, p).map_or(AssemblyRail::Unavailable, |stop| {
                assembly_rail(&state_at(h, l, stop.target), stop.curve.is_some())
            });
            let data = h.block_entity(l, p.to_array()).and_then(|b| b.data(h)).unwrap_or_default();
            let berth = Berth::read(&data);
            let mut u = ui();
            if let Some(v) = u.open.as_mut() {
                v.assembling = prop(&s, "assembling") == Some("true");
                v.rail = rail;
                v.fault = super::super::train::station_fault(&data);
                match v.shown.as_mut() {
                    Some(s) => {
                        if !s.tick(berth.as_ref()) {
                            v.shown = None;
                        }
                    }
                    None => v.shown = berth.map(|b| Shown::new(h, b)),
                }
            }
        }
    }
    let out = std::mem::take(&mut ui().out);
    if let Some(t) = createui::TO_SERVER_UI.get() {
        for m in out {
            let _ = t.send(h, &m);
        }
    }
}
pub(crate) fn key(h: &dyn ClientHost, k: &str, mods: u32) -> bool {
    let mut u = ui();
    let u = &mut *u;
    let Some(v) = u.open.as_mut() else {
        return false;
    };
    if k == "key.keyboard.escape" {
        return false;
    }
    let enter = matches!(k, "key.keyboard.enter" | "key.keyboard.keypad.enter");
    if v.assembling {
        if k == "key.keyboard.e" {
            u.close = true;
        }
    } else if v.name.focused {
        v.name.key(h, k, mods);
        if enter {
            sync_name(v, &mut u.out);
        }
    } else if let Some(s) = v.shown.as_mut().filter(|s| s.name.focused) {
        s.name.key(h, k, mods);
        if enter {
            sync_train(v, &mut u.out);
        }
    } else if k == "key.keyboard.e" {
        u.close = true;
    }
    true
}
pub(crate) fn typed(c: char) -> bool {
    let mut u = ui();
    let Some(v) = u.open.as_mut() else {
        return false;
    };
    if !v.assembling && !v.name.typed(c) && let Some(s) = v.shown.as_mut() {
        s.name.typed(c);
    }
    true
}
pub(crate) fn mouse(h: &dyn ClientHost, m: [f32; 2], b: i32, up: bool) -> bool {
    let mut u = ui();
    let u = &mut *u;
    let Some(p) = u.open.as_ref().map(|v| v.p) else {
        return false;
    };
    let count = u.areas.get(&p).map_or(0, |(_, a)| a.bogeys.len());
    let Some(v) = u.open.as_mut() else {
        return false;
    };
    if b != 0 {
        return true;
    }
    v.held = !up;
    if up || !v.has_drawn {
        return true;
    }
    let x = m[0] - v.at[0];
    let y = m[1] - v.at[1];
    if !v.assembling {
        let width = |s: &str| h.text_width(&mod_api::Text::literal(s)).unwrap_or_default() as f32;
        // Клик по строке выделяет всё название, повторный — ставит курсор.
        let on_name = y > 0. && y < 14. && x > 0. && x < 200.;
        if on_name && !v.name.focused {
            v.name.focused = true;
            v.name.select_all();
        } else {
            let left = name_x(width(&v.name.value), NAME_W);
            v.name.click(on_name, 0, x - left, h);
        }
        if let Some(s) = v.shown.as_mut() {
            let on_train = !on_name && y > 45. && y < 58. && x > 25. && x < 168.;
            if on_train && !s.name.focused {
                s.name.focused = true;
                s.name.select_all();
            } else {
                let left = name_x(width(&s.name.value), TRAIN_W);
                s.name.click(on_train, 0, x - left, h);
            }
        }
    }
    if let Some(button) = clicked(v, count, x, y) {
        let s = mod_api::SoundPlay::ui("minecraft:ui.button.click").with_volume(0.25).with_pitch(1.0);
        let _ = h.play_local_sound(&s, 0);
        if let Some(op) = button.op() {
            if matches!(button, Button::New | Button::Disassemble) {
                sync_all(v, &mut u.out);
            }
            let m = request(v, op);
            u.out.push(m);
        } else {
            u.close = true
        }
    }
    true
}
pub(crate) fn scroll(h: &dyn ClientHost, m: [f32; 2], dy: f64) -> bool {
    let mut u = ui();
    let Some(v) = u.open.as_mut() else {
        return false;
    };
    let x = m[0] - v.at[0];
    let y = m[1] - v.at[1];
    if v.assembling || !(35.0..88.).contains(&x) || !(102.0..118.).contains(&y) || dy == 0. {
        return false;
    }
    let n = (v.door_mode as i32 - dy.signum() as i32).clamp(0, 5) as usize;
    if std::mem::replace(&mut v.door_mode, n) != n {
        let s = mod_api::SoundPlay::ui("create:scroll_value").with_volume(0.25).with_pitch(1.5 + 0.1 * n as f32 / 6.0);
        let _ = h.play_local_sound(&s, 0);
    }
    true
}
/// `drawWordWrap`: возвращает число строк.
fn wrapped(d: &mut dyn DrawContext, text: &str, at: [f32; 2], width: f32, color: u32) -> usize {
    let mut rows = vec![];
    for line in text.lines() {
        let mut row = String::new();
        for word in line.split_whitespace() {
            let candidate = if row.is_empty() { word.to_owned() } else { format!("{row} {word}") };
            if !row.is_empty() && d.text_width(&candidate) > width {
                rows.push(std::mem::replace(&mut row, word.into()));
            } else {
                row = candidate;
            }
        }
        rows.push(row);
    }
    for (i, row) in rows.iter().enumerate() {
        d.text(row, [at[0], at[1] + 9. * i as f32], color, false);
    }
    rows.len()
}
fn tr(h: &dyn ClientHost, key: &str, args: &[String]) -> String {
    let key = match key {
        // Not translated in the original either.
        k if k.contains(' ') => return k.to_owned(),
        k if k.starts_with("loconautics.") => k.to_owned(),
        k => format!("create.{k}"),
    };
    let text = h.translate(&key).unwrap_or(key);
    args.iter().enumerate().fold(text, |t, (i, a)| {
        t.replace(&format!("%{}$s", i + 1), a).replacen("%s", a, 1)
    })
}
fn centred(d: &mut dyn DrawContext, text: &str, at: [f32; 2], color: u32) {
    let w = (d.text_width(text) / 2.).floor();
    d.text(text, [at[0] - w, at[1]], color, false);
}
/// Значок поезда и рамка его названия.
fn paint_train(d: &mut dyn DrawContext, s: &mut Shown, x: f32, y: f32) {
    const SHEET: &str = "create:gui/assemble";
    let position = s.previous + (s.position - s.previous) * (s.ticked.elapsed().as_secs_f32() * 20.).min(1.);
    let b = &s.berth;
    let mut offset = 0.;
    let piece = |d: &mut dyn DrawContext, offset: f32, length: i32| {
        let alpha = ((position + offset - 10.) / 30.).min((160. - position - offset) / 30.).clamp(0., 1.);
        let (u, w) = icon(length);
        if alpha > 0. {
            let tint = ((alpha * 255.) as u32) << 24 | 0xFF_FFFF;
            d.sprite(SHEET, [2. + u, 205., w, 10.], [x + position + offset, y + 20., w, 10.], Some(tint));
        }
        w
    };
    let n = b.spacing.len();
    for i in (1..n).rev() {
        offset += piece(d, offset, b.spacing[if b.backwards { n - i - 1 } else { i }]) + 1.;
    }
    offset += piece(d, offset, ENGINE);
    d.sprite(SHEET, [1., 179., 150., 18.], [x + 21., y + 42., 150., 18.], None);
    d.sprite(SHEET, [1., 198., 150., 1.], [x + 21., y + 60., 150., 26.], None);
    d.sprite(SHEET, [1., 200., 150., 4.], [x + 21., y + 86., 150., 4.], None);
    d.sprite(SHEET, [152., 179., 8., 6.], [x + (position + offset - 13.).clamp(25., 159.), y + 38., 8., 6.], None);
    let width = d.text_width(&s.name.value);
    let left = name_x(width, TRAIN_W);
    s.name.draw(d, [x + left, y + 47.], TRAIN_W, 0xffc6c6c6, true);
    if !s.name.focused {
        d.sprite("create:gui/schedule_2", [89., 239., 13., 13.], [x + (left + width + 5.).min(156.), y + 44., 13., 13.], None);
        if width > TRAIN_W {
            d.text("...", [x + 26., y + 47.], 0xffa6a6a6, true);
        }
    }
}
pub(crate) fn render(h: &dyn ClientHost, d: &mut dyn DrawContext, m: [f32; 2]) {
    let mut u = ui();
    let Some(p) = u.open.as_ref().map(|v| v.p) else {
        return;
    };
    let count = u.areas.get(&p).map_or(0, |(_, a)| a.bogeys.len());
    let Some(v) = u.open.as_mut() else { return };
    let size = d.size();
    let height = if v.assembling { 178. } else { 127. };
    let x = ((size[0] - 200.) / 2.).floor();
    let y = ((size[1] - height) / 2.).floor();
    v.at = [x, y];
    v.has_drawn = true;
    d.fill_gradient([0., 0., size[0], size[1]], 0xc0101010, 0xd0101010);
    let (bg, top) = if v.assembling { ("create:gui/assemble", 0.) } else { ("create:gui/schedule_2", 111.) };
    d.sprite(bg, [0., top, 200., height], [x, y, 200., height], None);
    let item = |id: &str| mod_api::Identifier::parse(id).ok().and_then(|i| h.item_key(&i));
    // Блок станции справа от окна.
    if let Some(k) = item(ID) {
        d.item(k, [x + 206., y + height - 56.], 64.);
    }
    if v.assembling {
        centred(d, &tr(h, "station.assembly_title", &[]), [x + 100., y + 4.], 0xff0e2233);
        if let Some((carriage, key, args)) = &v.fault {
            centred(d, &tr(h, "station.failed", &[]), [x + 97., y + 47.], 0xff775b5b);
            let mut top = y + 67.;
            if *carriage != -1 {
                d.text(&tr(h, "station.carriage_number", &[carriage.to_string()]), [x + 30., top], 0xff7a7a7a, false);
                top += 10.;
            }
            let mut args = args.clone();
            // Четвёртое слово `unmovableBlock` — блок.
            if key.ends_with("unmovableBlock") && let Some(b) = args.get_mut(3) {
                *b = h.translate(&crate::displaylink::block_name_key(h, b)).unwrap_or_else(|| b.clone());
            }
            top += wrapped(d, &tr(h, key, &args), [x + 30., top], 134., 0xff775b5b) as f32 * 9. + 5.;
            wrapped(d, &tr(h, "station.retry", &[]), [x + 30., top], 134., 0xff7a7a7a);
        } else {
            let key = match count {
                0 => "station.no_bogeys",
                1 => "station.one_bogey",
                _ => "station.more_bogeys",
            };
            centred(d, &tr(h, key, &[count.to_string()]), [x + 97., y + 47.], 0xff7a7a7a);
            for (key, top, width) in [("station.how_to", 62., 134.), ("station.how_to_1", 94., 134.), ("station.how_to_2", 117., 138.)] {
                wrapped(d, &tr(h, key, &[]), [x + 28., y + top], width, 0xff7a7a7a);
            }
        }
    } else {
        let width = d.text_width(&v.name.value);
        let left = name_x(width, NAME_W);
        v.name.draw(d, [x + left, y + 4.], NAME_W, 0xff592424, false);
        if !v.name.focused {
            d.sprite("create:gui/schedule_2", [0., 239., 13., 13.], [x + left + width + 5., y + 1., 13., 13.], None);
        }
        if let Some(k) = item("create:train_door") {
            d.item(k, [x + 14., y + 103.], 16.);
        }
        let mode = super::super::train::doors::MODES[v.door_mode];
        d.text(&tr(h, &format!("contraption.door_control.{mode}.short"), &[]), [x + 39., y + 108.], 0xffffffff, true);
        match v.shown.as_mut() {
            Some(s) => paint_train(d, s, x, y),
            None => centred(d, &tr(h, "station.idle", &[]), [x + 97., y + 47.], 0xff7a7a7a),
        }
    }
    let mut tips = vec![];
    for &button in buttons(v) {
        if button.paint(v, count, m, d) {
            let keys = button.tips(v);
            tips = keys.iter().map(|key| {
                let text = tr(h, key, &[]);
                // Причина отказа — двумя серыми строками.
                if keys.len() > 1 { crate::elevator_ui::styled(text, "gray", false) } else { mod_api::Text::literal(text) }
            }).collect();
        }
    }
    let at = [m[0] - x, m[1] - y];
    if !v.assembling && (35.0..88.).contains(&at[0]) && (102.0..118.).contains(&at[1]) {
        tips = crate::elevator_ui::door_tip(h, v.door_mode);
    }
    if !tips.is_empty() {
        let _ = d.gui_tooltip(&tips, m);
    }
}
pub(super) fn overlay(
    h: &dyn ClientHost,
    e: &mut mod_api::BlockEntitySubmitEvent<'_>,
    stop: &Stop,
    assembly: bool,
) {
    let Some(l) = h.local_player().and_then(|p| p.entity().level(h)) else {
        return;
    };
    let p = IVec3::from_array(e.pos);
    let st = state_at(h, l, stop.target);
    if block_of(&st) != super::super::ID {
        return;
    }
    let Some(a) = axes(shape(&st)).first() else {
        return;
    };
    let signed = *a * if stop.front { 1 } else { -1 };
    let cardinal = if signed.z.abs() >= signed.x.abs() {
        IVec3::Z * signed.z.signum()
    } else {
        IVec3::X * signed.x.signum()
    };
    let y = transport::horizontal_angle(cardinal);
    // resolveFlagAngle uses the *last* axis on a crossing. Track overlays
    // independently choose their target, so do not overwrite their signed axis.
    let flag_axis = *axes(shape(&st)).last().unwrap() * if stop.front { 1 } else { -1 };
    let (flag_rot, flipped) = flag_orientation(flag_axis, stop.target - p);
    let flag = ui().flags.get(&p).map(|(_, f)| *f).unwrap_or_default();
    let present = train_present(&e.entity.nbt);
    let assembly = assembly && !present;
    let draw = &mut *e.draw;
    let val = flag.frame(draw.partial());
    let mut progress = (val * 5.).min(1.).powi(2);
    if flag.raised && !flag.settled() && progress == 1. {
        let w = (val - 0.2) / 0.8;
        progress += (w * std::f32::consts::TAU * 4.).sin() / 8. / (w * 8.).max(1.);
    }
    draw.push();
    draw.rotate_about([0., 1., 0.], flag_rot, [0.5; 3]);
    let n = 1. / 512.;
    draw.translate([
        n,
        9.5 / 16.,
        if flipped { 14. / 16. - n } else { 2. / 16. + n },
    ]);
    draw.rotate_about(
        [1., 0., 0.],
        (if flipped { 1. } else { -1. }) * (270. + 90. * progress),
        [0.; 3],
    );
    draw.translate([0.5 / 16., 0., 0.]);
    draw.rotate_about([0., 1., 0.], if flipped { 0. } else { 180. }, [0.; 3]);
    draw.translate([-0.5 / 16., 0., 0.]);
    create::draw_model(
        draw,
        if assembly {
            "create:block/track_station/flag_assemble"
        } else if val > 0.75 {
            "create:block/track_station/flag_on"
        } else {
            "create:block/track_station/flag_off"
        },
        &[],
        None,
    );
    draw.pop();
    if let Some(point)=stop.curve {
        curve_point::render(h,l,draw,p,stop.target,stop.front,point,"create:block/track_overlay/station");
        return;
    }
    let delta = stop.target - p;
    if assembly {
        let u = ui();
        let Some((_, a)) = u.areas.get(&p) else {
            return;
        };
        for i in 0..a.len {
            if !a.valid(i) && !a.bogeys.contains(&i) {
                continue;
            }
            draw.push();
            draw.translate((delta + a.dir * (i + 1)).as_vec3().to_array());
            draw.rotate_about([0., 1., 0.], y, [0.5; 3]);
            create::draw_model(draw, "create:block/track_overlay/assembling", &[], None);
            draw.pop();
        }
    } else {
        super::super::track_overlay::linear(h,l,draw,p,stop.target,*a,stop.front,"create:block/track_overlay/station");
    }
}

#[cfg(test)]
mod flag_tests {
    use super::*;
    #[test]
    fn arrival_and_departure_use_ten_tick_chase_and_original_sound_edges() {
        let mut f = StationFlag::default();
        assert_eq!(f.tick(true), (true, false));
        assert!((f.frame(0.5) - 0.05).abs() < 1e-6);
        // Even if the train immediately leaves, finish raising and then hold
        // a settled frame before beginning the downward chase.
        for i in 2..=10 {
            assert_eq!(f.tick(false), (false, false));
            assert_eq!(f.frame(1.0) > 0.75, i >= 8);
        }
        assert!(!f.settled());
        assert_eq!(f.tick(false), (false, false));
        assert!(f.settled() && f.raised);
        let mut close_sounds = 0;
        for _ in 0..13 {
            let (up, down) = f.tick(false);
            assert!(!up);
            if down {
                assert!(f.previous > 0.15 && f.value <= 0.15);
                close_sounds += 1;
            }
        }
        assert!(f.settled() && !f.raised);
        assert_eq!(close_sounds, 1);
    }

    #[test]
    fn actual_station_occupancy_is_not_a_display_name_or_assembly_side_effect() {
        let mut n = Compound::new();
        assert!(!train_present(&n));
        // Preserve persisted C9 stations until the authoritative server sync.
        n.insert("PbArrivedTrain".into(), Tag::String("Local".into()));
        assert!(train_present(&n));
        n.insert("PbTrainPresent".into(), Tag::Byte(0));
        assert!(!train_present(&n));
        n.insert("PbArrivedTrain".into(), Tag::String("".into()));
        n.insert("PbTrainPresent".into(), Tag::Byte(1));
        assert!(train_present(&n));
        let mut f = StationFlag::default();
        for _ in 0..12 { f.tick(true); }
        // An assembly flag/upcoming train changing ownership of the same raised
        // target does not replay the arrival and does not drop the flag.
        assert_eq!(f.tick(train_present(&n)), (false, false));
        assert!(f.settled() && f.raised);
    }
    #[test]
    fn crossing_flag_uses_final_track_axis_and_facing_flips_the_platform_side() {
        let axis = *axes("cr_o").last().unwrap();
        assert_eq!(axis, IVec3::X);
        assert_eq!(flag_orientation(axis, IVec3::Z), (0., true));
        assert_eq!(flag_orientation(-axis, IVec3::Z), (180., false));
        // Minecraft Direction.getNearest compares Z before X for equal dots.
        assert_eq!(flag_orientation(IVec3::new(1, 0, -1), IVec3::ZERO), (90., false));
    }
}

#[cfg(test)]
mod assembly_controls_tests {
    use super::*;
    fn view(rail: AssemblyRail) -> View {
        View {
            p: IVec3::ZERO,
            name: Address::with_max("Platform", 25),
            sent: "Platform".into(),
            at: [0.; 2],
            assembling: false,
            rail,
            shown: None,
            held: false,
            has_drawn: true,
            door_mode: 0,
            door_sent: 0,
            fault: None,
        }
    }
    fn shown(berth: Berth) -> Shown {
        Shown { name: Address::with_max("T", 35), sent: "T".into(), position: 0., previous: 0., leaving: 0, ticked: std::time::Instant::now(), berth }
    }
    #[test]
    fn train_icon_arrives_stands_in_the_middle_and_leaves_in_eighty_ticks() {
        let mut b = Berth { id: 7, distance: 240, spacing: vec![0, 5, 12], ..Default::default() };
        // 19 + (13+1) + (19+1); перевёрнутый локомотив той же ширины.
        assert_eq!(icon_width(&b), 53.);
        assert_eq!(icon_target(&b), 74.);
        let mut s = shown(b.clone());
        assert!(s.tick(Some(&b)));
        assert_eq!(s.position, -53.);
        b.present = true;
        s.tick(Some(&b));
        assert_eq!(s.position, 74.);
        let mut ticks = 0;
        while s.tick(None) { ticks += 1; }
        assert_eq!(ticks, 80);
        assert!(s.position > 180.);
    }
    #[test]
    fn empty_station_uses_the_painted_original_hitbox_without_requiring_an_existing_train() {
        let straight = assembly_rail("create:track[shape=xo,turn=false,waterlogged=false]", false);
        let mut v = view(straight);
        assert_eq!(straight, AssemblyRail::Straight);
        assert_eq!(buttons(&v), [Button::New, Button::Done]);
        for (x, y) in [(84., 65.), (109.99, 82.99), (96., 74.)] {
            assert_eq!(clicked(&v, 0, x, y).and_then(Button::op), Some(1));
        }
        for (x, y) in [(83.99, 70.), (110., 70.), (94., 83.)] {
            assert_eq!(clicked(&v, 0, x, y), None);
        }
        v.has_drawn = false;
        assert_eq!(clicked(&v, 0, 96., 74.), None);
        v.has_drawn = true;
        // Поезд только подъезжает: разобрать нельзя, пока не встанет ровно.
        let berth = Berth { id: 7, distance: 80, spacing: vec![0, 5, 12], ..Default::default() };
        v.shown = Some(shown(berth));
        assert_eq!(clicked(&v, 0, 100., 74.), None);
        let s = v.shown.as_mut().unwrap();
        s.berth.present = true;
        assert_eq!(Button::Disassemble.tips(&v)[0], "station.train_not_aligned");
        v.shown.as_mut().unwrap().berth.can_disassemble = true;
        assert_eq!(clicked(&v, 0, 100., 74.).and_then(Button::op), Some(5));
        assert_eq!(clicked(&v, 0, 80., 74.), None);
        v.shown.as_mut().unwrap().berth.schedule = Some(false);
        assert_eq!(clicked(&v, 0, 80., 74.).and_then(Button::op), Some(7));
    }

    #[test]
    fn curve_diagonal_slope_and_lost_track_show_a_disabled_action_with_reason() {
        for (track, curve, expected, tip) in [
            (
                "create:track[shape=zo]",
                true,
                AssemblyRail::Curve,
                "station.no_assembly_curve",
            ),
            (
                "create:track[shape=pd]",
                false,
                AssemblyRail::NonOrthogonal,
                "station.no_assembly_diagonal",
            ),
            (
                "create:track[shape=ae]",
                false,
                AssemblyRail::NonOrthogonal,
                "station.no_assembly_diagonal",
            ),
            (
                "minecraft:air",
                false,
                AssemblyRail::Unavailable,
                "track_target.invalid",
            ),
        ] {
            assert_eq!(assembly_rail(track, curve), expected);
            let v = view(expected);
            assert!(buttons(&v).contains(&Button::New));
            assert!(Button::New.over(96., 74.));
            assert_eq!(Button::New.tips(&v)[0], tip);
            assert_eq!(clicked(&v, 0, 96., 74.), None);
            assert_eq!(clicked(&v, 0, 170., 110.), Some(Button::Done));
        }
    }

    #[test]
    fn assembly_confirm_is_disabled_until_a_real_bogey_and_closing_does_not_cancel() {
        let mut v = view(AssemblyRail::Straight);
        v.assembling = true;
        assert_eq!(clicked(&v, 0, 116., 163.), None);
        assert_eq!(Button::Assemble.tips(&v)[0], "station.assemble_train");
        assert_eq!(clicked(&v, 1, 116., 163.).and_then(Button::op), Some(4));
        assert_eq!(clicked(&v, 1, 90., 163.).and_then(Button::op), Some(2));
        // Loconautics' own button is the first in the row.
        assert_eq!(clicked(&v, 0, 66., 163.), None);
        assert_eq!(clicked(&v, 1, 66., 163.).and_then(Button::op), Some(9));
        assert_eq!(clicked(&v, 1, 172., 163.), Some(Button::Close));
        assert!(Button::Close.op().is_none());
    }
}
