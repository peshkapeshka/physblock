//! Геометрия тела без физического движка: то, что нужно клиенту.
//!
//! Клиент получает от сервера форму тела (клетки его локальной сетки и коробки в них)
//! и его позу каждый тик. По ним он:
//!  * находит, куда смотрит прицел (точная клетка и грань в локальной сетке тела);
//!  * сталкивает с ним игрока (модуль `walk`);
//!  * переносит игрока, стоящего на теле, вместе с ним.

use crate::physics::{BodyPose, Box6};
use rapier3d_f64::glamx::{DQuat, DVec3, IVec3};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub struct CellShape {
    /// Коробки относительно угла клетки (0..1). Пусто — у блока нет коллизии.
    pub boxes: Vec<Box6>,
}

impl CellShape {
    pub fn full() -> Self {
        Self { boxes: vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]] }
    }
}

#[derive(Clone, Debug, Default)]
pub struct BodyShape {
    pub cells: HashMap<IVec3, CellShape>,
    pub lo: IVec3,
    /// Включительно.
    pub hi: IVec3,
}

impl BodyShape {
    pub fn new(cells: HashMap<IVec3, CellShape>) -> Self {
        let mut lo = IVec3::splat(i32::MAX);
        let mut hi = IVec3::splat(i32::MIN);
        for c in cells.keys() {
            lo = lo.min(*c);
            hi = hi.max(*c);
        }
        if cells.is_empty() {
            lo = IVec3::ZERO;
            hi = IVec3::ZERO;
        }
        Self { cells, lo, hi }
    }

    /// Мировые границы тела в позе `pose`.
    pub fn world_aabb(&self, pose: &BodyPose) -> (DVec3, DVec3) {
        let a = self.lo.as_dvec3();
        let b = self.hi.as_dvec3() + 1.0;
        let mut lo = DVec3::splat(f64::MAX);
        let mut hi = DVec3::splat(f64::MIN);
        for i in 0..8 {
            let c = DVec3::new(
                if i & 1 == 0 { a.x } else { b.x },
                if i & 2 == 0 { a.y } else { b.y },
                if i & 4 == 0 { a.z } else { b.z },
            );
            let w = pose.to_world(c);
            lo = lo.min(w);
            hi = hi.max(w);
        }
        (lo, hi)
    }

    /// Отрезки луча `o + t·d` (локальные координаты, t в [0, tmax]), лежащие внутри формы.
    /// `solid_only` — только блоки с коллизией; иначе блок без коллизии считается целым
    /// кубом (в него можно прицелиться). Каждый отрезок: (t входа, t выхода, клетка,
    /// нормаль грани входа в локальной сетке). Отрезки по возрастанию t, не слитые.
    pub fn segments(&self, o: DVec3, d: DVec3, tmax: f64, solid_only: bool) -> Vec<(f64, f64, IVec3, IVec3)> {
        let mut out = Vec::new();
        // Обрезать луч границами формы.
        let lo = self.lo.as_dvec3();
        let hi = self.hi.as_dvec3() + 1.0;
        let Some((mut t0, t1, _)) = slab(o, d, lo, hi) else { return out };
        let t1 = t1.min(tmax);
        t0 = t0.max(0.0);
        if t0 > t1 {
            return out;
        }
        // DDA (Amanatides–Woo) по клеткам.
        let start = o + d * (t0 + 1e-9);
        let mut cell = start.floor().as_ivec3().clamp(self.lo, self.hi);
        let step = IVec3::new(sgn(d.x), sgn(d.y), sgn(d.z));
        let next_boundary = |c: i32, s: i32| if s > 0 { (c + 1) as f64 } else { c as f64 };
        let mut t_max = DVec3::new(
            axis_t(o.x, d.x, next_boundary(cell.x, step.x)),
            axis_t(o.y, d.y, next_boundary(cell.y, step.y)),
            axis_t(o.z, d.z, next_boundary(cell.z, step.z)),
        );
        let t_delta = DVec3::new(inv_abs(d.x), inv_abs(d.y), inv_abs(d.z));
        let mut guard = 0;
        loop {
            guard += 1;
            if guard > 4096 {
                break;
            }
            if let Some(shape) = self.cells.get(&cell) {
                let base = cell.as_dvec3();
                let full = [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]];
                let boxes: &[Box6] = if shape.boxes.is_empty() {
                    if solid_only { &[] } else { &full }
                } else {
                    &shape.boxes
                };
                for b in boxes {
                    let blo = base + DVec3::new(b[0], b[1], b[2]);
                    let bhi = base + DVec3::new(b[3], b[4], b[5]);
                    if let Some((a, z, n)) = slab(o, d, blo, bhi) {
                        let a = a.max(t0);
                        let z = z.min(t1);
                        if a <= z {
                            out.push((a, z, cell, n));
                        }
                    }
                }
            }
            // Следующая клетка.
            let (axis, tn) = if t_max.x <= t_max.y && t_max.x <= t_max.z {
                (0, t_max.x)
            } else if t_max.y <= t_max.z {
                (1, t_max.y)
            } else {
                (2, t_max.z)
            };
            if tn > t1 {
                break;
            }
            match axis {
                0 => {
                    cell.x += step.x;
                    t_max.x += t_delta.x;
                }
                1 => {
                    cell.y += step.y;
                    t_max.y += t_delta.y;
                }
                _ => {
                    cell.z += step.z;
                    t_max.z += t_delta.z;
                }
            }
            if cell.cmplt(self.lo).any() || cell.cmpgt(self.hi).any() {
                break;
            }
        }
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out
    }

    /// Первое попадание луча (мировые координаты) в тело в позе `pose`:
    /// (расстояние, клетка, нормаль грани в локальной сетке).
    pub fn raycast(&self, pose: &BodyPose, origin: DVec3, dir: DVec3, max: f64) -> Option<(f64, IVec3, IVec3)> {
        let o = pose.to_local(origin);
        let d = pose.rotation.inverse() * dir.normalize_or_zero();
        self.segments(o, d, max, false).into_iter().next().map(|(t, _, c, n)| (t, c, n))
    }

    /// Точка внутри твёрдой части тела (локальные координаты).
    pub fn contains_local(&self, p: DVec3) -> bool {
        let c = p.floor().as_ivec3();
        let Some(shape) = self.cells.get(&c) else { return false };
        let f = p - c.as_dvec3();
        shape.boxes.iter().any(|b| f.x >= b[0] && f.x <= b[3] && f.y >= b[1] && f.y <= b[4] && f.z >= b[2] && f.z <= b[5])
    }

}

