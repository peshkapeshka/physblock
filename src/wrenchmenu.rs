//! Меню поворота ключом (Create 6.0.10, MIT): RadialWrenchHandler, RadialWrenchMenu,
//! RadialWrenchMenuSubmitPacket, AllKeys.ROTATE_MENU; рисование — Catnip UIRenderHelper
//! (`streak`, `drawRadialSector`, `angledGradient`). Спрайты остаются в jar.
use super::*;
use mod_api::{ClientHost, DrawContext, LivingRef, PayloadCodec, PayloadId, ScreenView, ToServer};

const MOD: &str = "physblock";
const KEY: &str = "rotate_menu";
const WRENCH: &str = "create:wrench";
const INNER: f32 = 50.0;
const OUTER: f32 = 110.0;
const TEXT: u32 = 0xFF_EEEEEE;

/// Блок и состояние, выбранное в меню.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
struct Submit {
    x: i32,
    y: i32,
    z: i32,
    state: String,
}

static SEND: OnceLock<ToServer<Submit>> = OnceLock::new();
static ACTIONS: Mutex<Vec<(PlayerRef, Submit)>> = Mutex::new(Vec::new());

/// `VALID_PROPERTIES`: свойство по имени и набору значений и его подпись.
fn label(name: &str, values: &[String]) -> Option<&'static str> {
    let is = |want: &[&str]| values.len() == want.len() && want.iter().all(|w| values.iter().any(|v| v == w));
    match name {
        "axis" if is(&["x", "y", "z"]) || is(&["x", "z"]) => Some("Axis"),
        "facing"
            if is(&["north", "east", "south", "west", "up", "down"])
                || is(&["north", "east", "south", "west"])
                || is(&["down", "north", "south", "west", "east"]) =>
        {
            Some("Facing")
        }
        "target" if is(&["floor", "wall", "ceiling"]) => Some("Target"),
        "vertical" if is(&["true", "false"]) => Some("Vertical"),
        _ => None,
    }
}

/// `BLOCK_BLACKLIST`.
fn blacklisted(block: &str) -> bool {
    matches!(block, "create:large_water_wheel" | "create:water_wheel_structure" | "simulated:swivel_bearing" | "simulated:swivel_bearing_link_block" | "simulated:paired_docking_connector")
}

struct Prop {
    name: String,
    label: &'static str,
    values: Vec<String>,
}

/// Свойства поворота блока; значения — в порядке объявления.
fn props(host: &dyn Host, state: mod_api::BlockState, text: &str) -> Vec<Prop> {
    if blacklisted(kinetics::block_of(text)) {
        return Vec::new();
    }
    let Some(all) = host.block_states().definition(state.block()) else { return Vec::new() };
    ["axis", "facing", "target", "vertical"]
        .into_iter()
        .filter_map(|name| {
            let values = all.iter().find(|p| p.name == name)?.values.clone();
            let label = label(name, &values)?;
            Some(Prop { name: name.to_owned(), label, values })
        })
        .collect()
}

// ───────────────────────── сервер ─────────────────────────

pub(crate) fn register(r: &mut dyn Registrar) {
    r.register_key_mapping(
        mod_api::KeyRegistration::new(KEY, "key.keyboard.unknown")
            .label("create.keyinfo.rotate_menu")
            .context(mod_api::KeyConflictContext::InGame),
    );
    let mut payloads = r.payload_handlers();
    let mut v = payloads.registrar("1");
    let _ = SEND.set(v.play_to_server_typed(PayloadId("physblock:rotate_menu".into()), |msg: Submit, cx| {
        let p = cx.player().map_err(|e| format!("{e:?}"))?;
        let mut q = ACTIONS.lock().unwrap_or_else(|e| e.into_inner());
        if q.len() < 256 && msg.state.len() < 1024 {
            q.push((p, msg));
        }
        Ok(())
    }));
}

