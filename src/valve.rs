//! Жидкостный вентиль и ручки вентиля Create (MIT, © simibubi и др.):
//! `FluidValveBlock`, `FluidValveBlockEntity`, `FluidValveRenderer`, `ValveHandleBlock`,
//! `ValveHandleBlockEntity`, `ValveHandleScrollValueBehaviour`, `ValveHandleValueBox`,
//! `HandCrankBlockEntity.getIndependentAngle`.

use super::*;
use crate::kinetics::{block_of, prop};
use mod_api::{Compound, InteractionResult, Tag};
use std::collections::HashMap;
use std::sync::Mutex;

pub(crate) const VALVE: &str = crate::fluids::VALVE;
pub(crate) const POINTER: &str = "create:block/fluid_valve/pointer";
const KEY_POINTER: &str = "PbPointer";
const KEY_HANDLE: &str = "PbValveHandle";

pub(crate) const COLORS: [&str; 16] = [
    "white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black",
];

/// Ручка вентиля (`ValveHandleBlock`): медная или одна из 16 окрашенных.
pub(crate) fn is_handle(b: &str) -> bool {
    let Some(c) = b.strip_prefix("create:").and_then(|r| r.strip_suffix("_valve_handle")) else { return false };
    c == "copper" || COLORS.contains(&c)
}

/// Цвет ручки (None — медная).
fn handle_color(b: &str) -> Option<&str> {
    b.strip_prefix("create:").and_then(|r| r.strip_suffix("_valve_handle")).filter(|c| *c != "copper")
}

// ───────────────────────── вентиль ─────────────────────────

/// Указатель вентиля (`FluidValveBlockEntity.pointer`) из данных блок-сущности.
fn pointer_of(nbt: &Compound, s: &str) -> f32 {
    match nbt.get(&KEY_POINTER.into()) {
        Some(Tag::Float(v)) => f32::from_bits(*v),
        _ => {
            if prop(s, "enabled") == Some("true") {
                1.0
            } else {
                0.0
            }
        }
    }
}

/// Тик вентиля (`FluidValveBlockEntity.tick`, `onSpeedChanged`): указатель догоняет 1 при
/// положительной скорости и 0 иначе, со скоростью `clamp(|rpm| / 16 / 20, 0, 1)` за тик;
/// `enabled` меняется только на крайних значениях.
pub(crate) fn valve_tick(host: &mut dyn ServerHost, dim: &str, pos: IVec3, s: &str, nbt: &mut Compound) -> bool {
    let speed = crate::mech::speed_at(dim, pos) as f32;
    let had = nbt.get(&KEY_POINTER.into()).is_some();
    let old = pointer_of(nbt, s);
    let target = if speed > 0.0 { 1.0 } else { 0.0 };
    let step = (speed.abs() / 16.0 / 20.0).clamp(0.0, 1.0);
    let p = if old < target { (old + step).min(target) } else { (old - step).max(target) };
    let enabled = prop(s, "enabled") == Some("true");
    if enabled && p == 0.0 {
        crate::create::set_state_pub(host, dim, pos.to_array(), &plotsrv::with_prop(s, "enabled", "false"));
    } else if !enabled && p == 1.0 {
        crate::create::set_state_pub(host, dim, pos.to_array(), &plotsrv::with_prop(s, "enabled", "true"));
    }
    if p != old || !had {
        nbt.insert(KEY_POINTER.into(), Tag::Float(p.to_bits()));
        host.block_entity_sync(pos.to_array());
        return true;
    }
    false
}

/// Ключи вентиля и ручки для клиента.
pub(crate) fn update_tag(nbt: &Compound) -> Option<Compound> {
    let mut c = Compound::new();
    for k in [KEY_POINTER, KEY_HANDLE] {
        if let Some(t) = nbt.get(&k.into()) {
            c.insert(k.into(), t.clone());
        }
    }
    (!c.is_empty()).then_some(c)
}

/// Угол Create `AngleHelper.horizontalAngle`.
fn horizontal_angle(f: IVec3) -> f32 {
    match (f.x, f.z) {
        (0, 1) => 0.0,
        (-1, 0) => 90.0,
        (0, -1) => 180.0,
        (1, 0) => 270.0,
        _ => 0.0,
    }
}

