//! Pinned Create 6.0.10-280 FanScenes.direction. Private source candidate;
//! all BEs, air and the four parrot variants are isolated from the real world.
use crate::ponder_story::{Action, Area, Step, Story};
pub(crate) const FAN: [i32; 3] = [1, 1, 4];
pub(crate) const BIRD: [i32; 3] = [1, 1, 3]; // genuine air at floor-top, never pickable
pub(crate) const HASH: [u8; 32] = [
    179, 169, 197, 149, 241, 121, 154, 233, 74, 181, 51, 56, 191, 18, 215, 170, 148, 170, 5, 255,
    161, 66, 32, 230, 218, 141, 229, 124, 247, 201, 47, 75,
];
const fn cell(p: [i32; 3]) -> Area {
    Area(p, p)
}
const LINE: Area = Area([3, 1, 0], [3, 1, 5]);
const BOTTOM: Area = Area([4, 0, 0], [5, 0, 1]); // only two kinetic cells in this range
const OUT: Area = Area([1, 1, 4], [3, 1, 5]);
const POS_MID: [i32; 3] = [2, 1, 5];
const TOGGLE: Area = Area([3, 1, 4], [3, 2, 4]);
const INDICATOR: [i32; 3] = [1, 1, 5];
pub(crate) const STORY: Story = Story {
    resource: "create:ponder/fan/direction.nbt",
    id: "fan_direction",
    ticks: 298,
    steps: &[
        Step(0, Action::Show(Area([0, 0, 0], [5, 0, 5]), [0, 1, 0])),
        Step(0, Action::Spin(BOTTOM, 16.)),
        Step(0, Action::Spin(LINE, -32.)),
        Step(0, Action::Spin(OUT, -32.)),
        Step(0, Action::Spin(cell(POS_MID), 32.)),
        Step(5, Action::Show(LINE, [0, -1, 0])),
        Step(5, Action::Show(cell([3, 2, 4]), [0, -1, 0])),
        Step(5, Action::Show(Area([2, 1, 5], [1, 1, 5]), [0, -1, 0])),
        Step(15, Action::Show(cell(FAN), [0, 0, 1])),
        Step(55, Action::RotationDirection(INDICATOR, 2, -32.)),
        Step(
            77,
            Action::Cue {
                len: 80,
                key: "text_1",
                at: [1.5, 2., 4.5],
                tint: None,
                keyframe: true,
            },
        ),
        Step(167, Action::Power(TOGGLE, true)),
        Step(167, Action::Redstone([3, 2, 4])),
        Step(167, Action::Marker),
        Step(167, Action::Spin(OUT, 32.)),
        Step(167, Action::Spin(cell(POS_MID), -32.)),
        Step(167, Action::RotationDirection(INDICATOR, 2, 32.)),
        Step(
            198,
            Action::Cue {
                len: 60,
                key: "text_2",
                at: [1.5, 2., 4.5],
                tint: None,
                keyframe: false,
            },
        ),
        Step(268, Action::Power(TOGGLE, false)),
        Step(268, Action::Redstone([3, 2, 4])),
        Step(268, Action::Spin(BOTTOM, 64.)),
        Step(268, Action::Spin(LINE, -128.)),
        Step(268, Action::Spin(OUT, -128.)),
        Step(268, Action::Spin(cell(POS_MID), 128.)),
        Step(268, Action::RotationSpeedSmall(INDICATOR, 2, -128.)),
    ],
};
pub(super) fn north_rpm(t: u16) -> f32 {
    crate::ponder_story::phase(&STORY, FAN, t).1
}
pub(super) fn parts(
    d: &mut dyn mod_api::BlockEntityDrawContext,
    shaft: mod_api::ModelRef,
    blade: mod_api::ModelRef,
    t: u16,
    clock: u32,
) -> bool {
    let rpm = north_rpm(t);
    // Original EncasedFanRenderer uses the positive Z axis and both original
    // partials preface SOUTH (opposite NORTH), so there is no Y rotation.
    let phase = crate::kinetics::phase(
        crate::kinetics::Kind::Shaft,
        2,
        rapier3d_f64::glamx::IVec3::from_array(FAN),
    );
    let mut ok = true;
    for (m, turn) in [
        (shaft, super::water::angle(clock, rpm) + phase),
        (
            blade,
            super::water::angle(clock, crate::kinetics::fan_blade_speed(rpm)),
        ),
    ] {
        d.push();
        d.rotate_about([0., 0., 1.], turn, [0.5; 3]);
        ok &= d.model(m, u32::MAX).is_ok();
        d.pop();
    }
    ok
}
pub(super) fn bird_fade(t: u16) -> f32 {
    let f = (1. - f32::from(t.saturating_sub(55).min(10)) / 10.).clamp(0., 1.);
    1. - f * f
}
pub(super) fn bird_draw(
    d: &mut dyn mod_api::BlockEntityDrawContext,
    art: &mod_api::ModelPart,
    t: u16,
    clock: u32,
    variant: usize,
) -> bool {
    if t < 55 {
        return true;
    }
    let Some(&skin) = super::fan_parrot::SKINS.get(variant) else {
        return false;
    };
    let fade = bird_fade(t);
    if fade == 0. {
        return true;
    }
    let mut baked = art.clone();
    if !super::fan_parrot::set_pose(&mut baked, t, clock, 1.) {
        return false;
    }
    let (delta, yaw) = super::fan_parrot::offset(f64::from(t));
    d.push();
    // Own BIRD cell is at (1,1,3). The original spawns at (1.5,1,3.5).
    // CreateParrotInstruction: DOWN over 10 ticks. applyFade uses fade-1.
    d.translate([0.5, 0.5 * (1. - fade), 0.5 + delta as f32]);
    d.rotate_about([0., 1., 0.], yaw as f32, [0.; 3]);
    // EntityRenderDispatcher yaw=0, living model faces model-space -Z, feet at 24/16.
    d.scale([1., -1., -1.]);
    d.translate([0., -1.501, 0.]);
    let ok = d.model_part(&baked, skin, 0xff_ffff);
    d.pop();
    ok
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::ponder_story as story;
    #[test]
    fn fan_reversal_moves_exactly_output_segment_but_final_spin_multiplies_every_template_rotor() {
        for (pos, speed, rev) in [
            ([4, 0, 0], 16., false),
            ([5, 0, 1], 16., false),
            ([3, 1, 0], -32., false),
            ([3, 1, 1], -32., false),
            ([3, 1, 2], -32., false),
            ([3, 1, 3], -32., false),
            (FAN, -32., true),
            ([3, 1, 4], -32., true),
            ([1, 1, 5], -32., true),
            (POS_MID, 32., true),
            ([3, 1, 5], -32., true),
        ] {
            for t in [0, 55, 166, 167, 197, 198, 267, 268, 298] {
                assert_eq!(
                    story::phase(&STORY, pos, t).1,
                    speed
                        * if t >= 268 {
                            4.
                        } else if rev && t >= 167 {
                            -1.
                        } else {
                            1.
                        }
                );
            }
        }
        assert!(story::reveal_track(&STORY, FAN, 14.).is_none());
        assert_eq!(story::reveal_track(&STORY, FAN, 30.), Some(([0.; 3], 1.)));
        assert_eq!(
            (bird_fade(55), bird_fade(60), bird_fade(65)),
            (0., 0.75, 1.)
        );
        assert_eq!(BIRD, [1, 1, 3]);
        assert_eq!(
            super::super::source_progress(&STORY),
            (198, &[83u16, 167][..])
        );
        assert_eq!(super::super::plate_origin(&STORY), [0., 1.]);
    }
}

