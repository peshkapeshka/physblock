//! Луч сквозь мир и постройки: блоки тел стоят на участках по-настоящему, поэтому формы и
//! жидкости у них те же, что у блоков мира.

use super::bodies::Bodies;
use crate::physics::BodyPose;
use mod_api::{ClientHost, ClipBlock, ClipFluid, Host, LevelRef};
use rapier3d_f64::glamx::{DVec3, IVec3};

/// Куда попал луч.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    /// Клетка блока; у блока постройки — на её участке.
    pub block: [i32; 3],
    /// Грань, в которую вошёл луч, в сетке блока.
    pub face: [i32; 3],
    /// Точка попадания в мире.
    pub point: [f64; 3],
    pub distance: f64,
    /// Постройка, в чей блок попал луч.
    pub body: Option<u64>,
}

fn clip(host: &dyn Host, level: LevelRef, from: DVec3, to: DVec3, fluids: bool) -> Option<([i32; 3], [i32; 3], DVec3)> {
    let fluid = if fluids { ClipFluid::Any } else { ClipFluid::None };
    let hit = level.clip(host, from.to_array(), to.to_array(), ClipBlock::Visual, fluid).filter(|h| !h.miss)?;
    Some((hit.block, crate::worldshaper::dir(hit.face).to_array(), DVec3::from_array(hit.location)))
}

/// Пересекает ли отрезок коробку (с запасом в полблока: формы бывают больше клетки).
fn crosses(from: DVec3, to: DVec3, lo: DVec3, hi: DVec3) -> bool {
    let (lo, hi, d) = (lo - 0.5, hi + 0.5, to - from);
    let (mut a, mut b) = (0.0f64, 1.0f64);
    for k in 0..3 {
        if d[k].abs() < 1e-12 {
            if from[k] < lo[k] || from[k] > hi[k] {
                return false;
            }
            continue;
        }
        let (x, y) = ((lo[k] - from[k]) / d[k], (hi[k] - from[k]) / d[k]);
        (a, b) = (a.max(x.min(y)), b.min(x.max(y)));
    }
    a <= b
}

/// `bodies` — тело, его поза, начало участка и границы клеток (включительно).
fn cast(host: &dyn Host, level: LevelRef, from: [f64; 3], to: [f64; 3], fluids: bool, bodies: impl Iterator<Item = (u64, BodyPose, IVec3, [IVec3; 2])>) -> Option<Hit> {
    let (from, to) = (DVec3::from_array(from), DVec3::from_array(to));
    let mut best = clip(host, level, from, to, fluids).map(|(block, face, at)| Hit { block, face, point: at.to_array(), distance: at.distance(from), body: None });
    for (id, pose, base, [lo, hi]) in bodies {
        let (a, b) = (pose.to_local(from), pose.to_local(to));
        if !crosses(a, b, lo.as_dvec3(), hi.as_dvec3() + 1.0) {
            continue;
        }
        let base = base.as_dvec3();
        let Some((block, face, at)) = clip(host, level, base + a, base + b, fluids) else { continue };
        let point = pose.to_world(at - base);
        let distance = point.distance(from);
        if best.is_none_or(|h| distance < h.distance) {
            best = Some(Hit { block, face, point: point.to_array(), distance, body: Some(id) });
        }
    }
    best
}

impl Bodies<'_> {
    /// Первый блок на отрезке от `from` до `to` (точки мира), будь он в мире или на постройке.
    pub fn ray(&self, host: &dyn Host, from: [f64; 3], to: [f64; 3], fluids: bool) -> Option<Hit> {
        let bodies = self.world.subs.iter().filter_map(|(id, sub)| {
            let base = sub.plot.filter(|_| sub.plot_ready)?;
            let first = sub.visuals.first()?.local;
            let (lo, hi) = sub.visuals.iter().fold((first, first), |(lo, hi), v| (lo.min(v.local), hi.max(v.local)));
            Some((*id, self.world.scene.pose(*id)?, base, [lo, hi]))
        });
        cast(host, self.level, from, to, fluids, bodies)
    }
}

/// То же на клиенте — по тому, что игрок видит сейчас.
pub fn seen(host: &dyn ClientHost, level: LevelRef, from: [f64; 3], to: [f64; 3], fluids: bool) -> Option<Hit> {
    let bodies = crate::client::plotted();
    cast(host, level, from, to, fluids, bodies.into_iter())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ray_picks_only_bodies_it_can_touch() {
        let (lo, hi) = (DVec3::ZERO, DVec3::splat(3.0));
        assert!(crosses(DVec3::new(-5.0, 1.0, 1.0), DVec3::new(5.0, 1.0, 1.0), lo, hi));
        assert!(!crosses(DVec3::new(-5.0, 1.0, 1.0), DVec3::new(-2.0, 1.0, 1.0), lo, hi));
        assert!(!crosses(DVec3::new(-5.0, 9.0, 1.0), DVec3::new(5.0, 9.0, 1.0), lo, hi));
        // Луч из середины постройки.
        assert!(crosses(DVec3::splat(1.5), DVec3::new(1.5, 50.0, 1.5), lo, hi));
    }
}
