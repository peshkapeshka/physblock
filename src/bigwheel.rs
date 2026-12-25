//! Большое водяное колесо в руке. Create 6.0.10 (MIT) — `LargeWaterWheelBlockItem`:
//! не влезло у самой грани — ставится на блок дальше; не влезло и там — красная рамка и
//! сообщение.

use crate::{kinetics, machines, mech, transport};
use mod_api::{BlockUpdateFlags, Host, HostSide, InteractionResult, LevelRef, UseOnEvent};
use rapier3d_f64::glamx::{DVec3, IVec3};

const ID: &str = "create:large_water_wheel";
const RED: u32 = 0xff5d6c;

pub(crate) fn register(r: &mut dyn mod_api::Registrar) {
    let item = r.item_key(ID);
    r.item_part(item, Item);
}

fn fits(h: &dyn Host, l: LevelRef, pos: IVec3, axis: usize) -> bool {
    machines::replaceable(&transport::state_at(h, l, pos))
        && machines::wheel_structure(pos, axis).iter().all(|(c, _)| machines::replaceable(&transport::state_at(h, l, *c)))
}

/// `getAxisForPlacement` в клетке `pos`.
fn axis_at(h: &dyn Host, l: LevelRef, pos: IVec3, face: IVec3, look: IVec3, sneak: bool) -> usize {
    let shaft = |d: IVec3| kinetics::parse(&transport::state_at(h, l, pos + d)).is_some_and(|n| kinetics::port(&n, -d));
    match mech::preferred_facing(&shaft) {
        Some(d) if !sneak => kinetics::axis_sign(d).0,
        Some(_) => kinetics::axis_sign(face).0,
        None => kinetics::axis_sign(look).0,
    }
}

enum Place {
    /// Встаёт у грани — обычная установка.
    Usual,
    Further(IVec3, usize),
    No(IVec3, usize),
}

fn choose(h: &dyn Host, l: LevelRef, clicked: IVec3, face: IVec3, look: IVec3, sneak: bool) -> Place {
    let free = |p| machines::replaceable(&transport::state_at(h, l, p));
    let pos = if free(clicked) { clicked } else { clicked + face };
    let axis = axis_at(h, l, pos, face, look, sneak);
    if fits(h, l, pos, axis) {
        return Place::Usual;
    }
    if kinetics::axis_sign(face).0 != axis {
        // `BlockPlaceContext.at`: занятая клетка — ещё на одну дальше.
        let next = pos + face;
        let next = if free(next) { next } else { next + face };
        let a = axis_at(h, l, next, face, look, sneak);
        if fits(h, l, next, a) {
            return Place::Further(next, a);
        }
    }
    Place::No(pos, axis)
}

struct Item;

#[mod_api::horizon_part]
impl mod_api::ItemPart for Item {
    fn use_on(&self, host: HostSide, e: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        let (pos, face) = (IVec3::from_array(e.pos), IVec3::from_array(e.face));
        let find = |h: &dyn Host, p: mod_api::PlayerRef| {
            let l = p.entity().level(h)?;
            let rot = p.entity().rotation(h)?;
            let sneak = p.entity().is_shift_key_down(h)?;
            Some((l, choose(h, l, pos, face, mech::placement_look(rot[0], rot[1]), sneak)))
        };
        match host {
            HostSide::Client(h) => {
                let p = h.local_player()?;
                let (_, place) = find(&*h, p)?;
                match place {
                    Place::Usual => None,
                    Place::Further(..) => Some(InteractionResult::Success),
                    Place::No(at, axis) => {
                        let mut grow = DVec3::ONE;
                        grow[axis] = 0.0;
                        crate::create_outlines::flash(at.as_dvec3() - grow, at.as_dvec3() + 1.0 + grow, RED);
                        let _ = h.show_action_bar(crate::create::status_text("large_water_wheel.not_enough_space", vec![], Some("#ff5d6c")));
                        Some(InteractionResult::Fail)
                    }
                }
            }
            HostSide::Server(h) => {
                let p = h.player(e.player)?;
                let (l, place) = find(&*h, p)?;
                let (at, axis) = match place {
                    Place::Usual => return None,
                    Place::No(..) => return Some(InteractionResult::Fail),
                    Place::Further(at, axis) => (at, axis),
                };
                if p.may_use_item_at(&*h, at.to_array(), crate::decor::block_face(face), e.stack) != Some(true) {
                    return Some(InteractionResult::Fail);
                }
                let ext = kinetics::block_of(&transport::state_at(&*h, l, at - kinetics::unit(axis))) == ID;
                let st = h.block_state_id(&format!("{ID}[axis={},extension={ext}]", mech::AXES[axis]))?;
                if l.set_block(h, at.to_array(), st, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS).ok() != Some(true) {
                    return Some(InteractionResult::Fail);
                }
                if let Some(be) = h.block_entity(l, at.to_array()) {
                    let mut data = mod_api::Compound::new();
                    crate::advancements::set_owner(&mut data, p);
                    let _ = be.merge_data(h, data);
                }
                if p.is_creative(&*h) != Some(true) {
                    let _ = mod_api::LivingRef::new(p.entity()).set_hand_item(h, e.hand, e.stack.clone().shrink(1));
                }
                let c = (at.as_dvec3() + 0.5).to_array();
                let _ = l.play_sound(h, "minecraft:block.wood.place", c, mod_api::SoundSource::Blocks, 1.0, 0.8);
                let _ = l.game_event(h, "minecraft:block_place", c, mod_api::GameEventContext { source_entity: Some(p.entity()), affected_state: Some(st) });
                Some(InteractionResult::SuccessServer)
            }
        }
    }
}
