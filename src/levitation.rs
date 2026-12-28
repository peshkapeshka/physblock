//! Парящие блоки (левитит): подъём не сильнее веса и вязкое сопротивление движению.
//! Перенос `FloatingBlockController`, `FloatingBlockData` и `FloatingBlockMaterial` Sable (MIT,
//! RyanHCode, https://github.com/ryanhcode/sable).
//!
//! Сопротивление складывается из двух: слабого на любой скорости и сильного, которое гаснет,
//! когда скорость блока выше порога. Скорости блоков вращающегося тела разные, поэтому блоки
//! заменены облаком с тем же центром и разбросом, а сумма по нему берётся в готовом виде.

use rapier3d_f64::glamx::{DMat3, DVec3};

/// Парящий материал.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Floating {
    /// Не поднимать тело само: подъём лишь уравновешивает вес.
    pub prevent_self_lift: bool,
    /// Слабеет вместе с давлением воздуха.
    pub scale_with_pressure: bool,
    /// Сопротивление умножается на силу тяжести.
    pub scale_friction_with_gravity: bool,
    /// Сколько кпг держит один блок.
    pub lift_strength: f64,
    /// Скорость (м/с), выше которой сильное сопротивление отпускает.
    pub transition_speed: f64,
    pub slow_vertical_friction: f64,
    pub fast_vertical_friction: f64,
    pub slow_horizontal_friction: f64,
    pub fast_horizontal_friction: f64,
}

/// Блоки одного материала: сколько их, центр и разброс вокруг него.
pub(crate) struct Cluster {
    material: Floating,
    count: f64,
    center: DVec3,
    spread: DMat3,
    pressure: f64,
}

/// Тело, на которое действуют блоки. Всё в осях мира, точки — от центра масс, массы в кпг.
pub(crate) struct Body {
    pub velocity: DVec3,
    pub angular: DVec3,
    /// Масса вместе с тем, что висит на шарнирах тела.
    pub mass: f64,
    pub inverse_inertia: DMat3,
    pub gravity: DVec3,
}

fn outer(u: DVec3, v: DVec3) -> DMat3 {
    DMat3::from_cols(u * v.x, u * v.y, u * v.z)
}

fn trace(m: &DMat3) -> f64 {
    m.x_axis.x + m.y_axis.y + m.z_axis.z
}

fn scaled(k: f64) -> DMat3 {
    DMat3::from_diagonal(DVec3::splat(k))
}

impl Cluster {
    /// `points` — середины блоков от центра масс тела; `pressure` — давление в точке.
    pub fn new(material: Floating, points: &[DVec3], pressure: impl Fn(DVec3) -> f64) -> Option<Cluster> {
        if points.is_empty() {
            return None;
        }
        let count = points.len() as f64;
        let center = points.iter().sum::<DVec3>() / count;
        // 1/6 — разброс внутри самого блока.
        let spread = points.iter().fold(scaled(1.0 / 6.0), |m, p| m + outer(*p - center, *p - center) * (1.0 / count));
        let pressure = if material.scale_with_pressure { pressure(center) } else { 1.0 };
        Some(Cluster { material, count, center, spread, pressure })
    }

    /// For the Contraption Diagram: the middle from the centre of mass, the lift in units of gravity, the drag.
    pub fn shown(&self, body: &Body) -> (DVec3, f64, DVec3) {
        (self.center, self.material.lift_strength * self.pressure * self.count, self.friction(body).0)
    }

    /// Сопротивление: сила и момент.
    fn friction(&self, body: &Body) -> (DVec3, DVec3) {
        let m = &self.material;
        let scale = self.count * self.pressure * if m.scale_friction_with_gravity { body.gravity.length() } else { 1.0 };
        let w = body.angular;
        let mean = body.velocity + w.cross(self.center);
        // −сила на единицу скорости: вдоль тяжести — вертикальная, поперёк — горизонтальная.
        let drag = |vertical: f64, horizontal: f64, k: f64| {
            let g = body.gravity.length_squared();
            let along = if g > 1.0e-5 { outer(body.gravity, body.gravity) * ((horizontal - vertical) / g) } else { DMat3::ZERO };
            (along - scaled(horizontal)) * (scale * k)
        };
        let fast = drag(m.fast_vertical_friction, m.fast_horizontal_friction, 1.0);
        let mut force = fast * mean;
        let mut torque = self.center.cross(force) + spin(&self.spread, &fast) * w;
        if m.transition_speed > 0.0 {
            let k = 3.0 / (m.transition_speed * m.transition_speed);
            // Облако, взвешенное тем, насколько медленно движется каждая его точка.
            let inverse = self.spread.inverse() + (scaled(w.length_squared()) - outer(w, w)) * k;
            let near = inverse.inverse();
            let shift = near * (w.cross(mean) * k);
            let share = (near.determinant() / self.spread.determinant()).sqrt() * (-0.5 * (k * mean.length_squared() - shift.dot(inverse * shift))).exp();
            let slow = drag(m.slow_vertical_friction, m.slow_horizontal_friction, share);
            let f = slow * (mean + w.cross(shift));
            force += f;
            torque += (self.center + shift).cross(f) + spin(&near, &slow) * w;
        }
        (force, torque)
    }
}

