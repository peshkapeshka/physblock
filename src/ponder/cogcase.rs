//! KineticsScenes.cogwheelsCanBeEncased — private candidate; see source check.
use crate::ponder_story::{Action as A, Area, Step as S, Story};
use mod_api::{BlockEntityDrawContext, BlockKey};
pub(crate) const HASH: [u8; 32] = [
    0x66, 0xc1, 0xd3, 0xc9, 0x40, 0xc9, 0xba, 0x0a, 0xa9, 0xeb, 0x50, 0x62, 0x24, 0xa3, 0x64, 0x21,
    0xc7, 0x64, 0xb2, 0xdd, 0x7d, 0x4f, 0xdb, 0xef, 0xd0, 0xf2, 0x6f, 0xab, 0x38, 0x31, 0x5e, 0x68,
];
const fn at(x: i32, y: i32, z: i32) -> Area {
    Area([x, y, z], [x, y, z])
}
const fn show(t: u16, a: Area, d: [i8; 3]) -> S {
    S(t, A::Show(a, d))
}
const fn spin(t: u16, a: Area, speed: f32) -> S {
    S(t, A::Spin(a, speed))
}
const DOWN: [i8; 3] = [0, -1, 0];
pub(super) const UPPER: [i32; 3] = [2, 2, 2];
pub(super) const SMALL: &str = "create:andesite_encased_cogwheel";
pub(super) const BIG: &str = "create:brass_encased_large_cogwheel";
const AC: &str = "create:andesite_casing";
const BC: &str = "create:brass_casing";
const WRENCH: &str = "create:wrench";
const ENCASED_CLOSED: &str =
    "create:andesite_encased_cogwheel[axis=y,bottom_shaft=false,top_shaft=false]";
const ENCASED_OPEN: &str =
    "create:andesite_encased_cogwheel[axis=y,bottom_shaft=false,top_shaft=true]";
const LARGE_CLOSED: &str =
    "create:brass_encased_large_cogwheel[axis=y,bottom_shaft=false,top_shaft=false]";
