//! Create Crafts & Additions 1.7.3 by MRH (MIT). Its data and pictures come from `tools/import_crafts_additions.py`.

pub(crate) mod accumulator;
mod charge;
pub(crate) mod coil;
mod network;
mod power;
pub(crate) mod pump;
mod relay;
pub(crate) mod rotor;
pub(crate) mod servo;
mod wires;

use super::Addon;
use crate::api::fluids::Fluid;
use crate::api::kinetics::{KineticBlock, Part, attach};
use crate::api::vec_of;
use crate::plotsrv::with_prop;
use crate::{kinetics as net, mech, processing};
use glamx::IVec3;
use mod_api::{BlockEntityPart, BlockPart, BlockState, EntityWrite, HostTransaction, InsideEffect, InteractionResult, Registrar, ServerHost, Transaction};
use rapier3d_f64::glamx;
use std::sync::Mutex;

pub(crate) const ADDON: Addon = Addon { id: "createaddition", namespace: "createaddition" };

pub(crate) const ROLLING_MILL: &str = "createaddition:rolling_mill";
pub(crate) const ROLLING: &str = "createaddition:rolling";
pub(crate) const BURNING: &str = "createaddition:liquid_burning";
pub(crate) const CHARGING: &str = "createaddition:charging";
/// See `burner::liquid`.
pub(crate) const LIQUID_BURNER: &str = "createaddition:liquid_blaze_burner";
pub(crate) const LIQUID_HAT: &str = "createaddition:entity/liquid_hat";
/// Its cans and straw; the hat itself is the train hat of Create with another picture.
pub(crate) const LIQUID_HAT_CANS: &str = "createaddition:entity/liquid_hat_cans";
pub(crate) const STRAW: &str = "createaddition:straw";
const BARBED_WIRE: &str = "createaddition:barbed_wire";
const CAKES: [&str; 2] = ["createaddition:chocolate_cake", "createaddition:honey_cake"];

pub(crate) fn register(r: &mut dyn Registrar) {
    power::register(r);
    rotor::register(r);
    charge::register(r);
    pump::register(r);
    servo::register(r);
    for f in ["seed_oil", "bioethanol"] {
        let fluid = Fluid::new(&format!("createaddition:fluid/{f}_still")).flow(&format!("createaddition:fluid/{f}_flow"));
        crate::api::fluids::world(&format!("createaddition:{f}"), fluid);
    }
    wires::register(r);
    relay::register(r);
    coil::register(r);
    accumulator::register(r);
    // `RollingMillVisual`: a shaft through, and one a quarter block higher that turns the other way.
    KineticBlock::new(ROLLING_MILL)
        .stress_impact(8.0)
        .hide_shafts()
        .part(Part::along_axis("create:block/shaft"))
        .part(Part::along_axis("create:block/shaft").speed(-1.0).raised(0.25))
        .define();
    let ty = r.block_entity_type(ROLLING_MILL).blocks(&[ROLLING_MILL]).build();
    attach(r, &ty);
    if let Err(e) = r.block_entity_part(&ty, RollingMill) {
        eprintln!("physblock: rolling mill not registered: {e:?}");
    }
    let key = r.block_key(BARBED_WIRE);
    r.block_part(key, BarbedWire);
    for id in CAKES {
        let key = r.block_key(id);
        r.block_part(key, Cake);
    }
}

struct RollingMill;

#[mod_api::horizon_part]
impl BlockEntityPart for RollingMill {
    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = crate::level_of(&*host, &dim) else { return };
        if processing::mill_tick(host, &dim, level, IVec3::from_array(e.pos), &mut e.entity.nbt, true) {
            *e.reply = mod_api::BlockEntityTickReply::Changed;
        }
    }
}

