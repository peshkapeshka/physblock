//! Two original RedstoneScenes programs. Kept out of the public subject map during QA.
//! The exact NBT state is a pure function of the playhead. Seeking never registers
//! a fake in-world diode, mutates level power or samples another GUI session.
use crate::ponder_story::{PULSE_EXTENDER_GAUGE, PULSE_REPEATER_GAUGE, Story};

pub(super) fn gauge(story: &Story, pos: [i32; 3], block: &str, tick: u16) -> Option<(i32, i32)> {
    if pos != [2, 1, 2] {
        return None;
    }
    let rows = match (story.id, block) {
        ("pulse_extender", "create:pulse_extender") => PULSE_EXTENDER_GAUGE,
        ("pulse_repeater", "create:pulse_repeater") => PULSE_REPEATER_GAUGE,
        _ => return None,
    };
    let t = tick.min(story.ticks);
    let &(start, value, max, rate) = rows.iter().rev().find(|x| x.0 <= t)?;
    Some((
        i32::from(value) + i32::from(t - start) * i32::from(rate),
        i32::from(max),
    ))
}

// Ponder 1.0.82: HighlightValueBoxInstruction + ChasingAABBOutline +
// Outliner. This is an isolated GUI scene, with a fixed exterior camera.
#[cfg(test)]
use super::bounds::WHITE_SPRITE;
#[derive(Clone, Copy, Debug, PartialEq)]
struct Highlight {
    extent: [f32; 3],
    alpha: f32,
}

