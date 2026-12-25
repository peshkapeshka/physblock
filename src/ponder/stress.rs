//! Real KineticsScenes::gauge(false). The array of setters, not an invented
//! function of shaft RPM, drives the stress dial. Nothing uses gameplay stress.
use crate::ponder_story::{Action, Step};
pub(super) const GAUGE: [i32; 3] = [2, 1, 3];
pub(crate) const CRUSHER: &str = "create:crushing_wheel[axis=x]";

pub(super) fn dial(t: u16, p: f32) -> f32 {
    let mut before = 0.;
    let mut now = 0.;
    let mut target = 0.;
    // PonderScene ticks level BEs before applying this tick's instructions.
    let mut steps = crate::ponder_story::STRESSOMETER.steps.iter().peekable();
    for i in 0..=t {
        before = now;
        now += (target - now) * 0.125;
        while steps.peek().is_some_and(|v| v.0 <= i) {
            if let Some(Step(_, Action::StressValue(value))) = steps.next() {
                target = *value;
            }
        }
    }
    before + (now - before) * p.clamp(0., 1.)
}
/// KineticBlockEntityRenderer.CachedBuffers.block for the exact X variant.
/// The original kinetic renderer rotates the entire state around its own centre.
/// These two cells share the even y+z shaft phase, not opposite arcs. Never
/// emit both a static wheel and a second rotated block entity.
pub(super) fn crusher(
    pos: [i32; 3],
    state_name: &str,
    t: u16,
    clock: u32,
) -> Option<([f32; 3], [f32; 3])> {
    let first = match pos {
        [5, 1, 3] => 129,
        [4, 1, 3] => 149,
        _ => return None,
    };
    if t < first
        || crate::kinetics::block_of(state_name) != "create:crushing_wheel"
        || crate::kinetics::prop(state_name, "axis") != Some("x")
    {
        return None;
    }
    let a = super::water::angle(clock, 32.)
        + crate::kinetics::phase(crate::kinetics::Kind::Shaft, 0, pos.into());
    Some(([a, 0., 0.], pos.map(|v| v as f32 + 0.5)))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gauge_and_rigid_baked_wheels_follow_distinct_original_lifecycles() {
        assert_eq!(dial(129, 1.), 0.);
        assert_eq!(dial(130, 0.), 0.);
        assert_eq!(dial(130, 0.5), 0.03125);
        assert_eq!(dial(130, 1.), 0.0625);
        let a = dial(149, 1.);
        assert!((a - (0.5 * (1. - 0.875f32.powi(20)))).abs() < 1e-5);
        assert_eq!(dial(150, 0.), a);
        assert!((dial(150, 1.) - (a + (0.9 - a) * 0.125)).abs() < 1e-6);
        assert!((dial(280, 1.) - 0.9).abs() < 1e-5);
        assert!(crusher([4, 1, 3], CRUSHER, 148, 100).is_none());
        assert!(crusher([5, 1, 3], CRUSHER, 128, 100).is_none());
        let (a, pa) = crusher([5, 1, 3], CRUSHER, 129, 0).unwrap();
        let (b, pb) = crusher([4, 1, 3], CRUSHER, 149, 0).unwrap();
        assert_eq!(a, [22.5, 0., 0.]);
        assert_eq!(b, a);
        assert_eq!((pa, pb), ([5.5, 1.5, 3.5], [4.5, 1.5, 3.5]));
        assert!(crusher([4, 1, 3], "create:crushing_wheel[axis=z]", 149, 0).is_none());
        assert!(crusher([2, 1, 3], CRUSHER, 150, 0).is_none());
    }
    #[test]
    fn real_stress_program_keeps_independent_speed_and_goggles_and_compares_at_three_markers() {
        use crate::ponder_story::STRESSOMETER;
        let s = &STRESSOMETER;
        assert_eq!(s.ticks, 456);
        assert_eq!(super::super::source_progress(s), (456, &[45, 202, 332][..]));
        assert_eq!(crate::ponder_story::phase(s, GAUGE, 200).1, 32.);
        assert!(
            s.steps
                .iter()
                .any(|x| matches!(x, Step(189, Action::RightItem(80, _, "create:goggles"))))
        );
        assert!(
            s.steps
                .iter()
                .any(|x| matches!(x, Step(306, Action::Power(_, true))))
        );
        assert_eq!(
            s.steps
                .iter()
                .filter(|x| matches!(x.1, Action::Redstone(_)))
                .count(),
            3
        );
        assert_eq!(s.resource, crate::ponder_story::SPEEDOMETER.resource);
        assert_ne!(s.id, crate::ponder_story::SPEEDOMETER.id);
    }
}