#[mod_api::horizon_part]
impl BlockPart for RollingMill {
    /// `HorizontalKineticBlock.getStateForPlacement`: along a shaft next to it, else towards the player.
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let c = &e.context;
        let pos = IVec3::new(c.pos.x, c.pos.y, c.pos.z);
        let shaft = |d: IVec3| {
            let s = level.block_state((pos + d).to_array()).and_then(|b| level.state_string(b));
            s.and_then(|s| net::parse(&s)).is_some_and(|n| net::port(&n, -d))
        };
        let facing = crate::portable::preferred(&shaft).unwrap_or_else(|| -ahead(c.yaw));
        let (axis, sign) = net::axis_sign(facing);
        level.block_state_id(&with_prop(&level.state_string(e.state)?, "facing", mech::facing_name(axis, sign))).map(Some)
    }

    /// Whatever is held, a click takes the results, or else what waits to be rolled.
    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        if e.click.stack.is_some_and(|s| s.item().id(&*host).to_string() == "create:wrench") {
            return None;
        }
        processing::mill_take(host, e.click)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        processing::mill_take(host, e.click)
    }

    fn on_destroyed_by_player(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnDestroyedByPlayerEvent<'_>) -> Option<bool> {
        let level = host.player(e.player)?.entity().level(&*host)?;
        let dim = level.dimension().id(&*host)?.to_string();
        processing::mill_destroyed(host, &dim, level, IVec3::from_array(e.pos));
        None
    }
}

/// `getHorizontalDirection`
pub(super) fn ahead(yaw: f32) -> IVec3 {
    let mut look = mech::look_vec(yaw, 0.0);
    look.y = 0.0;
    mech::nearest_dir(look)
}

struct BarbedWire;

/// Where the wire points and whether it stands (`BarbedWireBlock.getStateForPlacement`).
fn wire_placed(face: IVec3, ahead: IVec3, sneaking: bool) -> (IVec3, bool) {
    if face.y == 0 {
        (-face, true)
    } else if sneaking {
        (IVec3::new(-ahead.z, 0, ahead.x), false)
    } else {
        (ahead, false)
    }
}

/// Who moved through barbed wire this tick: a mover may not be hurt with a named damage while it moves.
static PRICKED: Mutex<Vec<u32>> = Mutex::new(Vec::new());

pub(crate) fn clear_server() {
    network::clear();
    pump::clear();
    servo::clear();
    coil::clear();
    accumulator::clear();
    rotor::clear();
}

/// `Util.format`
pub(crate) fn short(n: i32) -> String {
    match n {
        1_000_000_000.. => format!("{:.1}G", (f64::from(n) / 1e8).round() / 10.0),
        1_000_000.. => format!("{:.1}M", (f64::from(n) / 1e5).round() / 10.0),
        1000.. => format!("{:.1}K", (f64::from(n) / 1e2).round() / 10.0),
        _ => n.to_string(),
    }
}

/// What `f` would move, without moving it.
fn trial(host: &mut dyn ServerHost, f: impl FnOnce(&mut dyn ServerHost, &Transaction) -> u32) -> u32 {
    let mut n = 0;
    let _ = host.transaction(|h, tx| {
        n = f(h, tx);
        Err::<(), ()>(())
    });
    n
}

fn commit(host: &mut dyn ServerHost, f: impl FnOnce(&mut dyn ServerHost, &Transaction) -> u32) -> u32 {
    host.transaction(|h, tx| Ok::<u32, ()>(f(h, tx))).unwrap_or(0)
}

pub(crate) fn server_tick(host: &mut dyn ServerHost) {
    network::tick();
    accumulator::server_tick(host);
    rotor::server_tick(host);
    let mut all = std::mem::take(&mut *PRICKED.lock().unwrap_or_else(|e| e.into_inner()));
    all.dedup();
    for id in all {
        let Some(ent) = host.entity(id) else { continue };
        let Some(level) = ent.level(&*host) else { continue };
        let amount = crate::cfg::CRAFTS_BARBED_WIRE_DAMAGE.get();
        if crate::fx::hurt_typed(host, ent, "createaddition:barbed_wire", "minecraft:generic", amount, None, None) == Some(true)
            && let Some(at) = ent.position(&*host)
        {
            crate::sounds::play(host, level, "minecraft:entity.player.hurt_sweet_berry_bush", at, mod_api::SoundSource::Neutral, 1.0, 1.0);
        }
    }
}