/// Указатель вентиля (`FluidValveRenderer.renderSafe`).
pub(crate) fn draw_pointer(draw: &mut dyn mod_api::BlockEntityDrawContext, s: &str, nbt: &Compound, shaft_axis: usize) {
    let Some(facing) = prop(s, "facing").and_then(crate::machines::facing_vec) else { return };
    let Some(pipe) = crate::pipes::pipe_axis(s) else { return };
    let rotation = -90.0 * pointer_of(nbt, s);
    let offset = if (pipe != 1 && shaft_axis == 0) || pipe == 1 { 90.0 } else { 0.0 };
    let x = if facing == IVec3::Y { 0.0 } else if facing == IVec3::NEG_Y { 180.0 } else { 90.0 };
    draw.push();
    draw.rotate_about([0.0, 1.0, 0.0], horizontal_angle(facing), [0.5; 3]);
    draw.rotate_about([1.0, 0.0, 0.0], x, [0.5; 3]);
    draw.rotate_about([0.0, 1.0, 0.0], offset + rotation, [0.5; 3]);
    crate::create::draw_model(draw, POINTER, &[], None);
    draw.pop();
}

/// Установка вентиля (`DirectionalAxisKineticBlock.getStateForPlacement` с
/// `FluidValveBlock.prefersConnectionTo`: поперёк — к трубам, по оси вала — к валам).
pub(crate) fn placement(look: IVec3, horizontal: IVec3, sneaking: bool, wet: bool, shaft: &dyn Fn(IVec3) -> bool, pipe: &dyn Fn(IVec3) -> bool) -> String {
    let facing = if sneaking { look } else { -look };
    let (fa, _) = kinetics::axis_sign(facing);
    let along = if fa != 1 {
        let perp = if fa == 0 { IVec3::Z } else { IVec3::X };
        let mut along = fa == 2;
        if shaft(IVec3::Y) || shaft(IVec3::NEG_Y) || pipe(perp) || pipe(-perp) {
            along = fa == 0;
        }
        along
    } else {
        let mut along = kinetics::axis_sign(horizontal).0 == 0;
        let mut pref: Option<IVec3> = None;
        // SOUTH, WEST, NORTH, EAST; `getClockWise`.
        for (d, cw) in [(IVec3::Z, IVec3::NEG_X), (IVec3::NEG_X, IVec3::NEG_Z), (IVec3::NEG_Z, IVec3::X), (IVec3::X, IVec3::Z)] {
            if !(shaft(d) || pipe(cw)) {
                continue;
            }
            if pref.is_some_and(|p| kinetics::axis_sign(p).0 != kinetics::axis_sign(d).0) {
                pref = None;
                break;
            }
            pref = Some(d);
        }
        if let Some(p) = pref {
            along = kinetics::axis_sign(p).0 == 0;
        }
        along
    };
    let (a, sg) = kinetics::axis_sign(facing);
    format!("{VALVE}[axis_along_first={along},enabled=false,facing={},waterlogged={wet}]", crate::mech::facing_name(a, sg))
}

// ───────────────────────── ручки ─────────────────────────

/// Данные ручки (`ValveHandleBlockEntity`): угол из окошка, перезарядка и анимация поворота.
#[derive(Clone, Copy, Debug)]
struct Handle {
    value: i32,
    cooldown: i32,
    start: i32,
    target: i32,
    total: i32,
    backwards: bool,
}

impl Default for Handle {
    fn default() -> Self {
        Handle { value: 45, cooldown: 0, start: 0, target: 0, total: 0, backwards: false }
    }
}

static HANDLES: Mutex<Option<HashMap<(String, IVec3), Handle>>> = Mutex::new(None);

