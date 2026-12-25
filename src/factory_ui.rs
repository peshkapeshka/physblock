//! Create (MIT) — FactoryPanelRenderer, FactoryPanelConnection.getPath / calculatePathDiff,
//! FactoryPanelConnectionHandler, FactoryPanelScreen, FactoryPanelEffectPacket.handle,
//! FilteringRenderer (предмет и подпись количества панели), ValueBox.ItemValueBox,
//! LogisticallyLinkedClientHandler.tickPanel.
//!
//! Клиент фабричного контроллера: панели, лампочки и стрелки связей рисует блок-сущность;
//! подключение панелей (`FactoryPanelConnectionHandler`) и окно настройки
//! (`FactoryPanelScreen`) живут здесь. Сообщения серверу — `UI_GAUGE` (см. `Op`).

use super::*;
use crate::createui::{MOD_ID, UI_GAUGE, UiMsg};
use crate::factory::{self, Conn, Gauge, PPos, Panel, SLOTS};
use crate::{kinetics, transport};
use mod_api::{BlockEntityDrawContext, ClientHost, DrawContext, ItemStack, Text, text::TextStyle};
use std::collections::HashMap;

/// Действия `UI_GAUGE` (поле `a`).
pub(crate) const OP_SHORT: i32 = 0;
pub(crate) const OP_AMOUNT: i32 = 1;
pub(crate) const OP_CONNECT: i32 = 2;
pub(crate) const OP_CONFIG: i32 = 3;
pub(crate) const OP_STATUS: i32 = 4;
/// Разделитель полей в `state`.
pub(crate) const SEP: char = '\u{1f}';

const HEADER_RGB: &str = "#5391E1";

// ───────────────────────── состояние клиента ─────────────────────────

#[derive(Default)]
struct Client {
    tick: u64,
    /// Лампочка панели (`bulb`, `LerpedFloat` с погоней 0.175 EXP): прошлое, текущее, цель,
    /// тик, когда панель рисовали.
    glow: HashMap<(IVec3, usize), (f32, f32, f32, u64)>,
    /// `FactoryPanelConnection.success`: (куда, откуда).
    success: HashMap<(PPos, PPos), bool>,
    /// Подключение или перенос (`connectingFrom`, `relocating`).
    connecting: Option<(PPos, bool)>,
    /// Цель переноса (`validRelocationTarget`) и её рамка.
    relocate_to: Option<(PPos, DVec3, DVec3)>,
    /// Контроллер под прицелом (подписи количества): клетка.
    aimed: Option<IVec3>,
    /// Панели в мире, нарисованные недавно: частота и рамка (подсветка сети).
    panels: HashMap<PPos, (u128, DVec3, DVec3, u64)>,
    screen: Option<Screen>,
    /// Открыть окно настройки этой панели.
    open: Option<PPos>,
    /// Закрыть экран в тике.
    close: bool,
    out: Vec<UiMsg>,
}

static CLIENT: Mutex<Option<Client>> = Mutex::new(None);

fn client<R>(f: impl FnOnce(&mut Client) -> R) -> R {
    let mut g = CLIENT.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Client::default))
}

pub(crate) fn clear() {
    *CLIENT.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn msg(op: i32, pos: IVec3, slot: usize) -> UiMsg {
    let mut m = UiMsg::at(UI_GAUGE, pos);
    m.a = op;
    m.b = slot as i32;
    m
}

/// Сообщение на панели действий (через сервер; цвет: 0 — нет, 1 — красный, 2 — зелёный).
fn status(at: IVec3, key: &str, args: &[String], color: i32) {
    let mut m = msg(OP_STATUS, at, 0);
    m.value = color;
    let mut s = key.to_owned();
    for a in args {
        s.push(SEP);
        s.push_str(a);
    }
    m.state = s;
    client(|c| c.out.push(m));
}

fn play(host: &dyn ClientHost, sound: &str, volume: f32, pitch: f32) {
    let Some(at) = host.local_player().and_then(|p| p.entity().position(host)) else { return };
    let s = mod_api::SoundPlay::at(sound, mod_api::SoundSource::Blocks, at).with_volume(volume).with_pitch(pitch);
    let _ = host.play_local_sound(&s, 0);
}

fn level(host: &dyn ClientHost) -> Option<LevelRef> {
    host.local_player().and_then(|p| p.entity().level(host))
}

fn panel(host: &dyn ClientHost, at: PPos) -> Option<Panel> {
    factory::panel_at(host, level(host)?, at)
}

/// Эффект сервера (`FactoryPanelEffectPacket.handle`).
pub(crate) fn on_effect(e: factory::GaugeEffect) {
    let from = PPos { pos: IVec3::new(e.fx, e.fy, e.fz), slot: e.fslot.clamp(0, 3) as usize };
    let to = PPos { pos: IVec3::new(e.tx, e.ty, e.tz), slot: e.tslot.clamp(0, 3) as usize };
    client(|c| {
        let g = c.glow.entry((to.pos, to.slot)).or_insert((0.0, 0.0, 0.0, c.tick));
        g.1 = 1.0;
        c.success.insert((to, from), e.success);
    });
}

// ───────────────────────── тик клиента ─────────────────────────

pub(crate) fn tick(host: &mut dyn ClientHost) {
    let now = client(|c| {
        c.tick += 1;
        let t = c.tick;
        for g in c.glow.values_mut() {
            g.0 = g.1;
            // `Chaser.EXP`.
            g.1 += (g.2 - g.1) * 0.175;
        }
        c.glow.retain(|_, g| t <= g.3 + 40);
        c.panels.retain(|_, p| t <= p.3 + 20);
        t
    });
    connection_tick(host, now);
    // Окно: открыть, закрыть, обновить.
    if let Some(at) = client(|c| c.open.take())
        && let Some(s) = Screen::new(host, at)
        && host.mod_screen_open(MOD_ID)
    {
        client(|c| c.screen = Some(s));
    }
    let open = client(|c| c.screen.as_ref().map(|s| s.at));
    if let Some(at) = open {
        if host.mod_screen() != Some(MOD_ID) || panel(&*host, at).is_none() {
            closing(&*host);
        } else {
            let p = panel(&*host, at);
            client(|c| {
                if let (Some(s), Some(p)) = (c.screen.as_mut(), p) {
                    s.refresh(&p);
                }
            });
            // `tick`: число входов поменялось — заново.
            let renew = client(|c| c.screen.as_ref().is_some_and(|s| s.stale));
            if renew && let Some(mut s) = Screen::new(&*host, at) {
                client(|c| {
                    if let Some(old) = c.screen.take() {
                        s.address = old.address;
                        s.promise = old.promise;
                        s.output = old.output;
                    }
                    c.screen = Some(s);
                });
            }
        }
    }
    if client(|c| std::mem::take(&mut c.close)) && host.mod_screen() == Some(MOD_ID) && client(|c| c.screen.is_none()) {
        host.mod_screen_close(MOD_ID);
    }
    let out = client(|c| std::mem::take(&mut c.out));
    if let Some(tok) = crate::createui::TO_SERVER_UI.get() {
        for m in &out {
            let _ = tok.send(host, m);
        }
    }
}

/// `FactoryPanelConnectionHandler.clientTick`.
fn connection_tick(host: &dyn ClientHost, now: u64) {
    let Some((from, relocating)) = client(|c| c.connecting) else { return };
    let me = host.local_player().and_then(|p| p.entity().position(host)).map(DVec3::from_array).unwrap_or(DVec3::ZERO);
    let block = IVec3::new(me.x.floor() as i32, me.y.floor() as i32, me.z.floor() as i32);
    if (from.pos - block).as_dvec3().length() >= 16.0 || panel(host, from).is_none() {
        client(|c| {
            c.connecting = None;
            c.relocate_to = None;
        });
        status(from.pos, "", &[], 0);
        return;
    }
    if now % 40 == 1 {
        status(from.pos, if relocating { "factory_panel.click_to_relocate" } else { "factory_panel.click_second_panel" }, &[], 0);
    }
    if !relocating {
        return;
    }
    client(|c| c.relocate_to = None);
    let Some(level) = level(host) else { return };
    let Some(mod_api::CrosshairTarget::Block { hit, .. }) = host.crosshair_target() else { return };
    let state = transport::state_at(host, level, from.pos);
    let off = DVec3::from_array(hit.point) + IVec3::from_array(hit.face).as_dvec3() / 32.0;
    let pos = IVec3::new(off.x.floor() as i32, off.y.floor() as i32, off.z.floor() as i32);
    let slot = factory::targeted_slot(pos, &state, off);
    let diff = pos - from.pos;
    let facing = factory::connected(&state);
    if diff.dot(facing.abs()) != 0 {
        return;
    }
    // `canSurvive`: опора — полная грань.
    let support = transport::state_at(host, level, pos - facing);
    if kinetics::block_of(&support) == crate::packager::PACKAGER {
        return;
    }
    if crate::createui::replaceable(kinetics::block_of(&support)) {
        return;
    }
    let (lo, hi) = bb(&state, PPos { pos, slot });
    client(|c| c.relocate_to = Some((PPos { pos, slot }, lo, hi)));
}

/// `FactoryPanelConnectionHandler.getBB`.
fn bb(state: &str, at: PPos) -> (DVec3, DVec3) {
    let c = at.pos.as_dvec3() + factory::slot_center(state, at.slot);
    let p = factory::plane(factory::connected(state)) * (3.0 / 16.0);
    (c - p, c + p)
}

/// Короткий клик по окошку панели (`FactoryPanelBehaviour.onShortInteract`, клиентская часть).
/// true — клик обработан здесь (серверу ничего не уходит).
pub(crate) fn short_click(host: &dyn ClientHost, pos: IVec3, slot: usize) -> bool {
    let at = PPos { pos, slot };
    let Some(p) = panel(host, at) else { return true };
    let held = host
        .local_player()
        .and_then(|pl| mod_api::LivingRef::new(pl.entity()).hand_item(host, mod_api::Hand::Main))
        .filter(|s| s.count() > 0)
        .map(|s| s.item().id(host).to_string())
        .unwrap_or_default();
    if p.targeting.len() + p.links.len() > 0 && held == "create:wrench" {
        return false;
    }
    if panel_clicked(host, at) {
        return true;
    }
    if p.filter.is_none() || crate::stocklink::is_linked_item(&held) {
        return false;
    }
    client(|c| c.open = Some(at));
    true
}

/// `FactoryPanelConnectionHandler.panelClicked`.
fn panel_clicked(host: &dyn ClientHost, to: PPos) -> bool {
    let Some((from, _)) = client(|c| c.connecting) else { return false };
    let at = panel(host, from);
    let clear = || {
        client(|c| {
            c.connecting = None;
            c.relocate_to = None;
        })
    };
    if to == from || at.is_none() {
        status(to.pos, "", &[], 0);
        clear();
        return true;
    }
    let at = at.unwrap();
    let Some(level) = level(host) else { return true };
    let me = panel(host, to);
    if let Some(issue) = issues(host, level, from, &at, to, me.as_ref()) {
        status(to.pos, issue, &[], 1);
        clear();
        play(host, "create:deny", 1.0, 1.0);
        return true;
    }
    let name = |p: Option<&Panel>| p.and_then(|p| p.filter.as_ref()).map(|f| host.hover_name(f)).unwrap_or_default();
    // `FactoryPanelConnectionPacket(panel, connectingFrom)`: в сообщении — получатель, в
    // `state` — источник.
    let mut m = msg(OP_CONNECT, from.pos, from.slot);
    m.state = format!("{} {} {} {} 0", to.pos.x, to.pos.y, to.pos.z, to.slot);
    client(|c| c.out.push(m));
    status(to.pos, "factory_panel.panels_connected", &[name(me.as_ref()), name(Some(&at))], 2);
    clear();
    play(host, "minecraft:block.amethyst_block.place", 0.5, 0.5);
    true
}

/// `checkForIssues(FactoryPanelBehaviour, FactoryPanelBehaviour)`.
fn issues(host: &dyn ClientHost, level: LevelRef, from: PPos, from_panel: &Panel, to: PPos, to_panel: Option<&Panel>) -> Option<&'static str> {
    if from_panel.targeted_by.iter().any(|c| c.from == to) {
        return Some("factory_panel.already_connected");
    }
    if from_panel.targeted_by.len() >= 9 {
        return Some("factory_panel.cannot_add_more_inputs");
    }
    let strip = |s: String| {
        let mut s = crate::plotsrv::with_prop(&s, "waterlogged", "false");
        s = crate::plotsrv::with_prop(&s, "powered", "false");
        for (n, _, _) in SLOTS {
            s = crate::plotsrv::with_prop(&s, n, "false");
        }
        s
    };
    let s1 = transport::state_at(host, level, to.pos);
    let s2 = transport::state_at(host, level, from.pos);
    let diff = to.pos - from.pos;
    if strip(s1.clone()) != strip(s2) {
        return Some("factory_panel.same_orientation");
    }
    if diff.dot(factory::connected(&s1).abs()) != 0 {
        return Some("factory_panel.same_surface");
    }
    if diff.as_dvec3().length() >= 16.0 {
        return Some("factory_panel.too_far_apart");
    }
    if factory::gauge_at(host, level, to.pos).is_some_and(|g| g.restocker) {
        return Some("factory_panel.input_in_restock_mode");
    }
    if to_panel.is_none_or(|p| p.filter.is_none()) || from_panel.filter.is_none() {
        return Some("factory_panel.no_item");
    }
    None
}