const WRENCH_AT: [f32; 3] = [2.75, 2., 2.25];
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Point {
    Up,
    Down,
    Right,
}
pub(crate) const STORY: Story = Story {
    resource: "create:ponder/cog/encasing.nbt",
    id: "cogwheel_casing",
    // Last 90-tick green caption at 348 holds and then fades for ten. Real progress bar ends at 395.
    ticks: 448,
    steps: &[
        S(0, A::Show(Area([0, 0, 0], [5, 0, 4]), [0, 1, 0])),
        spin(0, at(5, 0, 3), -16.),
        spin(0, at(1, 1, 3), -16.),
        spin(0, at(2, 1, 2), 32.),
        spin(0, at(3, 1, 2), -32.),
        spin(0, at(4, 1, 3), 16.),
        spin(0, at(3, 2, 2), -32.),
        spin(0, at(2, 2, 2), 0.),
        show(10, at(4, 1, 3), DOWN),
        show(15, Area([3, 1, 2], [3, 2, 2]), DOWN),
        show(15, at(2, 1, 2), DOWN),
        show(20, Area([1, 1, 3], [1, 1, 4]), [1, 0, 0]),
        S(40, A::PointedRmb(100, [3.5, 1., 2.5], AC, Point::Up)),
        S(47, A::Set([3, 1, 2], ENCASED_OPEN)),
        spin(47, at(3, 1, 2), -32.),
        S(62, A::PointedRmb(30, [2.5, 2., 2.5], AC, Point::Down)),
        S(69, A::Set([2, 1, 2], ENCASED_CLOSED)),
        spin(69, at(2, 1, 2), 32.),
        S(84, A::PointedRmb(60, [1.5, 1., 3.5], BC, Point::Up)),
        S(91, A::Set([1, 1, 3], LARGE_CLOSED)),
        spin(91, at(1, 1, 3), -16.),
        S(
            101,
            A::Cue {
                len: 70,
                key: "text_1",
                at: [1.5, 2., 3.5],
                tint: None,
                keyframe: true,
            },
        ),
        show(181, at(2, 2, 2), DOWN),
        S(
            196,
            A::Cue {
                len: 90,
                key: "text_2",
                at: [2.5, 2.5, 2.5],
                tint: Some(0xffff5d6c),
                keyframe: true,
            },
        ),
        S(296, A::Marker),
        S(296, A::PointedRmb(25, WRENCH_AT, WRENCH, Point::Right)),
        S(303, A::Set([2, 1, 2], ENCASED_OPEN)),
        spin(328, at(2, 2, 2), 32.),
        S(328, A::RotationDirection(UPPER, 1, 32.)),
        S(
            348,
            A::Cue {
                len: 90,
                key: "text_3",
                at: [2.25, 2., 2.75],
                tint: Some(0xff8cba51),
                keyframe: false,
            },
        ),
        S(388, A::PointedRmb(25, WRENCH_AT, WRENCH, Point::Right)),
        S(395, A::Set([2, 1, 2], ENCASED_CLOSED)),
        spin(395, at(2, 2, 2), 0.),
    ],
};
pub(super) fn shift(pos: [i32; 3], tick: u16) -> f32 {
    if pos != UPPER {
        return 0.;
    }
    let p = |start| f32::from(tick.saturating_sub(start).min(10)) / 10.;
    0.5 * (p(286) - p(318))
}
pub(super) const MODELS: [&str; 3] = [
    "create:block/cogwheel_shaftless",
    "create:block/large_cogwheel_shaftless",
    "create:block/shaft_half",
];
pub(crate) fn preflight(h: &dyn mod_api::ClientHost) -> Option<()> {
    for model in MODELS {
        crate::create::model_ref(model)?;
    }
    for item in [AC, BC, WRENCH] {
        h.item_key(&mod_api::Identifier::parse(item).ok()?)?;
    }
    for id in [SMALL, BIG, BC] {
        h.block_key(id)?;
    }
    h.block_state_id(super::rotors::CARRIER)?;
    Some(())
}
#[derive(Clone, Copy)]
pub(super) enum Case {
    Solid(BlockKey),
    WithTeeth(BlockKey, bool, bool),
}
pub(super) fn piece(h: &dyn mod_api::ClientHost, state: &str) -> Option<Case> {
    let b = crate::kinetics::block_of(state);
    match b {
        BC => Some(Case::Solid(h.block_key(b)?)),
        SMALL | BIG
            if crate::kinetics::prop(state, "axis") == Some("y")
                && crate::kinetics::prop(state, "bottom_shaft") == Some("false") =>
        {
            Some(Case::WithTeeth(
                h.block_key(b)?,
                b == BIG,
                crate::kinetics::prop(state, "top_shaft")?.parse().ok()?,
            ))
        }
        _ => None,
    }
}
/// This chapter uses only the +Y port. The shaftless teeth use the original
/// kinetic phase; the separately enabled north-up partial uses the shaft phase.
fn parts(large: bool, top: bool, pos: [i32; 3]) -> impl Iterator<Item = (&'static str, f32, f32)> {
    use crate::kinetics::{self, Kind};
    let p = rapier3d_f64::glamx::IVec3::from_array(pos);
    let kind = if large { Kind::LargeCog } else { Kind::Cog };
    [
        Some((kinetics::cog_model(large), kinetics::phase(kind, 1, p), 0.)),
        top.then(|| (MODELS[2], kinetics::phase(Kind::Shaft, 1, p), -90.)),
    ]
    .into_iter()
    .flatten()
}
impl Case {
    pub(super) fn draw(
        self,
        d: &mut dyn BlockEntityDrawContext,
        pos: [i32; 3],
        angle: f32,
        slide: [f32; 3],
    ) -> bool {
        d.push();
        d.translate(slide);
        let ok = match self {
            Self::Solid(block) => crate::client::draw_block(d, block, &[]),
            Self::WithTeeth(block, large, top) => {
                let mut ok = crate::client::draw_block(
                    d,
                    block,
                    &[
                        ("axis", "y"),
                        ("bottom_shaft", "false"),
                        ("top_shaft", if top { "true" } else { "false" }),
                    ],
                );
                let mut part = |name, phase: f32, orient_x: f32| {
                    let Some(model) = crate::create::model_ref(name) else {
                        return false;
                    };
                    d.push();
                    d.rotate_about([0., 1., 0.], angle + phase, [0.5; 3]);
                    if orient_x != 0. {
                        d.rotate_about([1., 0., 0.], orient_x, [0.5; 3]);
                    }
                    let ok = d.model(model, u32::MAX).is_ok();
                    d.pop();
                    ok
                };
                for (name, r, angle_x) in parts(large, top, pos) {
                    ok &= part(name, r, angle_x);
                }
                ok
            }
        };
        d.pop();
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ponder_story::{self as st, Action, Step};
    #[test]
    fn stationary_casing_is_not_a_spinning_part_and_the_shaft_is_not_baked_into_the_teeth() {
        assert_eq!(
            parts(false, false, [2, 1, 2]).collect::<Vec<_>>(),
            [(MODELS[0], 22.5, 0.)]
        );
        assert_eq!(
            parts(false, true, [3, 1, 2]).collect::<Vec<_>>(),
            [(MODELS[0], 0., 0.), (MODELS[2], 0., -90.)]
        );
        assert_eq!(
            parts(true, false, [1, 1, 3]).collect::<Vec<_>>(),
            [(MODELS[1], 22.5, 0.)]
        );
        assert_eq!(
            parts(true, true, [1, 1, 2]).collect::<Vec<_>>(),
            [(MODELS[1], 11.25, 0.), (MODELS[2], 0., -90.)]
        );
    }
    #[test]
    fn both_gear_types_get_real_case_and_the_upper_shaft_stops_after_the_last_wrench() {
        let state = |p, t| st::circuit_state(&STORY, p, t);
        assert_eq!(state([3, 1, 2], 46), None);
        assert_eq!(state([3, 1, 2], 47), Some(ENCASED_OPEN));
        assert_eq!(state([2, 1, 2], 68), None);
        assert_eq!(state([2, 1, 2], 69), Some(ENCASED_CLOSED));
        assert_eq!(state([1, 1, 3], 90), None);
        assert_eq!(state([1, 1, 3], 91), Some(LARGE_CLOSED));
        assert_eq!(state([2, 1, 2], 302), Some(ENCASED_CLOSED));
        assert_eq!(state([2, 1, 2], 303), Some(ENCASED_OPEN));
        assert_eq!(state([2, 1, 2], 395), Some(ENCASED_CLOSED));
        for (pos, rpm) in [
            ([5, 0, 3], -16.),
            ([4, 1, 3], 16.),
            ([3, 1, 2], -32.),
            ([2, 1, 2], 32.),
            ([1, 1, 3], -16.),
            ([3, 2, 2], -32.),
        ] {
            assert_eq!(st::phase(&STORY, pos, 0).1, rpm);
            assert_eq!(st::phase(&STORY, pos, 395).1, rpm);
        }
        assert_eq!(
            [327, 328, 394, 395].map(|t| st::phase(&STORY, UPPER, t).1),
            [0., 32., 32., 0.]
        );
        assert_eq!(st::choices("create:cogwheel"),Some(&[6,15,19][..]));
        assert_eq!(st::choices("create:large_cogwheel"),Some(&[15,10,19][..]));
    }
    #[test]
    fn genuine_independent_shaft_moves_only_during_original_windows_in_its_own_column() {
        assert!(!st::revealed(&STORY, UPPER, 180));
        assert_eq!(st::reveal_track(&STORY, UPPER, 196.), Some(([0.; 3], 1.)));
        let h = |t| shift(UPPER, t);
        assert_eq!(
            [286, 291, 296, 317, 318, 323, 328].map(h),
            [0., 0.25, 0.5, 0.5, 0.5, 0.25, 0.]
        );
        assert_eq!(shift([3, 2, 2], 291), 0.);
        assert_eq!(
            super::super::source_progress(&STORY),
            (395, &[107, 202, 296][..])
        );
        assert_eq!(STORY.ticks, 448);
        let key: Vec<_> = STORY
            .steps
            .iter()
            .filter_map(|&Step(t, a)| match a {
                Action::Marker => Some(t),
                Action::Cue { keyframe: true, .. } => Some(t + 6),
                _ => None,
            })
            .collect();
        assert_eq!(key, [107, 202, 296]);
    }
    #[test]
    fn original_five_pointer_windows_keep_each_item_direction_and_divot_position() {
        use Point::*;
        let windows: Vec<_> = STORY
            .steps
            .iter()
            .filter_map(|&Step(t, a)| match a {
                Action::PointedRmb(len, pos, item, side) => Some((t, len, pos, item, side)),
                _ => None,
            })
            .collect();
        assert_eq!(
            windows,
            [
                (40, 100, [3.5, 1., 2.5], AC, Up),
                (62, 30, [2.5, 2., 2.5], AC, Down),
                (84, 60, [1.5, 1., 3.5], BC, Up),
                (296, 25, WRENCH_AT, WRENCH, Right),
                (388, 25, WRENCH_AT, WRENCH, Right)
            ]
        );
        let v = |p| super::super::cog_input_geom([100., 100.], 1., p);
        assert_eq!(v(Up).0, [76., 110., 48., 24.]);
        assert_eq!(v(Down).0, [76., 66., 48., 24.]);
        assert_eq!(v(Right).0, [42., 88., 48., 24.]);
        assert_eq!(
            (v(Up).1, v(Down).1, v(Right).1),
            ([96., 101.], [96., 91.], [91., 96.])
        );
        assert_eq!((v(Up).2, v(Down).2, v(Right).2), (2, 0, 3));
    }
}
