//! Original BearingScenes.sail / sailFrame. The bearing and thirteen actual
//! carried cells share one original pivot; nothing looks up a gameplay body.
use crate::ponder_story::{Action as A, Area, Step as S, Story};
pub(crate) const BEARING: [i32; 3] = [2, 1, 2];
pub(super) const PIVOT: [f32; 3] = [2.5, 1.5, 2.5];
const fn cell(p: [i32; 3]) -> Area {
    Area(p, p)
}
include!("../ponder_sails.generated.rs");
pub(super) fn is(s: &Story) -> bool {
    matches!(s.id, "sail" | "sail_frame")
}
fn turns(s: &Story) -> &[(u16, f32, u16)] {
    if s.id == "sail" {
        &[
            (164, 180., 75),
            (240, 180., 0),
            (314, 90., 33),
            (418, 720., 300),
        ]
    } else {
        &[(164, 720., 300)]
    }
}
pub(super) fn angle(s: &Story, t: u16) -> f32 {
    turns(s)
        .iter()
        .filter(|(a, _, _)| t >= *a)
        .map(|(a, delta, n)| {
            if *n == 0 {
                *delta
            } else {
                *delta * f32::from((t - a).min(*n)) / f32::from(*n)
            }
        })
        .sum()
}
pub(super) fn moving(p: [i32; 3]) -> bool {
    p == [2, 2, 2] || (2..=4).contains(&p[1]) && (p[0] - 2).abs() + (p[2] - 2).abs() == 1
}
pub(super) fn identify(p: [i32; 3], from: [f32; 3], a: f32) -> [f32; 3] {
    if a == 0. || !moving(p) {
        return from;
    }
    let (sn, cs) = a.to_radians().sin_cos();
    let x = from[0] - PIVOT[0];
    let z = from[2] - PIVOT[2];
    [
        PIVOT[0] + x * cs + z * sn,
        from[1],
        PIVOT[2] - x * sn + z * cs,
    ]
}
pub(super) fn preflight(h: &dyn mod_api::ClientHost, s: &Story) -> Option<()> {
    crate::create::model_ref(crate::kinetics::BEARING_TOP_WOODEN)?;
    crate::create::model_ref("create:block/shaft_half")?;
    if s.id == "sail" {
        for item in ["minecraft:blue_dye", "minecraft:shears"] {
            h.item_key(&mod_api::Identifier::parse(item).ok()?)?;
        }
    }
    Some(())
}
pub(super) fn draw(
    d: &mut dyn mod_api::BlockEntityDrawContext,
    s: &Story,
    t: u16,
    shaft: mod_api::ModelRef,
    top: mod_api::ModelRef,
) -> bool {
    // The original template's bearing has no driven shaft: Speed=0, Running=false.
    let spin = crate::kinetics::phase(
        crate::kinetics::Kind::Shaft,
        1,
        rapier3d_f64::glamx::IVec3::from_array(BEARING),
    );
    d.push();
    d.rotate_about([0., 1., 0.], spin, [0.5; 3]);
    d.rotate_about([1., 0., 0.], 90., [0.5; 3]);
    let mut ok = d.model(shaft, u32::MAX).is_ok();
    d.pop();
    // Ponder tick snapshots prevAngle before AnimateBlockEntityInstruction;
    // BearingRenderer requests getInterpolatedAngle(partial-1), whose virtual
    // version interpolates prev->now at partial-.5. Our scene sample is t's end.
    let prev = angle(s, t.saturating_sub(1));
    let now = angle(s, t);
    d.push();
    d.rotate_about([0., 1., 0.], prev + (now - prev) * 0.5, [0.5; 3]);
    ok &= d.model(top, u32::MAX).is_ok();
    d.pop();
    // The source TextInstruction's BlockClusterOutline stays at the original
    // selection, not on the rotating plank. One cluster cell, no interior faces.
    if let Some(w) = t
        .checked_sub(125)
        .and_then(|a| super::bounds::width_factor(a, 89, 1.))
    {
        let old = d.light();
        d.set_light(0xf0f0);
        let faces =
            std::array::from_fn(|_| Some(super::bounds::white()));
        for (lo, hi) in super::bounds::edges([0., 1., 0.], [1., 2., 1.], w / 32.) {
            ok &= d.cube(lo, hi, faces, 0x8cba51);
        }
        d.set_light(old);
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scores_keep_each_original_motion_colour_and_original_marker_separate() {
        for (s, route, end, markers) in [
            (&SAIL, "create:white_sail", 418, &[50u16, 130, 273, 377][..]),
            (&SAIL_FRAME, "create:sail_frame", 164, &[50u16, 130][..]),
        ] {
            let id = crate::ponder_story::choices(route).unwrap();
            // The flying mods add their symmetric sail scene to Create's sail.
            assert_eq!(id.len(), if route == "create:white_sail" { 2 } else { 1 });
            assert_eq!(crate::ponder_story::at_scene(id[0]).unwrap().id, s.id);
            assert_eq!(super::super::source_progress(s), (end, markers));
            assert_eq!(super::super::original_scene_view(s, 0).scale, 27.);
            assert_eq!(s.ticks, end + 300);
            assert_eq!(
                (0..5)
                    .flat_map(|x| (0..5).flat_map(move |y| (0..5).map(move |z| [x, y, z])))
                    .filter(|&p| moving(p))
                    .count(),
                13
            );
        }
        let replacement = |s: &Story, p: [i32; 3], t| {
            s.steps
                .iter()
                .filter_map(|S(i, a)| match a {
                    A::Set(q, st) if *i <= t && *q == p => Some(*st),
                    _ => None,
                })
                .last()
        };
        assert_eq!(replacement(&SAIL, [2, 3, 1], 256), None);
        assert_eq!(
            replacement(&SAIL, [2, 3, 1], 257),
            Some("create:blue_sail[facing=west]")
        );
        assert_eq!(replacement(&SAIL, [2, 2, 1], 293), None);
        assert_eq!(
            replacement(&SAIL, [2, 2, 1], 294),
            Some("create:blue_sail[facing=west]")
        );
        assert_eq!(
            replacement(&SAIL, [3, 3, 2], 361),
            Some("create:sail_frame[facing=north]")
        );
        assert_eq!(replacement(&SAIL, [3, 4, 2], 397), None);
        assert_eq!(
            replacement(&SAIL, [3, 4, 2], 398),
            Some("create:sail_frame[facing=north]")
        );
        assert_eq!(
            replacement(&SAIL_FRAME, [1, 3, 2], 30),
            Some("create:sail_frame[facing=south]")
        );
        assert_eq!(
            replacement(&SAIL_FRAME, [3, 3, 2], 34),
            Some("create:sail_frame[facing=north]")
        );
        for (tick, expect) in [
            (164, 0.),
            (239, 180.),
            (240, 360.),
            (314, 360.),
            (347, 450.),
            (418, 450.),
            (718, 1170.),
        ] {
            assert_eq!(angle(&SAIL, tick), expect);
        }
        assert_eq!(angle(&SAIL_FRAME, 314), 360.);
        assert_eq!(angle(&SAIL_FRAME, 464), 720.);
    }
    #[test]
    fn identify_tracks_the_same_carried_sail_and_never_moves_the_bearing_or_floor() {
        let pos = [2, 3, 1];
        let p = pos.map(|x| x as f32 + 0.5);
        let new = identify(pos, p, 450.);
        for (v, w) in new.into_iter().zip([1.5, 3.5, 2.5]) {
            assert!((v - w).abs() < 2e-6);
        }
        assert_eq!(identify(BEARING, PIVOT, 180.), PIVOT);
        let floor = [0.5; 3];
        assert_eq!(identify([0, 0, 0], floor, 450.), floor);
    }
    #[test]
    fn two_real_bearing_parts_are_required_and_only_top_follows_the_plank_while_shafts_hold() {
        use mod_api::{BlockEntityDrawContext, ModelError, ModelRef};
        #[derive(Default)]
        struct D {
            depth: i8,
            turn: Vec<([f32; 3], f32)>,
            list: Vec<ModelRef>,
            reject: Option<ModelRef>,
            cubes: usize,
            light: u32,
        }
        impl BlockEntityDrawContext for D {
            fn push(&mut self) {
                self.depth += 1
            }
            fn pop(&mut self) {
                self.depth -= 1
            }
            fn rotate_about(&mut self, a: [f32; 3], ang: f32, p: [f32; 3]) {
                assert_eq!(p, [0.5; 3]);
                self.turn.push((a, ang));
            }
            fn model(&mut self, r: ModelRef, _: u32) -> Result<(), ModelError> {
                assert_eq!(self.depth, 1);
                self.list.push(r);
                if self.reject == Some(r) {
                    Err(ModelError::StaleModel)
                } else {
                    Ok(())
                }
            }
            fn cube(
                &mut self,
                a: [f32; 3],
                b: [f32; 3],
                faces: [Option<mod_api::CubeFace<'_>>; 6],
                tint: u32,
            ) -> bool {
                assert_eq!((tint, self.light), (0x8cba51, 0xf0f0));
                assert!(
                    faces
                        .iter()
                        .all(|f| f.unwrap().sprite == super::super::bounds::WHITE_SPRITE)
                );
                assert!(a.into_iter().zip(b).all(|(x, y)| x < y));
                self.cubes += 1;
                true
            }
            fn light(&self) -> u32 {
                self.light
            }
            fn set_light(&mut self, x: u32) {
                self.light = x
            }
        }
        use mod_api::__private::built::model_ref;
        let (shaft, top) = (model_ref(1, 2), model_ref(1, 3));
        for (tick, phase, edges) in [
            (100, 0., 0),
            (140, 0., 12),
            (169, 10.8, 12),
            (239, 178.8, 0),
            (241, 360., 0),
            (465, 561.6, 0),
        ] {
            let mut d = D {
                light: 0x4070,
                ..Default::default()
            };
            assert!(draw(&mut d, &SAIL, tick, shaft, top));
            assert_eq!(d.list, [shaft, top]);
            assert_eq!(d.turn[0], ([0., 1., 0.], 22.5));
            assert_eq!(d.turn[1], ([1., 0., 0.], 90.));
            assert_eq!(d.turn[2].0, [0., 1., 0.]);
            assert!(
                (d.turn[2].1 - phase).abs() < 0.0001,
                "{tick} {:?}",
                d.turn[2]
            );
            assert_eq!((d.cubes, d.light, d.depth), (edges, 0x4070, 0));
            d.reject = Some(top);
            assert!(!draw(&mut d, &SAIL, tick, shaft, top));
            assert_eq!(d.depth, 0);
        }
    }
}
