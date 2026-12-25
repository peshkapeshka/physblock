//! Catnip AABBOutline.bufferCuboidLine expressed in the pinned SDK's GUI scene space.
//! Points are cell-local in blocks; output cube endpoints are native model texels.
use crate::ponder_story::{Action, Step, Story};
use mod_api::{BlockEntityDrawContext, CubeFace};

pub(super) const WHITE_SPRITE: &str = "physblock:ponder/outline_white";
/// Грань рамки. Без явного UV `cube` берёт его из координат бруска, а у длинного ребра они
/// выходят за спрайт — на рамку попадают соседние картинки атласа.
pub(super) fn white() -> CubeFace<'static> {
    CubeFace::new(WHITE_SPRITE).with_uv([4.0, 4.0, 12.0, 12.0])
}
pub(super) fn edges(lo: [f32; 3], hi: [f32; 3], radius: f32) -> [([f32; 3], [f32; 3]); 12] {
    std::array::from_fn(|k| {
        let axis = k / 4;
        let j = (axis + 1) % 3;
        let h = (axis + 2) % 3;
        let mut start = lo;
        if k % 4 & 1 != 0 {
            start[j] = hi[j];
        }
        if k % 4 & 2 != 0 {
            start[h] = hi[h];
        }
        let mut end = start;
        end[axis] = hi[axis];
        // Outline.bufferCuboidLine gives half-width end caps as well as thickness.
        (
            start.map(|v| (v - radius) * 16.),
            end.map(|v| (v + radius) * 16.),
        )
    })
}