#[mod_api::horizon_part]
impl BlockPart for BarbedWire {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let c = &e.context;
        let (facing, stands) = wire_placed(vec_of(c.face), ahead(c.yaw), c.sneaking);
        let (axis, sign) = net::axis_sign(facing);
        let yes = |b: bool| if b { "true" } else { "false" };
        let wet = crate::fluids::placed_in_water(level, IVec3::new(c.pos.x, c.pos.y, c.pos.z));
        let s = with_prop(&level.state_string(e.state)?, "facing", mech::facing_name(axis, sign));
        level.block_state_id(&with_prop(&with_prop(&s, "vertical", yes(stands)), "waterlogged", yes(wet))).map(Some)
    }

    fn entity_inside(&self, host: &mut dyn mod_api::LevelRandomHost, e: &mut mod_api::EntityInsideEvent<'_>) {
        if !ADDON.on() {
            return;
        }
        e.effects.run_before(InsideEffect::Freeze, EntityWrite::StuckIn([0.25, 0.05, 0.25]));
        if !host.is_client_side() && host.swept_entity().is_some_and(|s| s.living && s.position != s.previous_position) {
            PRICKED.lock().unwrap_or_else(|e| e.into_inner()).push(e.entity as u32);
        }
    }
}

struct Cake;

#[mod_api::horizon_part]
impl BlockPart for Cake {
    /// `CACakeBlock.eat`; everything else is the game's own cake.
    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        if !ADDON.on() {
            return Some(InteractionResult::Pass);
        }
        let player = host.player(e.click.player)?;
        if !player.needs_food(&*host)? && !player.has_infinite_materials(&*host).unwrap_or(false) {
            return Some(InteractionResult::Pass);
        }
        let level = player.entity().level(&*host)?;
        let state = host.block_state_string(e.state)?;
        let _ = player.award_stat(host, mod_api::StatType::Custom, "minecraft:eat_cake_slice", 1);
        player.feed(host, 3, 0.3);
        let bites = net::prop(&state, "bites").and_then(|b| b.parse::<u32>().ok()).unwrap_or(0);
        let next = if bites < 6 { with_prop(&state, "bites", &(bites + 1).to_string()) } else { "minecraft:air".to_owned() };
        let next = host.block_state_id(&next)?;
        let _ = level.set_block(host, e.click.pos, next, mod_api::BlockUpdateFlags::CLIENTS | mod_api::BlockUpdateFlags::NEIGHBORS);
        Some(InteractionResult::Success)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn barbed_wire_lies_ahead_or_stands_on_a_wall() {
        assert_eq!(wire_placed(IVec3::Y, IVec3::NEG_Z, false), (IVec3::NEG_Z, false));
        // Clockwise of north is east.
        assert_eq!(wire_placed(IVec3::Y, IVec3::NEG_Z, true), (IVec3::X, false));
        assert_eq!(wire_placed(IVec3::X, IVec3::NEG_Z, true), (IVec3::NEG_X, true));
    }

    #[test]
    fn a_shaft_drives_through_the_rolling_mill() {
        KineticBlock::new(ROLLING_MILL).stress_impact(8.0).define();
        let node = |s: &str| net::parse(s).unwrap();
        let n = [
            (IVec3::ZERO, node("create:creative_motor[facing=east,rpm=p32]")),
            (IVec3::X, node("createaddition:rolling_mill[facing=west]")),
            (IVec3::X * 2, node("create:shaft[axis=x]")),
        ]
        .into_iter()
        .collect();
        let (speeds, nets) = net::solve_nets(&n);
        assert_eq!(speeds[&(IVec3::X * 2)], 32.0);
        assert_eq!(nets[0].stress.stress, 256.0);
    }
}