/// `FactoryPanelConnectionHandler.onRightClick`: Some(swing) — клик забран.
pub(crate) fn right_click(host: &dyn ClientHost) -> Option<bool> {
    let (from, relocating) = client(|c| c.connecting)?;
    let sneaking = host.local_player().and_then(|p| p.entity().is_shift_key_down(host)).unwrap_or(false);
    let clear = || {
        client(|c| {
            c.connecting = None;
            c.relocate_to = None;
        })
    };
    if relocating {
        let target = client(|c| c.relocate_to.map(|t| t.0)).filter(|_| !sneaking);
        if let Some(t) = target {
            let mut m = msg(OP_CONNECT, from.pos, from.slot);
            m.state = format!("{} {} {} {} 1", t.pos.x, t.pos.y, t.pos.z, t.slot);
            client(|c| c.out.push(m));
        } else {
            status(from.pos, "factory_panel.relocation_aborted", &[], 0);
        }
        clear();
        return Some(true);
    }
    let level = level(host)?;
    let mut missed = false;
    if let Some(mod_api::CrosshairTarget::Block { pos, .. }) = host.crosshair_target() {
        let pos = IVec3::new(pos.x, pos.y, pos.z);
        let s = transport::state_at(host, level, pos);
        // Редстоун-связь или передатчик информации (`FactoryPanelSupportBehaviour`).
        if matches!(kinetics::block_of(&s), crate::redlink::LINK | crate::displaylink::LINK) {
            let from_state = transport::state_at(host, level, from.pos);
            let at = panel(host, from);
            let issue = match at {
                None => Some("factory_panel.connection_aborted"),
                Some(_) => {
                    let dir = factory::connected(&from_state);
                    let f = kinetics::prop(&s, "facing").and_then(crate::plotsrv::direction_named).unwrap_or(dir);
                    let diff = pos - from.pos;
                    if f != dir {
                        Some("factory_panel.same_orientation")
                    } else if diff.dot(dir.abs()) != 0 {
                        Some("factory_panel.same_surface")
                    } else if diff.as_dvec3().length() >= 16.0 {
                        Some("factory_panel.too_far_apart")
                    } else {
                        None
                    }
                }
            };
            if let Some(issue) = issue {
                status(from.pos, issue, &[], 1);
                clear();
                play(host, "create:deny", 1.0, 1.0);
                return Some(true);
            }
            // Ближайшая к панели ячейка связи.
            let mut best = (f64::INFINITY, 0);
            for slot in 0..4 {
                let c = Conn { from: PPos { pos, slot }, amount: 1, bend: -1 };
                let d = path_diff(&from_state, from, &c).length_squared();
                if best.0 < d {
                    continue;
                }
                best = (d, slot);
            }
            let mut m = msg(OP_CONNECT, from.pos, from.slot);
            m.state = format!("{} {} {} {} 0", pos.x, pos.y, pos.z, best.1);
            client(|c| c.out.push(m));
            let name = host.translate(&format!("block.create.{}", kinetics::block_of(&s).trim_start_matches("create:"))).unwrap_or_default();
            status(from.pos, "factory_panel.link_connected", &[name], 2);
            clear();
            play(host, "minecraft:block.amethyst_block.place", 0.5, 0.5);
            return Some(true);
        }
        if kinetics::block_of(&s) != factory::GAUGE {
            missed = true;
        }
    }
    if !sneaking && !missed {
        return None;
    }
    clear();
    status(from.pos, "factory_panel.connection_aborted", &[], 0);
    Some(true)
}