fn sgn(v: f64) -> i32 {
    if v > 0.0 {
        1
    } else if v < 0.0 {
        -1
    } else {
        0
    }
}

fn axis_t(o: f64, d: f64, boundary: f64) -> f64 {
    if d == 0.0 { f64::INFINITY } else { (boundary - o) / d }
}

fn inv_abs(d: f64) -> f64 {
    if d == 0.0 { f64::INFINITY } else { 1.0 / d.abs() }
}

/// Пересечение луча с коробкой: (t входа, t выхода, нормаль грани входа).
fn slab(o: DVec3, d: DVec3, lo: DVec3, hi: DVec3) -> Option<(f64, f64, IVec3)> {
    let mut t0 = f64::NEG_INFINITY;
    let mut t1 = f64::INFINITY;
    let mut normal = IVec3::ZERO;
    for k in 0..3 {
        let (oo, dd, l, h) = (o[k], d[k], lo[k], hi[k]);
        if dd.abs() < 1e-12 {
            if oo < l || oo > h {
                return None;
            }
            continue;
        }
        let mut a = (l - oo) / dd;
        let mut b = (h - oo) / dd;
        let mut n = -1;
        if a > b {
            std::mem::swap(&mut a, &mut b);
            n = 1;
        }
        if a > t0 {
            t0 = a;
            normal = IVec3::ZERO;
            normal[k] = n;
        }
        t1 = t1.min(b);
        if t0 > t1 {
            return None;
        }
    }
    Some((t0, t1, normal))
}

/// Сдвинулось ли тело между позами заметнее порога: дрожание лежащего тела (у Rapier оно
/// бывает, пока тело не уснуло) не должно ни раскачивать игрока, ни дёргать блоки.
pub fn pose_moved(a: &BodyPose, b: &BodyPose, eps_move: f64, eps_deg: f64) -> bool {
    (a.origin - b.origin).length() > eps_move || a.rotation.angle_between(b.rotation).to_degrees() > eps_deg
}

/// Перенос точки, связанной с телом, из позы `from` в позу `to`.
pub fn carry_point(from: &BodyPose, to: &BodyPose, p: DVec3) -> DVec3 {
    to.to_world(from.to_local(p))
}

/// Поворот тела вокруг вертикали между позами, в градусах взгляда Minecraft (для взгляда
/// игрока). Берётся только вертикальная составляющая (twist) поворота `from → to`, поэтому
/// качание и наклон тела взгляд не крутят.
/// Поворот из `from` в `to` кратчайшим путём (ось × угол). У одного поворота два кватерниона,
/// `q` и `-q`; без выбора знака разность соседних поз выходила полным оборотом.
pub fn turn_between(from: DQuat, to: DQuat) -> DVec3 {
    let d = to * from.inverse();
    (if d.w < 0.0 { -d } else { d }).to_scaled_axis()
}