fn highlight(story: &Story, t: u16, partial: f32) -> Option<Highlight> {
    use crate::ponder_story::{Action, Step};
    let (start, len) = story.steps.iter().find_map(|&Step(at, a)| match a {
        Action::PulseBox(len) => Some((at, len)),
        _ => None,
    })?;
    let age = t.checked_sub(start)?;
    if age > len + 5 || !partial.is_finite() {
        return None;
    }
    let p = partial.clamp(0., 1.);
    let half = |n: i32| 1. - 0.5f32.powi(n.max(0));
    // Outline is ticked before the scene instruction: the first tick constructs a point;
    // second tick retargets to the expanded box; the third can begin to chase it.
    let age = i32::from(age);
    let a = half(age - 2);
    let b = half(age - 1);
    let extent_fraction = a + (b - a) * p;
    // Each show resets remaining to 1. One unrefreshed tick reaches 0;
    // negative ticks then fade cubically, culled below one eighth.
    let remaining = i32::from(len) - age;
    let strength = |r: i32| (1. + (r.min(0) as f32) / 8.).clamp(0., 1.);
    let alpha =
        (strength(remaining + 1) + (strength(remaining) - strength(remaining + 1)) * p).powi(3);
    if alpha < 0.125 {
        return None;
    }
    Some(Highlight {
        extent: [1. / 6., 1. / 16., 1. / 6.].map(|n| n * extent_fraction),
        alpha,
    })
}
impl Highlight {
    fn edges(self) -> [([f32; 3], [f32; 3]); 12] {
        let origin = [0.5, 3. / 16., 0.5];
        // AABBOutline.renderBox, outside-camera epsilon. Origin is in BE-local blocks.
        let ext = self.extent.map(|e| e + 1. / 128.);
        let lo: [f32; 3] = std::array::from_fn(|i| origin[i] - ext[i]);
        let hi: [f32; 3] = std::array::from_fn(|i| origin[i] + ext[i]);
        let radius = self.alpha / 30.; // fadeLineWidth is true, authored width 1/15
        super::bounds::edges(lo, hi, radius)
    }
}
pub(super) fn highlight_submit(
    s: &Story,
    t: u16,
    draw: &mut dyn mod_api::BlockEntityDrawContext,
) -> bool {
    let Some(h) = highlight(s, t, draw.partial()) else {
        return true;
    };
    let previous = draw.light();
    // Create's original lightmap is full-bright 0xf000f0; Horizon's packed form has
    // its sky/block byte adjacent and each channel ranges 0..240.
    draw.set_light(0xf0f0);
    let faces = std::array::from_fn(|_| Some(super::bounds::white()));
    let mut ok = true;
    for (lo, hi) in h.edges() {
        ok &= draw.cube(lo, hi, faces, 0xeeeeee);
    }
    draw.set_light(previous);
    ok
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ponder_story::{
        self as story, Action, PULSE_EXTENDER as E, PULSE_REPEATER as R, Step,
    };
    const D: [i32; 3] = [2, 1, 2];
    #[test]
    fn genuine_lamp_and_gauge_are_independently_timed_in_both_stories() {
        for (s, item, ticks, onoff, first, second) in [
            (
                &E,
                "create:pulse_extender",
                456,
                [(92, 188), (335, 441)],
                (90, 91),
                (157, 158),
            ),
            (
                &R,
                "create:pulse_repeater",
                351,
                [(60, 63), (348, 351)],
                (30, 31),
                (78, 79),
            ),
        ] {
            assert_eq!(s.ticks, ticks);
            assert!(gauge(s, [3, 1, 2], item, first.1).is_none());
            assert!(gauge(s, D, "create:pulse_timer", first.1).is_none());
            for (start, end) in onoff {
                let lamp = |t| story::circuit_state(s, [0, 1, 2], t);
                assert_ne!(lamp(start - 1), Some("minecraft:redstone_lamp[lit=true]"));
                assert_eq!(lamp(start), Some("minecraft:redstone_lamp[lit=true]"));
                assert_eq!(lamp(end - 1), Some("minecraft:redstone_lamp[lit=true]"));
                assert_eq!(lamp(end), Some("minecraft:redstone_lamp[lit=false]"));
            }
            assert_ne!(gauge(s, D, item, first.0), gauge(s, D, item, first.1));
            assert_ne!(gauge(s, D, item, second.0), gauge(s, D, item, second.1));
            assert_eq!(story::at_scene(story::choices(item).unwrap()[0]).unwrap().resource,s.resource);
        }
        let e = |t| gauge(&E, D, "create:pulse_extender", t);
        assert_eq!(
            (e(90), e(91), e(158), e(187), e(263), e(334), e(441), e(456)),
            (
                Some((0, 30)),
                Some((30, 30)),
                Some((29, 30)),
                Some((0, 30)),
                Some((0, 120)),
                Some((120, 120)),
                Some((34, 120)),
                Some((19, 120))
            )
        );
        let r = |t| gauge(&R, D, "create:pulse_repeater", t);
        assert_eq!(
            (r(31), r(60), r(62), r(79), r(158), r(348), r(350), r(351)),
            (
                Some((1, 30)),
                Some((30, 30)),
                Some((32, 30)),
                Some((0, 30)),
                Some((0, 120)),
                Some((120, 120)),
                Some((122, 120)),
                Some((122, 120))
            )
        );
    }

    #[test]
    fn cuboid_box_starts_as_point_chases_half_in_scene_and_fades_with_source_width() {
        let h = |age: u16, partial: f32| highlight(&E, 253 + age, partial);
        assert!(highlight(&E, 252, 1.).is_none());
        assert_eq!(h(0, 0.).unwrap().extent, [0.; 3]);
        assert_eq!(h(1, 1.).unwrap().extent, [0.; 3]);
        assert_eq!(h(2, 0.).unwrap().extent, [0.; 3]);
        assert_eq!(h(2, 1.).unwrap().extent, [1. / 12., 1. / 32., 1. / 12.]);
        assert_eq!(h(3, 0.).unwrap(), h(2, 1.).unwrap());
        let shape = h(58, 1.).unwrap();
        assert_eq!(shape.extent, [1. / 6., 1. / 16., 1. / 6.]);
        assert_eq!(h(60, 1.).unwrap().alpha, 1.);
        assert_eq!(h(61, 1.).unwrap().alpha, 0.875f32.powi(3));
        assert_eq!(h(64, 1.).unwrap().alpha, 0.125);
        assert!(h(65, 1.).is_none());
        assert!(highlight(&R, 147, 0.).is_none());
        assert_eq!(highlight(&R, 148 + 58, 1.).unwrap(), shape);
        for (i, (lo, hi)) in shape.edges().iter().enumerate() {
            for j in 0..3 {
                let span = if j == i / 4 {
                    2. * (shape.extent[j] + 1. / 128.) + 1. / 15.
                } else {
                    1. / 15.
                };
                assert!(((hi[j] - lo[j]) / 16. - span).abs() < 1e-6);
            }
        }
    }
    struct Mock {
        light: u32,
        lights: Vec<u32>,
        batches: Vec<([f32; 3], [f32; 3], u32)>,
        decline: bool,
    }
    impl mod_api::BlockEntityDrawContext for Mock {
        fn partial(&self) -> f32 {
            1.
        }
        fn light(&self) -> u32 {
            self.light
        }
        fn set_light(&mut self, value: u32) {
            self.light = value;
            self.lights.push(value);
        }
        fn cube(
            &mut self,
            lo: [f32; 3],
            hi: [f32; 3],
            faces: [Option<mod_api::CubeFace<'_>>; 6],
            tint: u32,
        ) -> bool {
            assert_eq!(self.light, 0xf0f0);
            assert!(
                faces
                    .iter()
                    .all(|f| f.is_some_and(|f| f.sprite == WHITE_SPRITE))
            );
            self.batches.push((lo, hi, tint));
            !(self.decline && self.batches.len() == 6)
        }
    }
    #[test]
    fn all_twelve_edges_use_original_sprite_restore_light_and_refuse_partial_output() {
        for decline in [false, true] {
            let mut d = Mock {
                light: 0x2070,
                lights: vec![],
                batches: vec![],
                decline,
            };
            assert!(highlight_submit(&R, 147, &mut d));
            assert!(d.batches.is_empty() && d.lights.is_empty());
            assert_eq!(highlight_submit(&R, 169, &mut d), !decline);
            assert_eq!(d.light, 0x2070);
            assert_eq!(d.lights, [0xf0f0, 0x2070]);
            assert_eq!(d.batches.len(), 12);
            assert!(d.batches.iter().all(|(_, _, t)| *t == 0xeeeeee));
            for (k, batch) in d.batches.iter().enumerate() {
                let (lo, hi) = highlight(&R, 169, 1.).unwrap().edges()[k];
                assert_eq!(*batch, (lo, hi, 0xeeeeee));
            }
        }
    }
    #[test]
    fn timings_original_markers_scroll_and_authored_right_hand_not_derived_from_text() {
        for (scene, start, total, markers, count) in
            [(&E, 253, 456, [36, 269], 5), (&R, 148, 351, [84, 164], 3)]
        {
            let mut texts = 0;
            let mut boxes = vec![];
            let mut hands = vec![];
            let mut keys = vec![];
            for &Step(t, a) in scene.steps {
                match a {
                    Action::PulseBox(len) => boxes.push((t, len)),
                    Action::Hands(len, p) => hands.push((t, len, p)),
                    Action::Cue { keyframe, .. } => {
                        texts += 1;
                        if keyframe {
                            keys.push(t + 6);
                        }
                    }
                    _ => {}
                }
            }
            assert_eq!(boxes, [(start, 60)]);
            assert_eq!(hands, [(start, 60, [2.5, 1.1875, 2.5])]);
            assert_eq!(texts, count);
            assert_eq!(keys, markers);
            assert_eq!(
                super::super::source_progress(scene),
                (total, markers.as_slice())
            );
        }
    }
}
