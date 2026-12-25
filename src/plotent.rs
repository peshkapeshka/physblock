//! Машины на телах и существа мира.
//!
//! Блок тела стоит на участке, а предметы и существа, которых он касается, — у тела в мире.
//! `Grid` переводит точки и скорости между ними; для блока мира он ничего не меняет, поэтому
//! машины считают всё в координатах своей клетки и не различают, где стоят.

use crate::physics::BodyPose;
use crate::plot;
use mod_api::{EntityRef, Host, LevelRef, ServerHost};
use rapier3d_f64::glamx::{DVec3, IVec3};
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub(crate) enum Grid {
    World,
    Body(IVec3, BodyPose),
    /// Клетка участка, чьего тела сейчас нет: рядом никого.
    Nowhere,
}

impl Grid {
    pub(crate) fn at(host: &dyn Host, level: LevelRef, p: IVec3) -> Grid {
        if !plot::in_area(p.x, p.z) {
            return Grid::World;
        }
        match level.dimension().id(host).and_then(|d| plot::body_at(&d, p)) {
            Some((base, pose)) => Grid::Body(base, pose),
            None => Grid::Nowhere,
        }
    }

    /// Точка мира в координатах клеток машины.
    pub(crate) fn point(&self, w: DVec3) -> DVec3 {
        match self {
            Grid::Body(base, pose) => base.as_dvec3() + pose.to_local(w),
            _ => w,
        }
    }

    /// Точка у машины — в мире.
    pub(crate) fn world(&self, q: DVec3) -> DVec3 {
        match self {
            Grid::Body(base, pose) => pose.to_world(q - base.as_dvec3()),
            _ => q,
        }
    }

    /// Направление мира — у машины.
    pub(crate) fn dir(&self, v: DVec3) -> DVec3 {
        match self {
            Grid::Body(_, pose) => pose.rotation.inverse() * v,
            _ => v,
        }
    }

    /// Направление у машины — в мире.
    pub(crate) fn world_dir(&self, v: DVec3) -> DVec3 {
        match self {
            Grid::Body(_, pose) => pose.rotation * v,
            _ => v,
        }
    }

    /// Кто задевает коробку `lo..hi` (в координатах машины).
    pub(crate) fn entities(&self, host: &dyn Host, level: LevelRef, lo: DVec3, hi: DVec3) -> Vec<EntityRef> {
        match self {
            Grid::World => level.entities_in(host, lo.to_array(), hi.to_array()).unwrap_or_default(),
            Grid::Nowhere => Vec::new(),
            Grid::Body(..) => {
                let c = self.world((lo + hi) * 0.5);
                let r = DVec3::splat((hi - lo).length() * 0.5);
                let mut found = level.entities_in(host, (c - r).to_array(), (c + r).to_array()).unwrap_or_default();
                found.retain(|e| {
                    let Some([a, b]) = e.bounding_box(host).map(|b| b.map(DVec3::from_array)) else { return false };
                    // Габариты существа стоят ровно; у машины они примерно те же вокруг его середины.
                    let (half, m) = ((b - a) * 0.5, self.point((a + b) * 0.5));
                    (m + half).cmpgt(lo).all() && (m - half).cmplt(hi).all()
                });
                found
            }
        }
    }

    pub(crate) fn position(&self, host: &dyn Host, e: EntityRef) -> Option<DVec3> {
        e.position(host).map(|p| self.point(DVec3::from_array(p)))
    }

    pub(crate) fn velocity(&self, host: &dyn Host, e: EntityRef) -> Option<DVec3> {
        e.velocity(host).map(|v| self.dir(DVec3::from_array(v)))
    }

    pub(crate) fn teleport(&self, host: &mut dyn ServerHost, e: EntityRef, to: DVec3, turn: Option<[f32; 2]>) -> bool {
        e.teleport_to(host, self.world(to).to_array(), turn)
    }
}

/// Кто рядом с машинами в этом тике, по кубам 8×8×8. Запрос сущностей у игры перебирает их все,
/// а сегментов ремня сотни: куб спрашивается один раз. Живёт, пока идёт один проход по машинам.
#[derive(Default)]
pub(crate) struct Crowd {
    /// None — в кубе толпа (например, display-сущности тела): там каждая машина спрашивает сама.
    cubes: HashMap<IVec3, Option<Vec<(EntityRef, DVec3, DVec3)>>>,
}

/// Сторона куба, запас вокруг него и сколько сущностей куба помнить.
const CUBE: f64 = 8.0;
const MARGIN: f64 = 2.0;
const CROWD: usize = 32;

impl Crowd {
    /// То же, что `Grid::entities`; коробка — не больше пары клеток.
    pub(crate) fn entities(&mut self, grid: &Grid, host: &dyn Host, level: LevelRef, lo: DVec3, hi: DVec3) -> Vec<EntityRef> {
        let c = grid.world((lo + hi) * 0.5);
        let r = match grid {
            Grid::Nowhere => return Vec::new(),
            Grid::World => (hi - lo) * 0.5,
            Grid::Body(..) => DVec3::splat((hi - lo).length() * 0.5),
        };
        if r.max_element() > MARGIN {
            return grid.entities(host, level, lo, hi);
        }
        let cube = (c / CUBE).floor();
        let near = self.cubes.entry(cube.as_ivec3()).or_insert_with(|| {
            let (a, b) = (cube * CUBE - MARGIN, (cube + 1.0) * CUBE + MARGIN);
            let found = level.entities_in(host, a.to_array(), b.to_array()).unwrap_or_default();
            (found.len() <= CROWD).then(|| {
                found.into_iter().filter_map(|e| e.bounding_box(host).map(|b| (e, DVec3::from_array(b[0]), DVec3::from_array(b[1])))).collect()
            })
        });
        let Some(near) = near else { return grid.entities(host, level, lo, hi) };
        // Кого-то проход уже мог подобрать или сдвинуть: задетых спрашиваем у игры заново.
        if near.iter().any(|(_, a, b)| (*b + 0.5).cmpgt(c - r).all() && (*a - 0.5).cmplt(c + r).all()) {
            return grid.entities(host, level, lo, hi);
        }
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rapier3d_f64::glamx::DQuat;

    #[test]
    fn grid_turns_points_there_and_back() {
        let g = Grid::Body(
            IVec3::new(plot::X0, 200, plot::Z0),
            BodyPose { origin: DVec3::new(5.0, 70.0, -3.0), rotation: DQuat::from_rotation_z(0.7), com_local: DVec3::splat(0.5) },
        );
        let w = DVec3::new(6.5, 71.0, -2.0);
        assert!((g.world(g.point(w)) - w).length() < 1e-6);
        assert!((g.world_dir(g.dir(w)) - w).length() < 1e-9);
        assert_eq!(Grid::World.point(w), w);
    }
}
