//! Подшипник на вращающейся постройке держит свою часть ровно. Перенос из Create 6.0.10 (MIT):
//! `StabilizedContraption`, `StabilizedBearingMovementBehaviour`, `Contraption.moveBearing`,
//! `Contraption.onEntityCreated` (под-постройки), `canBeStabilized` построек подшипника, часов и
//! вагонетки, `OrientedContraptionEntity.updateOrientation` (ветка `StabilizedContraption`).
//!
//! Часть перед таким подшипником — отдельное тело на шарнире постройки; мотор шарнира крутит
//! его навстречу постройке. У поршня, шкива, каретки, лифта и поезда подшипник ничего не
//! держит: блоки перед ним едут с постройкой.

use crate::create::{self, GlueBox};
use crate::physics::BodyPose;
use crate::{LevelWorld, Settle, State, SubLevel, bearing, contraption, kinetics, settle_body, transport};
use mod_api::{Host, LevelRef, ServerHost};
use rapier3d_f64::glamx::{DQuat, DVec3, IVec3};
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex, MutexGuard};

/// `sub.bearing_x` тела, которое держат ровно.
pub(crate) const MARK: IVec3 = IVec3::new(0, 0, 1);

/// `canBeStabilized(facing, pos)`: держит ли постройка подшипник `pos` ровно.
pub(crate) type Steady<'a> = &'a dyn Fn(IVec3, IVec3) -> bool;

/// Постройки, где ничего не держится ровно.
pub(crate) const NONE: Steady<'static> = &|_, _| false;

/// `BearingContraption.canBeStabilized`: `f` — куда смотрит подшипник постройки, `anchor` — её
/// первая клетка.
pub(crate) fn on_bearing(f: IVec3, anchor: IVec3) -> impl Fn(IVec3, IVec3) -> bool {
    move |facing, pos| !(facing == -f && pos == anchor) && (facing == f || facing == -f)
}

/// `ClockworkContraption.canBeStabilized`.
pub(crate) fn on_clock(f: IVec3, anchor: IVec3) -> impl Fn(IVec3, IVec3) -> bool {
    move |facing, pos| pos != anchor && pos + facing != anchor && (facing == f || facing == -f)
}

pub(crate) fn is(sub: &SubLevel) -> bool {
    sub.bearing.is_some() && sub.bearing_x == MARK
}

/// Часть, которую постройка держит ровно, ещё блоками.
pub(crate) struct Part {
    pos: IVec3,
    f: IVec3,
    cells: Vec<IVec3>,
    glue: Vec<GlueBox>,
}

/// Найти части перед подшипниками постройки `cells` (`onEntityCreated`). `seen` — занятые клетки.
#[allow(clippy::too_many_arguments)]
pub(crate) fn find(host: &dyn Host, level: LevelRef, glue: &[GlueBox], running: &dyn Fn(IVec3) -> bool, cells: &[IVec3], seen: &mut HashSet<IVec3>, steady: Steady<'_>) -> Vec<Part> {
    let mut out = Vec::new();
    for &pos in cells {
        let s = transport::state_at(host, level, pos);
        if kinetics::block_of(&s) != bearing::MECHANICAL {
            continue;
        }
        let Some(f) = transport::facing_vec(&s).filter(|f| steady(*f, pos)) else { continue };
        // Блоки постройки к этому времени уже сняты: искать только среди оставшихся.
        let mut mine: HashSet<IVec3> = seen.iter().chain(cells).copied().collect();
        let search = contraption::Search { host, level, glue, running, loose: false, steady: NONE };
        let Ok((part, used)) = search.collect(&[pos + f], &mut mine, None) else { continue };
        if part.is_empty() {
            continue;
        }
        seen.extend(part.iter().copied());
        out.push(Part { pos, f, cells: part, glue: used });
    }
    out
}

/// Сделать из частей тела на шарнирах постройки `parent`; `min` — её клетка 0 до сборки.
pub(crate) fn attach(host: &mut dyn ServerHost, st: &mut State, dim: &str, parent: u64, min: IVec3, parts: Vec<Part>, on_body: bearing::OnBody) {
    for part in parts {
        // Родитель постройки мог сдвинуться с начала сборки.
        let now = match on_body {
            Some((id, base, _)) => match st.world(dim).scene.pose(id) {
                Some(p) => Some((id, base, p)),
                None => return,
            },
            None => None,
        };
        let Some(base) = st.world(dim).subs.get(&parent).and_then(|s| s.plot) else { return };
        let Ok((child, cmin)) = bearing::make_body(host, st, dim, part.pos, &part.cells, now) else { continue };
        let at = base + (part.pos - min);
        let start = part.pos + part.f - cmin;
        let world = st.world(dim);
        if let Some(sub) = world.subs.get_mut(&child) {
            sub.bearing = Some((at, start));
            sub.bearing_x = MARK;
            sub.bearing_glue = part.glue.iter().map(|b| b.shift(-cmin)).collect();
        }
        bearing::hold(world, dim, at, part.f, parent, (part.pos - min).as_dvec3() + 0.5, child, start);
        world.scene.set_no_world(child, true);
        for b in part.glue {
            create::remove_glue(host, dim, b);
        }
    }
}

