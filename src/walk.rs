//! Столкновения игрока с телом в системе координат самого тела.
//!
//! Блоки тела в его локальной сетке — обычные коробки, как блоки мира. Поэтому коробка
//! игрока переносится в «кадр» тела: локальную сетку, повёрнутую на кратный 90° угол так,
//! что её ось, ближайшая к мировому верху, стала Y. В кадре игрок — обычная стоячая
//! коробка 0.6×1.8, и столкновения считаются как в ванилле: по осям, с шагом на 0.6.
//! Тело, лежащее на боку, для игрока — ровный пол; наклонное — ровный пол, по которому
//! горизонтальный ход игрока сохраняется, а высота меняется вместе с поверхностью.

use crate::physics::{BodyPose, Box6};
use crate::shape::BodyShape;
use rapier3d_f64::glamx::{DQuat, DVec3, IVec3};
use std::f64::consts::{FRAC_PI_2, PI};

/// Полуширина и рост коробки игрока.
pub const HALF: f64 = 0.3;
pub const HEIGHT: f64 = 1.8;
/// Допуск касания, как в ванилле.
const EPS: f64 = 1e-7;
/// Насколько коробка может зайти в блок тела и ещё считаться касающейся (тот же допуск у
/// выталкивания и у `overlaps`).
const TOUCH: f64 = 1e-6;
/// До какого наклона (косинус угла между верхом кадра и мировым верхом) по телу ходят как
/// по полу. Круче — игрок съезжает (гравитация тянет вниз по миру).
const WALK_COS: f64 = 0.7;
/// Насколько вверх выталкивать коробку игрока, оказавшуюся внутри тела (поворот тела под
/// игроком сменил ось кадра).
const MAX_LIFT: f64 = 0.75;
/// Насколько далеко в любую сторону выталкивать коробку, в которую въехало тело.
const MAX_PUSH: f64 = 1.6;

#[derive(Clone, Copy, Debug)]
pub struct Frame {
    origin: DVec3,
    /// Мир → кадр.
    to: DQuat,
    /// Локальная сетка → кадр (поворот на кратный 90° угол).
    snap: DQuat,
    /// Мировой верх в кадре.
    up: DVec3,
}

impl Frame {
    pub fn new(pose: &BodyPose) -> Self {
        let inv = pose.rotation.inverse();
        let u = inv * DVec3::Y;
        let a = u.abs();
        let snap = if a.y >= a.x && a.y >= a.z {
            if u.y > 0.0 { DQuat::IDENTITY } else { DQuat::from_rotation_x(PI) }
        } else if a.x >= a.z {
            if u.x > 0.0 { DQuat::from_rotation_z(FRAC_PI_2) } else { DQuat::from_rotation_z(-FRAC_PI_2) }
        } else if u.z > 0.0 {
            DQuat::from_rotation_x(-FRAC_PI_2)
        } else {
            DQuat::from_rotation_x(FRAC_PI_2)
        };
        let to = snap * inv;
        Frame { origin: pose.origin, to, snap, up: to * DVec3::Y }
    }
    pub fn point(&self, w: DVec3) -> DVec3 {
        self.to * (w - self.origin)
    }
    pub fn vector(&self, w: DVec3) -> DVec3 {
        self.to * w
    }
    pub fn world_vector(&self, c: DVec3) -> DVec3 {
        self.to.inverse() * c
    }
}

fn round(v: f64) -> f64 {
    (v * 1e9).round() / 1e9
}

