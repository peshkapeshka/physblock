//! Машины на телах и существа мира.
//!
//! Блок тела стоит на участке, а предметы и существа, которых он касается, — у тела в мире.
//! `Grid` переводит точки и скорости между ними; для блока мира он ничего не меняет, поэтому
//! машины считают всё в координатах своей клетки и не различают, где стоят.

use crate::physics::BodyPose;
use crate::plot;
use mod_api::{EntityRef, Host, LevelRef, ServerHost};
use rapier3d_f64::glamx::{DVec3, IVec3};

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
