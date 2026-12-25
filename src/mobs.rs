//! Сервер: мобы и тела.
//!
//! Мобы сталкиваются только с блоками мира, тел они не видят. Поэтому:
//!  * в начале тика мобов (миксин `mob_tick` в `Game::tick_mobs`) моб, стоящий на теле,
//!    переносится вместе с телом и считается стоящим на земле (ходит как по земле,
//!    прыгает, не копит скорость падения);
//!  * каждый его ход (хук `entity_move`) упирается в тела, как ход игрока на клиенте
//!    (`walk::collide_box_hit`), со ступеньками.
//!
//! Тела для этого публикуются каждый тик (`publish`), без блокировки состояния мода:
//! ход моба может случиться, пока оно занято (поршень на участке толкает сущность).

use crate::physics::BodyPose;
use crate::shape::BodyShape;
use crate::walk;
use rapier3d_f64::glamx::DVec3;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Тело для столкновений мобов: форма и позы до и после шага физики этого тика.
#[derive(Clone)]
pub struct MobBody {
    pub shape: Arc<BodyShape>,
    pub prev: BodyPose,
    pub cur: BodyPose,
    pub lo: DVec3,
    pub hi: DVec3,
}

static BODIES: Mutex<Option<HashMap<String, Vec<MobBody>>>> = Mutex::new(None);

/// Моб рядом с телами: где он сейчас (в этом тике), его размер, ступенька и стоит ли на теле.
#[derive(Clone, Debug)]
struct Mover {
    dim: String,
    feet: DVec3,
    size: walk::Size,
    step: f64,
    on_body: bool,
}

static MOVERS: Mutex<Option<HashMap<u32, Mover>>> = Mutex::new(None);

pub fn publish(dim: &str, bodies: Vec<MobBody>) {
    let mut g = BODIES.lock().unwrap_or_else(|e| e.into_inner());
    let map = g.get_or_insert_with(HashMap::new);
    if bodies.is_empty() {
        map.remove(dim);
    } else {
        map.insert(dim.to_owned(), bodies);
    }
}

pub fn clear() {
    *BODIES.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *MOVERS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn near(b: &MobBody, lo: DVec3, hi: DVec3) -> bool {
    !(b.hi.x < lo.x || b.lo.x > hi.x || b.hi.y < lo.y || b.lo.y > hi.y || b.hi.z < lo.z || b.lo.z > hi.z)
}

/// Что поправить мобу перед его тиком.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MobFix {
    /// Новая позиция (тело под мобом сдвинулось и унесло его).
    pub position: Option<[f64; 3]>,
    /// Моб стоит на теле: на земле, падение обнулить.
    pub on_body: bool,
}

/// Начало тика моба `id` в измерении `dim`: ступни `feet`, ширина и высота `size`,
/// ступенька `step`. None — тел рядом нет, ничего не менять.
pub fn mob_pre(dim: &str, id: u32, feet: [f64; 3], size: [f64; 2], step: f64) -> Option<MobFix> {
    let bodies = BODIES.lock().unwrap_or_else(|e| e.into_inner());
    let mut movers = MOVERS.lock().unwrap_or_else(|e| e.into_inner());
    let movers = movers.get_or_insert_with(HashMap::new);
    let list = bodies.as_ref().and_then(|m| m.get(dim));
    let mut feet = DVec3::from_array(feet);
    let size = walk::Size { half: size[0] / 2.0, height: size[1] };
    let margin = DVec3::new(size.half + 3.0, 3.0, size.half + 3.0);
    let close: Vec<&MobBody> = list.map(|l| l.iter().filter(|b| near(b, feet - margin, feet + margin + DVec3::Y * size.height)).collect()).unwrap_or_default();
    if close.is_empty() {
        movers.remove(&id);
        return None;
    }
    // Стоял на теле — тело несёт его с собой.
    let was_on = movers.get(&id).is_some_and(|m| m.on_body && m.dim == dim);
    let mut moved = None;
    if was_on {
        if let Some(b) = close.iter().find(|b| walk::rests_on_box(&b.shape, &b.prev, feet, size, 0.1)) {
            let to = b.cur.to_world(b.prev.to_local(feet));
            if to.distance_squared(feet) > 1e-10 {
                feet = to;
                moved = Some(to.to_array());
            }
        }
    }
    let on_body = close.iter().any(|b| walk::rests_on_box(&b.shape, &b.cur, feet, size, 0.05));
    movers.insert(id, Mover { dim: dim.to_owned(), feet, size, step, on_body });
    Some(MobFix { position: moved, on_body })
}

