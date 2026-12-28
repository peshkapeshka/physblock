//! Create 6.0.10 (MIT): SchematicTableScreen, SchematicannonScreen, AllKeys,
//! SchematicEditScreen, ToolSelectionScreen, ToolType, IconButton, Indicator, AllIcons,
//! AllGuiTextures, SchematicAndQuillHandler and SchematicPromptScreen.
use super::*;
use crate::{schematic_io as io, schematicannon as cannon, schematics as s};
use mod_api::{Compound, DrawContext, ItemStack, LivingRef, Tag};
const TOOLMENU: &str = "schematic_toolmenu";
const TEX: &str = "create:gui/schematics";
const CANN: &str = "create:gui/schematics_2";
pub fn register(r: &mut dyn Registrar) {
    r.register_key_mapping(
        mod_api::KeyRegistration::new(TOOLMENU, "key.keyboard.left.alt")
            .label("create.keyinfo.toolmenu")
            .context(mod_api::KeyConflictContext::InGame),
    );
}
fn ctl(h: &dyn ClientHost) -> bool {
    h.modifiers().control()
}
fn default_range(size: [i32; 3]) -> f64 {
    (IVec3::from_array(size).as_dvec3().length() / 4.)
        .floor()
        .clamp(1., 100.)
}
fn aim(h: &dyn ClientHost, p: PlayerRef, size: [i32; 3], range: f64) -> Option<[i32; 3]> {
    let fixed = if range >= 1. {
        range
    } else {
        default_range(size)
    };
    select(h, p, if ctl(h) { fixed } else { 70. }, ctl(h)).map(|(a, _)| a)
}
fn tr(h: &dyn ClientHost, key: &str) -> String {
    h.translate(key).unwrap_or_else(|| key.to_owned())
}
fn msg(kind: u8, p: [i32; 3]) -> s::Message {
    s::Message {
        kind,
        x: p[0],
        y: p[1],
        z: p[2],
        a: 0,
        b: 0,
        name: String::new(),
        bytes: vec![],
    }
}
fn send(h: &mut dyn ClientHost, m: &s::Message) {
    if let Some(t) = s::SEND.get() {
        let _ = t.send(h, m);
    }
}
fn hit(p: [f32; 2], x: f32, y: f32, w: f32, h: f32) -> bool {
    p[0] >= x && p[1] >= y && p[0] < x + w && p[1] < y + h
}
fn img(d: &mut dyn DrawContext, k: &str, src: [f32; 4], x: f32, y: f32) {
    d.sprite(k, src, [x, y, src[2], src[3]], None);
}
fn icon(d: &mut dyn DrawContext, x: f32, y: f32, uv: [f32; 2], on: bool) {
    draw_icon(d, x, y, uv, on, true);
}
fn draw_icon(d: &mut dyn DrawContext, x: f32, y: f32, uv: [f32; 2], green: bool, active: bool) {
    let background = if !active {
        90.
    } else if green {
        72.
    } else {
        0.
    };
    img(d, "create:gui/widgets", [background, 0., 18., 18.], x, y);
    img(
        d,
        "create:gui/icons",
        [uv[0], uv[1], 16., 16.],
        x + 1.,
        y + 1.,
    );
}
fn indicator(d: &mut dyn DrawContext, x: f32, y: f32, state: i32, button: i32) {
    // AllGuiTextures.INDICATOR_* and SchematicannonScreen.containerTick.
    let u = if state != button {
        0.
    } else if button == 1 {
        36.
    } else if button == 2 {
        54.
    } else {
        72.
    };
    img(d, "create:gui/widgets", [u, 18., 18., 6.], x, y);
}
fn center_color(d: &mut dyn DrawContext, text: &str, x: f32, y: f32, color: u32, shadow: bool) {
    d.text(text, [x - d.text_width(text) / 2., y], color, shadow);
}
fn bar(d: &mut dyn DrawContext, k: &str, mut src: [f32; 4], x: f32, y: f32, f: f32) {
    src[2] = (src[2] * f.clamp(0., 1.)).floor();
    if src[2] > 0. {
        img(d, k, src, x, y);
    }
}
fn inv(h: &dyn ClientHost, d: &mut dyn DrawContext, x: f32, y: f32) {
    img(d, "create:gui/player_inventory", [0., 0., 176., 108.], x, y);
    d.text(
        &tr(h, "container.inventory"),
        [x + 8., y + 6.],
        0xff404040,
        false,
    );
}
fn title(d: &mut dyn DrawContext, text: &str, x: f32, y: f32) {
    d.text(text, [x - d.text_width(text) / 2., y], 0xff505050, false);
}
#[derive(Default)]
struct Ui {
    menu: Option<String>,
    files: Vec<String>,
    index: usize,
    upload: Option<Upload>,
    settings: bool,
    dpos: Option<[i32; 3]>,
    actions: Vec<Action>,
    edit: Option<Editor>,
    open: bool,
    close: bool,
    tool: usize,
    marker: Option<(i32, s::Placement)>,
    delay: u8,
    corners: [Option<[i32; 3]>; 2],
    line: Vec<mod_api::WorldLine>,
    proj: Option<(String, io::Template)>,
    baked: Option<(s::Placement, u64, crate::schematic_preview::Plan)>,
    preview_retry: u8,
    draw_deployed: bool,
    focused: bool,
    free_range: f64,
    hud_offset: f32,
    /// Сообщения пера над хотбаром: ключ, числа, красное ли.
    notes: Vec<(&'static str, Vec<String>, bool)>,
}
struct Upload {
    bytes: Vec<u8>,
    sent: usize,
    ticks: u8,
}
enum Action {
    Send(s::Message),
    Button(mod_api::MenuRef, i32),
    Folder,
    Refresh,
}
struct Editor {
    name: String,
    origin: [f32; 2],
    fields: [String; 3],
    rot: u8,
    mirror: u8,
    field: usize,
    quill: bool,
    convert: bool,
}
static UI: LazyLock<Mutex<Ui>> = LazyLock::new(Default::default);
fn ui<R>(f: impl FnOnce(&mut Ui) -> R) -> R {
    f(&mut UI.lock().unwrap_or_else(|e| e.into_inner()))
}
pub fn reset() {
    ui(|u| *u = Ui::default());
}
pub fn closed() {
    ui(|u| {
        u.menu = None;
        u.upload = None;
        u.settings = false;
        u.edit = None;
        u.close = false;
    });
}
pub fn remember(p: [i32; 3]) {
    ui(|u| {
        u.dpos = Some(p);
        u.files = vec![];
        u.index = 0;
        u.settings = false;
        u.upload = None;
        u.actions.push(Action::Refresh);
    });
}
pub fn table(h: &dyn ClientHost, e: &mut mod_api::ScreenDrawEvent<'_>) {
    let [x, y] = e.origin;
    let d = &mut *e.draw;
    img(d, TEX, [10., 139., 214., 85.], x, y);
    inv(h, d, x + 19., y + 89.);
    let menu = h.local_player().and_then(|p| p.container_menu(h));
    let out = menu.and_then(|m| m.slot(h, 1)).flatten().is_some();
    let (name, prog, writing) = ui(|u| {
        u.menu = Some(s::TABLE.into());
        (
            u.files.get(u.index).cloned(),
            u.upload
                .as_ref()
                .map_or(0., |v| v.sent as f32 / v.bytes.len() as f32),
            u.upload.is_some(),
        )
    });
    let k = if writing {
        "create.gui.schematicTable.uploading"
    } else if out {
        "create.gui.schematicTable.finished"
    } else {
        "create.gui.schematicTable.title"
    };
    title(d, &tr(h, k), x + 103., y + 4.);
    if let Some(n) = name {
        d.text(
            &n,
            [x + 51., y + 28.],
            if writing || out {
                0xffccddff
            } else {
                0xffffffff
            },
            true,
        );
    } else {
        d.text(
            &tr(h, "create.gui.schematicTable.noSchematics"),
            [x + 54., y + 26.],
            0xffd3d3d3,
            false,
        );
    }
    draw_icon(d, x + 44., y + 58., [0., 16.], false, !writing && !out);
    icon(d, x + 20., y + 23., [32., 16.], false);
    icon(d, x + 206., y + 23., [48., 16.], false);
    bar(
        d,
        TEX,
        [10., 224., 84., 16.],
        x + 70.,
        y + 59.,
        if out { 1. } else { prog },
    );
    if let Some(k) = mod_api::Identifier::parse(s::TABLE)
        .ok()
        .and_then(|id| h.item_key(&id))
    {
        d.item(k, [x + 216., y + 46.], 48.);
    }
}
fn cannon_display(h: &dyn ClientHost, pos: Option<[i32; 3]>) -> Compound {
    pos.and_then(|pos| {
        let p = h.local_player()?;
        let l = p.level(h)?;
        h.block_entity(l, pos)?.data(h)
    })
    .map(|d| cannon::data(&d))
    .unwrap_or_default()
}
pub fn cannon(h: &dyn ClientHost, e: &mut mod_api::ScreenDrawEvent<'_>) {
    let (pos, options) = ui(|u| {
        u.menu = Some(s::CANNON.into());
        (u.dpos, u.settings)
    });
    let data = cannon_display(h, pos);
    let n = |key: &str| cannon::number(&data, key);
    let [x, y] = e.origin;
    let d = &mut *e.draw;
    img(d, CANN, [0., 77., 213., 42.], x, y);
    img(d, CANN, [0., 119., 213., 99.], x, y + 42.);
    img(d, CANN, [0., 0., 205., 15.], x, y - 2.);
    inv(h, d, x + 29., y + 143.);
    title(
        d,
        &tr(h, "create.gui.schematicannon.title"),
        x + 103.,
        y + 2.,
    );
    let label = cannon::label(n("Status"));
    let status_msg = tr(h, &format!("create.schematicannon.status.{label}"));
    let has_missing = matches!(data.get(&"Missing".into()), Some(Tag::Compound(_)));
    let status_x = x + 103. - if has_missing { 8. } else { 0. };
    center_color(d, &status_msg, status_x, y + 53., 0xffddeeff, false);
    if label == "schematicErrored" {
        d.text(
            &tr(h, "create.schematicannon.status.schematicErroredCheckLogs"),
            [status_x - d.text_width(&status_msg) / 2., y + 65.],
            0xffddeeff,
            false,
        );
    }
    bar(
        d,
        CANN,
        [191., 240., 16., 14.],
        x + 154.,
        y + 20.,
        n("Paper") as f32 / 20.,
    );
    bar(
        d,
        CANN,
        [76., 239., 114., 16.],
        x + 44.,
        y + 64.,
        n("Index") as f32 / n("Total").max(1) as f32,
    );
    if n("Creative") != 0 {
        img(d, CANN, [28., 239., 47., 16.], x + 36., y + 19.);
    } else {
        bar(
            d,
            CANN,
            [28., 222., 47., 16.],
            x + 36.,
            y + 19.,
            n("Fuel") as f32 / cfg::SCHEMATICANNON_SHOTS_PER_GUNPOWDER.get() as f32,
        );
    }
    let has_blueprint = h
        .local_player()
        .and_then(|p| p.container_menu(h))
        .and_then(|m| m.slot(h, 0))
        .flatten()
        .is_some();
    if has_blueprint {
        img(d, CANN, [1., 229., 26., 26.], x + 10., y + 60.);
    }
    let state = n("State");
    for (i, b) in [1, 2, 0].into_iter().enumerate() {
        let x = x + 75. + i as f32 * 18.;
        indicator(d, x, y + 79., state, b);
        let active = match b {
            1 => state != 1,
            2 => state == 1,
            _ => state != 0,
        };
        draw_icon(d, x, y + 85., [i as f32 * 16., 80.], false, active);
    }
    icon(d, x + 180., y + 111., [0., 16.], false);
    // Original showSettingsIndicator controls expansion but is not drawn.
    icon(d, x + 8., y + 111., [48., 80.], false);
    if options {
        for i in 0..4 {
            icon(
                d,
                x + 33. + i as f32 * 18.,
                y + 111.,
                [i as f32 * 16., 32.],
                n("Settings") & 3 == i,
            );
        }
        icon(d, x + 111., y + 111., [16., 48.], n("Settings") & 4 != 0);
        icon(d, x + 135., y + 111., [32., 48.], n("Settings") & 8 == 0);
    }
    if let Some(k) = mod_api::Identifier::parse(s::CANNON)
        .ok()
        .and_then(|id| h.item_key(&id))
    {
        d.item(k, [x + 216., y + 96.], 64.);
    }
    if let Some(Tag::Compound(t)) = data.get(&"Missing".into()) {
        if let Some(i) = ItemStack::from_nbt(h, t) {
            d.item_stack(&i, [x + 128., y + 49.], 16.);
        }
    }
}
/// `getExtraAreas`: the picture of the block beside the window, and the button on its edge.
pub(crate) fn extra_areas(screen: &mod_api::ScreenView<'_>) -> Vec<[f32; 4]> {
    let [x, y, _, _] = screen.rect;
    match screen.menu {
        Some(s::TABLE) => vec![[x + 214., y + 45., 48., 48.], [x + 206., y + 21., 18., 18.]],
        Some(s::CANNON) => vec![[x + 213., y + 79., 84., 92.]],
        _ => vec![],
    }
}
pub fn click(h: &dyn ClientHost, e: &mod_api::ScreenMouseButtonPressedPreEvent<'_>) -> bool {
    if e.button > 1 {
        return false;
    }
    let [x, y, _, _] = e.screen.rect;
    let mouse = [e.screen.mouse[0] - x, e.screen.mouse[1] - y];
    let within = |a, b| hit(mouse, a, b, 18., 18.);
    let m = h.local_player().and_then(|p| p.container_menu(h));
    if e.screen.menu == Some(s::TABLE) {
        if within(20., 23.) {
            ui(|u| u.actions.push(Action::Folder));
            return true;
        }
        if within(206., 23.) {
            ui(|u| u.actions.push(Action::Refresh));
            return true;
        }
        if within(44., 58.) {
            if m.is_some_and(|m| m.slot(h, 0).flatten().is_some() && m.slot(h, 1) == Some(None)) {
                let name = ui(|u| {
                    if u.upload.is_none() {
                        u.files.get(u.index).cloned()
                    } else {
                        None
                    }
                });
                if let Some(n) = name {
                    if let Some(b) = io::read(&n).filter(|b| io::decode(b).is_some()) {
                        let mut m = msg(0, [0; 3]);
                        m.name = n;
                        m.a = b.len() as i32;
                        ui(|u| {
                            u.actions.push(Action::Send(m));
                            u.upload = Some(Upload {
                                bytes: b,
                                sent: 0,
                                ticks: 0,
                            });
                        });
                    }
                }
            }
            return true;
        }
    } else if e.screen.menu == Some(s::CANNON) {
        if within(8., 111.) {
            ui(|u| u.settings = !u.settings);
            return true;
        }
        let mut id = [
            (75., 85., 6),
            (93., 85., 7),
            (111., 85., 8),
            (180., 111., 20),
        ]
        .into_iter()
        .find(|&(x, y, _)| within(x, y))
        .map(|(_, _, i)| i);
        if id.is_none() && ui(|u| u.settings) {
            id = [(33., 0), (51., 1), (69., 2), (87., 3), (111., 4), (135., 5)]
                .into_iter()
                .find(|&(x, _)| within(x, 111.))
                .map(|(_, i)| i);
        }
        if let (Some(m), Some(id)) = (m, id) {
            ui(|u| u.actions.push(Action::Button(m, id)));
            return true;
        }
    }
    let mut done = false;
    ui(|u| {
        let Some(a) = &mut u.edit else { return };
        let m = [
            e.screen.mouse[0] - a.origin[0],
            e.screen.mouse[1] - a.origin[1],
        ];
        if a.quill {
            if hit(m, 48., 23., 133., 18.) {
                a.field = 0;
                done = true;
            } else if hit(m, 7., 55., 18., 18.) {
                u.edit = None;
                discard(u);
                u.close = true;
                done = true;
            } else if hit(m, 158., 55., 18., 18.) {
                a.convert = false;
                u.close = true;
                done = true;
            } else if hit(m, 180., 55., 18., 18.) {
                a.convert = true;
                u.close = true;
                done = true;
            }
        } else {
            for i in 0..3 {
                if hit(m, 47. + 40. * i as f32, 22., 39., 18.) {
                    a.field = i;
                    done = true;
                    return;
                }
            }
            if hit(m, 159., 99., 18., 18.) {
                u.close = true;
                done = true
            }
        }
    });
    done
}
pub fn screen_scroll(e: &mod_api::ScreenMouseScrolledPreEvent<'_>) -> bool {
    let [x, y, _, _] = e.screen.rect;
    let m = [e.screen.mouse[0] - x, e.screen.mouse[1] - y];
    let step = e.scroll[1].signum() as i32;
    if e.screen.menu == Some(s::TABLE) && hit(m, 45., 23., 139., 18.) {
        ui(|u| {
            if !u.files.is_empty() {
                u.index = (u.index as i32 + step).rem_euclid(u.files.len() as i32) as usize;
            }
        });
        return true;
    }
    ui(|u| {
        let Some(a) = &mut u.edit else { return false };
        if a.quill {
            return false;
        }
        let m = [
            e.screen.mouse[0] - a.origin[0],
            e.screen.mouse[1] - a.origin[1],
        ];
        if hit(m, 45., 45., 118., 18.) {
            a.rot = (i32::from(a.rot) + step).rem_euclid(4) as u8;
            true
        } else if hit(m, 45., 67., 118., 18.) {
            a.mirror = (i32::from(a.mirror) + step).rem_euclid(3) as u8;
            true
        } else {
            false
        }
    })
}
fn hand(h: &dyn Host, p: PlayerRef) -> Option<ItemStack> {
    LivingRef::new(p.entity()).hand_item(h, Hand::Main)
}
fn select(h: &dyn ClientHost, p: PlayerRef, range: f64, free: bool) -> Option<([i32; 3], IVec3)> {
    let e = p.entity();
    let l = p.level(h)?;
    let from = DVec3::from_array(e.eye_position(h)?);
    let to = from + DVec3::from_array(e.view_vector(h)?) * range;
    if free {
        return Some((to.floor().as_ivec3().to_array(), IVec3::Y));
    }
    let r = l
        .clip(
            h,
            from.to_array(),
            to.to_array(),
            mod_api::ClipBlock::Outline,
            mod_api::ClipFluid::None,
        )
        .filter(|r| !r.miss && !r.world_border)?;
    let d = worldshaper::dir(r.face);
    let mut pos = IVec3::from_array(r.block);
    if d.y != 0 && !machines::replaceable(&s::state(h, l, r.block)) {
        pos += d;
    }
    Some((pos.to_array(), d))
}
fn push_state(u: &mut Ui, sign: i32, p: s::Placement, kind: u8) {
    let mut m = msg(kind, p.anchor);
    m.a = p.rot as i32;
    m.b = p.mirror as i32;
    u.actions.push(Action::Send(m));
    u.marker = Some((sign, p));
    u.delay = 12;
}
pub fn gameplay(h: &mut dyn ClientHost, e: &mod_api::InteractionKeyMappingTriggeredEvent) -> bool {
    if e.key != InteractionKey::Use || e.hand != Hand::Main {
        return false;
    }
    let Some(p) = h.local_player() else {
        return false;
    };
    let Some(st) = hand(h, p) else { return false };
    let id = st.item().id(h);
    if !matches!(id.as_str(), s::BLUEPRINT | s::QUILL) {
        return false;
    }
    let shift = p.entity().is_shift_key_down(h) == Some(true);
    if id == s::QUILL {
        let range = ui(|u| u.free_range.max(10.));
        let alt = select(h, p, if ctl(h) { range } else { 75. }, ctl(h)).map(|x| x.0);
        return ui(|u| {
            if shift {
                discard(u);
                return true;
            }
            if u.corners[1].is_some() {
                u.edit = Some(Editor {
                    name: String::new(),
                    origin: [0.; 2],
                    fields: [String::new(), String::new(), String::new()],
                    rot: 0,
                    mirror: 0,
                    field: 0,
                    quill: true,
                    convert: false,
                });
                u.open = true;
                return true;
            }
            let Some(a) = alt else {
                u.notes.push(("noTarget", vec![], false));
                return true;
            };
            let i = usize::from(u.corners[0].is_some());
            u.corners[i] = Some(a);
            u.notes.push((["firstPos", "secondPos"][i], vec![], false));
            true
        });
    }
    let Some(sig) = s::signature(&st) else {
        return false;
    };
    if !shift
        && let Some(CrosshairTarget::Block { state, .. }) = h.crosshair_target()
        && h.block_state_string(state)
            .is_some_and(|st| matches!(kinetics::block_of(&st), s::CANNON | "create:deployer"))
    {
        return false;
    }
    let saved = s::placement(&st);
    if shift {
        let here = if saved.deployed {
            saved.anchor
        } else {
            p.entity()
                .position(h)
                .map(|v| DVec3::from_array(v).floor().as_ivec3().to_array())
                .unwrap_or_default()
        };
        ui(|u| {
            u.edit = Some(Editor {
                name: io::string(crate::package::own(&st, s::FILE).as_ref())
                    .filter(|n| io::name(n))
                    .unwrap_or_else(|| "-".into()),
                origin: [0.; 2],
                fields: here.map(|n| n.to_string()),
                rot: saved.rot,
                mirror: saved.mirror,
                field: 3,
                quill: false,
                convert: false,
            });
            u.open = true;
        });
        return true;
    }
    let Some(size) = s::bounds(&st) else {
        return true;
    };
    ui(|u| {
        let mut pl = u
            .marker
            .filter(|(n, _)| *n == sig)
            .map_or(saved, |(_, p)| p);
        let tool = if pl.deployed { u.tool } else { 2 };
        match tool {
            2 => {
                if let Some(anchor) = aim(h, p, size, u.free_range) {
                    pl.anchor =
                        (IVec3::new(anchor[0] - size[0] / 2, anchor[1], anchor[2] - size[2] / 2)
                            + IVec3::from_array(orientation_centre(pl, size)))
                        .to_array();
                    pl.deployed = true;
                    push_state(u, sig, pl, 3);
                }
            }
            4 => {
                if let Some(face) = s::bounds(&st).and_then(|size| projection_face(h, p, pl, size))
                {
                    if face.y == 0 {
                        change_orientation(&mut pl, s::bounds(&st).unwrap(), |p| flip(p, face));
                        push_state(u, sig, pl, 3);
                    }
                }
            }
            5 if p.is_creative(h) == Some(true) => {
                push_state(u, sig, pl, 4);
            }
            _ => {}
        }
    });
    true
}
fn orientation_centre(mut p: s::Placement, size: [i32; 3]) -> [i32; 3] {
    let x = size[0] as f64 / 2.;
    let z = size[2] as f64 / 2.;
    let (dx, dz) = if size[0] % 2 == size[2] % 2 {
        (0., 0.)
    } else if x > z {
        (0., 0.5)
    } else {
        (0.5, 0.)
    };
    let a = (0.5 - x - dx) * if p.mirror == 2 { -1. } else { 1. };
    let b = (0.5 - z - dz) * if p.mirror == 1 { -1. } else { 1. };
    let (a, b) = match p.rot {
        1 => (-b, a),
        2 => (-a, -b),
        3 => (b, -a),
        _ => (a, b),
    };
    p.anchor = [(a + x).floor() as i32, 0, (b + z).floor() as i32];
    p.anchor
}
fn change_orientation(
    p: &mut s::Placement,
    size: [i32; 3],
    change: impl FnOnce(&mut s::Placement),
) {
    let o = IVec3::from_array(orientation_centre(*p, size));
    change(p);
    let n = IVec3::from_array(orientation_centre(*p, size));
    p.anchor = (IVec3::from_array(p.anchor) - o + n).to_array();
}
fn projection_face(h: &dyn Host, p: PlayerRef, pl: s::Placement, size: [i32; 3]) -> Option<IVec3> {
    let a = IVec3::from_array(pl.anchor);
    let b = IVec3::from_array(s::transform(pl, size.map(|x| x - 1))?);
    let lo = a.min(b).as_dvec3() - 0.01;
    let hi = (a.max(b) + IVec3::ONE).as_dvec3() + 0.01;
    let eye = DVec3::from_array(p.entity().eye_position(h)?);
    let dir = DVec3::from_array(p.entity().view_vector(h)?);
    let inside = eye.cmpge(lo).all() && eye.cmple(hi).all();
    let mut best = (75., None);
    for i in 0..3 {
        if dir[i].abs() < 1e-6 {
            continue;
        }
        for (side, coord) in [(-1, lo[i]), (1, hi[i])] {
            let hit = (coord - eye[i]) / dir[i];
            if !(0. ..best.0).contains(&hit) {
                continue;
            }
            let at = eye + dir * hit;
            if (0..3).all(|k| k == i || (at[k] >= lo[k] && at[k] <= hi[k])) {
                let mut f = IVec3::ZERO;
                f[i] = if inside { -side } else { side };
                best = (hit, Some(f));
            }
        }
    }
    best.1
}
fn flip(p: &mut s::Placement, face: IVec3) {
    let mir = if (face.x != 0) ^ (p.rot % 2 == 1) {
        2
    } else {
        1
    };
    if p.mirror == mir {
        p.mirror = 0
    } else if p.mirror == 0 {
        p.mirror = mir
    } else {
        p.mirror = 0;
        p.rot = (p.rot + 2) % 4;
    }
}
pub fn scroll(h: &dyn ClientHost, e: &mod_api::MouseScrollingEvent) -> bool {
    let Some(p) = h.local_player() else {
        return false;
    };
    let Some(st) = hand(h, p) else { return false };
    let id = st.item().id(h);
    let sign = e.scroll[1].signum() as i32;
    if id == s::QUILL && ctl(h) {
        ui(|u| {
            if let [Some(a), Some(b)] = u.corners {
                let a = IVec3::from_array(a);
                let b = IVec3::from_array(b);
                let lo = a.min(b);
                let hi = a.max(b);
                let pl = s::Placement {
                    anchor: lo.to_array(),
                    ..Default::default()
                };
                if let Some(f) = projection_face(h, p, pl, (hi - lo + IVec3::ONE).to_array()) {
                    let axis = if f.x != 0 {
                        0
                    } else if f.y != 0 {
                        1
                    } else {
                        2
                    };
                    let mut aa = lo;
                    let mut bb = hi;
                    if f[axis] < 0 {
                        aa[axis] = (lo[axis] - sign).min(hi[axis]);
                    } else {
                        bb[axis] = (hi[axis] + sign).max(lo[axis]);
                    }
                    u.corners = [Some(aa.to_array()), Some(bb.to_array())];
                    let size = (bb - aa + 1).to_array().map(|n| n.to_string()).to_vec();
                    u.notes.push(("dimensions", size, false));
                }
            } else {
                u.free_range = (u.free_range.max(10.) + f64::from(sign)).clamp(1., 100.);
            }
        });
        return true;
    }
    if id != s::BLUEPRINT {
        return false;
    }
    let Some(sig) = s::signature(&st) else {
        return false;
    };
    let saved = s::placement(&st);
    let sign = e.scroll[1].signum() as i32;
    if sign == 0 {
        return false;
    }
    ui(|u| {
        let mut pl = u
            .marker
            .filter(|(n, _)| *n == sig)
            .map_or(saved, |(_, p)| p);
        if !pl.deployed {
            if e.modifiers & 2 != 0 {
                let range = if u.free_range >= 1. {
                    u.free_range
                } else {
                    s::bounds(&st).map(default_range).unwrap_or(1.)
                };
                u.free_range = (range + f64::from(sign)).clamp(1., 100.);
                return true;
            }
            return false;
        }
        if h.is_down(crate::createui::MOD_ID, TOOLMENU) {
            let n = if p.is_creative(h) == Some(true) { 6 } else { 5 };
            u.tool = (u.tool as i32 - sign).rem_euclid(n) as usize; // ToolSelectionScreen.cycle: down is the next one
            u.focused = true;
            return true;
        }
        if e.modifiers & 2 == 0 {
            return false;
        }
        match u.tool {
            0 => {
                if let Some(face) = s::bounds(&st).and_then(|size| projection_face(h, p, pl, size))
                {
                    if face.y == 0 {
                        pl.anchor = (IVec3::from_array(pl.anchor) - face * sign).to_array();
                    }
                }
            }
            1 => pl.anchor[1] = pl.anchor[1].saturating_add(sign),
            3 => {
                if let Some(sz) = s::bounds(&st) {
                    change_orientation(&mut pl, sz, |p| {
                        p.rot = (i32::from(p.rot) + sign).rem_euclid(4) as u8
                    });
                }
            }
            4 => {
                if let Some(face) = s::bounds(&st).and_then(|size| projection_face(h, p, pl, size))
                {
                    if face.y == 0 {
                        change_orientation(&mut pl, s::bounds(&st).unwrap(), |p| flip(p, face));
                    }
                }
            }
            _ => return false,
        }
        push_state(u, sig, pl, 3);
        true
    })
}
pub fn editor(h: &dyn ClientHost, d: &mut dyn DrawContext) {
    ui(|u| {
        let Some(a) = &mut u.edit else { return };
        let (w, hh) = if a.quill { (213., 79.) } else { (192., 123.) };
        let [vw, vh] = d.size();
        a.origin = [
            (vw - w) / 2. - if a.quill { 0. } else { 6. },
            (vh - hh) / 2.,
        ];
        let [x, y] = a.origin;
        if a.quill {
            img(d, CANN, [0., 0., 213., 79.], x, y);
            title(
                d,
                &tr(h, "create.schematicAndQuill.title"),
                x + 103.,
                y + 4.,
            );
            d.text(
                &format!("{}_", a.fields[0]),
                [x + 49., y + 28.],
                0xffffffff,
                true,
            );
            icon(d, x + 7., y + 55., [16., 0.], false);
            icon(d, x + 158., y + 55., [0., 16.], false);
            icon(d, x + 180., y + 55., [0., 128.], false);
            let key = |id: &str| mod_api::Identifier::parse(id).ok().and_then(|id| h.item_key(&id));
            if let Some(k) = key(s::BLUEPRINT) {
                d.item(k, [x + 22., y + 24.], 16.);
            }
            if let Some(k) = key(s::QUILL) {
                d.item(k, [x + w + 6., y + hh - 38.], 48.);
            }
        } else {
            img(d, TEX, [10., 8., 192., 123.], x, y);
            title(d, &a.name, x + (w - 8.) / 2., y + 4.);
            if let Some(k) = mod_api::Identifier::parse(s::BLUEPRINT)
                .ok()
                .and_then(|id| h.item_key(&id))
            {
                d.item(k, [x + w + 6., y + hh - 40.], 48.);
            }
            for i in 0..3 {
                let f = &a.fields[i];
                d.text(
                    &if a.field == i {
                        format!("{f}_")
                    } else {
                        f.clone()
                    },
                    [x + 50. + 40. * i as f32, y + 28.],
                    0xffffffff,
                    true,
                );
            }
            d.text(
                &tr(
                    h,
                    &format!(
                        "create.schematic.rotation.{}",
                        ["none", "cw90", "cw180", "cw270"][a.rot as usize]
                    ),
                ),
                [x + 50., y + 50.],
                0xffffffff,
                true,
            );
            d.text(
                &tr(
                    h,
                    &format!(
                        "create.schematic.mirror.{}",
                        ["none", "leftRight", "frontBack"][a.mirror as usize]
                    ),
                ),
                [x + 50., y + 72.],
                0xffffffff,
                true,
            );
            icon(d, x + 159., y + 99., [0., 16.], false);
        }
    });
}
pub fn hud(h: &dyn ClientHost, d: &mut dyn DrawContext, hidden: bool) {
    if hidden {
        return;
    }
    let Some(p) = h.local_player() else { return };
    let Some(st) =
        hand(h, p).filter(|s| s.item().id(h) == s::BLUEPRINT && s::signature(s).is_some())
    else {
        return;
    };
    let pl = s::placement(&st);
    let n = if p.is_creative(h) == Some(true) { 6 } else { 5 };
    let count = if pl.deployed { n } else { 1 };
    let [vw, vh] = d.size();
    let width = (count as f32 * 50. + 30.).max(220.);
    let x = (vw - width) / 2.;
    let focused = h.is_down(crate::createui::MOD_ID, TOOLMENU);
    let (selected, offset) = ui(|u| {
        (
            if pl.deployed { u.tool.min(n - 1) } else { 2 },
            u.hud_offset,
        )
    });
    let y = vh - 105. - offset;
    let background = "create:gui/overlay";
    d.sprite(
        background,
        [0., 0., 16., 16.],
        [x, y, width, 30.],
        Some(if focused { 0xdfffffff } else { 0x7fffffff }),
    );
    let ids = ["move", "move_y", "deploy", "rotate", "flip", "print"];
    let uv = [
        [0., 64.],
        [16., 64.],
        [0., 48.],
        [32., 64.],
        [48., 64.],
        [0., 16.],
    ];
    let alpha = offset / 10.;
    let opacity = (alpha * 255.) as u32;
    if alpha > 0.25 {
        d.sprite(
            background,
            [0., 0., 16., 16.],
            [x, y + 33., width, 52.],
            Some((opacity << 24) | 0x00b2b2cc),
        );
        for (j, dy, color) in [
            (0, 38., 0xeeeeee),
            (1, 50., 0xccddff),
            (2, 60., 0xccddff),
            (3, 72., 0xccccdd),
        ] {
            if let Some(text) = h.translate(&format!(
                "create.schematic.tool.{}.description.{j}",
                ids[selected]
            )) {
                d.text(&text, [x + 5., y + dy], (opacity << 24) | color, false);
            }
        }
    }
    let start = x + 15. + if count == 1 { 65. } else { 0. };
    for i in 0..count {
        let op = if pl.deployed { i } else { 2 };
        let a = start + 50. * i as f32 + 16.;
        let is_active = op == selected;
        let height = if is_active { -10. } else { 0. };
        let opacity = if focused || is_active { 255 } else { 51 };
        let input = [uv[op][0], uv[op][1], 16., 16.];
        d.sprite(
            "create:gui/icons",
            input,
            [a, y + height + 12., 16., 16.],
            Some(opacity << 24),
        );
        d.sprite(
            "create:gui/icons",
            input,
            [a, y + height + 11., 16., 16.],
            Some((opacity << 24) | 0x00ffffff),
        );
        if is_active {
            center_color(
                d,
                &tr(h, &format!("create.schematic.tool.{}", ids[op])),
                a + 8.,
                y + 18.,
                0xffccddff,
                false,
            );
        }
    }
    if count > 1 {
        let mut prompt = tr(
            h,
            if focused {
                "create.gui.toolmenu.cycle"
            } else {
                "create.gui.toolmenu.focusKey"
            },
        );
        if !focused {
            let key = h
                .mod_key(crate::createui::MOD_ID, TOOLMENU)
                .map(|(key, _)| tr(h, &key))
                .unwrap_or_else(|| "Alt".into());
            prompt = prompt.replace("%1$s", &key).replace("%s", &key);
        }
        center_color(d, &prompt, vw / 2., y - 10., 0xffccddff, true);
    }
}
fn numbered(text: &str, n: i32) -> String {
    text.replace("%1$s", &n.to_string())
        .replace("%s", &n.to_string())
        .replace("%%", "%")
}
#[cfg(test)]
mod visual_tests {
    use super::*;
    #[test]
    fn schematic_cannon_labels_format_the_original_localized_percent() {
        assert_eq!(numbered("Порох: %1$s%%", 50), "Порох: 50%");
        assert_eq!(
            numbered("С порохом в запасе: %1$s", 1200),
            "С порохом в запасе: 1200"
        );
    }
}

pub fn overlay(h: &dyn ClientHost, e: &mut mod_api::ScreenRenderPostEvent<'_>) {
    let [x, y, _, _] = e.screen.rect;
    let point = e.screen.mouse;
    let m = [point[0] - x, point[1] - y];
    let mut tooltip: Vec<mod_api::Text> = vec![];
    let line = |key: &str| mod_api::Text::literal(tr(h, key));
    if e.screen.menu == Some(s::TABLE) {
        if hit(m, 20., 23., 18., 18.) {
            tooltip.push(line("create.gui.schematicTable.open_folder"));
        } else if hit(m, 206., 23., 18., 18.) {
            tooltip.push(line("create.gui.schematicTable.refresh"));
        }
    } else if e.screen.menu == Some(s::CANNON) {
        let menu = h.local_player().and_then(|p| p.container_menu(h));
        let (pos, options) = ui(|u| (u.dpos, u.settings));
        if hit(m, 36., 19., 47., 16.) {
            let d = cannon_display(h, pos);
            let fuel = cannon::number(&d, "Fuel");
            let creative = cannon::number(&d, "Creative") != 0;
            let percentage = if creative {
                100
            } else {
                fuel.saturating_mul(100) / 400
            };
            let percent = tr(h, "create.gui.schematicannon.gunpowderLevel");
            tooltip.push(mod_api::Text::literal(numbered(&percent, percentage)));
            if creative {
                tooltip.push(mod_api::Text::literal(format!(
                    "({})",
                    tr(h, "block.create.creative_crate")
                )));
            } else {
                let k = tr(h, "create.gui.schematicannon.shotsRemaining");
                tooltip.push(mod_api::Text::literal(numbered(&k, fuel)));
                if let Some(backup) = menu.and_then(|n| n.slot(h, 4)).flatten() {
                    let k = tr(h, "create.gui.schematicannon.shotsRemainingWithBackup");
                    let count = i32::try_from(backup.count()).unwrap_or(i32::MAX);
                    tooltip.push(mod_api::Text::literal(numbered(
                        &k,
                        fuel.saturating_add(count.saturating_mul(400)),
                    )));
                }
            }
        } else if hit(m, 112., 19., 16., 16.) {
            tooltip.push(line("create.gui.schematicannon.listPrinter"));
        } else if hit(m, 8., 111., 18., 18.) {
            tooltip.push(line("create.gui.schematicannon.showOptions"));
        } else {
            for (slot, l, t, key) in [
                (0, 15., 65., "schematic"),
                (2, 134., 19., "listPrinter"),
                (4, 15., 19., "gunpowder"),
            ] {
                if hit(m, l, t, 16., 16.) && menu.is_some_and(|n| n.slot(h, slot) == Some(None)) {
                    tooltip.push(line(&format!("create.gui.schematicannon.slot.{key}")));
                }
            }
            if options {
                for (idx, l, key) in [
                    (0, 33., "dontReplaceSolid"),
                    (1, 51., "replaceWithSolid"),
                    (2, 69., "replaceWithAny"),
                    (3, 87., "replaceWithEmpty"),
                    (4, 111., "skipMissing"),
                    (5, 135., "skipBlockEntities"),
                ] {
                    if !hit(m, l, 111., 18., 18.) {
                        continue;
                    }
                    tooltip.push(line(&format!("create.gui.schematicannon.option.{key}")));
                    let shift = tr(h, "create.tooltip.keyShift");
                    let tip = tr(h, "create.tooltip.holdForDescription")
                        .replace("%1$s", &shift)
                        .replace("%s", &shift);
                    tooltip.push(mod_api::Text::literal(tip));
                    if h.modifiers().shift() {
                        let settings = cannon::number(&cannon_display(h, pos), "Settings");
                        let enabled = match idx {
                            4 => settings & 4 != 0,
                            5 => settings & 8 == 0,
                            _ => settings & 3 == idx,
                        };
                        tooltip.push(line(if enabled {
                            "create.gui.schematicannon.optionEnabled"
                        } else {
                            "create.gui.schematicannon.optionDisabled"
                        }));
                        tooltip.push(line(&format!(
                            "create.gui.schematicannon.option.{key}.description"
                        )));
                    }
                }
            }
        }
    } else {
        editor(h, e.draw);
        tooltip = editor_tip(h, point);
    }
    if !tooltip.is_empty() {
        let _ = e.draw.gui_tooltip(&tooltip, point);
    }
}

/// Подсказки `SchematicPromptScreen` и списков `SchematicEditScreen`.
fn editor_tip(h: &dyn ClientHost, point: [f32; 2]) -> Vec<mod_api::Text> {
    ui(|u| {
        let Some(a) = &u.edit else { return vec![] };
        let m = [point[0] - a.origin[0], point[1] - a.origin[1]];
        if a.quill {
            let key = if hit(m, 7., 55., 18., 18.) {
                "action.discard"
            } else if hit(m, 158., 55., 18., 18.) {
                "action.saveToFile"
            } else if hit(m, 180., 55., 18., 18.) {
                "schematicAndQuill.convert"
            } else {
                return vec![];
            };
            return vec![mod_api::Text::literal(tr(h, &format!("create.{key}")))];
        }
        let list = |name: &str, options: &[&str], state: u8| {
            let options: Vec<_> = options.iter().map(|o| tr(h, &format!("create.schematic.{name}.{o}"))).collect();
            crate::displaylink::select_tip(&tr(h, &format!("create.schematic.{name}")), &options, i32::from(state))
        };
        if hit(m, 45., 45., 118., 18.) {
            list("rotation", &["none", "cw90", "cw180", "cw270"], a.rot)
        } else if hit(m, 45., 67., 118., 18.) {
            list("mirror", &["none", "leftRight", "frontBack"], a.mirror)
        } else {
            vec![]
        }
    })
}

/// `SchematicAndQuillHandler.discard`.
fn discard(u: &mut Ui) {
    u.corners = [None, None];
    u.notes.push(("abort", vec![], false));
}

/// Координаты `x, y, z` из буфера обмена.
fn pasted(text: &str) -> Option<[String; 3]> {
    let text = text.replace(' ', "");
    let v: Vec<_> = text.split(',').map(str::to_owned).collect();
    let v: [String; 3] = v.try_into().ok()?;
    v.iter().all(|n| n.parse::<i32>().is_ok()).then_some(v)
}

pub fn key(h: &dyn ClientHost, k: &str, modifiers: u32) -> bool {
    ui(|u| {
        let Some(a) = &mut u.edit else { return false };
        if k == "key.keyboard.v" && modifiers & 2 != 0 {
            if let Some(text) = h.clipboard_text() {
                if a.quill {
                    let room = 35usize.saturating_sub(a.fields[0].chars().count());
                    a.fields[0].extend(text.chars().filter(|c| !c.is_control()).take(room));
                } else if let Some(v) = pasted(&text) {
                    a.fields = v;
                }
            }
            return true;
        }
        match k {
            "key.keyboard.escape" if a.quill => {
                u.edit = None;
                u.close = true;
                true
            }
            // Enter в окне пера — «Сохранить».
            "key.keyboard.escape" | "key.keyboard.enter" => {
                u.close = true;
                true
            }
            "key.keyboard.tab" => {
                if !a.quill {
                    a.field = (a.field + 1) % 3;
                }
                true
            }
            "key.keyboard.backspace" => {
                if a.field < 3 {
                    a.fields[a.field].pop();
                }
                true
            }
            _ => false,
        }
    })
}
pub fn char_typed(v: char) -> bool {
    ui(|u| {
        let Some(a) = &mut u.edit else { return false };
        if a.field < 3 {
            let f = &mut a.fields[a.field];
            if (a.quill && f.chars().count() < 35 && !v.is_control())
                || (!a.quill && f.len() < 6 && (v.is_ascii_digit() || v == '-' && f.is_empty()))
            {
                f.push(v);
            }
        }
        true
    })
}
pub(super) fn boxlines(out: &mut Vec<mod_api::WorldLine>, a: [i32; 3], b: [i32; 3], c: u32) {
    let a = IVec3::from_array(a);
    let b = IVec3::from_array(b);
    for i in 0..8 {
        let corners = |n: usize| {
            IVec3::new(
                if n & 1 != 0 { b.x } else { a.x },
                if n & 2 != 0 { b.y } else { a.y },
                if n & 4 != 0 { b.z } else { a.z },
            )
        };
        for axis in [1, 2, 4] {
            if i & axis == 0 {
                out.push(mod_api::WorldLine::new(
                    corners(i).as_dvec3().to_array(),
                    corners(i | axis).as_dvec3().to_array(),
                    c,
                    1.5,
                    mod_api::WorldDepth::Tested,
                ));
            }
        }
    }
}
pub fn preview(d: &mut dyn mod_api::WorldDrawContext) {
    ui(|u| {
        if u.draw_deployed && let Some((_,_,plan))=&u.baked {
            plan.submit(d,&u.line);
        } else {
            crate::schematic_preview::submit_bounds(d,&u.line);
        }
    });
}

fn update(h: &dyn ClientHost) {
    let Some(p) = h.local_player() else {
        ui(|u|{u.line.clear();u.draw_deployed=false;});
        return;
    };
    let Some(st) = hand(h, p) else {
        ui(|u|{u.line.clear();u.draw_deployed=false;});
        return;
    };
    let id = st.item().id(h);
    ui(|u| {
        u.line.clear();
        u.draw_deployed=false;
        u.preview_retry=u.preview_retry.saturating_sub(1);
        if id == s::BLUEPRINT {
            let Some(size) = s::bounds(&st) else { return };
            let Some(sig) = s::signature(&st) else { return };
            let mut pl = u
                .marker
                .filter(|(n, _)| *n == sig)
                .map_or(s::placement(&st), |(_, p)| p);
            if !pl.deployed {
                let Some(a) = aim(h, p, size, u.free_range) else {
                    return;
                };
                pl.anchor = [a[0] - size[0] / 2, a[1], a[2] - size[2] / 2];
            }
            if let (Some(a), Some(b)) = (
                s::transform(pl, [0; 3]),
                s::transform(pl, size.map(|x| x - 1)),
            ) {
                let a = IVec3::from_array(a);
                let b = IVec3::from_array(b);
                let [x,y,z]=a.max(b).to_array();
                if let (Some(x),Some(y),Some(z))=(x.checked_add(1),y.checked_add(1),z.checked_add(1)) {
                    boxlines(&mut u.line,a.min(b).to_array(),[x,y,z],0xff6886c5);
                }
            }
            if pl.deployed && let Some((_,digest))=s::content_key(&st) {
                if u.proj.as_ref().is_none_or(|(current,_)| *current!=digest) {
                    u.proj=None;
                    u.baked=None;
                    if u.preview_retry==0 {
                        if let Some(t)=s::verified_bytes(&st,true).and_then(|b|io::decode(&b)){
                            u.proj=Some((digest,t));
                        } else { u.preview_retry=20; }
                    }
                }
                if let Some((_,t))=&u.proj {
                    let version=crate::schematic_preview::generation();
                    if u.baked.as_ref().is_none_or(|(old,g,_)|*old!=pl || *g!=version) {
                        u.baked=Some((pl,version,crate::schematic_preview::build(h,t,pl)));
                    }
                    u.draw_deployed=true;
                }
            }
        } else if id == s::QUILL {
            let here = select(
                h,
                p,
                if ctl(h) { u.free_range.max(10.) } else { 75. },
                ctl(h),
            )
            .map(|v| v.0);
            if let Some(a) = u.corners[0].or(here) {
                let a = IVec3::from_array(a);
                let b = IVec3::from_array(u.corners[1].or(here).unwrap_or(a.to_array()));
                boxlines(
                    &mut u.line,
                    a.min(b).to_array(),
                    (a.max(b) + IVec3::ONE).to_array(),
                    0xff6886c5,
                );
            }
        }
    });
}
pub fn tick(h: &mut dyn ClientHost) {
    // ToolSelectionScreen.update uses a ten-pixel exponential chase.
    let focused = h.is_down(crate::createui::MOD_ID, TOOLMENU)
        && h.local_player()
            .and_then(|p| hand(&*h, p))
            .is_some_and(|s| s.item().id(&*h) == crate::schematics::BLUEPRINT);
    ui(|u| u.hud_offset += ((if focused { 10. } else { 0. }) - u.hud_offset) * 0.1);

    let (open, close, edit, ops, corners) = ui(|u| {
        if u.delay > 0 {
            u.delay -= 1;
        } else {
            u.marker = None;
        }
        let open = std::mem::take(&mut u.open);
        let close = std::mem::take(&mut u.close);
        let e = if close { u.edit.take() } else { None };
        let mut ops = std::mem::take(&mut u.actions);
        if let Some(a) = &mut u.upload {
            if a.ticks > 0 {
                a.ticks -= 1
            } else if a.sent < a.bytes.len() {
                let end = (a.sent + io::chunk()).min(a.bytes.len());
                let mut m = msg(1, [0; 3]);
                m.a = a.sent as i32;
                m.bytes = a.bytes[a.sent..end].to_vec();
                a.sent = end;
                a.ticks = 10;
                ops.push(Action::Send(m));
            } else {
                ops.push(Action::Send(msg(2, [0; 3])));
                u.upload = None;
            }
        }
        (open, close, e, ops, u.corners)
    });
    if open {
        h.mod_screen_open(crate::createui::MOD_ID);
    }
    if let Some(a) = edit {
        if let Some(p) = h.local_player() {
            if a.quill {
                if let [Some(lo), Some(hi)] = corners {
                    export(h, p, &a.fields[0], lo, hi, a.convert);
                }
            } else if let Some(sig) = hand(h, p).as_ref().and_then(s::signature) {
                if let [Ok(x), Ok(y), Ok(z)] = a.fields.map(|a| a.parse::<i32>()) {
                    let mut m = msg(3, [x, y, z]);
                    m.a = a.rot as i32;
                    m.b = a.mirror as i32;
                    send(h, &m);
                    ui(|u| {
                        u.marker = Some((
                            sig,
                            s::Placement {
                                anchor: [x, y, z],
                                rot: a.rot,
                                mirror: a.mirror,
                                deployed: true,
                            },
                        ));
                        u.delay = 12;
                    });
                }
            }
        }
    }
    if close {
        h.mod_screen_close(crate::createui::MOD_ID);
    }
    for op in ops {
        match op {
            Action::Send(m) => send(h, &m),
            Action::Button(m, 20) => {
                m.close(h);
            }
            Action::Button(m, id) => {
                m.click_button(h, id);
            }
            Action::Folder => io::folder(),
            Action::Refresh => {
                let files = io::list();
                ui(|u| {
                    u.files = files;
                    u.index = 0;
                });
            }
        }
    }
    for (key, args, red) in ui(|u| std::mem::take(&mut u.notes)) {
        let args = args.into_iter().map(mod_api::Text::literal).collect();
        let line = crate::create::status_text(&format!("schematicAndQuill.{key}"), args, red.then_some("red"));
        let _ = h.show_action_bar(line);
    }
    update(h);
}
fn export(h: &mut dyn ClientHost, p: PlayerRef, n: &str, a: [i32; 3], b: [i32; 3], convert: bool) {
    let base = if n.trim().is_empty() {
        tr(h, "create.schematicAndQuill.fallbackName")
    } else {
        n.trim().into()
    };
    let n = format!("{}.nbt", base.replace(' ', "_"));
    let saved = (|| {
        if !io::name(&n) {
            return None;
        }
        let t = s::capture(h, p.level(h)?, a, b, &crate::createui::glue_areas())?;
        io::export(&n, &io::encode(&t)?)
    })();
    let Some(n) = saved else {
        ui(|u| u.notes.push(("failed", vec![], true)));
        return;
    };
    ui(|u| {
        u.notes.push(("saved", vec![n.clone()], false));
        u.corners = [None, None];
    });
    if convert {
        let mut m = msg(5, a);
        m.name = n;
        m.a = b[0];
        m.b = b[1];
        m.bytes = b[2].to_le_bytes().to_vec();
        send(h, &m);
    }
}