/// Поворот части вокруг оси `f` подшипника, при котором она стоит ровно на постройке с
/// поворотом `r`. Вертикальная ось держит направление, горизонтальная — верх.
fn level_angle(r: DQuat, f: DVec3) -> f64 {
    let keep = if f.y.abs() > 0.5 { DVec3::Z } else { DVec3::Y };
    let seen = r.inverse() * keep;
    f.dot(keep.cross(seen)).atan2(keep.dot(seen))
}

/// На сколько повёрнута постройка подшипника или часов вокруг оси `f` (в сетке постройки).
fn turned(world: &LevelWorld, parent: u64, f: DVec3) -> Option<f64> {
    let sub = world.subs.get(&parent)?;
    let (at, _) = sub.bearing?;
    let around = |key: u64| -> Option<f64> {
        let r = world.scene.pose(world.scene.hinge_child(key)?)?.rotation;
        let axis = r.inverse() * world.scene.slider_axis(key)?;
        Some(world.scene.hinge_angle(key)? * axis.dot(f).signum())
    };
    let own = around(bearing::joint_key(at, sub.bearing_x.x))?;
    // Минутная стрелка стоит на часовой.
    let under = if sub.bearing_x.x == 1 { around(bearing::joint_key(at, 0)).unwrap_or(0.0) } else { 0.0 };
    Some(own + under)
}

/// Нужный угол шарнира части.
fn target(world: &LevelWorld, parent: u64, f: DVec3) -> Option<f64> {
    if world.subs.get(&parent)?.cart.is_some() {
        return Some(level_angle(world.scene.pose(parent)?.rotation, f));
    }
    turned(world, parent, f).map(|a| -a)
}

fn wrap(a: f64) -> f64 {
    use std::f64::consts::{PI, TAU};
    (a + PI).rem_euclid(TAU) - PI
}

/// Части построек по телам построек: стоит часть — стоит и постройка
/// (`AbstractContraptionEntity.tickActors`).
static PARTS: LazyLock<Mutex<HashMap<(String, u64), Vec<u64>>>> = LazyLock::new(Mutex::default);

fn parts() -> MutexGuard<'static, HashMap<(String, u64), Vec<u64>>> {
    PARTS.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn parts_of(dim: &str, body: u64) -> Vec<u64> {
    parts().get(&(dim.to_owned(), body)).cloned().unwrap_or_default()
}

/// Запомнить части построек измерения (раз в тик).
pub(crate) fn note(dim: &str, world: &LevelWorld) {
    let mut p = parts();
    p.retain(|(d, _), _| d != dim);
    for (id, sub) in world.subs.iter().filter(|(_, s)| is(s)) {
        if let Some((parent, _)) = sub.bearing.and_then(|(at, _)| bearing::parent_of(world, at, *id)) {
            p.entry((dim.to_owned(), parent)).or_default().push(*id);
        }
    }
}

pub(crate) fn clear() {
    parts().clear();
}

/// Тик шарнира `key` части на постройке `parent`: держать ровно.
pub(crate) fn tick(world: &mut LevelWorld, key: u64, parent: u64, f: IVec3) {
    let f = f.as_dvec3();
    let (Some(want), Some(now), Some(pose)) = (target(world, parent, f), world.scene.hinge_angle(key), world.scene.pose(parent)) else {
        world.scene.set_hinge_speed(key, 0.0);
        return;
    };
    // Постройка вертится сама по себе (не вместе с телом, на котором её подшипник).
    let carrier = world.subs.get(&parent).and_then(|s| s.bearing).and_then(|(at, _)| bearing::parent_of(world, at, parent)).map_or(DVec3::ZERO, |(id, _)| world.scene.angvel(id));
    let spin = (world.scene.angvel(parent) - carrier).dot(pose.rotation * f);
    world.scene.set_hinge_speed(key, (wrap(want - now) * 12.0).clamp(-6.0, 6.0) - spin);
}

