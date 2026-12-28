//! `ClientBalloonEffectRenderer`, `HeatedCulledRenderRegion(Builder)` (Create Aeronautics, MIT): the
//! heat that shimmers on the inside of a filled balloon.

use crate::physics::BodyPose;
use rapier3d_f64::glamx::{DVec3, IVec3};
use mod_api::PipelineQuad;
use std::collections::{BTreeMap, HashSet};
use std::sync::Mutex;

/// A face seen from inside: corners top left, bottom left, bottom right, top right.
#[derive(Clone, Copy, Debug)]
struct Face {
    corners: [IVec3; 4],
    /// Into the balloon.
    inward: IVec3,
}

pub(crate) struct Region {
    pub cells: HashSet<IVec3>,
    faces: Vec<Face>,
    low: i32,
    height: i32,
    pub capacity: f64,
    /// How much gas each emitter says there is.
    pub filled: f64,
    pub age: u32,
    /// Ticks since its emitter last spoke: one that is gone or became part of a body is silent.
    pub silent: u32,
}

static REGIONS: Mutex<BTreeMap<[i32; 3], Region>> = Mutex::new(BTreeMap::new());

pub(crate) fn regions<T>(f: impl FnOnce(&mut BTreeMap<[i32; 3], Region>) -> T) -> T {
    f(&mut REGIONS.lock().unwrap_or_else(|e| e.into_inner()))
}

static TICK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Once a client tick.
pub(crate) fn tick() {
    TICK.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    regions(|m| {
        m.retain(|_, r| {
            r.silent += 1;
            r.silent < 3
        })
    });
}

/// Balloons are searched for twice a second at most.
pub(crate) fn search_now() -> bool {
    TICK.load(std::sync::atomic::Ordering::Relaxed) % 10 == 0
}

/// The hull of the cells; a floor counts only over something `airtight`.
fn hull(cells: &HashSet<IVec3>, airtight: &mut dyn FnMut(IVec3) -> bool) -> Vec<Face> {
    let mut out = Vec::new();
    for &c in cells {
        for d in [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
            if cells.contains(&(c + d)) || (d == IVec3::NEG_Y && !airtight(c + d)) {
                continue;
            }
            let up = if d.y == 0 { IVec3::Y } else { IVec3::Z };
            // The viewer looks along `d`.
            let right = d.cross(up);
            let at = |r: i32, u: i32| c + (IVec3::ONE + d + right * r + up * u) / 2;
            out.push(Face { corners: [at(-1, 1), at(-1, -1), at(1, -1), at(1, 1)], inward: -d });
        }
    }
    out
}

impl Region {
    pub fn new(cells: HashSet<IVec3>, capacity: f64, airtight: &mut dyn FnMut(IVec3) -> bool) -> Self {
        let low = cells.iter().map(|c| c.y).min().unwrap_or(0);
        let height = cells.iter().map(|c| c.y).max().unwrap_or(0) - low + 1;
        Self { faces: hull(&cells, airtight), cells, low, height, capacity, filled: 0.0, age: 0, silent: 0 }
    }

    /// Where the gas ends below: a full balloon has it a block under its lowest cell.
    fn cutoff(&self) -> f64 {
        let part = (self.filled / self.capacity.max(1.0)).clamp(0.0, 1.0);
        (1.0 - part) * (f64::from(self.height) + 1.0)
    }

    fn quads(&self, place: &dyn Fn(DVec3) -> DVec3) -> [Vec<PipelineQuad>; 2] {
        let cutoff = self.cutoff();
        let edge = 0x00FF_FFFF | ((1.0 + cutoff.fract() * 254.0).round() as u32) << 24;
        let mut out = [Vec::new(), Vec::new()];
        for f in &self.faces {
            let high = f.corners.iter().map(|c| f64::from(c.y - self.low) - cutoff).fold(f64::MIN, f64::max);
            if high <= 0.0 {
                continue;
            }
            let corners = f.corners.map(|c| place(c.as_dvec3() + f.inward.as_dvec3() * 0.01).to_array());
            if f.inward.y == 0 {
                let uv = f.corners.map(|c| [(c.x + c.z).rem_euclid(16) as f32, (f64::from(c.y - self.low) - cutoff) as f32]);
                // A neighbouring corner may have wrapped round.
                let first = uv[0][0];
                let side = if (uv[2][0] - first).abs() > 1.5 { first + (uv[2][0] - first).signum() * -1.0 } else { uv[2][0] };
                out[0].push(PipelineQuad::new(corners, [uv[0], uv[1], [side, uv[2][1]], [side, uv[3][1]]], edge));
            } else {
                let alpha = (high.min(1.0) * 255.0).round() as u32;
                if alpha > 0 {
                    out[1].push(PipelineQuad::spanning(corners, alpha << 24 | 0xFF_FFFF));
                }
            }
        }
        out
    }
}

pub(crate) fn draw_world(draw: &mut dyn mod_api::WorldDrawContext, partial: f32) {
    if !crate::cfg::HOT_AIR_RENDERING.get() {
        return;
    }
    regions(|all| {
        let mut drawn: Vec<IVec3> = Vec::new();
        for (at, r) in all.iter() {
            let at = IVec3::from_array(*at);
            // Several burners under one balloon: one of them draws it, for all with the most gas.
            let Some(&any) = r.cells.iter().next() else { continue };
            if r.filled <= 0.0 || drawn.iter().any(|c| r.cells.contains(c)) || all.iter().any(|(o, b)| b.filled > r.filled && b.cells.contains(&any) && *o != at.to_array()) {
                continue;
            }
            drawn.push(any);
            let (body, local) = crate::kinetics::client_key(any);
            let quads = if body == 0 {
                r.quads(&|p| p)
            } else {
                let Some(pose): Option<BodyPose> = crate::client::frame_pose(body, f64::from(partial)) else { continue };
                let shift = (local - any).as_dvec3();
                r.quads(&|p| pose.to_world(p + shift))
            };
            crate::chassisrange::hot_air(draw, &quads);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_silent_balloon_goes() {
        regions(|m| m.insert([1, 2, 3], Region::new([IVec3::ZERO].into(), 1.0, &mut |_| false)));
        tick();
        assert!(regions(|m| m.contains_key(&[1, 2, 3])));
        (0..3).for_each(|_| tick());
        assert!(!regions(|m| m.contains_key(&[1, 2, 3])));
    }

    #[test]
    fn faces_turn_inward_and_the_gas_fills_from_above() {
        let cells: HashSet<IVec3> = [IVec3::ZERO, IVec3::Y].into();
        let mut r = Region::new(cells, 2.0, &mut |_| false);
        // No floor: the balloon is open below.
        assert_eq!(r.faces.len(), 9);
        for f in &r.faces {
            let c = f.corners.map(|c| c.as_dvec3());
            // Counter-clockwise as seen from inside.
            assert!((c[1] - c[0]).cross(c[2] - c[1]).dot(f.inward.as_dvec3()) > 0.5, "{f:?}");
            assert!(f.corners.iter().all(|c| c.min_element() >= 0 && c.x <= 1 && c.z <= 1 && c.y <= 2));
        }
        assert_eq!(r.cutoff(), 3.0);
        assert!(r.quads(&|p| p).iter().all(Vec::is_empty));
        r.filled = 2.0;
        let [sides, tops] = r.quads(&|p| p);
        assert_eq!((sides.len(), tops.len()), (8, 1));
        assert!(sides.iter().all(|q| (q.uv[0][0] - q.uv[2][0]).abs() == 1.0));
    }
}
