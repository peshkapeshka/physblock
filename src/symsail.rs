//! Create Simulated (MIT, The Simulated Team): symmetric sails. A sail with cloth on both sides:
//! no lift, more drag, no front. `SymmetricSailBlock`, `SymmetricSailPlacementHelper`.

use super::*;
use crate::api::sails::{self, Sail};
use crate::bearing::COLORS;
use crate::transport::state_at;
use kinetics::{block_of, prop};
use mod_api::{BlockPart, Direction, InteractionResult, LevelRef, SoundSource};
use std::collections::HashSet;

pub(crate) const WHITE: &str = "simulated:white_symmetric_sail";

pub(crate) fn is_ours(block: &str) -> bool {
    block.strip_prefix("simulated:").and_then(|b| b.strip_suffix("_symmetric_sail")).is_some_and(|c| COLORS.contains(&c))
}

pub(crate) fn axis_of(state: &str) -> Option<usize> {
    ["x", "y", "z"].iter().position(|a| prop(state, "axis") == Some(a))
}

/// The four ways along the cloth, nearest to the clicked point first.
fn along(pos: IVec3, hit: DVec3, axis: usize) -> Vec<IVec3> {
    let to = hit - (pos.as_dvec3() + 0.5);
    let mut ways: Vec<IVec3> = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z].into_iter().filter(|d| d[axis] == 0).collect();
    ways.sort_by(|a, b| a.as_dvec3().distance(to).total_cmp(&b.as_dvec3().distance(to)));
    ways
}

/// `applyDye`: this one; if it has the colour already, the nearest neighbour without it; if they
/// all have it, the whole cloth.
fn dyed(pos: IVec3, hit: DVec3, target: &str, at: impl Fn(IVec3) -> String) -> Vec<IVec3> {
    if at(pos) != target {
        return vec![pos];
    }
    let Some(axis) = axis_of(target) else { return Vec::new() };
    let same = |p: IVec3| Some(at(p)).filter(|s| is_ours(block_of(s)) && axis_of(s) == Some(axis));
    let ways = along(pos, hit, axis);
    if let Some(p) = ways.iter().map(|d| pos + *d).find(|p| same(*p).is_some_and(|s| s != target)) {
        return vec![p];
    }
    let (mut queue, mut seen, mut out) = (std::collections::VecDeque::from([pos]), HashSet::from([pos]), Vec::new());
    for _ in 0..100 {
        let Some(c) = queue.pop_front() else { break };
        for d in &ways {
            let p = c + *d;
            if !seen.insert(p) {
                continue;
            }
            let Some(s) = same(p) else { continue };
            if s != target {
                out.push(p);
            }
            queue.push_back(p);
        }
    }
    out
}

struct Cloth;

