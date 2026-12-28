//! `AssemblyOperatorBlockItem`: a press, mixer, spout, deployer (or tesla coil) held on top of a belt, depot, basin or
//! ejector is placed above it with one block between.

use crate::kinetics::{self, block_of, prop};
use crate::mech;
use glamx::IVec3;
use mod_api::HostBlockStates as _;
use mod_api::{Compound, HostSide, InteractionResult, LevelRef, Registrar, ServerHost, SoundSource, UseOnEvent};
use rapier3d_f64::glamx;

const PRESS: &str = "create:mechanical_press";

fn ids() -> [&'static str; 5] {
    [PRESS, crate::processing::MIXER, crate::fluids::SPOUT, crate::deployer::DEPLOYER, crate::addons::crafts::coil::COIL]
}

/// `operatesOn`
fn operates_on(state: &str) -> bool {
    match block_of(state) {
        "create:belt" => prop(state, "slope") == Some("horizontal"),
        id => matches!(id, crate::processing::BASIN | crate::logistics::DEPOT | crate::ejector::EJECTOR),
    }
}

/// `getStateForPlacement` two blocks above, for a player who looks along `yaw`.
fn state(id: &str, yaw: f32, sneaking: bool, shaft: &impl Fn(IVec3) -> bool) -> String {
    let mut ahead = mech::look_vec(yaw, 0.0);
    ahead.y = 0.0;
    let ahead = mech::nearest_dir(ahead);
    let named = |d: IVec3| {
        let (axis, sign) = kinetics::axis_sign(d);
        mech::facing_name(axis, sign)
    };
    match id {
        PRESS => format!("{id}[facing={}]", named(crate::portable::preferred(shaft).unwrap_or(-ahead))),
        crate::deployer::DEPLOYER => format!("{id}[facing=down,axis_along_first={}]", mech::axis_along_first(IVec3::NEG_Y, ahead, shaft)),
        // The face that counts is the top one.
        crate::addons::crafts::coil::COIL => format!("{id}[facing={},powered=false]", if sneaking { "up" } else { "down" }),
        _ => id.to_owned(),
    }
}

struct Operator;

#[mod_api::horizon_part]
impl mod_api::ItemPart for Operator {
    fn use_on(&self, host: HostSide, e: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        if e.face != [0, 1, 0] {
            return None;
        }
        let pos = IVec3::from_array(e.pos);
        match host {
            HostSide::Client(h) => {
                let level = h.local_player()?.entity().level(&*h)?;
                operates_on(&crate::transport::state_at(&*h, level, pos)).then_some(InteractionResult::Success)
            }
            HostSide::Server(h) => {
                let level = h.player(e.player)?.entity().level(&*h)?;
                if !operates_on(&crate::transport::state_at(&*h, level, pos)) {
                    return None;
                }
                Some(if place(h, level, pos + IVec3::Y * 2, e).is_some() { InteractionResult::SuccessServer } else { InteractionResult::Fail })
            }
        }
    }
}

fn place(host: &mut dyn ServerHost, level: LevelRef, at: IVec3, e: &UseOnEvent<'_>) -> Option<()> {
    let player = host.player(e.player)?;
    let there = level.block_state(&*host, at.to_array())?;
    if host.block_states().replaceable(there) != Some(true) || player.may_use_item_at(&*host, at.to_array(), mod_api::BlockFace::Up, e.stack) != Some(true) {
        return None;
    }
    let id = e.stack.item().id(&*host).to_string();
    let [yaw, _] = player.entity().rotation(&*host)?;
    let shaft = |d: IVec3| kinetics::parse(&crate::transport::state_at(&*host, level, at + d)).is_some_and(|n| kinetics::port(&n, -d));
    let mut new = state(&id, yaw, crate::create::sneaking(&*host, e.player_entity_id), &shaft);
    if block_of(&crate::transport::state_at(&*host, level, at)) == "minecraft:water"
        && let wet = crate::plotsrv::with_prop(&new, "waterlogged", "true")
        && host.block_state_id(&wet).is_some()
    {
        new = wet;
    }
    let block = host.block_state_id(&new)?;
    player.place_block(host, level, at.to_array(), block, true).ok()?;
    if crate::plot::in_area(at.x, at.z) {
        crate::plot::push_change(at);
    } else if let Some(be) = host.block_entity(level, at.to_array()) {
        let mut data = Compound::new();
        crate::advancements::set_owner(&mut data, player);
        let _ = be.merge_data(host, data);
    }
    crate::sounds::play(host, level, "minecraft:block.metal.place", (at.as_dvec3() + 0.5).to_array(), SoundSource::Blocks, 1.0, 0.8);
    if player.is_creative(&*host) != Some(true) {
        let _ = mod_api::LivingRef::new(player.entity()).set_hand_item(host, e.hand, e.stack.clone().shrink(1));
    }
    Some(())
}

pub(crate) fn register(r: &mut dyn Registrar) {
    for id in ids() {
        let key = r.item_key(id);
        r.item_part(key, Operator);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn machines_stand_over_what_they_work_on() {
        assert!(operates_on("create:belt[slope=horizontal,part=start]") && !operates_on("create:belt[slope=upward,part=start]"));
        assert!(operates_on("create:depot") && operates_on("create:basin[facing=down]") && !operates_on("minecraft:stone"));
    }

    #[test]
    fn a_shaft_next_to_the_place_turns_the_press() {
        // Yaw 180 looks north.
        assert_eq!(state(PRESS, 180.0, false, &|_| false), "create:mechanical_press[facing=south]");
        assert_eq!(state(PRESS, 180.0, false, &|d| d == IVec3::X), "create:mechanical_press[facing=east]");
        assert!(state(crate::deployer::DEPLOYER, 180.0, false, &|_| false).contains("facing=down"));
    }
}