/// Куда встанут части, когда постройка `parent` встанет блоками: тело, начало сетки, поворот.
pub(crate) fn plan(world: &LevelWorld, parent: u64) -> Vec<(u64, IVec3, DVec3, DQuat)> {
    let Some((base, pose)) = world.subs.get(&parent).and_then(|s| s.plot).zip(world.scene.pose(parent)) else { return Vec::new() };
    let mut out: Vec<_> = world
        .subs
        .iter()
        .filter(|(_, s)| is(s))
        .filter_map(|(id, s)| {
            let (at, start) = s.bearing?;
            if !world.subs[&parent].visuals.iter().any(|v| base + v.local == at) {
                return None;
            }
            let axis = pose.rotation.inverse() * world.scene.slider_axis(bearing::joint_key(at, 0))?;
            let rotation = pose.rotation * DQuat::from_axis_angle(axis, target(world, parent, axis)?);
            let hinge = pose.to_world((at - base).as_dvec3() + 0.5 + axis * 0.5);
            let origin = hinge - rotation * (start.as_dvec3() + 0.5 - axis * 0.5);
            Some((*id, at, origin, rotation))
        })
        .collect();
    out.sort_by_key(|x| x.0);
    out
}

/// Постройка встала блоками — части за ней (`AbstractContraptionEntity.disassemble`). `carrier` —
/// тело, на участок которого она встала (None — в мир).
pub(crate) fn release(host: &mut dyn ServerHost, dim: &str, world: &mut LevelWorld, level: LevelRef, parts: Vec<(u64, IVec3, DVec3, DQuat)>, carrier: Option<(u64, IVec3)>) {
    for (id, at, origin, rotation) in parts {
        world.scene.remove_hinge(bearing::joint_key(at, 0));
        bearing::forget(dim, at);
        world.scene.set_pose(id, origin, rotation);
        let ok = match carrier {
            Some((body, base)) => bearing::merge_into(host, dim, world, level, id, body, base, true, false),
            None => settle_body(host, dim, world, id, Settle::Force),
        };
        // Место не загружено: остаётся телом, но уже ничьим.
        if !ok && let Some(sub) = world.subs.get_mut(&id) {
            sub.bearing = None;
            sub.bearing_x = IVec3::ZERO;
        }
    }
}

// ───────────────────────── клиент ─────────────────────────

/// Верх подшипника без своей части (`StabilizedBearingVisual`): угол вокруг `f`, при котором он
/// стоит ровно. `anchor` — первая клетка постройки подшипника, `on` — куда тот смотрит в сетке
/// постройки, `angle` — насколько повёрнута постройка вокруг `on`.
pub(crate) fn top_angle(f: IVec3, cell: IVec3, anchor: IVec3, on: IVec3, angle: f64) -> f64 {
    if on_bearing(on, anchor)(f, cell) { -angle * (on * f).element_sum() as f64 } else { 0.0 }
}