/// Коробки тела в кадре, задевающие область `[lo, hi]` кадра.
fn boxes_in(shape: &BodyShape, snap: DQuat, lo: DVec3, hi: DVec3, out: &mut Vec<Box6>) {
    let inv = snap.inverse();
    let a = inv * lo;
    let b = inv * hi;
    let (llo, lhi) = (a.min(b), a.max(b));
    let c0 = llo.floor().max(shape.lo.as_dvec3());
    let c1 = lhi.floor().min(shape.hi.as_dvec3());
    if c0.x > c1.x || c0.y > c1.y || c0.z > c1.z {
        return;
    }
    let (c0, c1) = (c0.as_ivec3(), c1.as_ivec3());
    let volume = (c1 - c0 + IVec3::ONE).as_dvec3();
    if volume.x * volume.y * volume.z > 200_000.0 {
        return;
    }
    for x in c0.x..=c1.x {
        for y in c0.y..=c1.y {
            for z in c0.z..=c1.z {
                let c = IVec3::new(x, y, z);
                let Some(cell) = shape.cells.get(&c) else { continue };
                let base = c.as_dvec3();
                for bx in &cell.boxes {
                    let p = snap * (base + DVec3::new(bx[0], bx[1], bx[2]));
                    let q = snap * (base + DVec3::new(bx[3], bx[4], bx[5]));
                    let (blo, bhi) = (p.min(q), p.max(q));
                    let r = [round(blo.x), round(blo.y), round(blo.z), round(bhi.x), round(bhi.y), round(bhi.z)];
                    if r[3] > lo.x && r[0] < hi.x && r[4] > lo.y && r[1] < hi.y && r[5] > lo.z && r[2] < hi.z {
                        out.push(r);
                    }
                }
            }
        }
    }
}

/// Размер коробки сущности: полуширина и рост.
#[derive(Clone, Copy, Debug)]
pub struct Size {
    pub half: f64,
    pub height: f64,
}

pub const PLAYER: Size = Size { half: HALF, height: HEIGHT };

fn entity_box(feet: DVec3, size: Size) -> Box6 {
    [feet.x - size.half, feet.y, feet.z - size.half, feet.x + size.half, feet.y + size.height, feet.z + size.half]
}

fn offset(bb: &Box6, d: DVec3) -> Box6 {
    [bb[0] + d.x, bb[1] + d.y, bb[2] + d.z, bb[3] + d.x, bb[4] + d.y, bb[5] + d.z]
}

fn expand(bb: &Box6, d: DVec3) -> Box6 {
    let mut r = *bb;
    for (i, v) in [d.x, d.y, d.z].into_iter().enumerate() {
        if v < 0.0 {
            r[i] += v;
        } else {
            r[i + 3] += v;
        }
    }
    r
}

/// Ход коробки `bb` по оси `axis` на `d`, пока она не упрётся в коробку из `boxes`.
fn clip(boxes: &[Box6], bb: &Box6, axis: usize, mut d: f64) -> f64 {
    if d.abs() < EPS {
        return 0.0;
    }
    let (o1, o2) = ((axis + 1) % 3, (axis + 2) % 3);
    for b in boxes {
        if bb[o1 + 3] <= b[o1] + EPS || bb[o1] >= b[o1 + 3] - EPS || bb[o2 + 3] <= b[o2] + EPS || bb[o2] >= b[o2 + 3] - EPS {
            continue;
        }
        // Коробка, в которую уже зашли не глубже TOUCH, — ещё стена (выталкивание считает
        // «внутри» с того же допуска); глубже — ваниль её не замечает, чтобы выйти.
        if d > 0.0 && b[axis] >= bb[axis + 3] - TOUCH {
            d = d.min(b[axis] - bb[axis + 3]);
        } else if d < 0.0 && b[axis + 3] <= bb[axis] + TOUCH {
            d = d.max(b[axis + 3] - bb[axis]);
        }
    }
    d
}

/// Ванильный порядок: сначала Y, потом большая из горизонтальных осей.
fn collide_boxes(boxes: &[Box6], bb: &Box6, m: DVec3) -> DVec3 {
    let mut bb = *bb;
    let y = clip(boxes, &bb, 1, m.y);
    bb = offset(&bb, DVec3::new(0.0, y, 0.0));
    let (x, z);
    if m.x.abs() < m.z.abs() {
        z = clip(boxes, &bb, 2, m.z);
        bb = offset(&bb, DVec3::new(0.0, 0.0, z));
        x = clip(boxes, &bb, 0, m.x);
    } else {
        x = clip(boxes, &bb, 0, m.x);
        bb = offset(&bb, DVec3::new(x, 0.0, 0.0));
        z = clip(boxes, &bb, 2, m.z);
    }
    DVec3::new(x, y, z)
}

fn horizontal_sq(v: DVec3) -> f64 {
    v.x * v.x + v.z * v.z
}