/// Ход моба `id` на `delta` (хук `entity_move`): упереть его в тела. None — моб не у тел.
pub fn mob_move(id: u32, delta: [f64; 3]) -> Option<[f64; 3]> {
    let mut movers = MOVERS.lock().unwrap_or_else(|e| e.into_inner());
    let mover = movers.as_mut()?.get_mut(&id)?;
    let bodies = BODIES.lock().unwrap_or_else(|e| e.into_inner());
    let list = bodies.as_ref()?.get(&mover.dim)?;
    let mut m = DVec3::from_array(delta);
    if !m.is_finite() {
        return None;
    }
    let reach = m.length() + mover.step + 1.0;
    let lo = mover.feet - DVec3::new(mover.size.half + reach, reach, mover.size.half + reach);
    let hi = mover.feet + DVec3::new(mover.size.half + reach, mover.size.height + reach, mover.size.half + reach);
    let mut hit = walk::Hit::default();
    for b in list.iter().filter(|b| near(b, lo, hi)) {
        let (r, h) = walk::collide_box_hit(&b.shape, &b.cur, mover.feet, mover.size, m, mover.step, mover.on_body);
        m = r;
        hit = hit.or(h);
    }
    mover.feet += m;
    if hit.ground {
        mover.on_body = true;
    }
    (m != DVec3::from_array(delta)).then_some(m.to_array())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shape::CellShape;
    use rapier3d_f64::glamx::{DQuat, IVec3};

    #[test]
    fn mob_stands_on_a_body_and_is_carried() {
        let mut cells = Vec::new();
        for x in 0..4 {
            for z in 0..4 {
                cells.push((IVec3::new(x, 0, z), CellShape { boxes: vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]] }));
            }
        }
        let shape = Arc::new(BodyShape::new(cells.into_iter().collect()));
        let pose = |x: f64| BodyPose { origin: DVec3::new(x, 64.0, 0.0), rotation: DQuat::IDENTITY, com_local: DVec3::ZERO };
        let body = |prev: f64, cur: f64| {
            let (lo, hi) = shape.world_aabb(&pose(cur));
            MobBody { shape: shape.clone(), prev: pose(prev), cur: pose(cur), lo, hi }
        };
        publish("t", vec![body(0.0, 0.0)]);
        // Зомби падает на тело: ход вниз обрезается на его верхе.
        let fix = mob_pre("t", 5, [2.0, 65.5, 2.0], [0.6, 1.95], 0.6).unwrap();
        assert!(!fix.on_body);
        let m = mob_move(5, [0.0, -1.0, 0.0]).unwrap();
        assert!((m[1] + 0.5).abs() < 1e-9, "{m:?}");
        // Следующий тик: стоит на теле; тело уехало на 0.5 по X — и он с ним.
        publish("t", vec![body(0.0, 0.5)]);
        let fix = mob_pre("t", 5, [2.0, 65.0, 2.0], [0.6, 1.95], 0.6).unwrap();
        assert!(fix.on_body);
        assert_eq!(fix.position, Some([2.5, 65.0, 2.0]));
        // Вдали от тел — ничего.
        assert_eq!(mob_pre("t", 6, [100.0, 65.0, 0.0], [0.6, 1.95], 0.6), None);
        assert_eq!(mob_move(6, [0.0, -1.0, 0.0]), None);
        clear();
    }
}
