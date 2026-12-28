//! Create 6.0.10 (MIT): SlidingDoorMovementBehaviour, DoorMovingInteraction,
//! DoorControl and DoorControlBehaviour. Only the wanted state transition
//! overrides a passenger's manual click. Doors on plots have no redstone world.
use super::*;

pub(crate) const KEY: &str = "PbDoorControl";
pub(crate) const MODES: [&str; 6] = ["all", "north", "east", "south", "west", "none"];
const CONTEXT: &str = "PbTrainDoorOpen";
pub(crate) fn mode(n: &Compound) -> usize {
    if let Some(Tag::Byte(i)) = n.get(&KEY.into()) {
        (*i as usize).min(5)
    } else {
        0
    }
}
fn wanted(mode: usize, door: IVec3) -> bool {
    mode == 0
        || match door {
            IVec3::NEG_Z => mode == 1,
            IVec3::X => mode == 2,
            IVec3::Z => mode == 3,
            IVec3::NEG_X => mode == 4,
            _ => false,
        }
}
pub(super) fn facing(s: &str, d: DVec3, r: DQuat) -> IVec3 {
    let old = transport::facing_vec(s).unwrap_or(IVec3::NEG_Z);
    let axis = IVec3::new(old.x.abs(), 0, old.z.abs());
    let v = r
        * (axis.as_dvec3()
            * if (d - old.as_dvec3() * 0.45).dot(axis.as_dvec3()) < 0. {
                -1.
            } else {
                1.
            });
    if v.x.abs() > v.z.abs() {
        IVec3::X * v.x.signum() as i32
    } else {
        IVec3::Z * v.z.signum() as i32
    }
}

fn vanilla_mate(h: &mut dyn ServerHost, l: LevelRef, p: IVec3, face: IVec3, open: bool) {
    if !l.is_loaded(h, p.to_array()) {
        return;
    }
    let Some(state) = l.block_state(h, p.to_array()) else { return };
    if !h.block_in_tag(state.block(), "minecraft:doors").unwrap_or(false) { return; }
    let st = h.block_state_string(state).unwrap_or_default();
    let id = block_of(&st);
    if prop(&st, "open") == Some(if open { "true" } else { "false" })
        || prop(&st, "open").is_none()
        || transport::facing_vec(&st).is_none_or(|d| d.dot(face) == 0)
    {
        return;
    }
    let lower = if prop(&st, "half") == Some("upper") {
        p - IVec3::Y
    } else {
        p
    };
    let upper = lower + IVec3::Y;
    let states = [state_at(h, l, lower), state_at(h, l, upper)];
    if states.iter().any(|s| block_of(s) != id) {
        return;
    }
    for (at, s) in [lower, upper].into_iter().zip(states) {
        prop_write(
            h,
            l,
            at,
            &with_prop(&s, "open", if open { "true" } else { "false" }),
        );
    }
}
// First actor visit on a newly assembled carriage has no previous position;
// if it already wants to open, wait one tick. Keep ticking even if stationary.
// Only a change in the desired state overrides a rider's manual choice.
const FIRST_WAIT: i8 = -1;
fn change_request(previous: Option<i8>, desired: bool) -> Option<i8> {
    let target = i8::from(desired);
    if previous == Some(target) { None }
    else if previous.is_none() && desired { Some(FIRST_WAIT) }
    else { Some(target) }
}

pub(super) fn tick(h: &mut dyn ServerHost, l: LevelRef, dim: &str, w: &LevelWorld, t: &Train) {
    let mode = door_station(t.station, t.speed, t.derailed)
        .and_then(|id| {
            network::station_targets(dim)
                .into_iter()
                .find(|s| s.id == id)
        })
        .and_then(|s| h.block_entity(l, s.block.to_array())?.data(h))
        .map(|n| mode(&n))
        .unwrap_or(5);
    for c in &t.cars {
        let Some((body, sub)) = c.body.and_then(|id| Some((id, w.subs.get(&id)?))) else { continue };
        let stalled = crate::actors::stalled(dim, body) || crate::deployer::stalled(dim, body);
        if c.cells.is_empty() { continue; }
        let (lo,hi) = super::cells::bounds(&c.cells);
        let center = (lo.as_dvec3()+hi.as_dvec3()) * 0.5 + DVec3::splat(0.5);
        drive(h, l, dim, sub, &Frame { plot: c.plot, center, origin: c.origin, rotation: c.rotation, mode: if stalled { 5 } else { mode } });
    }
}

/// Постройка, чьи двери едут: участок, середина границ и поза.
struct Frame {
    plot: IVec3,
    center: DVec3,
    origin: DVec3,
    rotation: DQuat,
    mode: usize,
}

/// `SlidingDoorMovementBehaviour` на остальных постройках: двери закрыты, у прибывшей кабины
/// лифта — по режиму контакта её этажа (`getElevatorDoorControl`).
pub(crate) fn contraptions(h: &mut dyn ServerHost, l: LevelRef, dim: &str, w: &LevelWorld) {
    for (&body, sub) in &w.subs {
        let (Some(plot), true, None) = (sub.plot, sub.plot_ready, sub.train) else { continue };
        if !transport::is_contraption(sub) || !sub.visuals.iter().any(|v| crate::sliding_doors::is_door(&block_id(h, v.state))) {
            continue;
        }
        let Some(pose) = w.scene.pose(body) else { continue };
        // `canOpen`: стоит на месте или лифт прибыл.
        let still = w.scene.point_velocity(body, pose.to_world(DVec3::ZERO)).length() * DT < 1.0 / 128.0;
        let mode = if transport::stalled(dim, body) { None } else { crate::controls::elevator_floor(dim, plot, still).and_then(|(key, y)| crate::elevator::door_mode(h, l, &key, y)) };
        let (lo, hi) = sub.visuals.iter().fold((IVec3::MAX, IVec3::MIN), |(lo, hi), v| (lo.min(v.local), hi.max(v.local)));
        let center = (lo.as_dvec3() + hi.as_dvec3()) * 0.5 + DVec3::splat(0.5);
        drive(h, l, dim, sub, &Frame { plot, center, origin: pose.to_world(DVec3::ZERO), rotation: pose.rotation, mode: mode.unwrap_or(5) });
    }
}