/// Ход с шагом на ступеньку до `max_step`, как у ванильной сущности.
fn collide_step(boxes: &[Box6], bb: &Box6, m: DVec3, max_step: f64, on_ground: bool) -> DVec3 {
    let r = collide_boxes(boxes, bb, m);
    let blocked_h = m.x != r.x || m.z != r.z;
    let below = m.y != r.y && m.y < 0.0;
    if max_step <= 0.0 || !(on_ground || below) || !blocked_h {
        return r;
    }
    let mut best = collide_boxes(boxes, bb, DVec3::new(m.x, max_step, m.z));
    let up = collide_boxes(boxes, &expand(bb, DVec3::new(m.x, 0.0, m.z)), DVec3::new(0.0, max_step, 0.0));
    if up.y < max_step {
        let side = collide_boxes(boxes, &offset(bb, up), DVec3::new(m.x, 0.0, m.z)) + up;
        if horizontal_sq(side) > horizontal_sq(best) {
            best = side;
        }
    }
    if horizontal_sq(best) > horizontal_sq(r) + EPS {
        let down = collide_boxes(boxes, &offset(bb, best), DVec3::new(0.0, m.y - best.y, 0.0));
        return best + down;
    }
    r
}

/// Насколько поднять коробку, чтобы она вышла из тела (0 — не внутри; None — не выйти).
fn lift_out(boxes: &[Box6], bb: &Box6) -> Option<f64> {
    let inside = |bb: &Box6| {
        boxes
            .iter()
            .filter(|b| (0..3).all(|i| bb[i + 3] > b[i] + TOUCH && bb[i] < b[i + 3] - TOUCH))
            .map(|b| b[4] - bb[1])
            .fold(0.0f64, f64::max)
    };
    let mut lift = 0.0;
    for _ in 0..4 {
        let d = inside(&offset(bb, DVec3::new(0.0, lift, 0.0)));
        if d <= 0.0 {
            return Some(lift);
        }
        lift += d;
        if lift > MAX_LIFT {
            return None;
        }
    }
    None
}

/// Тело въехало в коробку (вращается, качается) и вверх её не вытолкнуть: самый короткий
/// сдвиг по осям кадра, выводящий её из тела (вверх — со скидкой, вниз — с наценкой).
/// None — внутри глубже `MAX_PUSH` в любую сторону.
fn push_out(boxes: &[Box6], bb: &Box6) -> Option<DVec3> {
    let overlapping = |bb: &Box6| boxes.iter().filter(|b| (0..3).all(|i| bb[i + 3] > b[i] + TOUCH && bb[i] < b[i + 3] - TOUCH)).copied().collect::<Vec<_>>();
    if overlapping(bb).is_empty() {
        return Some(DVec3::ZERO);
    }
    let mut best: Option<(f64, DVec3)> = None;
    for axis in 0..3 {
        for sign in [1.0f64, -1.0] {
            let mut unit = DVec3::ZERO;
            unit[axis] = sign;
            let mut d = 0.0;
            for _ in 0..8 {
                let cur = offset(bb, unit * d);
                let pen = overlapping(&cur)
                    .iter()
                    .map(|b| if sign > 0.0 { b[axis + 3] - cur[axis] } else { cur[axis + 3] - b[axis] })
                    .fold(0.0f64, f64::max);
                if pen <= 0.0 {
                    let cost = d * if axis == 1 && sign > 0.0 { 0.6 } else if axis == 1 { 2.0 } else { 1.0 };
                    if best.is_none_or(|b| cost < b.0) {
                        best = Some((cost, unit * d));
                    }
                    break;
                }
                d += pen + 1e-4;
                if d > MAX_PUSH {
                    break;
                }
            }
        }
    }
    best.map(|b| b.1)
}

/// Заходит ли коробка игрока со ступнями в `feet` (мир) в тело глубже `TOUCH`.
pub fn overlaps(shape: &BodyShape, pose: &BodyPose, feet: DVec3) -> bool {
    overlaps_box(shape, pose, feet, PLAYER)
}

