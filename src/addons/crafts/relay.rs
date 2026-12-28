//! Redstone Relay (`RedstoneRelayBlock`): wires 0 to 3 bring energy in, 4 to 7 take it on while it has a signal.

use super::{network, wires};
use crate::api::goggles::{AQUA, GRAY, Target, Tooltip, WHITE};
use crate::api::{State, vec_of};
use crate::plotsrv::with_prop;
use glamx::{DVec3, IVec3};
use mod_api::{BlockFace, BlockPart, BlockState, BlockUpdateFlags, ClientHost, Direction, LevelRef, Registrar, ServerHost, SupportType};
use rapier3d_f64::glamx;

pub(super) const RELAY: &str = "createaddition:redstone_relay";

/// `getClockWise`
fn clockwise(d: IVec3) -> IVec3 {
    IVec3::new(-d.z, 0, d.x)
}

fn facing(s: &State<'_>) -> IVec3 {
    s.facing().map_or(IVec3::NEG_Z, vec_of)
}

/// `getNodeOffset`: where the wires of a side end, from the middle of the block.
pub(super) fn offset(s: &State<'_>, out: bool) -> DVec3 {
    let (f, way) = (facing(s), if out { 5.0 } else { -5.0 });
    if s.is("vertical") {
        (f.as_dvec3() - clockwise(f).as_dvec3() * way) / 16.0
    } else {
        (f.as_dvec3() * way - DVec3::Y) / 16.0
    }
}

/// `getAvailableNode`: whether a click there (in the block's own cell) is on the side that gives.
pub(super) fn gives(s: &State<'_>, at: DVec3) -> bool {
    let (f, p) = (facing(s).as_dvec3(), at - 0.5);
    if s.is("vertical") { p.dot(clockwise(facing(s)).as_dvec3()) < 0.0 } else { p.dot(f) > 0.0 }
}

/// Where it looks for a signal, and the direction it asks in, as the original has them.
fn inputs(s: &State<'_>) -> [(IVec3, Direction); 2] {
    if s.is("vertical") {
        return [(IVec3::Y, Direction::Down), (IVec3::NEG_Y, Direction::Up)];
    }
    let c = clockwise(facing(s));
    [c, -c].map(|v| (v, crate::transport::dir_of(v).unwrap_or(Direction::North)))
}

/// `calculateInputStrength`
fn fed(s: &State<'_>, signal: &dyn Fn(IVec3, Direction) -> i32, block: &dyn Fn(IVec3) -> Option<String>) -> bool {
    inputs(s).into_iter().any(|(v, d)| {
        signal(v, d) > 0
            || block(v).is_some_and(|b| {
                let b = State::new(&b);
                b.id() == "minecraft:redstone_wire" && b.get("power").is_some_and(|p| p != "0")
            })
    })
}

/// What it hangs on, and the face of that which has to carry it.
fn support(s: &State<'_>) -> (IVec3, BlockFace) {
    if !s.is("vertical") {
        return (IVec3::NEG_Y, BlockFace::Up);
    }
    let face = match s.facing() {
        Some(Direction::South) => BlockFace::North,
        Some(Direction::West) => BlockFace::East,
        Some(Direction::East) => BlockFace::West,
        _ => BlockFace::South,
    };
    (facing(s), face)
}

/// Each tick of its block entity: false once it has fallen off. `fresh`: just placed.
pub(super) fn stays(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, text: &str, fresh: bool) -> bool {
    let s = State::new(text);
    let (v, face) = support(&s);
    if level.block_face_sturdy(&*host, (pos + v).to_array(), face, SupportType::Center) == Some(false) {
        let _ = level.destroy_block(host, pos.to_array(), true, None, false);
        network::remove(dim, pos);
        return false;
    }
    if fresh && !s.is("powered") {
        let on = {
            let h = &*host;
            fed(&s, &|v, d| level.signal(h, (pos + v).to_array(), d).unwrap_or(0), &|v| level.block_state(h, (pos + v).to_array()).and_then(|b| h.block_state_string(b)))
        };
        if on && let Some(b) = host.block_state_id(&with_prop(text, "powered", "true")) {
            let _ = level.set_block(host, pos.to_array(), b, BlockUpdateFlags::CLIENTS);
        }
    }
    true
}

pub(super) fn register(r: &mut dyn Registrar) {
    let key = r.block_key(RELAY);
    r.block_part(key, Relay);
    crate::api::wrench::allow(RELAY);
    crate::api::goggles::info(RELAY, goggles);
}

fn goggles(host: &dyn ClientHost, t: &Target<'_>, tip: &mut Tooltip<'_>) {
    let Some(mod_api::CrosshairTarget::Block { pos, hit, .. }) = host.crosshair_target() else { return };
    let out = gives(&t.state, DVec3::from_array(hit.point) - DVec3::new(f64::from(pos.x), f64::from(pos.y), f64::from(pos.z)));
    let tr = |k: &str| host.translate(&format!("createaddition.tooltip.{k}")).unwrap_or_default();
    tip.spans(0, vec![(tr("relay.info"), WHITE)]);
    tip.spans(0, vec![(tr("energy.selected"), GRAY)]);
    tip.spans(0, vec![(format!("  {}", tr(if out { "energy.pull" } else { "energy.push" })), AQUA)]);
    tip.spans(0, vec![(tr("energy.usage"), GRAY)]);
    let used = t.data(host).map_or(0, |c| wires::used(&c, out));
    tip.spans(0, vec![(format!(" {}⚡/t", super::short(used)), AQUA)]);
}