#[cfg(test)]
mod model_tests {
    use super::*;
    use mod_api::{BlockEntityDrawContext, ModelError, ModelRef};
    #[derive(Default)]
    struct Draw {
        turns: Vec<f32>,
        models: Vec<ModelRef>,
        depth: i8,
        reject: Option<ModelRef>,
    }
    impl BlockEntityDrawContext for Draw {
        fn push(&mut self) {
            self.depth += 1
        }
        fn pop(&mut self) {
            self.depth -= 1
        }
        fn rotate_about(&mut self, axis: [f32; 3], deg: f32, pivot: [f32; 3]) {
            assert_eq!((axis, pivot, self.depth), ([0., 0., 1.], [0.5; 3], 1));
            self.turns.push(deg);
        }
        fn model(&mut self, m: ModelRef, col: u32) -> Result<(), ModelError> {
            assert_eq!((col, self.depth), (u32::MAX, 1));
            self.models.push(m);
            if self.reject == Some(m) {
                Err(ModelError::UnknownModel)
            } else {
                Ok(())
            }
        }
    }
    #[test]
    fn centre_uses_two_original_models_and_fivefold_independent_blade_on_each_side_of_toggle() {
        use mod_api::__private::built::model_ref;
        let (shaft, blade) = (model_ref(1, 2), model_ref(1, 3));
        for (t, turn, blade_turn) in [(120, -9.6, -48.), (167, 9.6, 48.), (268, -38.4, -192.)] {
            let mut d = Draw::default();
            assert!(parts(&mut d, shaft, blade, t, 1));
            assert_eq!(d.models, [shaft, blade]);
            let ph = crate::kinetics::phase(
                crate::kinetics::Kind::Shaft,
                2,
                rapier3d_f64::glamx::IVec3::from_array(FAN),
            );
            assert!(
                (d.turns[0] - ph - turn).abs() < 1e-4 && (d.turns[1] - blade_turn).abs() < 1e-4
            );
            assert_ne!(d.turns[0], d.turns[1]);
            d.reject = Some(blade);
            assert!(!parts(&mut d, shaft, blade, t, 1));
            assert_eq!(d.depth, 0);
        }
    }
}