/// То же для сущности размера `size`.
pub fn overlaps_box(shape: &BodyShape, pose: &BodyPose, feet: DVec3, size: Size) -> bool {
    let f = Frame::new(pose);
    let bb = entity_box(f.point(feet), size);
    let mut boxes = Vec::new();
    boxes_in(shape, f.snap, DVec3::new(bb[0], bb[1], bb[2]), DVec3::new(bb[3], bb[4], bb[5]), &mut boxes);
    boxes.iter().any(|b| (0..3).all(|i| bb[i + 3] > b[i] + TOUCH && bb[i] < b[i + 3] - TOUCH))
}

/// Стоит ли игрок (ступни `feet` в мире) на теле: под коробкой в кадре тело ближе `gap`.
pub fn rests_on(shape: &BodyShape, pose: &BodyPose, feet: DVec3, gap: f64) -> bool {
    rests_on_box(shape, pose, feet, PLAYER, gap)
}

/// То же для сущности размера `size`.
pub fn rests_on_box(shape: &BodyShape, pose: &BodyPose, feet: DVec3, size: Size, gap: f64) -> bool {
    let f = Frame::new(pose);
    let bb = entity_box(f.point(feet), size);
    let mut boxes = Vec::new();
    boxes_in(shape, f.snap, DVec3::new(bb[0], bb[1] - gap - 0.1, bb[2]), DVec3::new(bb[3], bb[1] + 0.1, bb[5]), &mut boxes);
    clip(&boxes, &bb, 1, -gap) > -gap + EPS
}

/// Ход игрока `m` (мир), ступни в `feet`, с учётом тела `shape` в позе `pose`.
pub fn collide(shape: &BodyShape, pose: &BodyPose, feet: DVec3, m: DVec3, max_step: f64, on_ground: bool) -> DVec3 {
    collide_box(shape, pose, feet, PLAYER, m, max_step, on_ground)
}

/// Ход `m` сущности размера `size` (ступни в `feet`) с учётом тела.
pub fn collide_box(shape: &BodyShape, pose: &BodyPose, feet: DVec3, size: Size, m: DVec3, max_step: f64, on_ground: bool) -> DVec3 {
    collide_box_hit(shape, pose, feet, size, m, max_step, on_ground).0
}

/// Что тело сделало с ходом: столкновения считаются в сетке тела, а не по разнице мировых
/// векторов (на наклонённом теле ход поворачивается, и это не удар).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hit {
    /// Ход остановлен вдоль «вертикали» тела (пол, потолок, ступенька, выталкивание).
    pub vertical: bool,
    /// Сущность встала на тело.
    pub ground: bool,
    /// Ход упёрся в стену тела.
    pub horizontal: bool,
}

impl Hit {
    pub fn or(self, o: Hit) -> Hit {
        Hit { vertical: self.vertical || o.vertical, ground: self.ground || o.ground, horizontal: self.horizontal || o.horizontal }
    }
}

/// Ход игрока с тем, что тело сделало с ним.
pub fn collide_hit(shape: &BodyShape, pose: &BodyPose, feet: DVec3, m: DVec3, max_step: f64, on_ground: bool) -> (DVec3, Hit) {
    collide_box_hit(shape, pose, feet, PLAYER, m, max_step, on_ground)
}