/// For four distinct original ChaseAABBInstruction slots, initial and target boxes
/// coincide: unlike PulseBox, these don't chase outward from a point. Outliner's
/// expired solid lines shrink cubically; it doesn't blend their material.
pub(super) fn width_factor(age: u16, length: u16, partial: f32) -> Option<f32> {
    if !partial.is_finite() || u32::from(age) > u32::from(length) + 5 {
        return None;
    }
    let remaining = i32::from(length) - i32::from(age);
    let level = |r: i32| (1. + r.min(0) as f32 / 8.).clamp(0., 1.);
    let p = partial.clamp(0., 1.);
    let a = level(remaining + 1);
    let v = (a + (level(remaining) - a) * p).powi(3);
    (v >= 0.125).then_some(v)
}
/// Submitted in the wheel carrier's **unrotated** cell-local coordinate system,
/// in the same scene geometry pass as the water, shafts and genuine wheel model.
pub(super) fn wheel(
    d: &mut dyn BlockEntityDrawContext,
    s: &Story,
    t: u16,
    anchor: [i32; 3],
) -> bool {
    let p = d.partial();
    let boxes = s.steps.iter().filter_map(|&Step(at, a)| {
        let Action::Outline(length, color, lo, hi) = a else {
            return None;
        };
        let w = width_factor(t.checked_sub(at)?, length, p)?;
        let lo = std::array::from_fn(|i| lo[i] - anchor[i] as f32 - 1. / 128.);
        let hi = std::array::from_fn(|i| hi[i] - anchor[i] as f32 + 1. / 128.);
        Some((lo, hi, w / 32., color & 0xffffff))
    });
    let mut boxes = boxes.peekable();
    if boxes.peek().is_none() {
        return true;
    }
    let saved = d.light();
    d.set_light(0xf0f0);
    let faces = std::array::from_fn(|_| Some(white()));
    let mut ok = true;
    for (lo, hi, radius, rgb) in boxes {
        for (a, b) in edges(lo, hi, radius) {
            ok &= d.cube(a, b, faces, rgb);
        }
    }
    d.set_light(saved);
    ok
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ponder::{bigwater, water};
    struct Draw {
        partial: f32,
        light: u32,
        fail: Option<usize>,
        lights: Vec<u32>,
        cubes: Vec<([f32; 3], [f32; 3], u32)>,
    }
    impl Default for Draw {
        fn default() -> Self {
            Self {
                partial: 1.,
                light: 0x4070,
                fail: None,
                lights: vec![],
                cubes: vec![],
            }
        }
    }
    impl BlockEntityDrawContext for Draw {
        fn partial(&self) -> f32 {
            self.partial
        }
        fn light(&self) -> u32 {
            self.light
        }
        fn set_light(&mut self, n: u32) {
            self.lights.push(n);
            self.light = n;
        }
        fn cube(
            &mut self,
            a: [f32; 3],
            b: [f32; 3],
            faces: [Option<CubeFace<'_>>; 6],
            t: u32,
        ) -> bool {
            assert_eq!(self.light, 0xf0f0);
            assert!(
                faces
                    .iter()
                    .all(|f| f.is_some_and(|f| f.sprite == WHITE_SPRITE))
            );
            self.cubes.push((a, b, t));
            self.fail != Some(self.cubes.len())
        }
    }
    #[test]
    fn four_distinct_boxes_start_full_width_and_fade_together_after_original_duration() {
        for (s, anchor, first, end, min0, max0) in [
            (
                &water::WATER,
                water::WHEEL,
                55,
                135,
                [-1., 16., 0.],
                [17., 20., 16.],
            ),
            (
                &bigwater::STORY,
                bigwater::WHEEL,
                65,
                145,
                [-2., 32., -16.],
                [18., 36., 32.],
            ),
        ] {
            for (tick, count) in [
                (first - 1, 0),
                (first, 12),
                (first + 5, 24),
                (first + 10, 36),
                (first + 15, 48),
                (end, 48),
                (end + 4, 48),
                (end + 5, 0),
            ] {
                let mut d = Draw::default();
                assert!(wheel(&mut d, s, tick, anchor));
                assert_eq!(d.cubes.len(), count);
                assert_eq!(d.light, 0x4070);
                if count == 0 {
                    assert!(d.lights.is_empty());
                    continue;
                }
                assert_eq!(d.lights, [0xf0f0, 0x4070]);
                let r = if tick == end + 4 { 0.5 * 0.125 } else { 0.5 };
                for (k, (lo, hi, t)) in d.cubes[..12].iter().enumerate() {
                    assert_eq!(*t, 0x0084ff);
                    let axis = k / 4;
                    for i in 0..3 {
                        let span = if i == axis {
                            max0[i] - min0[i] + 0.25
                        } else {
                            0.
                        };
                        assert!((hi[i] - lo[i] - span - 2. * r).abs() < 1e-6);
                        assert!(lo[i] >= min0[i] - 0.125 - r && hi[i] <= max0[i] + 0.125 + r);
                    }
                }
            }
            let mut bad = Draw {
                fail: Some(25),
                ..Default::default()
            };
            assert!(!wheel(&mut bad, s, first + 15, anchor));
            assert_eq!(bad.light, 0x4070);
            assert_eq!(bad.cubes.len(), 48);
        }
        assert_eq!(width_factor(84, 80, 1.), Some(0.125));
        assert_eq!(width_factor(85, 80, 0.), Some(0.125));
        assert!(width_factor(85, 80, 0.5).is_none());
        assert!(width_factor(0, 80, f32::NAN).is_none());
    }
    #[test]
    fn original_blue_wood_caption_is_not_flow_markers_medium_palette() {
        for (s, text) in [(&water::WATER, "text_3"), (&bigwater::STORY, "text_5")] {
            assert_eq!(
                s.steps
                    .iter()
                    .filter(|&&Step(_, a)| matches!(a, Action::Outline(_, 0xff0084ff, ..)))
                    .count(),
                4
            );
            assert_eq!(
                s.steps.iter().find_map(|&Step(_, a)| match a {
                    Action::Cue { key, tint, .. } if key == text => tint,
                    _ => None,
                }),
                Some(0xff5f6caf)
            );
        }
    }
}