#[mod_api::horizon_part]
impl BlockPart for Cloth {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let state = level.state_string(e.state)?;
        let look = crate::mech::nearest_dir(crate::mech::look_vec(e.context.yaw, e.context.pitch));
        let axis = ["x", "y", "z"][kinetics::axis_sign(look).0];
        Some(level.block_state_id(&plotsrv::with_prop(&state, "axis", axis)))
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let c = e.click;
        let stack = c.stack.filter(|s| s.count() > 0)?;
        let player = host.player(c.player)?;
        let level: LevelRef = player.entity().level(&*host)?;
        let pos = IVec3::from_array(c.pos);
        let state = state_at(&*host, level, pos);
        let axis = axis_of(&state)?;
        let hit = DVec3::from_array(c.hit.point);
        let held = stack.item().id(&*host).to_string();
        if let Some(color) = held.strip_prefix("minecraft:").and_then(|h| h.strip_suffix("_dye")).filter(|c| COLORS.contains(c)) {
            // `BlockHelper.copyProperties`: with whatever else its state says, water too.
            let target = state.replacen(block_of(&state), &format!("simulated:{color}_symmetric_sail"), 1);
            for p in dyed(pos, hit, &target, |p| state_at(&*host, level, p)) {
                crate::balloon::set(host, level, p, &target);
            }
            let _ = level.play_sound(host, "minecraft:item.dye.use", hit.to_array(), SoundSource::Blocks, 1.0, 1.1 - crate::fx::rand() as f32 * 0.2);
            return Some(InteractionResult::Success);
        }
        if held != WHITE || player.may_build(&*host) != Some(true) {
            return None;
        }
        let free = |p: IVec3| crate::createui::replaceable(block_of(&state_at(&*host, level, p)));
        let next = crate::createui::sail_offset(pos, hit, axis, free)?;
        crate::balloon::set(host, level, next, &format!("{WHITE}[axis={}]", ["x", "y", "z"][axis]));
        let _ = level.play_sound(host, "minecraft:block.wool.place", (next.as_dvec3() + 0.5).to_array(), SoundSource::Blocks, 1.0, 0.8);
        if !player.is_creative(&*host).unwrap_or(false) {
            let _ = mod_api::LivingRef::new(player.entity()).set_hand_item(host, c.hand, stack.clone().shrink(1));
        }
        Some(InteractionResult::Success)
    }

    fn fall_on(&self, _: &mut dyn mod_api::LevelRandomHost, e: &mut mod_api::FallOnEvent<'_>) {
        e.damage = 0.0;
    }

    fn bounce_restitution(&self, _: mod_api::LevelSide, e: &mut mod_api::BounceRestitutionEvent<'_>) {
        e.factor = 0.26;
    }
}

/// `SimBlockMovementChecks`: a sail holds on to everything along its cloth, nothing on its two faces.
fn hold(id: &str) {
    crate::api::contraptions::BlockRules::new()
        .attached_to(|s, d| axis_of(s.as_str()).is_some_and(|a| kinetics::axis_sign(crate::api::vec_of(d)).0 != a))
        .register(id);
}

pub(crate) fn register(r: &mut dyn Registrar) {
    for c in COLORS {
        let id = format!("simulated:{c}_symmetric_sail");
        let key = r.block_key(&id);
        r.block_part(key, Cloth);
        hold(&id);
        // `sable$getLiftScalar`, `sable$getParallelDragScalar`.
        sails::register(&id, |s| {
            let normal = [Direction::East, Direction::Up, Direction::South][axis_of(s.as_str())?];
            Some(Sail { normal, lift: 0.0, drag: 1.75 })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloth_holds_on_along_itself() {
        hold("simulated:lime_symmetric_sail");
        let sail = "simulated:lime_symmetric_sail[axis=y]";
        for d in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
            assert!(crate::contraption::attached_towards(sail, d));
        }
        assert!(!crate::contraption::attached_towards(sail, IVec3::Y) && !crate::contraption::attached_towards(sail, IVec3::NEG_Y));
    }

    #[test]
    fn dye_spreads_step_by_step() {
        let red = "simulated:red_symmetric_sail[axis=y]";
        let cell = |p: IVec3, red_ones: &[IVec3]| match () {
            _ if p.y != 0 || p.x.abs() > 2 || p.z != 0 => "minecraft:air".to_owned(),
            _ if red_ones.contains(&p) => red.to_owned(),
            _ => "simulated:white_symmetric_sail[axis=y]".to_owned(),
        };
        let hit = DVec3::new(0.9, 0.5, 0.5);
        assert_eq!(dyed(IVec3::ZERO, hit, red, |p| cell(p, &[])), [IVec3::ZERO]);
        assert_eq!(dyed(IVec3::ZERO, hit, red, |p| cell(p, &[IVec3::ZERO])), [IVec3::X]);
        let mut rest = dyed(IVec3::ZERO, hit, red, |p| cell(p, &[IVec3::ZERO, IVec3::X, IVec3::NEG_X]));
        rest.sort_by_key(|p| p.x);
        assert_eq!(rest, [IVec3::new(-2, 0, 0), IVec3::new(2, 0, 0)]);
    }
}
