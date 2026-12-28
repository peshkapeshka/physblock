//! Клиент верёвок Create Simulated (MIT, THIRD_PARTY_NOTICES.md): съезд и срезание —
//! `ZiplineClientManager`; подсветка концов при связывании — `ClientRopeItemHandler`.
use crate::create_outlines::{self, Prism};
use crate::{chainconv, createui, kinetics, rope};
use mod_api::{ClientHost, CrosshairTarget, Hand, InteractionAttempt, InteractionKey, LivingRef, ParticleKey, ParticleOptions, WorldDrawContext};
use rapier3d_f64::glamx::{DVec3, IVec3};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// `HALF_THICKNESS`, `CONTINUOUS_STEP_SIZE`.
const HALF: f64 = 4.0 / 16.0;
const STEP: f64 = 0.25;
/// `maxRopeZiplineAngle`, градусы.
/// `SimColors`.
const LIME: u32 = 0x9E_DE73;
const ORANGE: u32 = 0xFF_C966;
const RED: u32 = 0xFF_7171;

/// Сообщения `UI_ZIPLINE`: едет, слез, срезать.
pub(crate) const RIDE: i32 = 0;
pub(crate) const STOP: i32 = 1;
pub(crate) const BREAK: i32 = 2;
/// Взмах рукой, когда поехал с зажатой кнопкой (обычный клик машет сам).
pub(crate) const SWING: i32 = 3;

/// Верёвка: тело хозяина и его клетка.
type Id = (i64, IVec3);

#[derive(Clone, Copy)]
struct Dot {
    prev: DVec3,
    now: DVec3,
    target: DVec3,
    width: f64,
    rgb: u32,
    ttl: i32,
}

#[derive(Default)]
struct State {
    riding: Option<Id>,
    hovering: Option<Id>,
    grounded: u32,
    ticks: u64,
    last: Option<DVec3>,
    dots: HashMap<i32, Dot>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static DUST: OnceLock<ParticleKey> = OnceLock::new();

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    f(STATE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(State::default))
}