/// Рамки подключения, переноса и сети предмета в руке.
pub(crate) fn draw_world(host: &dyn ClientHost, out: &mut Vec<mod_api::WorldLine>) {
    let (connecting, target, tick, panels) = client(|c| (c.connecting, c.relocate_to, c.tick, c.panels.clone()));
    let line = |a: DVec3, b: DVec3, color: u32, w: f32| mod_api::WorldLine::new(a.to_array(), b.to_array(), color, w, mod_api::WorldDepth::Tested);
    let mut boxed = |lo: DVec3, hi: DVec3, color: u32, w: f32| {
        for (a, b) in crate::chainconv::box_edges(lo, hi) {
            out.push(line(a, b, color, w));
        }
    };
    if let Some((from, _)) = connecting
        && let Some(level) = level(host)
    {
        let state = transport::state_at(host, level, from.pos);
        let (lo, hi) = bb(&state, from);
        boxed(lo, hi, 0xFF000000 | if tick % 16 > 8 { 0x38b764 } else { 0xa7f070 }, 2.0);
        if let Some((_, lo, hi)) = target {
            boxed(lo, hi, 0xFF_eeeeee, 2.0);
        }
    }
    // `LogisticallyLinkedClientHandler.tickPanel`.
    if let Some(freq) = crate::stocklink::held_network(host) {
        let me = host.local_player().and_then(|p| p.entity().position(host)).map(DVec3::from_array).unwrap_or(DVec3::ZERO);
        for (at, (f, lo, hi, _)) in panels {
            if f != freq || (at.pos.as_dvec3() + 0.5).distance(me) >= 64.0 {
                continue;
            }
            let k = 1.5 / 128.0;
            let p = (hi - lo).signum().abs() * k;
            boxed(lo + p, hi - p, 0xFF000000 | if tick % 16 < 8 { 0x708DAD } else { 0x90ADCD }, 1.5);
        }
    }
}

/// Прицел на контроллере (подписи количества у всех его панелей).
pub(crate) fn set_aimed(pos: Option<IVec3>) {
    client(|c| c.aimed = pos);
}

// ───────────────────────── путь стрелки ─────────────────────────

/// `FactoryPanelConnection.calculatePathDiff`.
fn path_diff(state: &str, to: PPos, c: &Conn) -> DVec3 {
    let (xr, yr) = (factory::x_rot(state), factory::y_rot(state));
    let sdx = SLOTS[to.slot].1 - SLOTS[c.from.slot].1;
    let sdy = SLOTS[to.slot].2 - SLOTS[c.from.slot].2;
    let mut d = (to.pos - c.from.pos).as_dvec3();
    d = factory::rotate(d, -yr, 1);
    d = factory::rotate(d, -xr - 90.0, 0);
    d = factory::rotate(d, -180.0, 1);
    d += DVec3::new(sdx as f64 * 0.5, 0.0, sdy as f64 * 0.5);
    DVec3::new(d.x, 0.0, d.z)
}

const SOUTH: IVec3 = IVec3::new(0, 0, 1);
const NORTH: IVec3 = IVec3::new(0, 0, -1);
const WEST: IVec3 = IVec3::new(-1, 0, 0);
const EAST: IVec3 = IVec3::new(1, 0, 0);

fn manhattan(v: IVec3) -> i32 {
    v.x.abs() + v.y.abs() + v.z.abs()
}