/// Момент сопротивления вращению облака `x` вокруг своей середины, на единицу скорости.
fn spin(x: &DMat3, y: &DMat3) -> DMat3 {
    let yx = *y * *x;
    (scaled(trace(x)) - *x) * (scaled(trace(y)) - *y) - (scaled(trace(&yx)) - yx)
}

/// Сила и момент всех парящих блоков тела, кпг·м/с² от центра масс.
pub(crate) fn forces(clusters: &[Cluster], body: &Body) -> (DVec3, DVec3) {
    let (mut force, mut torque) = (DVec3::ZERO, DVec3::ZERO);
    let (mut held, mut weighted) = (0.0, DVec3::ZERO);
    for c in clusters {
        let (f, t) = c.friction(body);
        force += f;
        torque += t;
        let lift = c.material.lift_strength * c.pressure * c.count;
        if c.material.prevent_self_lift {
            held += lift;
            weighted += c.center * lift;
        } else {
            let f = -body.gravity * lift;
            force += f;
            torque += c.center.cross(f);
        }
    }
    let g = body.gravity.length_squared();
    if held > 0.0 && g > 0.0 {
        let at = weighted / held;
        let lift = -body.gravity * held;
        let turn = at.cross(lift);
        // Ускорение точки подъёма; больше, чем нужно против тяжести, не поднимать.
        let up = (body.inverse_inertia * turn).cross(at) + lift / body.mass;
        let k = (-g / body.gravity.dot(up)).min(1.0);
        force += lift * k;
        torque += turn * k;
    }
    (force, torque)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEVITITE: Floating = Floating {
        prevent_self_lift: true,
        scale_with_pressure: false,
        scale_friction_with_gravity: true,
        lift_strength: 10.0,
        transition_speed: 3.0,
        slow_vertical_friction: 2.0,
        fast_vertical_friction: 0.1,
        slow_horizontal_friction: 1.5,
        fast_horizontal_friction: 0.05,
    };

    fn body(velocity: DVec3, angular: DVec3, mass: f64) -> Body {
        Body { velocity, angular, mass, inverse_inertia: scaled(1.0 / mass), gravity: DVec3::new(0.0, -11.0, 0.0) }
    }

    fn line(n: i32) -> Vec<DVec3> {
        (0..n).map(|i| DVec3::new(f64::from(i) - f64::from(n - 1) / 2.0, 0.0, 0.0)).collect()
    }

    fn cluster(points: &[DVec3]) -> [Cluster; 1] {
        [Cluster::new(LEVITITE, points, |_| 1.0).unwrap()]
    }

    #[test]
    fn levitite_holds_the_weight_but_never_lifts() {
        let f = forces(&cluster(&line(1)), &body(DVec3::ZERO, DVec3::ZERO, 5.0)).0;
        assert!((f.y - 55.0).abs() < 1.0e-9, "{f}");
        // Больше десяти кпг один блок не держит.
        let f = forces(&cluster(&line(1)), &body(DVec3::ZERO, DVec3::ZERO, 30.0)).0;
        assert!((f.y - 110.0).abs() < 1.0e-9, "{f}");
    }

    #[test]
    fn drag_lets_go_above_the_transition_speed() {
        let drag = |v: f64| -forces(&cluster(&line(1)), &body(DVec3::X * v, DVec3::ZERO, 5.0)).0.x / v;
        assert!((drag(0.01) - 1.55 * 11.0).abs() < 0.01);
        assert!((drag(20.0) - 0.05 * 11.0).abs() < 1.0e-6);
    }

    /// Готовая сумма совпадает с суммой по точкам облака, пока сопротивление линейно.
    #[test]
    fn spinning_matches_a_sum_over_blocks() {
        let m = Floating { transition_speed: 0.0, slow_vertical_friction: 0.0, slow_horizontal_friction: 0.0, lift_strength: 0.0, ..LEVITITE };
        let points = line(7);
        let b = body(DVec3::new(0.3, 0.2, -0.1), DVec3::new(0.0, 0.5, 0.2), 9.0);
        let (f, t) = Cluster::new(m, &points, |_| 1.0).unwrap().friction(&b);
        let (mut ef, mut et) = (DVec3::ZERO, DVec3::ZERO);
        for p in &points {
            for i in 0..3 {
                for s in [-1.0, 1.0] {
                    let q = *p + DVec3::AXES[i] * s * 0.5f64.sqrt();
                    let v = b.velocity + b.angular.cross(q);
                    let force = -DVec3::new(0.05 * v.x, 0.1 * v.y, 0.05 * v.z) * 11.0 / 6.0;
                    ef += force;
                    et += q.cross(force);
                }
            }
        }
        assert!((f - ef).length() < 1.0e-9 && (t - et).length() < 1.0e-9, "{f} {ef} / {t} {et}");
    }

    #[test]
    fn friction_only_slows_down() {
        for w in [DVec3::Y * 0.2, DVec3::Z * 2.0, DVec3::new(1.0, 2.0, 3.0)] {
            let b = body(DVec3::new(0.4, 0.0, 1.0), w, 9.0);
            let (f, t) = Cluster::new(LEVITITE, &line(5), |_| 1.0).unwrap().friction(&b);
            assert!(f.dot(b.velocity) + t.dot(w) < 0.0, "{f} {t}");
        }
    }
}