/// `RadialWrenchMenuSubmitPacket.handle` — в тике уровня игрока.
pub(crate) fn run(host: &mut dyn ServerHost, level: LevelRef) {
    let mine: Vec<(PlayerRef, Submit)> = {
        let mut q = ACTIONS.lock().unwrap_or_else(|e| e.into_inner());
        let (mine, rest): (Vec<_>, Vec<_>) = q.drain(..).partition(|(p, _)| p.level(&*host) == Some(level));
        *q = rest.into_iter().filter(|(p, _)| p.level(&*host).is_some()).collect();
        mine
    };
    for (p, m) in mine {
        let pos = IVec3::new(m.x, m.y, m.z);
        let Some(dim) = level.dimension().id(&*host) else { continue };
        let Some(key) = level.block_state(&*host, pos.to_array()) else { continue };
        let Some(old) = host.block_state_string(key) else { continue };
        let center = plot::seen_center(pos);
        let near = p.entity().eye_position(&*host).is_some_and(|e| DVec3::from_array(e).distance(center) <= 9.0);
        let wrench = LivingRef::new(p.entity()).hand_item(&*host, Hand::Main).is_some_and(|s| s.item().id(&*host) == WRENCH);
        if !near || !wrench || p.may_build(&*host) != Some(true) || kinetics::block_of(&old) != kinetics::block_of(&m.state) {
            continue;
        }
        // Меняется только свойство из меню: остальное — как в мире сейчас.
        let Some(new) = props(&*host, key, &old).into_iter().find_map(|q| {
            let v = kinetics::prop(&m.state, &q.name)?;
            (q.values.iter().any(|x| x == v) && kinetics::prop(&old, &q.name) != Some(v)).then(|| plotsrv::with_prop(&old, &q.name, v))
        }) else {
            continue;
        };
        create::set_state_pub(host, &dim, pos.to_array(), &new);
        // `Block.updateFromNeighbourShapes`.
        if let Some(s) = level.update_from_neighbour_shapes(host, pos.to_array()).and_then(|s| host.block_state_string(s))
            && s != new
            && kinetics::block_of(&s) == kinetics::block_of(&new)
        {
            create::set_state_pub(host, &dim, pos.to_array(), &s);
        }
        if plot::in_area(pos.x, pos.z) {
            plot::push_change(pos);
        }
        mech::rotate_sound(host, level, center);
    }
}

// ───────────────────────── клиент ─────────────────────────

struct Menu {
    pos: IVec3,
    state: mod_api::BlockState,
    text: String,
    props: Vec<Prop>,
    prop: usize,
    selected: usize,
    age: u32,
    /// Закрыть: Some(true) — с применением.
    close: Option<bool>,
    physical: Option<String>,
}

impl Menu {
    fn select(&mut self) {
        let p = &self.props[self.prop];
        self.selected = kinetics::prop(&self.text, &p.name).and_then(|v| p.values.iter().position(|x| x == v)).unwrap_or(0);
    }

    fn state_of(&self, i: usize) -> String {
        let p = &self.props[self.prop];
        plotsrv::with_prop(&self.text, &p.name, &p.values[i])
    }
}

#[derive(Default)]
struct Ui {
    menu: Option<Menu>,
    cooldown: u8,
    held: bool,
}

static UI: LazyLock<Mutex<Ui>> = LazyLock::new(Default::default);

fn ui() -> std::sync::MutexGuard<'static, Ui> {
    UI.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn clear() {
    *ui() = Ui::default();
}

pub(crate) fn active(h: &dyn ClientHost) -> bool {
    h.mod_screen() == Some(MOD) && ui().menu.is_some()
}

fn try_open(h: &mut dyn ClientHost) -> Option<Menu> {
    let p = h.local_player()?;
    if p.is_spectator(h) == Some(true) || LivingRef::new(p.entity()).hand_item(&*h, Hand::Main)?.item().id(&*h) != WRENCH {
        return None;
    }
    let level = p.level(&*h)?;
    let pos = createui::aimed_cell()?;
    let state = level.block_state(&*h, pos.to_array())?;
    let text = h.block_state_string(state)?;
    let props = props(&*h, state, &text);
    if props.is_empty() || !h.mod_screen_open(MOD) {
        return None;
    }
    let mut m = Menu { pos, state, text, props, prop: 0, selected: 0, age: 0, close: None, physical: h.mod_key(MOD, KEY).map(|k| k.0) };
    m.select();
    Some(m)
}