/// Точка занята блоком (`level.noCollision(new AABB(v, v).inflate(1 / 128f))`).
fn blocked(host: &dyn ClientHost, v: DVec3) -> bool {
    let k = 1.0 / 128.0;
    let lo = (v - k).floor();
    let hi = (v + k).floor();
    for x in lo.x as i32..=hi.x as i32 {
        for y in lo.y as i32..=hi.y as i32 {
            for z in lo.z as i32..=hi.z as i32 {
                let cell = DVec3::new(x as f64, y as f64, z as f64);
                let boxes = match crate::ponder::show::boxes(host, [x, y, z]) {
                    Some(b) => b,
                    None => host.block_collision([x, y, z]),
                };
                for b in boxes {
                    let (bl, bh) = (cell + DVec3::new(b[0], b[1], b[2]), cell + DVec3::new(b[3], b[4], b[5]));
                    if v.x + k > bl.x && v.x - k < bh.x && v.y + k > bl.y && v.y - k < bh.y && v.z + k > bl.z && v.z - k < bh.z {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// `FactoryPanelConnection.getPath`: направления по полу панели от `to` к источнику.
fn path(host: &dyn ClientHost, state: &str, to: PPos, c: &Conn) -> Vec<IVec3> {
    let find = c.bend == -1;
    let diff = path_diff(state, to, c);
    let start = to.pos.as_dvec3() + factory::slot_center(state, to.slot);
    let (xr, yr) = (factory::x_rot(state), factory::y_rot(state));
    let mut out = Vec::new();
    'modes: for mode in 0..=4 {
        out.clear();
        if !find && mode != c.bend {
            continue;
        }
        let desperate = mode == 4;
        let mut first = IVec3::ZERO;
        let d2 = diff * 2.0 + 0.1;
        let mut last = IVec3::new(d2.x.floor() as i32, 0, d2.z.floor() as i32);
        if mode > 1 {
            let flip_x = (diff.x > 0.0) ^ (mode % 2 == 1);
            let flip_z = (diff.z > 0.0) ^ (mode % 2 == 0);
            let ceil = |a: i32| -((-a).div_euclid(2));
            let floor = |a: i32| a.div_euclid(2);
            let (cx, cz, fx, fz) = (ceil(last.x), ceil(last.z), floor(last.x), floor(last.z));
            first = IVec3::new(if flip_x { fx } else { cx }, 0, if flip_z { fz } else { cz });
            last = IVec3::new(if !flip_x { fx } else { cx }, 0, if !flip_z { fz } else { cz });
        }
        let mut last_dir: Option<IVec3> = None;
        let mut cur: Option<IVec3> = None;
        for mut t in [first, last] {
            let far_z = t.z.abs() > t.x.abs();
            let z_pref = if desperate { far_z } else { mode % 2 == 1 };
            let order = if z_pref { [SOUTH, NORTH, WEST, EAST] } else { [WEST, EAST, SOUTH, NORTH] };
            for _ in 0..100 {
                if t == IVec3::ZERO {
                    break;
                }
                for d in order {
                    if last_dir.is_some_and(|l| d == -l) {
                        continue;
                    }
                    if cur.is_none_or(|cd| manhattan(t + d) < manhattan(t + cd)) {
                        cur = Some(d);
                    }
                }
                let d = cur.unwrap_or(SOUTH);
                last_dir = Some(d);
                t += d;
                out.push(d);
            }
        }
        if find && !desperate {
            let mut travelled = IVec3::ZERO;
            for d in out.iter().take(out.len().saturating_sub(1)) {
                travelled += *d;
                let mut off = travelled.as_dvec3() * 0.5;
                off = factory::rotate(off, 180.0, 1);
                off = factory::rotate(off, xr + 90.0, 0);
                off = factory::rotate(off, yr, 1);
                if blocked(host, start + off) {
                    continue 'modes;
                }
            }
        }
        break;
    }
    out
}

// ───────────────────────── отрисовка ─────────────────────────

fn glow_of(pos: IVec3, slot: usize, target: f32, partial: f32) -> f32 {
    client(|c| {
        let t = c.tick;
        let g = c.glow.entry((pos, slot)).or_insert((target, target, target, t));
        g.2 = target;
        g.3 = t;
        g.0 + (g.1 - g.0) * partial
    })
}

/// Повороты панели (`FactoryPanelModel.addPanel`, `FactoryPanelRenderer`).
fn panel_pose(draw: &mut dyn BlockEntityDrawContext, state: &str) {
    draw.rotate_about([0.0, 1.0, 0.0], factory::y_rot(state) as f32, [0.5; 3]);
    draw.rotate_about([1.0, 0.0, 0.0], factory::x_rot(state) as f32 + 90.0, [0.5; 3]);
    draw.rotate_about([0.0, 1.0, 0.0], 180.0, [0.5; 3]);
}

fn model(draw: &mut dyn BlockEntityDrawContext, name: &str) {
    if let Some(m) = crate::create::model_ref(name) {
        let _ = crate::create::terrain(draw, m, mod_api::TerrainModelOptions::default());
    }
}

/// Отрезок стрелки (`connections/{arrow,line,dotted}_<направление>`): плоский квадрат на
/// высоте 0.15 пикселя, верхняя грань повёрнута на 180°.
fn segment(draw: &mut dyn BlockEntityDrawContext, dir: IVec3, kind: u8, animated: bool, color: u32) {
    let px = 1.0 / 16.0;
    let (x0, x1, z0, z1) = match (dir.x, dir.z) {
        (0, 1) => (-2.0, 2.0, 0.0, 8.0),
        (0, -1) => (-2.0, 2.0, -8.0, 0.0),
        (1, 0) => (0.0, 8.0, -2.0, 2.0),
        _ => (-8.0, 0.0, -2.0, 2.0),
    };
    let uv = match (kind, dir.x, dir.z) {
        (0, 0, -1) => [12.0, 0.0, 16.0, 8.0],
        (0, 0, 1) => [8.0, 0.0, 12.0, 8.0],
        (0, 1, 0) => [8.0, 8.0, 16.0, 12.0],
        (0, _, _) => [8.0, 12.0, 16.0, 16.0],
        (_, 0, -1) => [4.0, 0.0, 8.0, 8.0],
        (_, 0, 1) => [0.0, 0.0, 4.0, 8.0],
        (_, 1, 0) => [0.0, 8.0, 8.0, 12.0],
        _ => [0.0, 12.0, 8.0, 16.0],
    };
    let sprite = match (kind, animated) {
        (2, _) => "create:block/factory_panel_dotted_connections",
        (_, true) => "create:block/factory_panel_connections_animated",
        _ => "create:block/factory_panel_connections",
    };
    let y = 0.15 * px;
    let (x0, x1, z0, z1) = (x0 * px, x1 * px, z0 * px, z1 * px);
    let corners = [[x1, y, z1], [x1, y, z0], [x0, y, z0], [x0, y, z1]];
    draw.quad(sprite, corners, uv, color);
}

/// `Color.mixColors`.
fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| {
        let (x, y) = (((a >> s) & 0xFF) as f32, ((b >> s) & 0xFF) as f32);
        ((x + (y - x) * t).round().clamp(0.0, 255.0) as u32) << s
    };
    ch(16) | ch(8) | ch(0)
}

fn styled(s: impl Into<String>, color: Option<&str>) -> Text {
    let mut st = TextStyle::default();
    st.color = color.map(str::to_owned);
    Text::literal(s).with_style(st)
}

/// `getCountLabelForValueBox`.
fn count_label(host: &dyn ClientHost, p: &Panel) -> Option<Text> {
    let f = p.filter.as_ref()?;
    if p.waiting {
        return Some(Text::literal("?"));
    }
    let inf = p.last_level >= crate::summary::INF;
    let max = crate::filters::max_stack(host, f) as i32;
    let in_storage = p.last_level / if p.up_to { 1 } else { max };
    let stacks = if p.up_to { "" } else { "\u{25A4}" };
    if p.count == 0 {
        return Some(styled(if inf { "  \u{221e}".to_owned() } else { format!("{in_storage}{stacks}") }, Some("#F1EFE8")));
    }
    let color = if p.satisfied {
        "#D7FFA8"
    } else if p.promised_satisfied {
        "#FFCD75"
    } else {
        "#FFBFA8"
    };
    Some(
        styled(if inf { "  \u{221e}".to_owned() } else { format!("   {in_storage}{stacks}") }, Some(color))
            .append(Text::literal(if p.last_promised == 0 { "" } else { "\u{23F6}" }))
            .append(styled("/", Some("white")))
            .append(styled(format!("{}{stacks}  ", p.count), Some("#F1EFE8"))),
    )
}

/// Блок-сущность: панели, лампочки, стрелки, предметы фильтров и подписи.
pub(crate) fn render(host: &dyn ClientHost, draw: &mut dyn BlockEntityDrawContext, pos: IVec3, state: &str, g: &Gauge) {
    if kinetics::block_of(state) != factory::GAUGE {
        return;
    }
    let partial = draw.partial();
    let light = draw.light();
    let lvl = level(host);
    let aimed = client(|c| c.aimed) == Some(pos);
    let sneaking = host.local_player().and_then(|p| p.entity().is_shift_key_down(host)).unwrap_or(false);
    let tick = client(|c| c.tick);
    for slot in 0..4 {
        let Some(p) = &g.panels[slot] else { continue };
        let (sx, sy) = (SLOTS[slot].1 as f32 * 0.5, SLOTS[slot].2 as f32 * 0.5);
        let me = PPos { pos, slot };
        let (lo, hi) = bb(state, me);
        if crate::ponder::show::frame().is_none() {
            client(|c| c.panels.insert(me, (p.freq, lo, hi, tick)));
        }
        // Панель (`FactoryPanelModel`).
        let name = match (p.count == 0, g.restocker) {
            (true, false) => factory::PANEL,
            (true, true) => factory::PANEL_RESTOCKER,
            (false, false) => factory::PANEL_BULB,
            (false, true) => factory::PANEL_RESTOCKER_BULB,
        };
        draw.push();
        panel_pose(draw, state);
        draw.translate([sx, 0.0, sy]);
        model(draw, name);
        draw.pop();
        let glow = glow_of(pos, slot, if p.redstone || p.satisfied { 1.0 } else { 0.0 }, partial);
        // Лампочка (`renderBulb`): ярче 0.125 — светится.
        if p.count > 0 {
            let red = p.redstone || p.missing_address(g.restocker);
            draw.push();
            panel_pose(draw, state);
            draw.translate([sx, 0.0, sy]);
            if glow > 0.125 {
                draw.set_light(0x00F0_00F0);
            }
            model(draw, if red { factory::RED_LIGHT } else { factory::LIGHT });
            draw.set_light(light);
            draw.pop();
        }
        // Стрелки (`renderPath`).
        let links = p.links.iter().map(|c| (c, true));
        for (c, is_link) in p.targeted_by.iter().map(|c| (c, false)).chain(links) {
            let link_state = lvl.map(|l| transport::state_at(host, l, c.from.pos)).unwrap_or_default();
            let redstone = is_link && kinetics::block_of(&link_state) == crate::redlink::LINK;
            let display = is_link && kinetics::block_of(&link_state) == crate::displaylink::LINK;
            let reversed = display || redstone && kinetics::prop(&link_state, "receiver") != Some("true");
            let success = client(|cl| cl.success.get(&(me, c.from)).copied().unwrap_or(true));
            let (mut color, mut y_off): (u32, f32);
            if display {
                // `displayLinkMode`: зелёные точки.
                color = 0x3C9852;
                y_off = 0.0;
            } else if redstone {
                color = if reversed {
                    if p.count == 0 {
                        0x888898
                    } else if p.satisfied {
                        0xEF0000
                    } else {
                        0x580101
                    }
                } else if p.redstone {
                    0xEF0000
                } else {
                    0x580101
                };
                y_off = 0.5;
            } else {
                color = p.ingredient_color(g.restocker);
                y_off = 1.0 + if p.promised_satisfied { 1.0 } else if p.satisfied { 0.0 } else { 2.0 };
                if !p.redstone && !p.waiting && glow > 0.0 && !p.satisfied {
                    let t = 1.0 - (1.0 - glow) * (1.0 - glow);
                    color = mix(color, if success { 0xEAF2EC } else { 0xE5654B }, t);
                    if !p.satisfied && !p.promised_satisfied {
                        y_off += if success { 1.0 } else { 2.0 } * t;
                    }
                }
            }
            let animated = !redstone && !display && !p.missing_address(g.restocker) && !p.waiting && !p.satisfied && !p.redstone;
            let dirs = path(host, state, me, c);
            let (mut cx, mut cz) = (0.0f32, 0.0f32);
            let n = dirs.len();
            for (i, d) in dirs.iter().enumerate() {
                if !reversed {
                    cx += d.x as f32 * 0.5;
                    cz += d.z as f32 * 0.5;
                }
                let arrow = if reversed { i == n - 1 } else { i == 0 };
                let kind = if display { 2 } else if arrow { 0 } else { 1 };
                let model_dir = if reversed { *d } else { -*d };
                // `get2DDataValue`: юг 0, запад 1, север 2, восток 3.
                let d2 = match (d.x, d.z) {
                    (0, 1) => 0,
                    (-1, 0) => 1,
                    (0, -1) => 2,
                    _ => 3,
                };
                draw.push();
                panel_pose(draw, state);
                draw.translate([sx + 0.25, 0.0, sy + 0.25]);
                draw.translate([cx, (y_off + (d2 % 2) as f32 * 0.125) / 512.0, cz]);
                segment(draw, model_dir, kind, animated, color);
                draw.pop();
                if reversed {
                    cx += d.x as f32 * 0.5;
                    cz += d.z as f32 * 0.5;
                }
            }
        }
        // Предмет фильтра (`FilteringRenderer.renderOnBlockEntity`).
        let center = factory::slot_center(state, slot);
        if let Some(f) = &p.filter {
            let id = f.item().id(host).to_string();
            let block3d = crate::beltinv::item_is_3d(host, &id, f.item());
            draw.push();
            box_pose(draw, state, center);
            let k = if block3d { 1.0 } else { 0.5 } + 1.0 / 64.0;
            draw.scale([k; 3]);
            let z = (if block3d { 0.0 } else { -0.15 }) + transport::custom_z_offset(&id);
            draw.translate([0.0, 0.0, z]);
            draw.item(f, mod_api::ItemDisplayContext::Fixed, None, pos.x ^ pos.z ^ slot as i32);
            draw.pop();
            // Подпись количества (`ValueBox.ItemValueBox.renderContents`).
            if aimed
                && !sneaking
                && let Some(label) = count_label(host, p)
            {
                let w = draw.text_width(&label).unwrap_or(0.0);
                draw.push();
                box_pose(draw, state, center);
                draw.scale([-1.0 / 64.0; 3]);
                draw.translate([17.5, -5.0, 7.0]);
                draw.translate([-w, 0.0, 0.0]);
                draw.translate([-7.0, 10.0, if block3d { 10.25 } else { 0.0 }]);
                draw.scale([1.5; 3]);
                let _ = draw.text(&label, [0.0, 0.0], 0xEDEDED, true, Some(0x333333));
                draw.pop();
            }
        }
    }
}

/// `ValueBoxTransform.transform` панели: середина ячейки, поворот, масштаб 0.5.
fn box_pose(draw: &mut dyn BlockEntityDrawContext, state: &str, center: DVec3) {
    draw.translate([center.x as f32, center.y as f32, center.z as f32]);
    draw.rotate_about([0.0, 1.0, 0.0], factory::y_rot(state) as f32 + 180.0, [0.0; 3]);
    draw.rotate_about([1.0, 0.0, 0.0], -factory::x_rot(state) as f32, [0.0; 3]);
    draw.scale([0.5; 3]);
}

/// Подсказка у прицела (`FilteringRenderer.tick`: подпись, совет, удержание).
pub(crate) fn tip(host: &dyn ClientHost, pos: IVec3, slot: usize) -> Vec<(String, u32)> {
    let tr = |k: &str| host.translate(&format!("create.{k}")).unwrap_or_else(|| k.to_owned());
    let Some(lvl) = level(host) else { return Vec::new() };
    let Some(g) = factory::gauge_at(host, lvl, pos) else { return Vec::new() };
    let Some(p) = &g.panels[slot] else { return Vec::new() };
    // `getLabel`.
    let (label, color) = if !p.targeted_by.is_empty() && p.count == 0 {
        (tr("gui.factory_panel.no_target_amount_set"), 0xFF_FF5555)
    } else if p.missing_address(g.restocker) {
        (tr("gui.factory_panel.address_missing"), 0xFF_FF5555)
    } else if let Some(f) = &p.filter {
        if p.waiting {
            (tr("factory_panel.some_links_unloaded"), 0xFF_FFFFFF)
        } else if p.count == 0 || p.targeted_by.is_empty() {
            (host.hover_name(f), 0xFF_FFFFFF)
        } else if p.redstone {
            (format!("{} {}", host.hover_name(f), tr("factory_panel.redstone_paused")), 0xFF_FFFFFF)
        } else if !p.satisfied {
            (format!("{} {}", host.hover_name(f), tr("factory_panel.in_progress")), 0xFF_FFFFFF)
        } else {
            (host.hover_name(f), 0xFF_FFFFFF)
        }
    } else {
        (tr("factory_panel.new_factory_task"), 0xFF_FFFFFF)
    };
    let mut out = vec![(label, color)];
    out.push((tr(if p.filter.is_none() { "logistics.filter.click_to_set" } else { "factory_panel.click_to_configure" }), 0xFF_A0A0A0));
    if p.filter.is_some() {
        out.push((tr("factory_panel.hold_to_set_amount"), 0xFF_A0A0A0));
    }
    out
}

/// Окошко на клиенте: значение доски (ряд × 100 + число), есть ли фильтр.
pub(crate) fn value(host: &dyn ClientHost, pos: IVec3, slot: usize) -> Option<(i32, bool)> {
    let p = panel(host, PPos { pos, slot })?;
    Some((if p.up_to { 0 } else { 100 } + p.count, p.filter.is_some()))
}

// ───────────────────────── окно настройки ─────────────────────────

/// `availableCraftingRecipe`: раскладка по клеткам (номера входов) и сколько выйдет.
#[derive(Clone)]
struct Grid {
    cells: Vec<Option<usize>>,
    output: i32,
}

/// `searchForCraftingRecipe` и `convertRecipeToPackageOrderContext`.
fn search(host: &dyn ClientHost, output: Option<&ItemStack>, inputs: &[(PPos, Option<ItemStack>, i32)]) -> Option<Grid> {
    let output = output?;
    if inputs.is_empty() {
        return None;
    }
    let items: Vec<Option<&ItemStack>> = inputs.iter().map(|(_, s, _)| s.as_ref()).collect();
    let to_use: std::collections::HashSet<_> = items.iter().flatten().map(|s| s.item()).collect();
    host.recipes_of_type("minecraft:crafting").iter().find_map(|r| {
        // `shouldIgnoreInAutomation`.
        if r.id.ends_with("_manual_only") {
            return None;
        }
        // Дешёвая проверка раньше разбора ингредиентов: результат известен почти всегда.
        if r.results.first().is_some_and(|s| s.item() != output.item()) {
            return None;
        }
        let r = crate::stockcraft::read(host, r).filter(|r| r.result.item() == output.item())?;
        let fits = |i: usize, e: usize| r.ingredients[i].as_ref().zip(items[e]).is_some_and(|(g, s)| g.test(host, s));
        let mut used = std::collections::HashSet::new();
        for i in (0..r.ingredients.len()).filter(|&i| r.ingredients[i].is_some()) {
            let e = (0..items.len()).find(|&e| fits(i, e))?;
            used.insert(items[e]?.item());
        }
        if used.len() < to_use.len() || r.ingredients.len() > 9 {
            return None;
        }
        // Количества входов здесь не важны (`respectAmounts = false`).
        let left: Vec<i32> = inputs.iter().map(|(_, _, n)| if *n > 0 { i32::MAX } else { 0 }).collect();
        let cells = crate::stockcraft::pattern(r.ingredients.len(), &|i| r.ingredients[i].is_none(), &fits, r.shape, &left);
        Some(Grid { cells, output: r.result.count() as i32 })
    })
}

struct Screen {
    grid: Option<Grid>,
    /// `craftingActive`.
    crafting: bool,
    at: PPos,
    restocker: bool,
    address: crate::address::Address,
    /// `promiseExpiration` (−1..30).
    promise: i32,
    /// Вход: откуда, предмет источника, количество.
    inputs: Vec<(PPos, Option<ItemStack>, i32)>,
    output: i32,
    filter: Option<ItemStack>,
    links: bool,
    promised: i32,
    send_reset: bool,
    send_redstone_reset: bool,
    stale: bool,
    origin: [f32; 2],
    down: bool,
}

impl Screen {
    fn new(host: &dyn ClientHost, at: PPos) -> Option<Self> {
        let lvl = level(host)?;
        let g = factory::gauge_at(host, lvl, at.pos)?;
        let p = g.panels[at.slot].clone()?;
        let inputs: Vec<_> = p
            .targeted_by
            .iter()
            .map(|c| {
                let src = if c.from.pos == at.pos { g.panels[c.from.slot].clone() } else { factory::panel_at(host, lvl, c.from) };
                match src {
                    Some(s) => (c.from, s.filter.clone(), c.amount),
                    None => (c.from, None, 0),
                }
            })
            .collect();
        // `getFrogAddress`: адрес лягушачьего порта над пополняемым упаковщиком — первым.
        let frog = factory::restocked_packager(host, lvl, at.pos, &crate::transport::state_at(host, lvl, at.pos), g.restocker)
            .and_then(|q| crate::frogport::client_address(host, lvl, q + IVec3::Y));
        let address = crate::address::Address::suggesting(&p.address, false, frog);
        let grid = search(host, p.filter.as_ref(), &inputs);
        Some(Screen {
            crafting: grid.is_some() && !p.craft.is_empty(),
            grid,
            at,
            restocker: g.restocker,
            address,
            promise: p.promise_interval,
            inputs,
            output: p.output.max(1),
            filter: p.filter.clone(),
            links: !p.links.is_empty(),
            promised: p.last_promised,
            send_reset: false,
            send_redstone_reset: false,
            stale: false,
            origin: [0.0; 2],
            down: false,
        })
    }

    fn refresh(&mut self, p: &Panel) {
        if self.inputs.len() != p.targeted_by.len() {
            self.stale = true;
        }
        self.filter = p.filter.clone();
        self.links = !p.links.is_empty();
        self.promised = p.last_promised;
    }

    /// Раскладка, если включён режим верстака.
    fn arrangement(&self) -> Option<&Grid> {
        self.grid.as_ref().filter(|_| self.crafting)
    }

    fn height(&self) -> f32 {
        (if self.restocker { 40.0 } else { 96.0 }) + 64.0
    }

    /// `sendIt`.
    fn send(&self, remove: Option<PPos>, clear_promises: bool) -> UiMsg {
        let mut m = msg(OP_CONFIG, self.at.pos, self.at.slot);
        let mut parts = vec![self.address.value.clone(), self.output.to_string(), self.promise.to_string()];
        parts.push(remove.map_or("-".into(), |r| format!("{} {} {} {}", r.pos.x, r.pos.y, r.pos.z, r.slot)));
        parts.push(format!("{} {} {}", clear_promises as u8, self.send_reset as u8, self.send_redstone_reset as u8));
        let amount = |i: usize| match (self.arrangement(), &self.inputs[i].1) {
            (Some(g), Some(s)) => g.cells.iter().flatten().filter(|&&e| self.inputs[e].1.as_ref() == Some(s)).count() as i32,
            _ => self.inputs[i].2,
        };
        let inputs: Vec<String> = self.inputs.iter().enumerate().map(|(i, (f, _, _))| format!("{} {} {} {} {}", f.pos.x, f.pos.y, f.pos.z, f.slot, amount(i))).collect();
        parts.push(inputs.join(","));
        // `craftingArrangement`: номера входов по клеткам; предметы сервер берёт с их панелей.
        let cells = self.arrangement().map(|g| g.cells.iter().map(|c| c.map_or("-".into(), |e| e.to_string())).collect::<Vec<_>>());
        parts.push(cells.unwrap_or_default().join(" "));
        m.state = parts.join(&SEP.to_string());
        m
    }
}

/// Сервер: разобрать `OP_CONFIG` (`item` — предмет панели-входа для клетки раскладки).
pub(crate) fn parse_config(s: &str, item: &dyn Fn(PPos) -> Option<ItemStack>) -> Option<factory::Config> {
    let f: Vec<&str> = s.split(SEP).collect();
    if f.len() < 6 {
        return None;
    }
    let ppos = |t: &str| -> Option<(PPos, Vec<i32>)> {
        let v: Vec<i32> = t.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        (v.len() >= 4).then(|| (PPos { pos: IVec3::new(v[0], v[1], v[2]), slot: v[3].clamp(0, 3) as usize }, v[4..].to_vec()))
    };
    let flags: Vec<bool> = f[4].split_whitespace().map(|x| x == "1").collect();
    let inputs: Vec<_> = f[5].split(',').filter_map(ppos).map(|(p, rest)| (p, rest.first().copied().unwrap_or(1).max(1))).collect();
    let cells: Vec<&str> = f.get(6).map(|c| c.split_whitespace().take(9).collect()).unwrap_or_default();
    let craft = cells.iter().map(|c| c.parse::<usize>().ok().and_then(|i| inputs.get(i)).and_then(|(p, _)| item(*p))).collect();
    Some(factory::Config {
        address: crate::address::sanitize(f[0]),
        output: f[1].parse::<i32>().ok()?.max(1),
        promise_interval: f[2].parse::<i32>().ok()?.clamp(-1, 30),
        remove: if f[3] == "-" { None } else { ppos(f[3]).map(|p| p.0) },
        clear_promises: flags.first().copied().unwrap_or(false),
        reset: flags.get(1).copied().unwrap_or(false),
        redstone_reset: flags.get(2).copied().unwrap_or(false),
        inputs,
        craft,
    })
}

fn tr(host: &dyn ClientHost, k: &str) -> String {
    host.translate(&format!("create.{k}")).unwrap_or_else(|| k.to_owned())
}

fn st(s: impl Into<String>, color: Option<&str>, italic: bool) -> Text {
    let mut t = TextStyle::default();
    t.color = color.map(str::to_owned);
    if italic {
        t.italic = Some(true);
    }
    Text::literal(s).with_style(t)
}

fn shift(host: &dyn ClientHost) -> bool {
    host.is_key_down("key.keyboard.left.shift") || host.is_key_down("key.keyboard.right.shift")
}

fn button_sound(host: &dyn ClientHost) {
    let s = mod_api::SoundPlay::ui("minecraft:ui.button.click").with_volume(0.25).with_pitch(1.0);
    let _ = host.play_local_sound(&s, 0);
}

fn over(m: [f32; 2], x: f32, y: f32, w: f32, h: f32) -> bool {
    m[0] >= x && m[0] < x + w && m[1] >= y && m[1] < y + h
}

/// Окно закрылось (`removed` → `sendIt(null, false)`).
pub(crate) fn closing(host: &dyn ClientHost) {
    let s = client(|c| c.screen.take());
    if let Some(s) = s {
        let m = s.send(None, false);
        client(|c| {
            c.out.push(m);
            c.close = true;
        });
        let _ = host;
    }
}

fn ours(host: &dyn ClientHost) -> bool {
    host.mod_screen() == Some(MOD_ID) && client(|c| c.screen.is_some())
}

/// Иконки и кнопки (`IconButton`): (x, y, иконка, подсказка).
fn buttons(s: &Screen) -> Vec<(f32, f32, [f32; 2], &'static str, u8)> {
    let (w, h) = (200.0, s.height());
    let mut out = vec![
        (w - 33.0, h - 25.0, [0.0, 16.0], "gui.factory_panel.save_and_close", 0),
        (w - 55.0, h - 25.0, [16.0, 0.0], "gui.factory_panel.reset", 1),
    ];
    if s.grid.is_some() {
        out.push((31.0, 27.0, [32.0, 0.0], "gui.factory_panel.activate_crafting", 4));
    }
    if !s.restocker {
        out.push((31.0, 47.0, [0.0, 0.0], "gui.factory_panel.connect_input", 2));
        out.push((31.0, 67.0, [64.0, 192.0], "gui.factory_panel.relocate", 3));
    }
    out
}

pub(crate) fn render_screen(host: &dyn ClientHost, draw: &mut dyn DrawContext, m: [f32; 2]) {
    if !ours(host) {
        return;
    }
    let size = draw.size();
    let Some((s_at, restocker, inputs, output, filter, links, promised, promise, down, grid)) = client(|c| {
        let s = c.screen.as_mut()?;
        let h = s.height();
        s.origin = [((size[0] - 200.0) / 2.0).floor(), ((size[1] - h) / 2.0).floor()];
        Some((s.at, s.restocker, s.inputs.clone(), s.output, s.filter.clone(), s.links, s.promised, s.promise, s.down, s.arrangement().cloned()))
    }) else {
        return;
    };
    let _ = s_at;
    let (x, y) = client(|c| c.screen.as_ref().map(|s| (s.origin[0], s.origin[1]))).unwrap_or_default();
    let h = if restocker { 104.0 } else { 160.0 };
    let tex = "create:gui/factory_gauge";
    draw.fill_gradient([0.0, 0.0, size[0], size[1]], 0xC0_101010, 0xD0_101010);
    // Фон.
    let bg_h = if restocker { 40.0 } else { 96.0 };
    if restocker {
        draw.sprite(tex, [32.0, 0.0, 192.0, 96.0], [x, y - 16.0, 192.0, 96.0], None);
        draw.sprite(tex, [32.0, 112.0, 192.0, 40.0], [x, y, 192.0, 40.0], None);
    } else {
        draw.sprite(tex, [32.0, 0.0, 192.0, 96.0], [x, y, 192.0, 96.0], None);
    }
    draw.sprite(tex, [32.0, 176.0, 200.0, 64.0], [x, y + bg_h, 200.0, 64.0], None);
    let mut tip: Vec<Text> = Vec::new();
    // Входы.
    let input_at = |i: usize| {
        if restocker { (x + 88.0, y + 12.0) } else { (x + 68.0 + (i % 3) as f32 * 20.0, y + 28.0 + (i / 3) as f32 * 20.0) }
    };
    for (i, cell) in grid.iter().flat_map(|g| g.cells.iter()).enumerate() {
        let (ix, iy) = input_at(i);
        if let Some(it) = cell.and_then(|e| inputs[e].1.as_ref()) {
            draw.gui_draw_item_with(it, [ix, iy], Some(""));
        }
        if over(m, ix - 2.0, iy - 2.0, 20.0, 20.0) {
            tip = vec![
                st(tr(host, "gui.factory_panel.crafting_input"), Some(HEADER_RGB), false),
                st(tr(host, "gui.factory_panel.crafting_input_tip"), Some("gray"), false),
                st(tr(host, "gui.factory_panel.crafting_input_tip_1"), Some("gray"), false),
            ];
        }
    }
    for (i, (_, item, n)) in inputs.iter().enumerate().filter(|_| grid.is_none()) {
        let (ix, iy) = input_at(i);
        if let Some(it) = item {
            draw.gui_draw_item_with(it, [ix, iy], Some(&n.to_string()));
        }
        if over(m, ix - 2.0, iy - 2.0, 20.0, 20.0) {
            match item {
                None => {
                    tip = vec![st(tr(host, "gui.factory_panel.empty_panel"), Some(HEADER_RGB), false), st(tr(host, "gui.factory_panel.left_click_disconnect"), Some("dark_gray"), true)];
                }
                Some(it) => {
                    let name = format!("{} x{n}", host.hover_name(it));
                    tip = vec![
                        st(tr(host, "gui.factory_panel.sending_item").replace("%1$s", &name), Some(HEADER_RGB), false),
                        st(tr(host, "gui.factory_panel.scroll_to_change_amount"), Some("dark_gray"), true),
                        st(tr(host, "gui.factory_panel.left_click_disconnect"), Some("dark_gray"), true),
                    ];
                }
            }
        }
    }
    if inputs.is_empty() && !restocker {
        let (ix, iy) = input_at(0);
        if m[1] > iy && m[1] < iy + 60.0 && m[0] > ix && m[0] < ix + 60.0 {
            tip = vec![
                st(tr(host, "gui.factory_panel.unconfigured_input"), Some(HEADER_RGB), false),
                st(tr(host, "gui.factory_panel.unconfigured_input_tip"), Some("gray"), false),
                st(tr(host, "gui.factory_panel.unconfigured_input_tip_1"), Some("gray"), false),
            ];
        }
    }
    if restocker {
        let (ix, iy) = input_at(inputs.len());
        if let Some(f) = &filter {
            draw.item_stack(f, [ix, iy], 16.0);
            if over(m, ix - 2.0, iy - 2.0, 20.0, 20.0) {
                tip = vec![
                    st(tr(host, "gui.factory_panel.sending_item").replace("%1$s", &host.hover_name(f)), Some(HEADER_RGB), false),
                    st(tr(host, "gui.factory_panel.sending_item_tip"), Some("gray"), false),
                    st(tr(host, "gui.factory_panel.sending_item_tip_1"), Some("gray"), false),
                ];
            }
        }
    }
    // Выход.
    if !restocker {
        let (ox, oy) = (x + 160.0, y + 48.0);
        if let Some(f) = &filter {
            draw.gui_draw_item_with(f, [ox, oy], Some(&output.to_string()));
            if over(m, ox - 1.0, oy - 1.0, 18.0, 18.0) {
                tip = vec![
                    st(tr(host, "gui.factory_panel.expected_output").replace("%1$s", &format!("{} x{output}", host.hover_name(f))), Some(HEADER_RGB), false),
                    st(tr(host, "gui.factory_panel.expected_output_tip"), Some("gray"), false),
                    st(tr(host, "gui.factory_panel.expected_output_tip_1"), Some("gray"), false),
                    st(tr(host, "gui.factory_panel.expected_output_tip_2"), Some("dark_gray"), true),
                ];
                if grid.is_some() {
                    tip.pop();
                }
            }
        }
    }
    // Адрес.
    let (ax, ay) = (x + 36.0, y + h - 51.0);
    let (value, focused) = client(|c| {
        let s = c.screen.as_mut().unwrap();
        s.address.draw(draw, [ax, ay], 108.0, 0xff555555, false);
        (s.address.value.clone(), s.address.focused)
    });
    if over(m, ax, ay, 108.0, 10.0) && !focused {
        tip = if value.trim().is_empty() {
            let k = if restocker { "restocker_address" } else { "recipe_address" };
            vec![
                st(tr(host, &format!("gui.factory_panel.{k}")), Some(HEADER_RGB), false),
                st(tr(host, &format!("gui.factory_panel.{k}_tip")), Some("gray"), false),
                st(tr(host, &format!("gui.factory_panel.{k}_tip_1")), Some("gray"), false),
                st(tr(host, "gui.schedule.lmb_edit"), Some("dark_gray"), true),
            ]
        } else {
            let k = if restocker { "restocker_address_given" } else { "recipe_address_given" };
            vec![st(tr(host, &format!("gui.factory_panel.{k}")), Some(HEADER_RGB), false), st(format!("'{value}'"), Some("gray"), false)]
        };
    }
    // Заголовок.
    let title = tr(host, if restocker { "gui.factory_panel.title_as_restocker" } else { "gui.factory_panel.title_as_recipe" });
    draw.text(&title, [x + 97.0 - (draw.text_width(&title) / 2.0).floor(), y + if restocker { -12.0 } else { 4.0 }], 0xFF_3D3C48, false);
    // Предпросмотр.
    let py = if restocker { 0.0 } else { 60.0 };
    if let Some(k) = mod_api::Identifier::parse(factory::GAUGE).ok().and_then(|i| host.item_key(&i)) {
        draw.item(k, [x + 195.0, y + 55.0 + py], 64.0);
    }
    if let Some(f) = &filter {
        draw.item_stack(f, [x + 214.0, y + 68.0 + py], 26.0);
    }
    // Редстоун-связи.
    if links {
        let (lx, ly) = (x + 9.0, y + h - 24.0);
        draw.sprite("create:gui/frogport_and_mailbox", [26.0, 55.0, 18.0, 18.0], [lx - 1.0, ly - 1.0, 18.0, 18.0], None);
        if let Some(k) = mod_api::Identifier::parse(crate::redlink::LINK).ok().and_then(|i| host.item_key(&i)) {
            draw.item(k, [lx, ly], 16.0);
        }
        if over(m, lx, ly, 16.0, 16.0) {
            tip = vec![st(tr(host, "gui.factory_panel.has_link_connections"), Some(HEADER_RGB), false), st(tr(host, "gui.factory_panel.left_click_disconnect"), Some("dark_gray"), true)];
        }
    }
    // Срок заказов (`ScrollInput`).
    let (px, pyy) = (x + 97.0, y + h - 24.0);
    let label = if promise == -1 { " /".to_owned() } else if promise == 0 { "30s".to_owned() } else { format!("{promise}m") };
    draw.text(&label, [px + 3.0, pyy + 4.0], 0xffeeeeee, true);
    if over(m, px, pyy, 28.0, 16.0) {
        tip = vec![
            st(tr(host, if promise == -1 { "gui.factory_panel.promises_do_not_expire" } else { "gui.factory_panel.promises_expire_title" }), Some(HEADER_RGB), false),
            st(tr(host, "gui.scrollInput.scrollToModify"), Some("dark_gray"), true),
        ];
    }
    // Обещания.
    let (bx, by) = (x + 68.0, y + h - 24.0);
    if let Some(k) = mod_api::Identifier::parse("create:cardboard_package_12x12").ok().and_then(|i| host.item_key(&i))
        && let Some(st0) = ItemStack::new(k, 1)
    {
        draw.gui_draw_item_with(&st0, [bx, by], Some(&promised.to_string()));
    }
    if over(m, bx, by, 16.0, 16.0) {
        let k = if restocker { "restocker" } else { "recipe" };
        tip = if promised == 0 {
            vec![
                st(tr(host, "gui.factory_panel.no_open_promises"), Some(HEADER_RGB), false),
                st(tr(host, &format!("gui.factory_panel.{k}_promises_tip")), Some("gray"), false),
                st(tr(host, &format!("gui.factory_panel.{k}_promises_tip_1")), Some("gray"), false),
                st(tr(host, "gui.factory_panel.promise_prevents_oversending"), Some("gray"), false),
            ]
        } else {
            let name = filter.as_ref().map(|f| host.hover_name(f)).unwrap_or_default();
            vec![
                st(tr(host, "gui.factory_panel.promised_items"), Some(HEADER_RGB), false),
                st(format!("{name} x{promised}"), None, false),
                st(tr(host, "gui.factory_panel.left_click_reset"), Some("dark_gray"), true),
            ]
        };
    }
    // Кнопки.
    let s = client(|c| c.screen.as_ref().map(|s| buttons(s))).unwrap_or_default();
    for (bx, by, icon, key, id) in s {
        let (bx, by) = (x + bx, y + by);
        let hov = over(m, bx, by, 18.0, 18.0);
        let src = if hov && down {
            36.0
        } else if hov {
            18.0
        } else if id == 4 && grid.is_some() {
            72.0
        } else {
            0.0
        };
        draw.sprite("create:gui/widgets", [src, 0.0, 18.0, 18.0], [bx, by, 18.0, 18.0], None);
        draw.sprite("create:gui/icons", [icon[0], icon[1], 16.0, 16.0], [bx + 1.0, by + 1.0, 16.0, 16.0], None);
        if hov {
            tip = vec![Text::literal(tr(host, key))];
        }
    }
    client(|c| if let Some(s) = c.screen.as_mut() { s.address.draw_popup(host, draw, m) });
    if !tip.is_empty() {
        let _ = draw.gui_tooltip(&tip, m);
    }
}

pub(crate) fn mouse(host: &dyn ClientHost, m: [f32; 2], button: i32, released: bool) -> bool {
    if !ours(host) {
        return false;
    }
    client(|c| {
        if let Some(s) = c.screen.as_mut() {
            s.down = !released && button == 0;
        }
    });
    if released {
        return true;
    }
    let Some((x, y, h, inputs, restocker, btns, crafting)) =
        client(|c| c.screen.as_ref().map(|s| (s.origin[0], s.origin[1], s.height(), s.inputs.clone(), s.restocker, buttons(s), s.arrangement().is_some())))
    else {
        return true;
    };
    // Адрес.
    if client(|c| c.screen.as_mut().is_some_and(|s| s.address.popup_click(m))) {
        return true;
    }
    let inside = over(m, x + 36.0, y + h - 51.0, 108.0, 10.0);
    client(|c| {
        if let Some(s) = c.screen.as_mut() {
            s.address.click(inside, button, m[0] - x - 36.0, host);
        }
    });
    if inside {
        return true;
    }
    if button != 0 {
        return true;
    }
    // Убрать вход.
    if !restocker && !crafting {
        for (i, (from, _, _)) in inputs.iter().enumerate() {
            let (ix, iy) = (x + 68.0 + (i % 3) as f32 * 20.0, y + 28.0 + (i / 3) as f32 * 20.0);
            if over(m, ix, iy, 16.0, 16.0) {
                let msg = client(|c| c.screen.as_ref().map(|s| s.send(Some(*from), false)));
                if let Some(msg) = msg {
                    client(|c| c.out.push(msg));
                }
                button_sound(host);
                return true;
            }
        }
    }
    // Сбросить обещания.
    if over(m, x + 68.0, y + h - 24.0, 16.0, 16.0) {
        let msg = client(|c| c.screen.as_ref().map(|s| s.send(None, true)));
        if let Some(msg) = msg {
            client(|c| c.out.push(msg));
        }
        button_sound(host);
        return true;
    }
    // Отключить редстоун-связи.
    if over(m, x + 9.0, y + h - 24.0, 16.0, 16.0) {
        let msg = client(|c| {
            let s = c.screen.as_mut()?;
            if !s.links {
                return None;
            }
            s.send_redstone_reset = true;
            let m = s.send(None, false);
            s.send_redstone_reset = false;
            Some(m)
        });
        if let Some(msg) = msg {
            client(|c| c.out.push(msg));
            button_sound(host);
        }
        return true;
    }
    for (bx, by, _, _, id) in btns {
        if !over(m, x + bx, y + by, 18.0, 18.0) {
            continue;
        }
        button_sound(host);
        match id {
            0 => closing(host),
            1 => {
                client(|c| {
                    if let Some(s) = c.screen.as_mut() {
                        s.send_reset = true;
                    }
                });
                closing(host);
            }
            2 | 3 => {
                let at = client(|c| c.screen.as_ref().map(|s| s.at));
                closing(host);
                if let Some(at) = at {
                    // `startConnection` / `startRelocating`.
                    client(|c| {
                        c.connecting = Some((at, id == 3));
                        c.relocate_to = None;
                        c.tick = c.tick / 40 * 40;
                    });
                }
            }
            4 => client(|c| {
                let Some(s) = c.screen.as_mut() else { return };
                s.crafting = !s.crafting;
                if let Some(n) = s.arrangement().map(|g| g.output) {
                    s.output = n;
                }
            }),
            _ => {}
        }
        return true;
    }
    true
}

pub(crate) fn scroll(host: &dyn ClientHost, m: [f32; 2], dy: f64) -> bool {
    if !ours(host) {
        return false;
    }
    if dy == 0.0 {
        return true;
    }
    let step = dy.signum() as i32 * if shift(host) { 10 } else { 1 };
    client(|c| {
        let Some(s) = c.screen.as_mut() else { return };
        if s.address.popup_scroll(m, dy) {
            return;
        }
        let (x, y, h) = (s.origin[0], s.origin[1], s.height());
        let crafting = s.arrangement().is_some();
        for i in 0..if crafting { 0 } else { s.inputs.len() } {
            let (ix, iy) = (x + 68.0 + (i % 3) as f32 * 20.0, y + 26.0 + (i / 3) as f32 * 20.0);
            if over(m, ix, iy, 16.0, 16.0) {
                let (_, item, n) = &mut s.inputs[i];
                if let Some(it) = item {
                    let max = crate::filters::max_stack(host, it) as i32;
                    *n = (*n + step).clamp(1, max);
                }
                return;
            }
        }
        if !crafting && !s.restocker && over(m, x + 160.0, y + 48.0, 16.0, 16.0) {
            let max = s.filter.as_ref().map_or(64, |f| crate::filters::max_stack(host, f) as i32);
            s.output = (s.output + step).clamp(1, max);
            return;
        }
        // `ScrollInput` срока: −1..30.
        if over(m, x + 97.0, y + h - 24.0, 28.0, 16.0) {
            s.promise = (s.promise + step).clamp(-1, 30);
        }
    });
    true
}

pub(crate) fn key(host: &dyn ClientHost, k: &str, mods: u32) -> bool {
    if !ours(host) {
        return false;
    }
    let taken = client(|c| c.screen.as_mut().is_some_and(|s| s.address.focused && s.address.key(host, k, mods)));
    if taken {
        return true;
    }
    if k == "key.keyboard.escape" {
        return false;
    }
    if k == "key.keyboard.e" && !client(|c| c.screen.as_ref().is_some_and(|s| s.address.focused)) {
        closing(host);
    }
    true
}

pub(crate) fn char_typed(host: &dyn ClientHost, ch: char) -> bool {
    if !ours(host) {
        return false;
    }
    client(|c| c.screen.as_mut().is_some_and(|s| s.address.focused && s.address.typed(ch)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn straight_path_on_floor() {
        // Пол, север; источник левее на одну ячейку: путь — один шаг.
        let state = "create:factory_gauge[face=floor,facing=north]";
        let to = PPos { pos: IVec3::ZERO, slot: 1 };
        let c = Conn { from: PPos { pos: IVec3::ZERO, slot: 0 }, amount: 1, bend: 4 };
        let d = path_diff(state, to, &c);
        assert!((d.length() - 0.5).abs() < 1e-9, "{d:?}");
    }

    #[test]
    fn wall_path_between_panels() {
        let state = "create:factory_gauge[face=wall,facing=west,top_left=true,bottom_left=true]";
        let to = PPos { pos: IVec3::ZERO, slot: 0 };
        let c = Conn { from: PPos { pos: IVec3::ZERO, slot: 2 }, amount: 1, bend: -1 };
        let d = path_diff(state, to, &c);
        eprintln!("diff {d:?} center to {:?} from {:?}", factory::slot_center(state, 0), factory::slot_center(state, 2));
        assert!((d.length() - 0.5).abs() < 1e-9, "{d:?}");
    }

    #[test]
    fn config_roundtrip() {
        let cfg = parse_config(&format!("Дом{SEP}3{SEP}-1{SEP}-{SEP}0 1 0{SEP}1 2 3 0 5,4 5 6 1 7{SEP}0 - 1 - 5 - - - -"), &|_| None).unwrap();
        assert_eq!(cfg.craft.len(), 9);
        assert_eq!(cfg.address, "Дом");
        assert_eq!(cfg.output, 3);
        assert!(cfg.reset && !cfg.clear_promises);
        assert_eq!(cfg.inputs.len(), 2);
        assert_eq!(cfg.inputs[1].1, 7);
    }
}

/// Идёт подключение или перенос панели.
pub(crate) fn connecting() -> bool {
    client(|c| c.connecting.is_some())
}