pub(crate) fn clear() {
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub(crate) fn register(r: &mut dyn mod_api::Registrar) {
    let _ = DUST.set(r.particle_key("minecraft:dust"));
}

fn held(host: &dyn ClientHost, hand: Hand) -> String {
    host.local_player()
        .and_then(|p| LivingRef::new(p.entity()).hand_item(host, hand))
        .map(|s| s.item().id(host).to_string())
        .unwrap_or_default()
}

/// `BLOCK_INTERACTION_RANGE` + 1.
fn reach(host: &dyn ClientHost) -> f64 {
    let Some(p) = host.local_player() else { return 5.5 };
    LivingRef::new(p.entity())
        .attribute_value(host, "minecraft:block_interaction_range")
        .unwrap_or(if p.is_creative(host) == Some(true) { 5.0 } else { 4.5 })
        + 1.0
}

/// Куда смотрит игрок: точка в мире и настоящая клетка блока.
fn looked(host: &dyn ClientHost) -> Option<(DVec3, IVec3)> {
    if let Some(h) = crate::client::aimed() {
        return Some((h.point, kinetics::client_plot(h.body)? + h.cell));
    }
    match host.crosshair_target()? {
        CrosshairTarget::Block { pos, hit, .. } => Some((DVec3::from_array(hit.point), IVec3::new(pos.x, pos.y, pos.z))),
        _ => None,
    }
}

/// `raycastRope`: ближайшая верёвка, чей короб на отрезке задет лучом раньше `best` (квадрат).
fn raycast(lines: &[(Id, Vec<DVec3>)], from: DVec3, to: DVec3, mut best: f64) -> Option<Id> {
    let mut hit = None;
    for (id, line) in lines {
        for w in line.windows(2) {
            let d = w[1] - w[0];
            let len = d.length();
            if len < 1e-9 {
                continue;
            }
            let y = d / len;
            let x = y.cross(if y.y.abs() > 0.9 { DVec3::X } else { DVec3::Y }).normalize();
            let z = x.cross(y);
            let local = |p: DVec3| { let q = p - w[0]; DVec3::new(q.dot(x), q.dot(y), q.dot(z)) };
            let (a, b) = (local(from), local(to));
            let Some(t) = clip(a, b, DVec3::new(-HALF, 0.0, -HALF), DVec3::new(HALF, len, HALF)) else { continue };
            let dist = ((b - a) * t).length_squared();
            if dist <= best {
                best = dist;
                hit = Some(*id);
            }
        }
    }
    hit
}

/// `AABB.clip`: доля отрезка до входа в короб; изнутри — None.
fn clip(a: DVec3, b: DVec3, lo: DVec3, hi: DVec3) -> Option<f64> {
    let d = b - a;
    let (mut t0, mut t1) = (f64::NEG_INFINITY, f64::INFINITY);
    for k in 0..3 {
        if d[k].abs() < 1e-12 {
            if a[k] < lo[k] || a[k] > hi[k] {
                return None;
            }
            continue;
        }
        let (p, q) = ((lo[k] - a[k]) / d[k], (hi[k] - a[k]) / d[k]);
        t0 = t0.max(p.min(q));
        t1 = t1.min(p.max(q));
    }
    (t0 <= t1 && (0.0..=1.0).contains(&t0)).then_some(t0)
}

/// `getClosestPointOnStrand`: точка и направление звена.
fn closest(line: &[DVec3], p: DVec3) -> (DVec3, DVec3) {
    let mut best = (f64::MAX, DVec3::ZERO, DVec3::ZERO);
    for w in line.windows(2) {
        let d = w[1] - w[0];
        let n = d.normalize_or_zero();
        let q = w[0] + n * (p - w[0]).dot(n).clamp(0.0, d.length());
        let dist = q.distance_squared(p);
        if dist < best.0 {
            best = (dist, q, n);
        }
    }
    (best.1, best.2)
}

fn steep(normal: DVec3) -> bool {
    normal.y.abs() > crate::cfg::SIM_MAX_ROPE_ZIPLINE_ANGLE.wide().to_radians().sin()
}

/// Ноги игрока и точка над головой, которой он держится за верёвку.
fn grip(host: &dyn ClientHost) -> Option<(DVec3, DVec3)> {
    let p = host.local_player()?;
    let e = p.entity();
    let feet = DVec3::from_array(e.position(host)?);
    let bb = e.bounding_box(host)?;
    let scale = LivingRef::new(e).attribute_value(host, "minecraft:scale").unwrap_or(1.0);
    Some((feet, feet + DVec3::Y * (bb[1][1] - bb[0][1] + 0.5 * scale)))
}

/// `canStartRiding` с сообщением над хотбаром.
fn can_start(host: &dyn ClientHost, line: &[DVec3]) -> bool {
    let Some((feet, top)) = grip(host) else { return false };
    let (at, normal) = closest(line, top);
    let key = if at.distance_squared(feet) > reach(host).powi(2) {
        "simulated.zipline.too_far"
    } else if steep(normal) {
        "simulated.zipline.too_steep"
    } else {
        return true;
    };
    chainconv::status(key, "#FF7171");
    false
}

fn tell(id: Id, what: i32) {
    let mut m = createui::UiMsg::at(createui::UI_ZIPLINE, id.1);
    m.value = what;
    createui::send(m);
}

fn embark(host: &dyn ClientHost, id: Id) {
    chainconv::status("mount.onboard", "");
    chainconv::play_ui(host, "minecraft:block.wool.hit", 1.0, 0.5);
    with(|s| {
        s.riding = Some(id);
        s.grounded = 0;
    });
    tell(id, RIDE);
}

fn disembark(host: &dyn ClientHost) {
    if let Some(id) = with(|s| s.riding.take()) {
        tell(id, STOP);
    }
    chainconv::play_ui(host, "minecraft:block.wool.hit", 0.75, 0.35);
}

/// `onUse`: ключом — поехать, с Shift или ножницами — срезать. true — клик наш.
pub(crate) fn interact(host: &dyn ClientHost, e: &mut mod_api::InteractionKeyMappingTriggeredEvent) -> bool {
    if e.key != InteractionKey::Use || e.attempt != InteractionAttempt::Press || e.hand != Hand::Main {
        return false;
    }
    let Some(id) = with(|s| s.hovering.filter(|h| s.riding != Some(*h))) else { return false };
    let item = held(host, Hand::Main);
    let sneaking = host.local_player().and_then(|p| p.entity().is_shift_key_down(host)) == Some(true);
    if item == "create:wrench" && !sneaking {
        let Some((_, line)) = rope::lines().into_iter().find(|l| l.0 == id) else { return false };
        if !can_start(host, &line) {
            return false;
        }
        embark(host, id);
    } else if matches!(item.as_str(), "create:wrench" | "minecraft:shears") {
        tell(id, BREAK);
    } else {
        return false;
    }
    e.swing_hand = true;
    true
}

pub(crate) fn tick(host: &mut dyn ClientHost) {
    if host.is_paused() {
        return;
    }
    let lines = rope::lines();
    if with(|s| s.riding.is_some()) {
        riding(host, &lines);
    }
    hover(host, &lines);
    let feet = grip(&*host).map(|g| g.0);
    with(|s| {
        s.ticks += 1;
        s.last = feet;
        for d in s.dots.values_mut() {
            d.ttl -= 1;
            d.prev = d.now;
            d.now = d.now.lerp(d.target, 0.5);
        }
        s.dots.retain(|_, d| d.ttl >= -8);
    });
    if host.mod_screen().is_none() {
        preview(host);
    }
}

fn hover(host: &dyn ClientHost, lines: &[(Id, Vec<DVec3>)]) {
    let item = held(host, Hand::Main);
    with(|s| s.hovering = None);
    if !matches!(item.as_str(), "create:wrench" | "minecraft:shears") {
        return;
    }
    let Some(player) = host.local_player() else { return };
    let e = player.entity();
    let (Some(eye), Some(look)) = (e.eye_position(host).map(DVec3::from_array), e.view_vector(host).map(DVec3::from_array)) else { return };
    let to = eye + look * reach(host);
    let point = match host.crosshair_target() {
        Some(CrosshairTarget::Entity { point, .. }) => Some(DVec3::from_array(point)),
        _ => looked(host).map(|l| l.0),
    };
    let best = point.map_or(f64::MAX, |p| p.distance_squared(eye));
    let found = raycast(lines, eye, to, best);
    let search = with(|s| {
        s.hovering = found;
        s.riding.is_none() && found.is_none()
    });
    let down = host.mapping("key.use").ok().flatten().is_some_and(|m| m.down);
    if !search || !down || e.is_shift_key_down(host) == Some(true) {
        return;
    }
    // `holdUseSearch`: лучи по пути, который игрок пролетел за тик.
    let Some((feet, _)) = grip(host) else { return };
    let moved = feet - with(|s| s.last).unwrap_or(feet);
    let length = moved.length().min(15.0);
    let dir = moved.normalize_or_zero();
    let mut i = 0.0;
    while i < length.max(0.01) {
        let off = -dir * i;
        if let Some(id) = raycast(lines, eye + off, to + off, best)
            && let Some((_, line)) = lines.iter().find(|l| l.0 == id)
            && can_start(host, line)
        {
            embark(host, id);
            tell(id, SWING);
            return;
        }
        i += STEP;
    }
}

/// `ridingTick`.
fn riding(host: &mut dyn ClientHost, lines: &[(Id, Vec<DVec3>)]) {
    if held(&*host, Hand::Main) != "create:wrench" {
        return disembark(&*host);
    }
    let Some(player) = host.local_player() else { return };
    let e = player.entity();
    let ground = e.on_ground(&*host) == Some(true);
    let (id, grounded, ticks) = with(|s| {
        s.grounded = if ground { s.grounded + 1 } else { 0 };
        (s.riding, s.grounded, s.ticks)
    });
    let Some(id) = id else { return };
    let line = lines.iter().find(|l| l.0 == id).map(|l| &l.1).filter(|l| l.len() > 1);
    let flying = player.abilities(&*host).is_some_and(|a| a.flying);
    let (Some(line), Some((_, top))) = (line, grip(&*host)) else { return disembark(&*host) };
    if grounded > 5 || flying || e.is_shift_key_down(&*host) == Some(true) {
        return disembark(&*host);
    }
    let v = DVec3::from_array(e.velocity(&*host).unwrap_or([0.0; 3]));
    let Some(kick) = pull(line, top, v, reach(&*host)) else { return disembark(&*host) };
    host.push_player(kick.as_vec3().to_array());
    if ticks % 10 == 0 {
        tell(id, RIDE);
    }
}

/// Прибавка к скорости за тик; None — игрок доехал до конца или отстал от верёвки.
fn pull(line: &[DVec3], top: DVec3, v: DVec3, reach: f64) -> Option<DVec3> {
    let (at, n) = closest(line, top);
    let end = at.distance_squared(*line.last()?) < 0.25;
    let start = at.distance_squared(line[0]) < 0.25;
    if v.length_squared() > 1e-8 {
        let along = v.normalize().dot(n);
        if end && along > 0.6 || start && along < -0.6 {
            return None;
        }
    }
    let diff = at - top;
    if diff.length_squared() > reach * reach {
        return None;
    }
    let assist = n * v.dot(n) * 0.04;
    let mut damp = v * -0.6;
    damp -= n * n.dot(damp);
    Some(damp + assist + diff * (diff.length().sqrt() * 0.3))
}

// ───────────────────────── связывание ─────────────────────────

fn state_of(host: &dyn ClientHost, cell: IVec3) -> String {
    let (body, local) = kinetics::client_key(cell);
    if body != 0 {
        return kinetics::client_block(body, local).unwrap_or_default();
    }
    host.local_player()
        .and_then(|p| p.entity().level(host))
        .and_then(|l| l.block_state(host, cell.to_array()))
        .and_then(|s| host.block_state_string(s))
        .unwrap_or_default()
}

fn dot(slot: i32, at: DVec3, width: f64, rgb: u32) {
    with(|s| {
        let d = s.dots.entry(slot).or_insert(Dot { prev: at, now: at, target: at, width, rgb, ttl: 0 });
        d.target = at;
        d.rgb = rgb;
        d.ttl = 1;
    });
}

/// `ClientRopeItemHandler.tick`.
fn preview(host: &mut dyn ClientHost) {
    let Some(player) = host.local_player() else { return };
    let living = LivingRef::new(player.entity());
    let Some(first) = [Hand::Main, Hand::Off]
        .into_iter()
        .filter_map(|h| living.hand_item(&*host, h))
        .filter(|s| s.item().id(&*host) == rope::COUPLING)
        .find_map(|s| rope::first_of(&s))
    else {
        return;
    };
    let e = player.entity();
    let (point, cell) = match host.crosshair_target() {
        Some(CrosshairTarget::Entity { .. }) if crate::client::aimed().is_none() => return,
        _ => match looked(&*host) {
            Some(l) => l,
            // Мимо — тоже `BlockHitResult`, на конце луча.
            None => {
                let (Some(eye), Some(look)) = (e.eye_position(&*host).map(DVec3::from_array), e.view_vector(&*host).map(DVec3::from_array)) else { return };
                let p = eye + look * (reach(&*host) - 1.0);
                (p, p.floor().as_ivec3())
            }
        },
    };
    let from = crate::client::seen_center(first);
    let near = from.distance_squared(point) < rope::max_range() * rope::max_range();
    let target = state_of(&*host, cell);
    let kind = kinetics::block_of(&target);
    let valid = near
        && cell != first
        && rope::is_holder(kind)
        && !rope::client_has_rope(cell)
        && !(kind == rope::WINCH && kinetics::block_of(&state_of(&*host, first)) == rope::WINCH);
    let rgb = if valid { LIME } else if near { ORANGE } else { RED };
    dot(-1, from, 1.0 / 3.0, rgb);
    let mut to = point;
    if valid {
        to = crate::client::seen_center(cell);
        dot(-2, to, 1.0 / 3.0, rgb);
        let back = (from - to).normalize_or_zero();
        for i in 0..from.distance(to).floor() as i32 {
            dot(i, to + back * i as f64, 1.0 / 8.0, rgb);
        }
    } else if !near {
        to = from + (to - from).normalize_or_zero() * (rope::max_range() - 0.5);
        dot(-2, to, 1.0 / 3.0, rgb);
    }
    let Some(key) = DUST.get() else { return };
    let c = [rgb >> 16 & 255, rgb >> 8 & 255, rgb & 255].map(|v| v as f32 / 255.0);
    for _ in 0..4 {
        host.add_particle(&ParticleOptions::dust(key.clone(), c, 1.0), from.lerp(to, crate::fx::rand()).to_array(), [0.0; 3]);
    }
}

pub(crate) fn draw(draw: &mut dyn WorldDrawContext, cam: DVec3, partial: f32) {
    let list: Vec<Prism> = with(|s| {
        s.dots
            .values()
            .map(|d| {
                let p = d.prev.lerp(d.now, f64::from(partial));
                Prism { a: p, b: p, width: d.width * create_outlines::opacity(d.ttl, partial), rgb: d.rgb }
            })
            .collect()
    });
    create_outlines::draw_prisms(draw, cam, list);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line() -> Vec<DVec3> {
        vec![DVec3::new(0.0, 10.0, 0.0), DVec3::new(10.0, 5.0, 0.0)]
    }

    #[test]
    fn ray_hits_only_the_rope_box_and_not_past_a_block() {
        let ropes = [((0, IVec3::ZERO), vec![DVec3::ZERO, DVec3::X * 10.0])];
        let (from, to) = (DVec3::new(5.0, 0.2, -4.0), DVec3::new(5.0, 0.2, 1.0));
        assert!(raycast(&ropes, from, to, f64::MAX).is_some());
        assert!(raycast(&ropes, from + DVec3::Y * 0.1, to + DVec3::Y * 0.1, f64::MAX).is_none());
        assert!(raycast(&ropes, from, to, 9.0).is_none());
    }

    #[test]
    fn rider_is_pulled_to_the_rope_and_leaves_at_its_end() {
        let l = line();
        let below = DVec3::new(5.0, 7.0, 0.0);
        let kick = pull(&l, below, DVec3::ZERO, 5.5).unwrap();
        assert!(kick.y > 0.0);
        // Вдоль верёвки скорость растёт на 4%, поперёк гаснет.
        let n = (l[1] - l[0]).normalize();
        let on = l[0].lerp(l[1], 0.5);
        assert!((pull(&l, on, n, 5.5).unwrap() - n * 0.04).length() < 1e-9);
        assert!(pull(&l, l[1], n, 5.5).is_none());
        assert!(pull(&l, l[1], -n, 5.5).is_some());
        assert!(pull(&l, below - DVec3::Y * 9.0, DVec3::ZERO, 5.5).is_none());
    }

    #[test]
    fn only_nearly_vertical_ropes_are_too_steep() {
        let at = |deg: f64| DVec3::new(deg.to_radians().cos(), -deg.to_radians().sin(), 0.0);
        assert!(!steep(at(84.0)));
        assert!(steep(at(86.0)));
    }
}