pub(crate) fn tick(h: &mut dyn ClientHost) {
    if active(h) {
        let level = h.local_player().and_then(|p| p.level(&*h));
        let mut u = ui();
        let Some(m) = u.menu.as_mut() else { return };
        m.age += 1;
        let same = level
            .and_then(|l| l.block_state(&*h, m.pos.to_array()))
            .is_some_and(|s| s.block() == m.state.block());
        if !same {
            m.close = Some(false);
        }
        // Отпускание клавиши мода экран может не увидеть (кнопка мыши): проверить саму клавишу.
        if m.close.is_none() && m.age > 1 && h.window_focused() && m.physical.as_ref().is_some_and(|k| !h.is_key_down(k)) {
            m.close = Some(true);
        }
        let Some(apply) = m.close else { return };
        let pick = (m.pos, m.state_of(m.selected), m.text.clone());
        u.menu = None;
        u.cooldown = 2;
        drop(u);
        if apply && pick.1 != pick.2 && let Some(tx) = SEND.get() {
            let _ = tx.send(h, &Submit { x: pick.0.x, y: pick.0.y, z: pick.0.z, state: pick.1 });
        }
        h.mod_screen_close(MOD);
        return;
    }
    if ui().menu.take().is_some() {
        ui().cooldown = 2;
    }
    let down = h.is_down(MOD, KEY);
    let click = h.consume_click(MOD, KEY);
    let fresh = {
        let mut u = ui();
        let fresh = (click || down && !u.held) && u.cooldown == 0;
        u.held = down;
        if !down {
            u.cooldown = u.cooldown.saturating_sub(1);
        }
        fresh
    };
    if fresh && h.mod_screen().is_none() && h.playing() {
        let menu = try_open(h);
        ui().menu = menu;
    }
}

pub(crate) fn closing() {
    let mut u = ui();
    if u.menu.take().is_some() {
        u.cooldown = 2;
    }
}

pub(crate) fn mouse(h: &dyn ClientHost, button: i32) -> bool {
    if !active(h) {
        return false;
    }
    if let Some(m) = ui().menu.as_mut() {
        match button {
            0 => m.close = Some(true),
            1 => m.close = Some(false),
            _ => {}
        }
    }
    true
}

pub(crate) fn release(h: &dyn ClientHost, key: &str) -> bool {
    if !active(h) {
        return false;
    }
    let mut u = ui();
    let Some(m) = u.menu.as_mut().filter(|m| m.physical.as_deref() == Some(key)) else { return false };
    m.close = Some(true);
    true
}

pub(crate) fn scroll(h: &dyn ClientHost, dy: f64) -> bool {
    if !active(h) || dy == 0.0 {
        return false;
    }
    if let Some(m) = ui().menu.as_mut() {
        let next = m.prop as i32 + if dy > 0.0 { -1 } else { 1 };
        if (0..m.props.len() as i32).contains(&next) {
            m.prop = next as usize;
            m.select();
        }
    }
    true
}

/// Сектор под курсором (`renderWindow`): `dx`, `dy` — от середины окна.
fn sector(dx: f32, dy: f32, n: usize) -> Option<usize> {
    if dx.hypot(dy) <= INNER - 5.0 || n == 0 {
        return None;
    }
    let size = 360.0 / n as f32;
    let a = (-dx.atan2(dy).to_degrees() + 180.0 + size / 2.0).rem_euclid(360.0);
    Some(((a / size) as usize).min(n - 1))
}

fn argb(rgb: [f32; 3], a: f32) -> u32 {
    let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    c(a) << 24 | c(rgb[0]) << 16 | c(rgb[1]) << 8 | c(rgb[2])
}

/// `drawRadialSector`: середина сектора — под углом `mid` по часовой стрелке от верха.
fn radial(d: &mut dyn DrawContext, c: [f32; 2], r: [f32; 2], mid: f32, arc: f32, rgb: [f32; 3], a: [f32; 2]) {
    let steps = (arc / 6.0).ceil().max(1.0) as usize;
    // Цвет четырёхугольника один: переход от края к краю — кольцами.
    let rings = if a[0] == a[1] { 1 } else { 8 };
    let at = |ring: f32, deg: f32| {
        let (s, k) = deg.to_radians().sin_cos();
        [c[0] + s * ring, c[1] - k * ring]
    };
    for i in 0..steps {
        let (g0, g1) = (mid - arc / 2.0 + arc * i as f32 / steps as f32, mid - arc / 2.0 + arc * (i + 1) as f32 / steps as f32);
        for j in 0..rings {
            let (t0, t1) = (j as f32 / rings as f32, (j + 1) as f32 / rings as f32);
            let (r0, r1) = (r[0] + (r[1] - r[0]) * t0, r[0] + (r[1] - r[0]) * t1);
            let alpha = a[0] + (a[1] - a[0]) * (t0 + t1) / 2.0;
            d.quad([at(r0, g0), at(r1, g0), at(r1, g1), at(r0, g1)], argb(rgb, alpha));
        }
    }
}

