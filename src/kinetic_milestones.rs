//! Create 6.0.10 (MIT): SpeedControllerBlockEntity.updateTargetRotation,
//! StressGaugeBlockEntity.addToGoggleTooltip/onObserved, GaugeObservedPacket.
use crate::{
    advancements::{self, Builtin},
    kinetics::{self, Kind, Net, Node, Stress},
};
use mod_api::{
    BlockEntityRef, ClipBlock, ClipFluid, EquipmentSlot, LevelRef, LivingRef, PlayerRef, ServerHost,
};
use rapier3d_f64::glamx::{DVec3, IVec3};
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
};

pub(crate) const CONTROLLER: &str = "create:rotation_speed_controller";
pub(crate) const GAUGE: &str = "create:stressometer";
const LIMIT: usize = 256;
const APPLY_TICKS: i64 = 4;

type Key = (LevelRef, IVec3);

#[derive(Clone, Copy)]
struct TargetChange {
    controller: BlockEntityRef,
    target: i32,
    when: i64,
}
static TARGETS: LazyLock<Mutex<HashMap<Key, TargetChange>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[derive(Clone, Copy)]
struct Observation {
    viewer: PlayerRef,
    pos: IVec3,
    gauge: BlockEntityRef,
}
type Observations = HashMap<(LevelRef, u128), Observation>;
static OBSERVATIONS: LazyLock<Mutex<Observations>> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub(crate) fn clear() {
    TARGETS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    OBSERVATIONS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
}

// The RPM edit may happen before this tick's collected network states
// reflect the actual new blockstate. Wait only for the solve incorporating
// this edit, never for a later unrelated power-up or an arbitrary cog.
pub(crate) fn target_changed(
    h: &dyn ServerHost,
    l: LevelRef,
    pos: IVec3,
    old_be: Option<BlockEntityRef>,
    target: i32,
) {
    if crate::plot::in_area(pos.x, pos.z) {
        return;
    }
    let (Some(controller), Some(when)) = (old_be, l.game_time(h)) else {
        return;
    };
    if h.block_entity(l, pos.to_array()) != Some(controller)
        || !l
            .block_state(h, pos.to_array())
            .and_then(|s| h.block_state_string(s))
            .and_then(|s| kinetics::parse(&s))
            .is_some_and(|n| n.kind == Kind::SpeedController && n.rpm == target)
    {
        return;
    }
    let mut q = TARGETS.lock().unwrap_or_else(|e| e.into_inner());
    if q.len() < LIMIT || q.contains_key(&(l, pos)) {
        q.insert(
            (l, pos),
            TargetChange {
                controller,
                target,
                when,
            },
        );
    }
}