fn with_handles<R>(f: impl FnOnce(&mut HashMap<(String, IVec3), Handle>) -> R) -> R {
    f(HANDLES.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
}

fn int(c: &Compound, k: &str) -> Option<i32> {
    match c.get(&k.into()) {
        Some(Tag::Int(v)) => Some(*v),
        _ => None,
    }
}

fn load(nbt: &Compound) -> Handle {
    let mut h = Handle::default();
    if let Some(Tag::Compound(c)) = nbt.get(&KEY_HANDLE.into()) {
        h.value = int(c, "Value").unwrap_or(45);
        h.cooldown = int(c, "Cooldown").unwrap_or(0);
        h.start = int(c, "StartAngle").unwrap_or(0);
        h.target = int(c, "TargetAngle").unwrap_or(0);
        h.total = int(c, "TotalUseTicks").unwrap_or(0);
        h.backwards = int(c, "Backwards").unwrap_or(0) != 0;
    }
    h
}

fn save(h: &Handle, in_use: i32) -> Tag {
    let mut c = Compound::new();
    c.insert("Value".into(), Tag::Int(h.value));
    c.insert("Cooldown".into(), Tag::Int(h.cooldown));
    c.insert("StartAngle".into(), Tag::Int(h.start));
    c.insert("TargetAngle".into(), Tag::Int(h.target));
    c.insert("TotalUseTicks".into(), Tag::Int(h.total));
    c.insert("Backwards".into(), Tag::Int(h.backwards as i32));
    c.insert("InUse".into(), Tag::Int(in_use));
    Tag::Compound(c)
}

/// Тик ручки (`ValveHandleBlockEntity.tick`): перезарядка после поворота, данные клиенту.
pub(crate) fn handle_tick(host: &mut dyn ServerHost, dim: &str, pos: IVec3, nbt: &mut Compound) -> bool {
    let key = (dim.to_owned(), pos);
    let in_use = crate::machines::crank_left(dim, pos);
    let h = with_handles(|m| {
        let h = m.entry(key).or_insert_with(|| load(nbt));
        if in_use == 0 && h.cooldown > 0 {
            h.cooldown -= 1;
        }
        *h
    });
    let tag = save(&h, in_use);
    if nbt.get(&KEY_HANDLE.into()) != Some(&tag) {
        nbt.insert(KEY_HANDLE.into(), tag);
        host.block_entity_sync(pos.to_array());
        return true;
    }
    false
}

/// `ValveHandleBlockEntity.activate`: повернуть на угол из окошка (с Shift — обратно).
fn activate(dim: &str, pos: IVec3, sneak: bool) -> bool {
    if crate::mech::speed_at(dim, pos) != 0.0 || crate::machines::crank_left(dim, pos) > 0 {
        return false;
    }
    let key = (dim.to_owned(), pos);
    let Some((in_use, clockwise)) = with_handles(|m| {
        let h = m.entry(key).or_default();
        if h.cooldown > 0 {
            return None;
        }
        let value = h.value;
        let target = value.abs();
        // `convertToAngular(32)`: градусов за тик.
        let per_tick = crate::machines::CRANK_SPEED as f64 * 360.0 / 60.0 / 20.0;
        let in_use = (target as f64 / per_tick).ceil() as i32 + 2;
        // На сервере `independentAngle` всегда 0.
        h.start = 0;
        let turn = if target > 135 { 180 } else { 90 } * value.signum();
        h.target = ((h.start + turn) as f32 / 90.0).round() as i32 * 90;
        h.total = in_use;
        h.backwards = sneak;
        h.cooldown = 4;
        Some((in_use, (value < 0) ^ sneak))
    }) else {
        return false;
    };
    crate::machines::crank_set(dim, pos, in_use, clockwise);
    true
}

/// Забирает ли сервер клик предметом `held` по ручке (`ValveHandleBlock.onBlockActivated`:
/// всё, кроме ключа с Shift). Нужна и в `clicks.rs`.
pub(crate) fn handle_takes(state: &str, held: &str, sneaking: bool) -> bool {
    is_handle(block_of(state)) && !(held == "create:wrench" && sneaking)
}

/// `ValveHandleBlock.clicked`: краситель другого цвета перекрашивает (бесплатно), иначе —
/// поворот.
pub(crate) fn clicked(host: &mut dyn ServerHost, dim: &str, pos: IVec3, state: &str, held: &str, sneak: bool, player: Option<mod_api::PlayerRef>) -> Option<InteractionResult> {
    if let Some(p) = player
        && !p.may_build(&*host).unwrap_or(true)
    {
        return None;
    }
    let dye = held.strip_prefix("minecraft:").and_then(|r| r.strip_suffix("_dye")).filter(|c| COLORS.contains(c));
    if let Some(c) = dye
        && Some(c) != handle_color(block_of(state))
    {
        let facing = prop(state, "facing").unwrap_or("up");
        let wet = prop(state, "waterlogged").unwrap_or("false");
        crate::create::set_state_pub(host, dim, pos.to_array(), &format!("create:{c}_valve_handle[facing={facing},waterlogged={wet}]"));
        return Some(InteractionResult::Success);
    }
    activate(dim, pos, sneak);
    Some(InteractionResult::Success)
}

pub(crate) fn angle_of(dim: &str, pos: IVec3) -> Option<i32> {
    Some(with_handles(|m| m.get(&(dim.to_owned(), pos)).map_or(45, |h| h.value)))
}

/// Значение окошка ручки (`ValveHandleScrollValueBehaviour.setValueSettings`): ряд ⟳ —
/// отрицательный угол.
pub(crate) fn set_angle(dim: &str, pos: IVec3, v: i32) -> bool {
    let v = v.signum() * v.abs().clamp(1, 180);
    with_handles(|m| {
        let h = m.entry((dim.to_owned(), pos)).or_default();
        let changed = h.value != v;
        h.value = v;
        changed
    })
}

/// Короткий клик по окошку ручки — тот же поворот (`onShortInteract`).
pub(crate) fn short_interact(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, player: mod_api::PlayerRef) {
    let state = crate::transport::state_at(&*host, level, pos);
    if !is_handle(block_of(&state)) {
        return;
    }
    let living = mod_api::LivingRef::new(player.entity());
    let held = living.hand_item(&*host, mod_api::Hand::Main).map(|s| s.item().id(&*host).to_string()).unwrap_or_default();
    let sneak = player.entity().is_shift_key_down(&*host).unwrap_or(false);
    clicked(host, dim, pos, &state, &held, sneak, Some(player));
}

/// Клиент: данные ручки из блок-сущности (значение, в работе, всего, начало, цель, назад).
fn client_handle(nbt: &Compound) -> Option<(i32, i32, i32, i32, i32, bool)> {
    let Some(Tag::Compound(c)) = nbt.get(&KEY_HANDLE.into()) else { return None };
    Some((
        int(c, "Value").unwrap_or(45),
        int(c, "InUse").unwrap_or(0),
        int(c, "TotalUseTicks").unwrap_or(0),
        int(c, "StartAngle").unwrap_or(0),
        int(c, "TargetAngle").unwrap_or(0),
        int(c, "Backwards").unwrap_or(0) != 0,
    ))
}

/// Угол ручки на клиенте (`HandCrankBlockEntity.getIndependentAngle`), если её не крутит сеть.
pub(crate) fn client_angle(nbt: &Compound, s: &str, partial: f32) -> f32 {
    let Some((_, in_use, total, start, target, back)) = client_handle(nbt) else { return 0.0 };
    let step = prop(s, "facing").and_then(kinetics::facing_axis).map(|(_, d)| d).unwrap_or(1) as f32;
    let a = if in_use > 0 && total > 0 {
        let t = (total as f32).min(total as f32 - in_use as f32 + partial) / total as f32;
        start as f32 + (target - start) as f32 * t
    } else {
        target as f32
    };
    a * if back { -1.0 } else { 1.0 } * step
}

/// Клиент: значение окошка ручки и видно ли окошко (`showValue`: не во время поворота).
pub(crate) fn client_value(host: &dyn ClientHost, pos: IVec3) -> Option<i32> {
    let level = host.local_player()?.entity().level(host)?;
    let nbt = host.block_entity(level, pos.to_array())?.data(host)?;
    match client_handle(&nbt) {
        Some((_, in_use, ..)) if in_use > 0 => None,
        Some((v, ..)) => Some(v),
        None => Some(45),
    }
}

/// Окошко ручки (`ValveHandleValueBox`): на стороне `facing`, точка (8, 8, 4.5) стороны
/// «юг», попадание — ближе `0.5 / 1.5`.
pub(crate) fn handle_box(s: &str, pos: IVec3, point: [f64; 3]) -> Option<([f64; 3], IVec3)> {
    let f = prop(s, "facing").and_then(crate::machines::facing_vec)?;
    let local = DVec3::new(0.0, 0.0, 4.5 / 16.0 - 0.5);
    // `Sided`: поворот по `horizontalAngle(side)` вокруг Y, затем `verticalAngle` вокруг X.
    let ry = horizontal_angle(f).to_radians() as f64;
    let v = DVec3::new(local.x * ry.cos() + local.z * ry.sin(), local.y, -local.x * ry.sin() + local.z * ry.cos());
    let rx: f64 = if f == IVec3::Y { -90f64 } else if f == IVec3::NEG_Y { 90.0 } else { 0.0 };
    let rx = rx.to_radians();
    let v = DVec3::new(v.x, v.y * rx.cos() - v.z * rx.sin(), v.z * rx.cos() + v.y * rx.sin());
    let center = pos.as_dvec3() + DVec3::splat(0.5) + v;
    crate::createui::near(DVec3::from_array(point).distance(center), 0.5 / 1.5).then_some((center.to_array(), f))
}

/// Есть ли в `pos` ручка вентиля (у неё нет звука ручки: `HandCrankBlockEntity.tickAudio`).
pub(crate) fn is_handle_at(dim: &str, pos: IVec3) -> bool {
    with_handles(|m| m.contains_key(&(dim.to_owned(), pos)))
}

/// Блок снят — забыть ручку (не при перекраске: та же клетка останется ручкой).
pub(crate) fn forget(dim: &str, pos: IVec3) {
    with_handles(|m| m.remove(&(dim.to_owned(), pos)));
}

/// Клиент: сколько ещё тиков ручка поворачивается.
pub(crate) fn client_in_use(nbt: &Compound) -> i32 {
    client_handle(nbt).map(|h| h.1).unwrap_or(0)
}