/// То же на вагонетке.
pub(crate) fn cart_top_angle(f: IVec3, pose: &BodyPose) -> f64 {
    level_angle(pose.rotation, f.as_dvec3())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bearing_is_stabilised_only_along_the_parent_axis() {
        let steady = on_bearing(IVec3::X, IVec3::ZERO);
        assert!(steady(IVec3::X, IVec3::new(0, 3, 0)));
        assert!(steady(IVec3::NEG_X, IVec3::new(0, 3, 0)));
        assert!(!steady(IVec3::Y, IVec3::new(0, 3, 0)));
        // Подшипник, прижатый к подшипнику постройки.
        assert!(!steady(IVec3::NEG_X, IVec3::ZERO));
        let clock = on_clock(IVec3::Z, IVec3::ZERO);
        assert!(!clock(IVec3::Z, IVec3::ZERO));
        assert!(!clock(IVec3::Z, IVec3::NEG_Z));
        assert!(clock(IVec3::Z, IVec3::new(2, 0, 0)));
    }

    #[test]
    fn a_vertical_bearing_keeps_its_heading_on_a_turning_cart() {
        for (yaw, up) in [(0.4, 1.0), (3.1, 1.0), (-2.0, -1.0)] {
            let f = DVec3::Y * up;
            let r = DQuat::from_rotation_y(yaw);
            let part = r * DQuat::from_axis_angle(f, level_angle(r, f));
            assert!((part * DVec3::Z - DVec3::Z).length() < 1e-9, "{yaw}");
        }
    }

    #[test]
    fn a_horizontal_bearing_follows_the_cart_heading_and_stays_upright() {
        let f = DVec3::X;
        let r = DQuat::from_rotation_y(3.0) * DQuat::from_rotation_x(0.5);
        let part = r * DQuat::from_axis_angle(f, level_angle(r, f));
        assert!((part * DVec3::Y - DVec3::Y).length() < 1e-9);
        assert!((part * DVec3::X - r * DVec3::X).length() < 1e-9);
    }

    /// Вагонетка: тяжёлая кабина не опрокидывает лёгкую постройку и сама стоит ровно.
    #[test]
    fn a_heavy_cabin_does_not_tilt_the_carts_contraption() {
        let mut world = LevelWorld::new();
        let block = |y: i32, m: &str| crate::physics::BlockSpec { local: IVec3::new(0, y, 0), boxes: vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]], material: crate::material_for(m) };
        let at = DVec3::new(0.0, 100.0, 0.0);
        let cart = world.scene.add_body(&[block(0, "minecraft:slime_block"), block(1, "minecraft:slime_block")], at, DQuat::IDENTITY, DVec3::ZERO, DVec3::ZERO).unwrap();
        let cabin = world.scene.add_body(&[block(0, "minecraft:gold_block")], at + DVec3::new(0.0, 1.0, 1.0), DQuat::IDENTITY, DVec3::ZERO, DVec3::ZERO).unwrap();
        world.scene.set_carried(cart, true);
        world.scene.set_no_world(cabin, true);
        let key = bearing::joint_key(IVec3::new(0, 1, 0), 0);
        assert!(world.scene.add_hinge(key, Some(cart), cabin, DVec3::new(0.5, 1.5, 1.0), DVec3::new(0.5, 0.5, 0.0), DVec3::Z));
        for t in 0..200 {
            let v = if (t / 25) % 2 == 0 { 8.0 } else { -8.0 };
            world.scene.set_velocity(cart, DVec3::X * v, DVec3::ZERO);
            tick(&mut world, key, cart, IVec3::Z);
            world.scene.step(0.05, 4);
            let (a, b) = (world.scene.pose(cart).unwrap(), world.scene.pose(cabin).unwrap());
            assert!((a.rotation * DVec3::Y - DVec3::Y).length() < 1e-6 && (a.origin.y - 100.0).abs() < 1e-6, "тик {t}: {a:?}");
            let up = b.rotation * DVec3::Y;
            assert!((up - DVec3::Y).length() < 0.15, "тик {t}: {up}");
            assert!((b.origin - a.origin - DVec3::new(0.0, 1.0, 1.0)).length() < 0.2, "тик {t}");
        }
    }

    /// Колесо обозрения: кабина на шарнире крутящегося колеса остаётся вертикальной.
    #[test]
    fn a_cabin_stays_upright_on_a_spinning_wheel() {
        let mut world = LevelWorld::new();
        let block = |x: i32| crate::physics::BlockSpec { local: IVec3::new(x, 0, 0), boxes: vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]], material: crate::material_for("minecraft:stone") };
        let wheel_at = DVec3::new(0.0, 100.0, 0.0);
        let wheel = world.scene.add_body(&[block(0), block(1), block(2), block(3)], wheel_at, DQuat::IDENTITY, DVec3::ZERO, DVec3::ZERO).unwrap();
        let cabin = world.scene.add_body(&[block(0)], wheel_at + DVec3::new(3.0, 0.0, 1.0), DQuat::IDENTITY, DVec3::ZERO, DVec3::ZERO).unwrap();
        let hub = IVec3::new(0, 100, -1);
        let mut sub = SubLevel::new(Vec::new(), DVec3::ZERO);
        sub.bearing = Some((hub, IVec3::ZERO));
        world.subs.insert(wheel, sub);
        let (main, own) = (bearing::joint_key(hub, 0), bearing::joint_key(IVec3::new(3, 0, 0), 0));
        assert!(world.scene.add_hinge(main, None, wheel, hub.as_dvec3() + DVec3::new(0.5, 0.5, 1.0), DVec3::new(0.5, 0.5, 0.0), DVec3::Z));
        assert!(world.scene.add_hinge(own, Some(wheel), cabin, DVec3::new(3.5, 0.5, 1.0), DVec3::new(0.5, 0.5, 0.0), DVec3::Z));
        let mut worst: f64 = 0.0;
        for t in 0..200 {
            world.scene.set_hinge_speed(main, 1.6);
            tick(&mut world, own, wheel, IVec3::Z);
            world.scene.step(0.05, 4);
            if t > 20 {
                worst = worst.max(crate::physics::rel_angle(DQuat::IDENTITY, world.scene.pose(cabin).unwrap().rotation, DVec3::Z).abs());
            }
        }
        assert!(world.scene.hinge_angle(main).unwrap().abs() > 0.1, "колесо крутится");
        assert!(worst < 0.1, "кабина наклонилась на {worst}");
    }
}