fn applicable(when: i64, target: i32, now: i64, sampled_target: Option<i32>) -> Apply {
    if !now
        .checked_sub(when)
        .is_some_and(|age| (0..=APPLY_TICKS).contains(&age))
    {
        return Apply::Drop;
    }
    if sampled_target == Some(target) {
        Apply::Check
    } else {
        Apply::Wait
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Apply {
    Drop,
    Check,
    Wait,
}

fn right_cog(state: &str) -> bool {
    // CogWheelBlock is the only dedicated original implementation; encased
    // large wheels, vertical cogs and the smaller ordinary cog are distinct.
    kinetics::block_of(state) == "create:large_cogwheel"
        && matches!(kinetics::prop(state, "axis"), Some("x" | "z"))
}

fn solve_targets(
    h: &dyn ServerHost,
    l: LevelRef,
    nodes: &HashMap<IVec3, Node>,
    speeds: &HashMap<IVec3, f64>,
) {
    let Some(now) = l.game_time(h) else { return };
    let mut due = Vec::new();
    TARGETS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|&(level, pos), change| {
            if l != level {
                return true;
            }
            let sampled = nodes
                .get(&pos)
                .filter(|n| n.kind == Kind::SpeedController)
                .map(|n| n.rpm);
            match applicable(change.when, change.target, now, sampled) {
                Apply::Wait => true,
                Apply::Drop => false,
                Apply::Check => {
                    due.push((pos, *change));
                    false
                }
            }
        });
    for (pos, change) in due {
        if h.block_entity(l, pos.to_array()) != Some(change.controller)
            || !l
                .block_state(h, pos.to_array())
                .and_then(|s| h.block_state_string(s))
                .and_then(|s| kinetics::parse(&s))
                .is_some_and(|n| n.kind == Kind::SpeedController && n.rpm == change.target)
            || !speeds
                .get(&pos)
                .is_some_and(|rpm| rpm.is_finite() && *rpm != 0.0)
            || !right_cog(&crate::transport::state_at(h, l, pos + IVec3::Y))
        {
            continue;
        }
        advancements::machine_event(h, l, pos.to_array(), Builtin::SpeedController);
    }
}

fn looking_at_gauge(h: &dyn ServerHost, l: LevelRef, p: PlayerRef, q: IVec3) -> bool {
    if p.entity().level(h) != Some(l)
        || p.may_build(h) != Some(true)
        || p.is_spectator(h) != Some(false)
        || crate::plot::in_area(q.x, q.z)
        || !l.is_loaded(h, q.to_array())
    {
        return false;
    }
    let ent = p.entity();
    let living = LivingRef::new(ent);
    if !living
        .equipment(h, EquipmentSlot::Head)
        .is_some_and(|stack| crate::api::goggles::is_goggles(&stack.item().id(h)))
    {
        return false;
    }
    let (Some(eye), Some(look)) = (ent.eye_position(h), ent.view_vector(h)) else {
        return false;
    };
    let eye = DVec3::from_array(eye);
    let look = DVec3::from_array(look).normalize_or_zero();
    let reach = living
        .attribute_value(h, "minecraft:block_interaction_range")
        .unwrap_or(4.5);
    if !reach.is_finite() || reach <= 0.0 || !eye.is_finite() || look == DVec3::ZERO {
        return false;
    }
    let end = eye + look * reach.min(64.0);
    l.clip(
        h,
        eye.to_array(),
        end.to_array(),
        ClipBlock::Outline,
        ClipFluid::None,
    )
    .is_some_and(|hit| !hit.miss && !hit.world_border && hit.block == q.to_array())
        && kinetics::block_of(&crate::transport::state_at(h, l, q)) == GAUGE
}

pub(crate) fn observe(h: &dyn ServerHost, l: LevelRef, p: PlayerRef, q: IVec3) {
    let key = (l, p.uuid());
    {
        let obs = OBSERVATIONS.lock().unwrap_or_else(|e| e.into_inner());
        if obs.len() >= LIMIT || obs.contains_key(&key) {
            return;
        }
    }
    if looking_at_gauge(h, l, p, q)
        && let Some(gauge) = h.block_entity(l, q.to_array())
    {
        OBSERVATIONS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(
                key,
                Observation {
                    viewer: p,
                    pos: q,
                    gauge,
                },
            );
    }
}

// StressGaugeBlockEntity's actual dial is float. Zero-speed and empty networks
// cannot show one, overload reads 1.125, and Mth.equal's tolerance is strict.
fn maxed(stress: Stress, rpm: f64) -> bool {
    if !rpm.is_finite()
        || rpm == 0.0
        || stress.over()
        || !stress.capacity.is_finite()
        || !stress.stress.is_finite()
        || stress.capacity <= 0.0
    {
        return false;
    }
    let dial = stress.stress as f32 / stress.capacity as f32;
    (dial - 1.0).abs() < 1.0e-5_f32
}

fn solve_observations(h: &dyn ServerHost, l: LevelRef, nets: &[Net], speeds: &HashMap<IVec3, f64>) {
    let mut ready = Vec::new();
    OBSERVATIONS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|&(level, _), obs| {
            if l != level {
                return true;
            }
            ready.push(*obs);
            false
        });
    for Observation { viewer, pos, gauge } in ready {
        if h.block_entity(l, pos.to_array()) != Some(gauge) || !looking_at_gauge(h, l, viewer, pos)
        {
            continue;
        }
        // Original behavior stores the real placement owner, not whichever
        // player happens to read their gauge.
        advancements::machine_event(h, l, pos.to_array(), Builtin::Stressometer);
        if nets
            .iter()
            .find(|n| n.cells.contains_key(&pos))
            .is_some_and(|n| maxed(n.stress, speeds.get(&pos).copied().unwrap_or(0.0)))
        {
            advancements::machine_event(h, l, pos.to_array(), Builtin::StressometerMaxed);
        }
    }
}

pub(crate) fn solved(
    h: &dyn ServerHost,
    l: LevelRef,
    nodes: &HashMap<IVec3, Node>,
    nets: &[Net],
    speeds: &HashMap<IVec3, f64>,
) {
    solve_targets(h, l, nodes, speeds);
    solve_observations(h, l, nets, speeds);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maximum_uses_the_original_dial_not_the_rounded_display_percent() {
        let is = |stress, capacity, rpm| maxed(Stress { stress, capacity }, rpm);
        assert!(is(1024.0, 1024.0, -64.0));
        assert!(is(1023.998, 1024.0, 64.0));
        assert!(!is(1023.5, 1024.0, 64.0)); // Formats to 100%, but the dial is not 1.
        assert!(!is(1024.001, 1024.0, 64.0)); // Overstress is not maximum use.
        assert!(!is(1024.0, 1024.0, 0.0));
        assert!(!is(0.0, 0.0, 64.0));
        assert!(!is(f64::NAN, 1024.0, 64.0));
    }

    #[test]
    fn rpm_setting_cannot_trigger_from_a_previous_or_later_unrelated_solve() {
        assert_eq!(applicable(100, 64, 100, Some(32)), Apply::Wait);
        assert_eq!(applicable(100, 64, 101, None), Apply::Wait);
        assert_eq!(applicable(100, 64, 101, Some(64)), Apply::Check);
        assert_eq!(applicable(100, 64, 105, Some(64)), Apply::Drop);
        assert_eq!(applicable(100, 64, 99, Some(64)), Apply::Drop);
    }

    #[test]
    fn only_a_dedicated_horizontal_large_cog_meets_the_callback() {
        assert!(right_cog("create:large_cogwheel[axis=x]"));
        assert!(right_cog("create:large_cogwheel[axis=z]"));
        assert!(!right_cog("create:large_cogwheel[axis=y]"));
        assert!(!right_cog("create:cogwheel[axis=x]"));
        assert!(!right_cog("create:andesite_encased_large_cogwheel[axis=x]"));
    }
}