/// `UIRenderHelper.streak`, чёрный с прозрачностью 0.8: вбок от середины.
fn streak(d: &mut dyn DrawContext, c: [f32; 2], dir: f32) {
    let stops = [(0.0, 0.625), (0.5, 0.5), (0.75, 0.0625), (1.0, 0.0)];
    const LEN: f32 = 65.0;
    for w in stops.windows(2) {
        for i in 0..8 {
            let t = |k: f32| w[0].0 + (w[1].0 - w[0].0) * k / 8.0;
            let a = w[0].1 + (w[1].1 - w[0].1) * (i as f32 + 0.5) / 8.0;
            let (x0, x1) = (c[0] + dir * t(i as f32) * LEN, c[0] + dir * t(i as f32 + 1.0) * LEN);
            d.quad([[x0, c[1] - 16.0], [x1, c[1] - 16.0], [x1, c[1] + 16.0], [x0, c[1] + 16.0]], argb([0.0; 3], a * 0.8));
        }
    }
}

fn centered(d: &mut dyn DrawContext, t: &str, x: f32, y: f32) {
    let w = d.text_width(t);
    d.text(t, [x - (w / 2.0).floor(), y], TEXT, true);
}

pub(crate) fn render(h: &dyn ClientHost, d: &mut dyn DrawContext, e: &ScreenView<'_>) {
    if !active(h) {
        return;
    }
    let [yaw, pitch] = h.local_player().and_then(|p| p.entity().rotation(h)).unwrap_or_default();
    let mut u = ui();
    let Some(m) = u.menu.as_mut() else { return };
    let [x, y, w, z] = e.rect;
    let c = [(x + w / 2.0).floor(), (y + z / 2.0).floor()];
    // `BACKGROUND_COLOR` 0x50101010 проявляется за секунду.
    let fade = ((m.age as f32 + e.partial_tick) / 20.0).min(1.0);
    d.fill([x, y, w, z], ((0x50 as f32 * fade) as u32) << 24 | 0x101010);

    let n = m.props[m.prop].values.len();
    let (dx, dy) = (e.mouse[0] - c[0], e.mouse[1] - c[1]);
    if let Some(i) = sector(dx, dy, n) {
        m.selected = i;
        // `renderDirectionIndicator`.
        let (s, k) = dx.atan2(dy).sin_cos();
        let at = |px: f32, py: f32| {
            let py = py + INNER + 3.0;
            [c[0] + px * k + py * s, c[1] - px * s + py * k]
        };
        let rim = [(5.0, -5.0), (3.0, -4.5), (0.0, -4.2), (-3.0, -4.5), (-5.0, -5.0)];
        for v in rim.windows(2) {
            d.quad([at(0.0, 0.0), at(v[0].0, v[0].1), at(v[1].0, v[1].1), at(0.0, 0.0)], argb([0.8; 3], 0.52));
        }
    }

    if n >= 2 {
        let arc = 360.0 / n as f32;
        for i in 0..n {
            let mid = i as f32 * arc;
            let hot = i == m.selected;
            let (rgb, inner, outer) = if hot { ([0.9, 0.9, 0.6], 0.125, 0.45) } else { ([1.0; 3], 0.05, 0.3) };
            if hot {
                radial(d, c, [OUTER + 2.0, OUTER + 3.0], mid, arc, rgb, [outer; 2]);
            }
            radial(d, c, [INNER, OUTER], mid, arc, rgb, [inner, outer]);
            radial(d, c, [INNER - 3.0, INNER - 2.0], mid, arc, rgb, [0.5; 2]);

            // Блок в этом положении, повёрнутый как в мире перед игроком.
            let (s, k) = mid.to_radians().sin_cos();
            let q = [c[0] + s * 80.0, c[1] - k * 80.0];
            if let Some(state) = h.block_state_id(&m.state_of(i)) {
                let kinetic = h.block_states().block_entity_type(state);
                let entity = kinetic.filter(|t| t.starts_with("create:")).and_then(|t| {
                    let fields = mod_api::item::containers::ModBlockEntityFields { nbt: Default::default(), items: vec![], data: vec![] };
                    Some(mod_api::SceneBlockEntity::new(mod_api::Identifier::parse(&t).ok()?, fields))
                });
                let view = mod_api::SceneView::new([0.5; 3], yaw + 180.0, pitch, 24.0);
                let rect = [q[0] - 26.0, q[1] - 26.0, q[0] + 26.0, q[1] + 26.0];
                let scene = |entity| mod_api::Scene::new(vec![mod_api::SceneBlock::new([0; 3], state, entity)]);
                if d.draw_scene(rect, &scene(entity), view).is_err() {
                    let _ = d.draw_scene(rect, &scene(None), view);
                }
            }
            if hot {
                let p = &m.props[m.prop];
                let v = &p.values[i];
                // `AttachFace` в Java печатается именем константы.
                let t = if p.name == "target" { v.to_uppercase() } else { v.clone() };
                centered(d, &t, q[0], q[1] + 15.0);
            }

            // Черта между секторами (`angledGradient`).
            let (s, k) = (mid + arc / 2.0).to_radians().sin_cos();
            let mut ray = |from: f32, to: f32| {
                for j in 0..8 {
                    let t = |v: f32| from + (to - from) * v / 8.0;
                    let (r0, r1) = (t(j as f32), t(j as f32 + 1.0));
                    let at = |r: f32, o: f32| [c[0] + s * r + k * o, c[1] - k * r + s * o];
                    let a = 0.5 - 0.35 * (j as f32 + 0.5) / 8.0;
                    d.quad([at(r0, -0.25), at(r1, -0.25), at(r1, 0.25), at(r0, 0.25)], argb([1.0; 3], a));
                }
            };
            ray(INNER + 20.0, INNER + 20.0 + (OUTER - INNER - 10.0));
            ray(INNER + 20.0, INNER + 20.0 - 25.0);
        }
    }

    streak(d, c, 1.0);
    streak(d, c, -1.0);
    // `PonderGuiTextures.ICON_SCROLL`, `AllIcons.I_PRIORITY_HIGH` / `I_PRIORITY_LOW`.
    let hint = |d: &mut dyn DrawContext, y: f32, icon: f32, text_y: f32, t: &str| {
        d.sprite("ponder:gui/widgets", [16.0, 64.0, 16.0, 16.0], [c[0] - 14.0, c[1] + y, 16.0, 16.0], None);
        d.sprite("create:gui/icons", [icon, 0.0, 16.0, 16.0], [c[0] - 1.0, c[1] + y, 16.0, 16.0], None);
        centered(d, t, c[0], c[1] + text_y);
    };
    if m.prop > 0 {
        hint(d, -46.0, 96.0, -30.0, m.props[m.prop - 1].label);
    }
    if m.prop + 1 < m.props.len() {
        hint(d, 30.0, 80.0, 22.0, m.props[m.prop + 1].label);
    }
    // Подписи в Create не переводятся.
    centered(d, "Currently", c[0], c[1] - 13.0);
    centered(d, "Changing:", c[0], c[1] - 3.0);
    centered(d, m.props[m.prop].label, c[0], c[1] + 7.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sectors_start_at_the_top_and_go_clockwise() {
        assert_eq!(sector(0.0, -80.0, 4), Some(0));
        assert_eq!(sector(80.0, 0.0, 4), Some(1));
        assert_eq!(sector(0.0, 80.0, 4), Some(2));
        assert_eq!(sector(-80.0, 0.0, 4), Some(3));
        assert_eq!(sector(-1.0, -80.0, 6), Some(0));
        assert_eq!(sector(10.0, 10.0, 4), None);
    }

    #[test]
    fn only_original_rotation_properties_open_the_menu() {
        let v = |s: &[&str]| s.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(label("axis", &v(&["x", "y", "z"])), Some("Axis"));
        assert_eq!(label("facing", &v(&["north", "south", "west", "east"])), Some("Facing"));
        assert_eq!(label("facing", &v(&["up", "down"])), None);
        assert_eq!(label("vertical", &v(&["true", "false"])), Some("Vertical"));
        assert_eq!(label("half", &v(&["top", "bottom"])), None);
        assert!(blacklisted("create:large_water_wheel") && !blacklisted("create:water_wheel"));
    }
}