/// Стоит ли поезд на станции, а лифт — на этаже (`SlidingDoorMovementBehaviour.shouldOpen` без вида дверей).
pub(crate) fn at_stop(dim: &str, w: &LevelWorld, body: u64, sub: &SubLevel) -> bool {
    let Some(plot) = sub.plot else { return false };
    if crate::actors::stalled(dim, body) || transport::stalled(dim, body) {
        return false;
    }
    if let Some(train) = sub.train {
        return super::stopped_at_station(dim, train);
    }
    let Some(pose) = w.scene.pose(body) else { return false };
    let still = w.scene.point_velocity(body, pose.to_world(DVec3::ZERO)).length() * DT < 1.0 / 128.0;
    crate::controls::elevator_floor(dim, plot, still).is_some()
}

fn drive(h: &mut dyn ServerHost, l: LevelRef, dim: &str, sub: &SubLevel, f: &Frame) {
    for v in &sub.visuals {
        if !crate::sliding_doors::is_door(&block_id(h, v.state)) {
            continue;
        }
        let p = f.plot + v.local;
        let s = state_at(h, l, p);
        if prop(&s, "half") != Some("lower") {
            continue;
        }
        let face = facing(&s, v.local.as_dvec3() + 0.5 - f.center, f.rotation);
        // SlidingDoorMovementBehaviour.mustTickWhileDisabled: a disabled
        // actor still ticks so an open door actually closes. The stall in
        // the original belongs to this carriage, not its whole train.
        let desired = crate::controls::actor_enabled(dim, p, block_of(&s)) && wanted(f.mode, face);
        let Some(be) = h.block_entity(l, p.to_array()) else {
            continue;
        };
        let data = be.data(h).unwrap_or_default();
        let prev = match data.get(&CONTEXT.into()) {
            Some(Tag::Byte(b)) => Some(*b),
            _ => None,
        };
        let Some(next) = change_request(prev, desired) else { continue };
        let mut n = Compound::new();
        n.insert(CONTEXT.into(), Tag::Byte(next));
        if be.merge_data(h, n).is_err() || next == FIRST_WAIT { continue; }
        if crate::sliding_doors::mounted_change(h, l, p, desired) {
            let where_ = f.origin + f.rotation * (v.local.as_dvec3() + 0.5);
            vanilla_mate(h, l, where_.floor().as_ivec3() + face, face, desired);
            if desired {
                let _ = l.play_sound(
                    h,
                    "minecraft:block.iron_door.open",
                    where_.to_array(),
                    SoundSource::Blocks,
                    0.125,
                    1.,
                );
            }
        }
    }
}
pub(crate) fn dismount(n: &mut Compound) {
    n.remove(&CONTEXT.into());
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mode_follows_world_platform_not_door_hinge() {
        let f = facing(
            "create:train_door[facing=east]",
            DVec3::new(2., 0., 0.),
            DQuat::from_rotation_y(std::f64::consts::FRAC_PI_2),
        );
        assert_eq!(f, IVec3::NEG_Z);
        assert!(wanted(1, f));
        assert!(!wanted(2, f));
        assert!(wanted(0, f));
        assert!(!wanted(5, f));
    }
}

#[cfg(test)]
mod movement_state_tests {
    use super::*;
    #[test]
    fn moving_doors_wait_for_the_first_position_then_only_touch_state_on_edges() {
        assert_eq!(change_request(None, true), Some(FIRST_WAIT));
        assert_eq!(change_request(Some(FIRST_WAIT), true), Some(1));
        assert_eq!(change_request(Some(1), true), None);
        assert_eq!(change_request(Some(1), false), Some(0));
        assert_eq!(change_request(Some(0), false), None);
        assert_eq!(change_request(Some(0), true), Some(1));
        assert_eq!(change_request(None, false), Some(0));
        assert_eq!(change_request(Some(FIRST_WAIT), false), Some(0));
    }
    #[test]
    fn real_platform_enable_follows_berth_and_never_only_a_stopped_signal() {
        let d = facing("create:train_door[facing=east]", DVec3::X * 2.,
            DQuat::from_rotation_y(std::f64::consts::FRAC_PI_2));
        let request = |station, speed, derailed, stalled: bool, previous| {
            let mode = door_station(station, speed, derailed).map_or(5, |_| 1);
            change_request(previous, !stalled && wanted(mode, d))
        };
        assert_eq!(request(None, 0., false, false, None), Some(0));
        assert_eq!(request(None, 0., false, false, Some(0)), None);
        assert_eq!(request(Some(42), 0., false, false, Some(0)), Some(1));
        assert_eq!(request(Some(42), 0., false, false, Some(1)), None);
        assert_eq!(request(Some(42), 1. / 128., false, false, Some(1)), Some(0));
        assert_eq!(request(Some(42), 0., false, true, Some(1)), Some(0));
        assert_eq!(request(Some(42), 0., true, false, Some(1)), Some(0));
        assert_eq!(request(None, 0., false, false, Some(1)), Some(0));
    }

}
