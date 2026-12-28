//! `TransmissionBlock`, `TransmissionBlockEntity`: a split shaft whose far half turns at the speed a redstone signal
//! asks for, whatever drives the other half; a second signal turns it around.

use super::ADDON;
use crate::api::kinetics::{KineticBlock, Shape, set_client_far_speed, set_far_speed, set_stress_impact};
use crate::api::{Axis, State, vec_of};
use crate::redlink::{self, Frequency};
use crate::{kinetics, level_of, mech, plotsrv, transport};
use mod_api::{
    BlockEntityPart, BlockEntityTickReply, BlockPart, BlockState, BlockUpdateFlags, Compound, InteractionResult, ItemStack, LevelRef, PlayerRef, Registrar,
    ServerHost, Tag,
};
use rapier3d_f64::glamx::IVec3;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

const ID: &str = "loconautics:transmission";
/// `transmission.suImpact`
const IMPACT: f64 = 8.0;
const POWER: &str = "RedstonePower";
const TURNED: &str = "DirectionActive";
const FREQUENCY: &str = "Frequency";
/// The two of the speed, then the two of the direction.
const KEYS: [&str; 4] = ["SpeedFirst", "SpeedSecond", "DirFirst", "DirSecond"];
/// `gui.loconautics.bind_frequency.*`: the rows of the window.
pub(crate) const ROWS: [&str; 2] = ["speed", "direction"];

/// What a block heard last. The later of a neighbour's signal and a link's counts, as in the original, where each of
/// them sets the power when it changes.
#[derive(Default)]
struct Heard {
    near: Option<[i32; 2]>,
    link: [Option<i32>; 2],
    /// The saved frequencies `freq` was made of.
    tag: Option<Tag>,
    freq: [[Frequency; 2]; 2],
    seen: i64,
}

static HEARD: LazyLock<Mutex<HashMap<(String, IVec3), Heard>>> = LazyLock::new(Default::default);