pub fn collide_box_hit(shape: &BodyShape, pose: &BodyPose, feet: DVec3, size: Size, m: DVec3, max_step: f64, on_ground: bool) -> (DVec3, Hit) {
    let f = Frame::new(pose);
    let mut bb = entity_box(f.point(feet), size);
    let reach = m.length() + max_step.max(0.0) + 1.0;
    let mut boxes = Vec::new();
    boxes_in(
        shape,
        f.snap,
        DVec3::new(bb[0], bb[1], bb[2]) - reach,
        DVec3::new(bb[3], bb[4], bb[5]) + reach,
        &mut boxes,
    );
    if boxes.is_empty() {
        return (m, Hit::default());
    }
    let push = match lift_out(&boxes, &bb) {
        Some(l) => DVec3::new(0.0, l, 0.0),
        None => push_out(&boxes, &bb).unwrap_or(DVec3::ZERO),
    };
    let lift = push.y.max(0.0);
    let side = push.x != 0.0 || push.z != 0.0 || push.y < 0.0;
    bb = offset(&bb, push);
    let grounded = (on_ground || lift > 0.0) && clip(&boxes, &bb, 1, -0.05) > -0.05 + EPS;
    let cm = if grounded && f.up.y > WALK_COS {
        // По телу идут как по полу: горизонтальный ход игрока ложится на плоскость тела,
        // сохраняя мировую горизонталь, а вертикальный (гравитация, прыжок) идёт по
        // нормали тела.
        let ch = f.vector(DVec3::new(m.x, 0.0, m.z));
        let t = ch - f.up * (ch.y / f.up.y);
        DVec3::new(t.x, m.y, t.z)
    } else {
        f.vector(m)
    };
    let r = collide_step(&boxes, &bb, cm, max_step, on_ground || grounded);
    if lift == 0.0 && !side && r == cm && !grounded {
        return (m, Hit::default());
    }
    let vertical = lift > 0.0 || push.y < 0.0 || (r.y - cm.y).abs() > 1e-9;
    let horizontal = side || (r.x - cm.x).abs() > 1e-9 || (r.z - cm.z).abs() > 1e-9;
    let hit = Hit { vertical, ground: lift > 0.0 || (vertical && cm.y < 0.0), horizontal };
    let walk = grounded && f.up.y > WALK_COS;
    let mut w = if walk && !hit.vertical {
        // Ничего не упёрлось по вертикали (прыжок): вертикаль хода — мировая, как у ванили,
        // а не по нормали тела.
        f.world_vector(DVec3::new(r.x + push.x, 0.0, r.z + push.z)) + DVec3::new(0.0, m.y, 0.0)
    } else {
        f.world_vector(r + push)
    };
    // Шум поворота не должен выглядеть как столкновение.
    for (wi, mi) in [(&mut w.x, m.x), (&mut w.y, m.y), (&mut w.z, m.z)] {
        if (*wi - mi).abs() < 1e-9 {
            *wi = mi;
        }
    }
    (w, hit)
}

/// Коробка выброшенного предмета.
pub const ITEM: Size = Size { half: 0.125, height: 0.25 };
/// Трение предмета, лежащего на теле (ванильное трение о землю: скользкость 0.6).
const ITEM_FRICTION: f64 = 0.6;
/// Ванильное сопротивление воздуха для предмета (скорость ×0.98 за тик).
const AIR_DRAG: f64 = 0.98;

