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

fn clip(host: &dyn Host, level: LevelRef, from: DVec3, to: DVec3, shape: ClipBlock, fluids: bool) -> Option<([i32; 3], [i32; 3], DVec3)> {
    let fluid = if fluids { ClipFluid::Any } else { ClipFluid::None };
    let hit = level.clip(host, from.to_array(), to.to_array(), shape, fluid).filter(|h| !h.miss)?;
    Some((hit.block, crate::worldshaper::dir(hit.face).to_array(), DVec3::from_array(hit.location)))
}

/// Куски отрезка (доли от 0 до 1), лежащие в коробке, и ось, по которой он в неё вошёл.
fn within(from: DVec3, to: DVec3, lo: DVec3, hi: DVec3) -> Option<(f64, f64, Option<usize>)> {
    let d = to - from;
    let (mut a, mut b, mut axis) = (0.0f64, 1.0f64, None);
    for k in 0..3 {
        if d[k].abs() < 1e-12 {
            if from[k] < lo[k] || from[k] > hi[k] {
                return None;
            }
            continue;
        }
        let (x, y) = ((lo[k] - from[k]) / d[k], (hi[k] - from[k]) / d[k]);
        if x.min(y) > a {
            (a, axis) = (x.min(y), Some(k));
        }
        b = b.min(x.max(y));
    }
    (a <= b).then_some((a, b, axis))
}

/// Коробка постройки в сетке её участка: с запасом в полблока (формы бывают больше клетки), но не
/// дальше её чанков — на соседнем, незагруженном, луч Horizon обрывается.
fn room(base: IVec3, lo: IVec3, hi: IVec3) -> (DVec3, DVec3) {
    const EDGE: f64 = 1e-6;
    let (lo, hi) = (base + lo, base + hi);
    let (mut from, mut to) = (lo.as_dvec3() - 0.5, hi.as_dvec3() + 1.5);
    for k in [0, 2] {
        from[k] = from[k].max(f64::from(lo[k] >> 4 << 4) + EDGE);
        to[k] = to[k].min(f64::from(((hi[k] >> 4) + 1) << 4) - EDGE);
    }
    (from, to)
}

/// `bodies` — тело, его поза, начало участка и границы клеток (включительно).
fn cast(host: &dyn Host, level: LevelRef, from: [f64; 3], to: [f64; 3], shape: ClipBlock, fluids: bool, bodies: impl Iterator<Item = (u64, BodyPose, IVec3, [IVec3; 2])>, owns: impl Fn(u64, IVec3) -> bool) -> Option<Hit> {
    let (from, to) = (DVec3::from_array(from), DVec3::from_array(to));
    let mut best = clip(host, level, from, to, shape, fluids).map(|(block, face, at)| Hit { block, face, point: at.to_array(), distance: at.distance(from), body: None });
    for (id, pose, base, [lo, hi]) in bodies {
        let (lo, hi) = room(base, lo, hi);
        let grid = base.as_dvec3();
        let (a, b) = (grid + pose.to_local(from), grid + pose.to_local(to));
        let Some((start, end, axis)) = within(a, b, lo, hi) else { continue };
        let (first, last) = (a.lerp(b, start), a.lerp(b, end));
        // Части распавшейся постройки делят один участок: блоки соседней луч этой проходит насквозь.
        let mut start = first;
        let mut found = None;
        for _ in 0..64 {
            let Some(h) = clip(host, level, start, last, shape, fluids) else { break };
            let cell = IVec3::from_array(h.0);
            if owns(id, cell - base) {
                found = Some(h);
                break;
            }
            let c = cell.as_dvec3();
            let Some((_, out, _)) = within(start, last, c, c + 1.0) else { break };
            let next = start.lerp(last, out) + (last - start).normalize_or_zero() * 1e-4;
            if (last - next).dot(last - first) <= 0.0 {
                break;
            }
            start = next;
        }
        let Some((block, mut face, at)) = found else { continue };
        // Луч начат вплотную к блоку у края чанка: грань — та, через которую он вошёл.
        if let Some(k) = axis.filter(|_| at.distance(first) < 0.01) {
            face = [0; 3];
            face[k] = if b[k] > a[k] { -1 } else { 1 };
        }
        let point = pose.to_world(at - grid);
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
        self.cast(host, from, to, ClipBlock::Visual, fluids)
    }

    /// The same for what flies: stopped by whatever one can bump into, glass too.
    pub fn ray_solid(&self, host: &dyn Host, from: [f64; 3], to: [f64; 3]) -> Option<Hit> {
        self.cast(host, from, to, ClipBlock::Collider, false)
    }

    fn cast(&self, host: &dyn Host, from: [f64; 3], to: [f64; 3], shape: ClipBlock, fluids: bool) -> Option<Hit> {
        let bodies = self.world.subs.iter().filter_map(|(id, sub)| {
            let base = sub.plot.filter(|_| sub.plot_ready)?;
            let first = sub.visuals.first()?.local;
            let (lo, hi) = sub.visuals.iter().fold((first, first), |(lo, hi), v| (lo.min(v.local), hi.max(v.local)));
            Some((*id, self.world.scene.pose(*id)?, base, [lo, hi]))
        });
        cast(host, self.level, from, to, shape, fluids, bodies, |id, cell| self.world.subs.get(&id).is_some_and(|s| s.visuals.iter().any(|v| v.local == cell)))
    }
}

/// То же на клиенте — по тому, что игрок видит сейчас.
pub fn seen(host: &dyn ClientHost, level: LevelRef, from: [f64; 3], to: [f64; 3], fluids: bool) -> Option<Hit> {
    let bodies = crate::client::plotted();
    cast(host, level, from, to, ClipBlock::Visual, fluids, bodies.into_iter(), |id, cell| crate::client::cell_state(id, cell).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ray_is_cut_to_the_body() {
        let (lo, hi) = (DVec3::ZERO, DVec3::splat(3.0));
        let cut = |a: DVec3, b: DVec3| within(a, b, lo, hi);
        assert_eq!(cut(DVec3::new(-5.0, 1.0, 1.0), DVec3::new(5.0, 1.0, 1.0)), Some((0.5, 0.8, Some(0))));
        assert_eq!(cut(DVec3::new(-5.0, 1.0, 1.0), DVec3::new(-2.0, 1.0, 1.0)), None);
        assert_eq!(cut(DVec3::new(-5.0, 9.0, 1.0), DVec3::new(5.0, 9.0, 1.0)), None);
        // Луч из середины постройки.
        assert!(matches!(cut(DVec3::splat(1.5), DVec3::new(1.5, 50.0, 1.5)), Some((0.0, _, None))));
    }

    #[test]
    fn ray_stays_in_the_chunks_of_the_body() {
        let (lo, hi) = room(IVec3::new(32, 100, -16), IVec3::ZERO, IVec3::new(1, 0, 15));
        assert!(lo.x > 32.0 && lo.x < 32.001 && lo.y == 99.5 && lo.z > -16.0 && lo.z < -15.999);
        assert!(hi.x == 34.5 && hi.y == 101.5 && hi.z < 0.0 && hi.z > -0.001);
    }
}