pub(crate) fn clear() {
    HEARD.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// `getPlusFace`: the side that hears the speed; the one opposite hears the direction.
fn plus_face(axis: usize, plus_side: bool) -> IVec3 {
    let base = if axis == 0 { IVec3::NEG_Z } else { IVec3::NEG_X };
    if plus_side { -base } else { base }
}

fn face_of(state: &str) -> Option<IVec3> {
    let axis = mech::AXES.iter().position(|a| Some(*a) == kinetics::prop(state, "axis"))?;
    Some(plus_face(axis, kinetics::prop(state, "plus_side") == Some("true")))
}

/// `computeTargetRPM`
fn target(power: i32) -> f32 {
    (f64::from(power.clamp(0, 15)) * 256.0 / 15.0).ceil() as f32
}

fn number(nbt: &Compound, key: &str) -> i32 {
    match nbt.get(&key.into()) {
        Some(Tag::Int(v)) => *v,
        Some(Tag::Byte(v)) => i32::from(*v),
        _ => 0,
    }
}

/// The signed speed of the far half.
fn wanted(nbt: &Compound) -> f32 {
    let rpm = target(number(nbt, POWER));
    if number(nbt, TURNED) != 0 { -rpm } else { rpm }
}

fn stacks(host: &dyn mod_api::Host, nbt: &Compound) -> [Option<ItemStack>; 4] {
    let Some(Tag::Compound(c)) = nbt.get(&FREQUENCY.into()) else { return Default::default() };
    KEYS.map(|k| match c.get(&k.into()) {
        Some(Tag::Compound(s)) => ItemStack::from_nbt(host, s),
        _ => None,
    })
}

fn air(state: Option<String>) -> bool {
    state.is_none_or(|s| matches!(kinetics::block_of(&s), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"))
}

pub(super) fn register(r: &mut dyn Registrar) {
    // The halves are apart until a signal comes; the real speed is set as the game runs.
    let kind = KineticBlock::new(ID)
        .shape(|s| Shape::split(s.axis().unwrap_or(Axis::Y), 0.0))
        .stress_impact(IMPACT)
        .register(r);
    if let Err(e) = r.block_entity_part(&kind, Transmission) {
        eprintln!("physblock: transmission not registered: {e:?}");
    }
    // `getRotatedBlockState`: on an end the two hearing sides change places, elsewhere it turns.
    crate::api::wrench::on_use(ID, |host, w| {
        let (face, state) = (vec_of(w.face), w.state.as_str().to_owned());
        let axis = kinetics::axis_sign(face).0;
        let next = if kinetics::prop(&state, "axis") == Some(mech::AXES[axis]) {
            let on = kinetics::prop(&state, "plus_side") == Some("true");
            plotsrv::with_prop(&state, "plus_side", if on { "false" } else { "true" })
        } else {
            let turned = 3 - axis - mech::AXES.iter().position(|a| Some(*a) == kinetics::prop(&state, "axis")).unwrap_or(1);
            let at = IVec3::from_array(w.pos);
            let mut s = plotsrv::with_prop(&plotsrv::with_prop(&state, "axis", mech::AXES[turned]), "plus_side", "false");
            // `updateAfterWrenched`: the sides that touch something, as when it is placed.
            for d in SIDES.into_iter().filter(|d| kinetics::axis_sign(*d).0 != turned) {
                let near = transport::state_at(&*host, w.level, at + d);
                s = plotsrv::with_prop(&s, crate::fluids::dir_name(d), if air(Some(near)) { "false" } else { "true" });
            }
            s
        };
        let Some(id) = host.block_state_id(&next) else { return false };
        w.level.set_block(host, w.pos, id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS).is_ok()
    });
}

const SIDES: [IVec3; 6] = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];

/// Whether the player may still use the window of the block at `pos`.
pub(crate) fn allowed(host: &dyn ServerHost, player: PlayerRef, dim: &str, pos: IVec3) -> Option<LevelRef> {
    let level = player.entity().level(host)?;
    let at = rapier3d_f64::glamx::DVec3::from_array(player.entity().position(host)?);
    (level.dimension().id(host)? == dim
        && kinetics::block_of(&transport::state_at(host, level, pos)) == ID
        && at.distance(crate::plot::seen_center(pos)) <= 8.0)
        .then_some(level)
}

/// `TransmissionMenu.saveData`
pub(crate) fn save(host: &mut dyn ServerHost, player: PlayerRef, dim: &str, pos: IVec3, items: &[Option<ItemStack>]) {
    let Some(level) = allowed(&*host, player, dim, pos) else { return };
    let Some(be) = host.block_entity(level, pos.to_array()) else { return };
    let mut freq = Compound::new();
    for (key, item) in KEYS.iter().zip(items) {
        let tag = item.as_ref().and_then(|s| s.to_nbt(&*host)).unwrap_or_default();
        freq.insert((*key).into(), Tag::Compound(tag));
    }
    let mut nbt = Compound::new();
    nbt.insert(FREQUENCY.into(), Tag::Compound(freq));
    let _ = be.merge_data(host, nbt);
}

struct Transmission;

#[mod_api::horizon_part]
impl BlockPart for Transmission {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let mut text = mech::pillar(level, e)?;
        let axis = mech::AXES.iter().position(|a| Some(*a) == kinetics::prop(&text, "axis"))?;
        let pos = IVec3::new(e.context.pos.x, e.context.pos.y, e.context.pos.z);
        for d in SIDES.into_iter().filter(|d| kinetics::axis_sign(*d).0 != axis) {
            let near = level.block_state((pos + d).to_array()).and_then(|b| level.state_string(b));
            text = plotsrv::with_prop(&text, crate::fluids::dir_name(d), if air(near) { "false" } else { "true" });
        }
        level.block_state_id(&text).map(Some)
    }

    fn update_shape(&self, level: &mut dyn mod_api::LevelTicksHost, e: &mut mod_api::UpdateShapeEvent) -> Option<BlockState> {
        let s = level.state_string(e.state)?;
        let d = vec_of(e.direction);
        if kinetics::prop(&s, "axis") == Some(mech::AXES[kinetics::axis_sign(d).0]) {
            return None;
        }
        let near = level.state_string(e.neighbour);
        level.block_state_id(&plotsrv::with_prop(&s, crate::fluids::dir_name(d), if air(near) { "false" } else { "true" }))
    }

    /// With both hands empty.
    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let player = host.player(e.click.player)?;
        let hands = mod_api::LivingRef::new(player.entity());
        let empty = |h| hands.hand_item(&*host, h).is_none_or(|s| s.count() == 0);
        if !ADDON.on() || !empty(mod_api::Hand::Main) || !empty(mod_api::Hand::Off) {
            return None;
        }
        let level = player.entity().level(&*host)?;
        let dim = level.dimension().id(&*host)?.as_str().to_owned();
        let pos = IVec3::from_array(e.click.pos);
        let data = host.block_entity(level, e.click.pos)?.data(&*host)?;
        let items = stacks(&*host, &data);
        crate::filters::open_frequencies(host, player, dim, pos, items.into());
        Some(InteractionResult::Success)
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Transmission {
    fn block_entity_submit(&self, _host: &dyn mod_api::ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        set_client_far_speed(e.pos, wanted(&e.entity.nbt));
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = level_of(&*host, &dim) else { return };
        let pos = IVec3::from_array(e.pos);
        let state = transport::state_at(&*host, level, pos);
        let Some(plus) = face_of(&state).filter(|_| kinetics::block_of(&state) == ID) else { return };
        let now = level.game_time(&*host).unwrap_or(0);
        let near = [plus, -plus].map(|d| transport::dir_of(-d).and_then(|dir| level.signal(&*host, (pos + d).to_array(), dir)).unwrap_or(0));
        let tag = e.entity.nbt.get(&FREQUENCY.into()).cloned();
        let mut power = [number(&e.entity.nbt, POWER), number(&e.entity.nbt, TURNED)];
        let old = power;
        {
            let mut all = HEARD.lock().unwrap_or_else(|e| e.into_inner());
            if now % 200 == 0 {
                all.retain(|(d, _), h| *d != dim || now.abs_diff(h.seen) <= 100);
            }
            let heard = all.entry((dim.clone(), pos)).or_default();
            heard.seen = now;
            if heard.tag != tag {
                let items = stacks(&*host, &e.entity.nbt);
                let of = |i: usize| Frequency::of(&*host, items[i].as_ref());
                heard.freq = [[of(0), of(1)], [of(2), of(3)]];
                heard.link = [None; 2];
                heard.tag = tag;
            }
            for i in 0..2 {
                if heard.near.is_some_and(|n| n[i] != near[i]) {
                    power[i] = near[i];
                }
                if heard.freq[i].iter().all(|f| *f == Frequency::default()) {
                    continue;
                }
                let got = redlink::power_at(&dim, crate::plot::seen_center(pos), &heard.freq[i], now);
                if heard.link[i] != Some(got) {
                    heard.link[i] = Some(got);
                    power[i] = got;
                }
            }
            heard.near = Some(near);
        }
        power = [power[0].clamp(0, 15), i32::from(power[1] > 0)];
        if power != old {
            e.entity.nbt.insert(POWER.into(), Tag::Int(power[0]));
            e.entity.nbt.insert(TURNED.into(), Tag::Byte(power[1] as i8));
            *e.reply = BlockEntityTickReply::Changed;
            host.block_entity_sync(e.pos);
        }
        set_far_speed(&*host, e.pos, wanted(&e.entity.nbt));
        // `calculateStressApplied`: the load goes with the speed that comes out.
        let input = mech::speed_at(&dim, pos).abs();
        let rpm = f64::from(target(power[0]));
        set_stress_impact(&*host, e.pos, if input == 0.0 { IMPACT } else { IMPACT * rpm / input });
        let next = plotsrv::with_prop(&state, "powered", if power[0] > 0 { "true" } else { "false" });
        if next != state
            && let Some(id) = host.block_state_id(&next)
        {
            let _ = level.set_block(host, e.pos, id, BlockUpdateFlags::CLIENTS);
        }
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut c = Compound::new();
        c.insert(POWER.into(), Tag::Int(number(&e.entity.nbt, POWER)));
        c.insert(TURNED.into(), Tag::Byte(number(&e.entity.nbt, TURNED) as i8));
        Some(c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speeds_and_sides() {
        assert_eq!([0, 1, 7, 8, 15].map(target), [0.0, 18.0, 120.0, 137.0, 256.0]);
        let of = |axis: &str, plus: bool| face_of(&format!("{ID}[axis={axis},plus_side={plus},powered=false]"));
        assert_eq!(of("z", false), Some(IVec3::NEG_X));
        assert_eq!(of("x", false), Some(IVec3::NEG_Z));
        assert_eq!(of("y", true), Some(IVec3::X));
    }
}