/// Скорость, которую надо дать предмету (сервер, до его ванильного тика), чтобы его ход
/// `скорость − гравитация` учёл тела. Каждое тело — `(форма, поза тиком раньше, поза до шага
/// физики, поза после)`. Лежащий на теле предмет едет вместе с ним, а своё движение по телу
/// тормозит трением. None — тела ход не меняют.
pub fn item_velocity(bodies: &[(&BodyShape, &BodyPose, &BodyPose, &BodyPose)], p: DVec3, v: DVec3, size: Size, gravity: f64) -> Option<DVec3> {
    let mut disp = DVec3::ZERO;
    let mut last = DVec3::ZERO;
    let mut resting = false;
    for (shape, older, prev, cur) in bodies {
        if rests_on_box(shape, prev, p, size, 0.05) {
            resting = true;
            disp = crate::shape::carry_point(prev, cur, p) - p;
            // Сдвиг тела за прошлый тик — та часть скорости предмета, что досталась от тела.
            last = p - crate::shape::carry_point(prev, older, p);
            break;
        }
    }
    let m = if resting {
        // Скорость после прошлого тика уже умножена ванилью на сопротивление воздуха: без
        // поправки предмет на едущем теле понемногу отставал бы.
        DVec3::new((v.x / AIR_DRAG - last.x) * ITEM_FRICTION, v.y - gravity, (v.z / AIR_DRAG - last.z) * ITEM_FRICTION)
    } else {
        DVec3::new(v.x, v.y - gravity, v.z)
    };
    let start = p + disp;
    let mut r = m;
    for (shape, _, _, cur) in bodies {
        r = collide_box(shape, cur, start, size, r, 0.0, resting);
    }
    if !resting && r == m {
        return None;
    }
    let total = disp + r;
    Some(DVec3::new(total.x, total.y + gravity, total.z))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shape::CellShape;
    use std::collections::HashMap;

    fn slab(nx: i32, nz: i32) -> BodyShape {
        let mut cells = HashMap::new();
        for x in 0..nx {
            for z in 0..nz {
                cells.insert(IVec3::new(x, 0, z), CellShape::full());
            }
        }
        BodyShape::new(cells)
    }

    fn pose(rot: DQuat) -> BodyPose {
        BodyPose { origin: DVec3::new(0.0, 64.0, 0.0), rotation: rot, com_local: DVec3::ZERO }
    }

    /// Ступни игрока, стоящего на верхней грани плиты над локальной точкой (x, z).
    fn on_top(p: &BodyPose, x: f64, z: f64) -> DVec3 {
        p.to_world(DVec3::new(x, 1.0, z))
    }

    #[test]
    fn flat_body_is_a_floor() {
        let shape = slab(8, 8);
        let p = pose(DQuat::IDENTITY);
        let feet = DVec3::new(4.0, 65.0, 4.0);
        let r = collide(&shape, &p, feet, DVec3::new(0.2, -0.08, 0.0), 0.6, true);
        assert_eq!(r, DVec3::new(0.2, 0.0, 0.0));
        // В воздухе над телом — без изменений.
        let r = collide(&shape, &p, feet + DVec3::Y * 3.0, DVec3::new(0.2, -0.08, 0.0), 0.6, false);
        assert_eq!(r, DVec3::new(0.2, -0.08, 0.0));
        // Падение останавливается на поверхности.
        let r = collide(&shape, &p, feet + DVec3::Y * 0.5, DVec3::new(0.0, -1.0, 0.0), 0.6, false);
        assert!((r.y + 0.5).abs() < 1e-9, "{r}");
    }

    #[test]
    fn body_on_its_side_is_a_floor() {
        // Тело повёрнуто на 90° вокруг Z и чуть-чуть ещё: игрок идёт прямо, без рысканья.
        let shape = slab(1, 16);
        let p = pose(DQuat::from_rotation_z(FRAC_PI_2 + 0.01));
        // Верх тела теперь — грань его локальной +X (поворот вокруг Z уводит +X вверх).
        let f = Frame::new(&p);
        let top_x = if (f.to * p.rotation * DVec3::X).y > 0.0 { 1.0 } else { 0.0 };
        let feet = p.to_world(DVec3::new(top_x, 0.5, 2.0));
        let r = collide(&shape, &p, feet, DVec3::new(0.0, -0.08, 0.2), 0.6, true);
        assert!((r.z - 0.2).abs() < 1e-9 && r.x == 0.0, "{r}");
        assert!(r.y.abs() < 0.01, "{r}");
    }

    #[test]
    fn walking_up_a_slope_is_smooth() {
        let shape = slab(16, 4);
        let a = 20f64.to_radians();
        let p = pose(DQuat::from_rotation_z(a));
        let mut feet = on_top(&p, 2.0, 2.0);
        let mut last = None;
        for _ in 0..20 {
            let r = collide(&shape, &p, feet, DVec3::new(0.2, -0.08, 0.0), 0.6, true);
            assert!((r.x - 0.2).abs() < 1e-9 && r.z == 0.0, "{r}");
            assert!((r.y - 0.2 * a.tan()).abs() < 1e-6, "{r}");
            if let Some(l) = last {
                assert!((r.y - l as f64).abs() < 1e-9);
            }
            last = Some(r.y);
            feet += r;
        }
        // И вниз — так же ровно, не падая с уступов.
        for _ in 0..10 {
            let r = collide(&shape, &p, feet, DVec3::new(-0.2, -0.08, 0.0), 0.6, true);
            assert!((r.y + 0.2 * a.tan()).abs() < 1e-6, "{r}");
            feet += r;
        }
    }

    #[test]
    fn steps_onto_a_block_on_a_tilted_body() {
        let mut shape = slab(16, 4);
        // Полублок: на него шагают, на целый блок — нет.
        shape.cells.insert(IVec3::new(6, 1, 1), CellShape { boxes: vec![[0.0, 0.0, 0.0, 1.0, 0.5, 1.0]] });
        shape.cells.insert(IVec3::new(6, 1, 3), CellShape::full());
        shape = BodyShape::new(shape.cells);
        let p = pose(DQuat::from_rotation_z(0.1));
        let mut feet = on_top(&p, 4.0, 1.5);
        let mut top = 0.0f64;
        for _ in 0..12 {
            let r = collide(&shape, &p, feet, DVec3::new(0.2, -0.08, 0.0), 0.6, true);
            feet += r;
            top = top.max(Frame::new(&p).point(feet).y);
        }
        assert!((top - 1.5).abs() < 1e-6, "{top}");
        // Целый блок останавливает.
        let mut feet = on_top(&p, 4.0, 3.5);
        for _ in 0..20 {
            feet += collide(&shape, &p, feet, DVec3::new(0.2, -0.08, 0.0), 0.6, true);
        }
        assert!((Frame::new(&p).point(feet).x - 5.7).abs() < 1e-6, "{feet}");
    }

    #[test]
    fn item_lands_on_a_tilted_body_and_rides_with_it() {
        let shape = slab(8, 8);
        let p0 = pose(DQuat::from_rotation_z(0.2));
        // Предмет падает на тело и останавливается на нём.
        let mut p = p0.to_world(DVec3::new(4.0, 2.0, 4.0));
        let mut v = DVec3::ZERO;
        for _ in 0..40 {
            if let Some(nv) = item_velocity(&[(&shape, &p0, &p0, &p0)], p, v, ITEM, 0.04) {
                v = nv;
            }
            // Ванильный шаг предмета: гравитация, ход, сопротивление воздуха.
            v.y -= 0.04;
            p += v;
            v *= 0.98;
        }
        let top = Frame::new(&p0).point(p).y;
        assert!((top - 1.0).abs() < 1e-6, "{top}");
        // Тело едет по 0.3 блока за тик — предмет на нём едет следом (на старте чуть
        // отстаёт по инерции) и не падает.
        let start = Frame::new(&p0).point(p);
        let (mut older, mut prev) = (p0, p0);
        for _ in 0..10 {
            let mut cur = prev;
            cur.origin.x += 0.3;
            v = item_velocity(&[(&shape, &older, &prev, &cur)], p, v, ITEM, 0.04).unwrap();
            v.y -= 0.04;
            p += v;
            v *= 0.98;
            older = prev;
            prev = cur;
        }
        let end = Frame::new(&prev).point(p);
        assert!((end.y - 1.0).abs() < 1e-6, "{end}");
        assert!((end - start).length() < 1e-6, "{start} → {end}");
    }

    #[test]
    fn body_moved_into_player_pushes_sideways() {
        // Стена 1×3×1 въехала в игрока сбоку на 0.2 (вверх на 3 не вытолкнуть): его
        // выносит вбок, а не оставляет внутри.
        let mut cells = HashMap::new();
        for y in 0..3 {
            cells.insert(IVec3::new(0, y, 0), CellShape::full());
        }
        let shape = BodyShape::new(cells);
        let p = pose(DQuat::IDENTITY);
        let feet = DVec3::new(1.1, 64.0, 0.5);
        let r = collide(&shape, &p, feet, DVec3::ZERO, 0.6, true);
        assert!((r.x - 0.2).abs() < 1e-3 && r.y.abs() < 1e-6, "{r:?}");
    }

    #[test]
    fn frame_takes_the_axis_closest_to_up() {
        // Наклон больше 45° — полом становится боковая грань.
        let p = pose(DQuat::from_rotation_z(FRAC_PI_2 * 0.5 + 0.1));
        let f = Frame::new(&p);
        assert!((f.to * p.rotation * DVec3::X - DVec3::Y).length() < 1e-9);
        assert!(f.up.y > WALK_COS);
        let shape = slab(4, 4);
        assert!(rests_on(&shape, &pose(DQuat::IDENTITY), DVec3::new(2.0, 65.0, 2.0), 0.05));
        assert!(!rests_on(&shape, &pose(DQuat::IDENTITY), DVec3::new(2.0, 65.2, 2.0), 0.05));
    }
}