struct Relay;

#[mod_api::horizon_part]
impl BlockPart for Relay {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let c = &e.context;
        let face = vec_of(c.face);
        let look = super::ahead(c.yaw);
        let (f, stands) = placed(face, look, c.sneaking);
        let (axis, sign) = crate::kinetics::axis_sign(f);
        let s = with_prop(&level.state_string(e.state)?, "facing", crate::mech::facing_name(axis, sign));
        let s = with_prop(&s, "vertical", if stands { "true" } else { "false" });
        let (v, side) = support(&State::new(&s));
        if level.face_sturdy([c.pos.x + v.x, c.pos.y + v.y, c.pos.z + v.z], side, SupportType::Center) == Some(false) {
            return Some(None);
        }
        level.block_state_id(&s).map(Some)
    }

    fn neighbor_changed(&self, level: &mut dyn mod_api::LevelTicksHost, e: &mut mod_api::NeighborChangedEvent) {
        let Some(text) = level.state_string(e.state) else { return };
        let (s, pos) = (State::new(&text), IVec3::new(e.pos.x, e.pos.y, e.pos.z));
        if s.id() == RELAY && fed_in(&*level, &s, pos) != s.is("powered") {
            let _ = level.schedule_block_tick(pos.to_array(), e.state.block(), 2);
        }
    }

    /// As a repeater: a signal that is gone again by now still switches it on.
    fn tick_block(&self, level: &mut dyn mod_api::LevelWriteHost, e: &mut mod_api::TickBlockEvent) -> mod_api::Flow {
        let Some(text) = level.state_string(e.state) else { return mod_api::Flow::Continue };
        let (s, pos) = (State::new(&text), IVec3::new(e.pos.x, e.pos.y, e.pos.z));
        if s.id() != RELAY {
            return mod_api::Flow::Continue;
        }
        let was = s.is("powered");
        if (!was || !fed_in(&*level, &s, pos))
            && let Some(b) = level.block_state_id(&with_prop(&text, "powered", if was { "false" } else { "true" }))
        {
            let _ = level.set_block(pos.to_array(), b, BlockUpdateFlags::CLIENTS);
        }
        mod_api::Flow::Cancel
    }

    fn should_redstone_wire_connect_to(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::ShouldRedstoneWireConnectToEvent) {
        let Some(text) = level.state_string(e.state) else { return };
        let s = State::new(&text);
        e.connected = !s.is("vertical") && e.direction.is_some_and(|d| vec_of(d).abs() != facing(&s).abs());
    }
}

fn fed_in(level: &dyn mod_api::LevelTicksHost, s: &State<'_>, pos: IVec3) -> bool {
    fed(s, &|v, d| level.signal((pos + v).to_array(), d), &|v| level.block_state((pos + v).to_array()).and_then(|b| level.state_string(b)))
}

/// `getStateForPlacement`
fn placed(face: IVec3, look: IVec3, sneaking: bool) -> (IVec3, bool) {
    if face.y == 0 { (-face, true) } else { (if sneaking { -clockwise(look) } else { clockwise(look) }, false) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLAT: &str = "createaddition:redstone_relay[facing=north,powered=false,vertical=false]";
    const WALL: &str = "createaddition:redstone_relay[facing=west,powered=false,vertical=true]";

    #[test]
    fn wires_end_on_the_posts_like_the_original() {
        let (flat, wall) = (State::new(FLAT), State::new(WALL));
        assert_eq!(offset(&flat, true) * 16.0, DVec3::new(0.0, -1.0, -5.0));
        assert_eq!(offset(&flat, false) * 16.0, DVec3::new(0.0, -1.0, 5.0));
        assert_eq!(offset(&wall, false) * 16.0, DVec3::new(-1.0, 0.0, -5.0));
        assert_eq!(offset(&wall, true) * 16.0, DVec3::new(-1.0, 0.0, 5.0));
        // A click on a post takes the side whose wires end there.
        for s in [&flat, &wall] {
            assert!(gives(s, offset(s, true) + 0.5) && !gives(s, offset(s, false) + 0.5));
        }
    }

    #[test]
    fn it_listens_beside_itself_only() {
        let s = State::new(FLAT);
        let dust = |at: IVec3| move |v: IVec3| (v == at).then(|| "minecraft:redstone_wire[power=3]".to_owned());
        assert!(fed(&s, &|_, _| 0, &dust(IVec3::X)) && !fed(&s, &|_, _| 0, &dust(IVec3::Z)));
        assert!(fed(&s, &|v, d| i32::from(v == IVec3::NEG_X && d == Direction::West), &|_| None));
        assert!(fed(&State::new(WALL), &|v, d| i32::from(v == IVec3::Y && d == Direction::Down), &|_| None));
        assert_eq!(placed(IVec3::Y, IVec3::NEG_Z, false), (IVec3::X, false));
        assert_eq!(placed(IVec3::X, IVec3::NEG_Z, false), (IVec3::NEG_X, true));
    }
}