pub fn yaw_delta(from: &BodyPose, to: &BodyPose) -> f64 {
    let d = to.rotation * from.rotation.inverse();
    let (y, w) = (d.y, d.w);
    let n = (y * y + w * w).sqrt();
    if n < 1e-9 {
        return 0.0;
    }
    let mut a = 2.0 * (y / n).atan2(w / n);
    while a > std::f64::consts::PI {
        a -= std::f64::consts::TAU;
    }
    while a < -std::f64::consts::PI {
        a += std::f64::consts::TAU;
    }
    // Поворот на +a вокруг +Y уменьшает yaw Minecraft.
    -a.to_degrees()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(n: i32) -> BodyShape {
        let mut cells = HashMap::new();
        for x in 0..n {
            for y in 0..n {
                for z in 0..n {
                    cells.insert(IVec3::new(x, y, z), CellShape::full());
                }
            }
        }
        BodyShape::new(cells)
    }

    fn pose(origin: DVec3, rotation: DQuat) -> BodyPose {
        BodyPose { origin, rotation, com_local: DVec3::splat(0.5) }
    }

    #[test]
    fn ray_hits_exact_cell_and_face() {
        let s = cube(3);
        let p = pose(DVec3::new(10.0, 64.0, 10.0), DQuat::IDENTITY);
        // Сверху вниз в клетку (1, 2, 1).
        let (t, c, n) = s.raycast(&p, DVec3::new(11.5, 70.0, 11.5), -DVec3::Y, 10.0).unwrap();
        assert!((t - 3.0).abs() < 1e-9);
        assert_eq!(c, IVec3::new(1, 2, 1));
        assert_eq!(n, IVec3::Y);
        // Сбоку.
        let (_, c, n) = s.raycast(&p, DVec3::new(5.0, 65.5, 10.2), DVec3::X, 10.0).unwrap();
        assert_eq!(c, IVec3::new(0, 1, 0));
        assert_eq!(n, -IVec3::X);
        // Мимо.
        assert!(s.raycast(&p, DVec3::new(5.0, 80.0, 10.0), DVec3::X, 10.0).is_none());
    }

    #[test]
    fn ray_hits_tilted_body_on_its_own_face() {
        let s = cube(2);
        // Наклон на 30° вокруг X: верхняя грань смотрит вверх и вбок.
        let rot = DQuat::from_rotation_x(30f64.to_radians());
        let p = pose(DVec3::new(0.0, 64.0, 0.0), rot);
        let top_center = p.to_world(DVec3::new(0.5, 2.0, 1.0));
        let (_, c, n) = s.raycast(&p, top_center + DVec3::Y * 3.0, -DVec3::Y, 10.0).unwrap();
        assert_eq!(n, IVec3::Y, "попадание в верхнюю грань тела");
        assert_eq!(c.y, 1);
    }

    #[test]
    fn carry_follows_rotation() {
        let a = pose(DVec3::ZERO, DQuat::IDENTITY);
        let b = pose(DVec3::new(1.0, 0.0, 0.0), DQuat::from_rotation_y(90f64.to_radians()));
        let q = carry_point(&a, &b, DVec3::new(1.0, 0.0, 0.0));
        assert!((q - DVec3::new(1.0, 0.0, -1.0)).length() < 1e-9);
        assert!((yaw_delta(&a, &b).abs() - 90.0).abs() < 1e-6);
    }

    #[test]
    fn yaw_ignores_tilt() {
        let a = pose(DVec3::ZERO, DQuat::IDENTITY);
        let tilted = pose(DVec3::ZERO, DQuat::from_rotation_x(0.3));
        assert!(yaw_delta(&a, &tilted).abs() < 1e-9);
        let turned = pose(DVec3::ZERO, DQuat::from_rotation_y(10f64.to_radians()) * DQuat::from_rotation_x(0.3));
        assert!((yaw_delta(&tilted, &turned) + 10.0).abs() < 1e-6);
    }

    #[test]
    fn non_solid_blocks_can_be_aimed_at_but_not_stood_on() {
        let mut cells = HashMap::new();
        cells.insert(IVec3::ZERO, CellShape { boxes: vec![] });
        let s = BodyShape::new(cells);
        let p = pose(DVec3::ZERO, DQuat::IDENTITY);
        assert!(s.raycast(&p, DVec3::new(0.5, 3.0, 0.5), -DVec3::Y, 5.0).is_some());
        assert!(!crate::walk::rests_on(&s, &p, DVec3::new(0.5, 1.0, 0.5), 0.05));
        assert_eq!(crate::walk::collide(&s, &p, DVec3::new(0.5, 1.5, 0.5), DVec3::new(0.0, -1.0, 0.0), 0.6, false), DVec3::new(0.0, -1.0, 0.0));
    }
}
