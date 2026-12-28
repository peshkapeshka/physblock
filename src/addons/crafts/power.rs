//! Electric Motor, Alternator and the creative Energy Cube.

use crate::api::goggles::{AQUA, Target, Tooltip};
use crate::api::kinetics::{KineticBlock, attach, client_speed, max_speed, set_generated_speed, set_stress_capacity, set_stress_impact, speed};
use crate::api::values::{Amount, Limit};
use crate::api::{State, opposite, vec_of};
use crate::cfg;
use crate::plotsrv::with_prop;
use glamx::{DVec3, IVec3};
use mod_api::{BlockEntityPart, BlockPart, BlockState, ClientHost, Compound, Direction, ENERGY, EnergyHandler, LevelRef, ModEnergyBuffer, Registrar, ServerHost, Tag, Transaction};
use rapier3d_f64::glamx;

pub(super) const MOTOR: &str = "createaddition:electric_motor";
pub(super) const ALTERNATOR: &str = "createaddition:alternator";
pub(super) const CREATIVE: &str = "createaddition:creative_energy";
const SPEED: &str = "ScrollValue";
const ACTIVE: &str = "active";
pub(super) const SIDES: [Direction; 6] = [Direction::Down, Direction::Up, Direction::North, Direction::South, Direction::West, Direction::East];

/// `getEnergyConsumptionRate`: FE a tick for a motor at `rpm`.
fn consumption(rpm: i32, at_most_speed: i32, least: i32) -> i32 {
    if rpm == 0 { 0 } else { (f64::from(at_most_speed) * f64::from(rpm.abs()) / 256.0).max(f64::from(least)) as i32 }
}

/// `getEnergyProductionRate`
fn production(rpm: f32, at_most_speed: i32, efficiency: f64) -> i32 {
    (f64::from(at_most_speed) * (f64::from((rpm as i32).abs()) / 256.0) * efficiency) as i32
}

pub(super) fn motor_use(rpm: i32) -> i32 {
    consumption(rpm, cfg::CRAFTS_FE_AT_MAX_RPM.get(), cfg::CRAFTS_MOTOR_LEAST.get())
}

fn made(rpm: f32) -> i32 {
    production(rpm, cfg::CRAFTS_FE_AT_MAX_RPM.get(), f64::from(cfg::CRAFTS_ALTERNATOR_EFFICIENCY.get()))
}

pub(super) fn register(r: &mut dyn Registrar) {
    KineticBlock::new(MOTOR).front_shaft().stress_capacity(64.0).define();
    let ty = r.block_entity_type(MOTOR).blocks(&[MOTOR]).build();
    attach(r, &ty);
    if let Err(e) = r.block_entity_part(&ty, Motor) {
        eprintln!("physblock: electric motor not registered: {e:?}");
    }
    let key = r.block_key(MOTOR);
    r.block_energy(&key, ModEnergyBuffer { capacity: cfg::CRAFTS_MOTOR_CAPACITY.get(), max_insert: cfg::CRAFTS_MOTOR_IN.get(), max_extract: 0, insert_faces: [true; 6], extract_faces: [false; 6] });
    Amount {
        key: SPEED,
        side_key: None,
        title: "create.generic.speed",
        row: "⟲",
        above: Some("⟳"),
        format: "%s",
        min: 1,
        max: Limit::Set(cfg::CRAFTS_MOTOR_RANGE),
        step: 1,
        default: 32,
        clipboard: "Settings",
        slot: |s, face, _| {
            let f = IVec3::from_array(face);
            (s.facing().map(|d| -vec_of(d)) == Some(f)).then(|| (face, (DVec3::splat(0.5) + f.as_dvec3() * (7.5 / 16.0)).to_array()))
        },
    }
    .register(MOTOR);
    crate::api::goggles::after(MOTOR, |host, t, tip| rate(host, tip, "consumption", motor_use(t.data(host).map_or(32, |c| wanted(&c)))));

    KineticBlock::new(ALTERNATOR).stress_impact(64.0).define();
    let ty = r.block_entity_type(ALTERNATOR).blocks(&[ALTERNATOR]).build();
    attach(r, &ty);
    if let Err(e) = r.block_entity_part(&ty, Alternator) {
        eprintln!("physblock: alternator not registered: {e:?}");
    }
    let key = r.block_key(ALTERNATOR);
    r.block_energy(&key, ModEnergyBuffer { capacity: cfg::CRAFTS_ALTERNATOR_CAPACITY.get(), max_insert: 0, max_extract: cfg::CRAFTS_ALTERNATOR_OUT.get(), insert_faces: [false; 6], extract_faces: [true; 6] });
    crate::api::goggles::after(ALTERNATOR, |host, t: &Target<'_>, tip| rate(host, tip, "production", made(t.pos.map_or(0.0, client_speed))));

    let ty = r.block_entity_type(CREATIVE).blocks(&[CREATIVE]).build();
    if let Err(e) = r.block_entity_part(&ty, Creative) {
        eprintln!("physblock: energy cube not registered: {e:?}");
    }
    let key = r.block_key(CREATIVE);
    r.block_capability(&ENERGY, &key, |_, _, _, _| super::ADDON.on().then(|| Box::new(Endless) as Box<dyn EnergyHandler>));
}

pub(super) fn rate(host: &dyn ClientHost, tip: &mut Tooltip<'_>, what: &str, n: i32) {
    use crate::api::goggles::GRAY;
    const DARK_GRAY: u32 = 0xFF55_5555;
    let tr = |k: &str| host.translate(k).unwrap_or_default();
    tip.spans(0, vec![(tr(&format!("createaddition.tooltip.energy.{what}")), GRAY)]);
    tip.spans(0, vec![(format!(" {}⚡/t ", super::short(n)), AQUA), (tr("create.gui.goggles.at_current_speed"), DARK_GRAY)]);
}

pub(super) fn num(c: &Compound, k: &str) -> Option<i32> {
    match c.get(&k.into()) {
        Some(Tag::Int(v)) => Some(*v),
        _ => None,
    }
}

/// The speed set on a motor.
fn wanted(c: &Compound) -> i32 {
    let most = cfg::CRAFTS_MOTOR_RANGE.get();
    num(c, SPEED).unwrap_or(32).clamp(-most, most)
}

fn state_of(host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
    level.block_state(host, pos).and_then(|b| host.block_state_string(b))
}

struct Motor;

#[mod_api::horizon_part]
impl BlockPart for Motor {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        crate::api::kinetics::directional_placement(level, e).map(Some)
    }
}

/// `ElectricMotorBlockEntity.tick`: whether it runs, and the energy left.
pub(super) fn motor_step(active: bool, off: bool, energy: i32, needs: i32) -> (bool, i32) {
    if !active {
        return (energy > needs * 2 && !off, energy);
    }
    (energy >= needs && !off, (energy - needs).max(0))
}

#[mod_api::horizon_part]
impl BlockEntityPart for Motor {
    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some([SPEED, ACTIVE].into_iter().filter_map(|k| Some((k.into(), e.entity.nbt.get(&k.into())?.clone()))).collect())
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        let dim = host.dimension().to_owned();
        let Some(level) = crate::level_of(&*host, &dim) else { return };
        let Some(text) = state_of(&*host, level, e.pos) else { return };
        let state = State::new(&text);
        if state.id() != MOTOR {
            return;
        }
        let off = level.has_neighbor_signal(&*host, e.pos);
        if off != state.is("powered")
            && let Some(s) = host.block_state_id(&with_prop(&text, "powered", if off { "true" } else { "false" }))
        {
            let _ = level.set_block(host, e.pos, s, mod_api::BlockUpdateFlags::CLIENTS);
        }
        let rpm = wanted(&e.entity.nbt);
        let was = matches!(e.entity.nbt.get(&ACTIVE.into()), Some(Tag::Byte(1)));
        let energy = num(&e.entity.nbt, "energy").unwrap_or(0);
        let (active, left) = motor_step(was, off || !super::ADDON.on(), energy, motor_use(rpm));
        if left != energy {
            e.entity.nbt.insert("energy".into(), Tag::Int(left));
            *e.reply = mod_api::BlockEntityTickReply::Changed;
        }
        if active != was {
            e.entity.nbt.insert(ACTIVE.into(), Tag::Byte(active.into()));
            *e.reply = mod_api::BlockEntityTickReply::Changed;
            host.block_entity_sync(e.pos);
        }
        let sign = state.facing().map_or(1, |f| vec_of(f).element_sum());
        set_stress_capacity(&*host, e.pos, su());
        set_generated_speed(&*host, e.pos, if active { (rpm * sign) as f32 } else { 0.0 });
    }
}

/// `max_stress / 256`: what one rpm of a motor gives and one of an alternator takes.
pub(super) fn su() -> f64 {
    f64::from(cfg::CRAFTS_MAX_STRESS.get()) / 256.0
}

/// Offer up to `most` to the neighbours at `sides`; `have` runs down (None: endless).
pub(super) fn share(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], sides: impl IntoIterator<Item = Direction>, most: i32, mut have: Option<i32>) -> Option<i32> {
    for d in sides {
        let Some(cap) = level.capability(host, &ENERGY, (IVec3::from_array(pos) + vec_of(d)).to_array(), Some(opposite(d))) else { continue };
        let n = have.map_or(most, |h| h.min(most)).max(0) as u32;
        let went = super::commit(host, |h, tx| cap.insert(h, tx, n));
        have = have.map(|h| h - went as i32);
    }
    have
}

struct Alternator;

#[mod_api::horizon_part]
impl BlockPart for Alternator {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        crate::api::kinetics::directional_placement(level, e).map(Some)
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Alternator {
    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        let dim = host.dimension().to_owned();
        let Some(level) = crate::level_of(&*host, &dim) else { return };
        set_stress_impact(&*host, e.pos, su());
        let old = num(&e.entity.nbt, "energy").unwrap_or(0);
        let rpm = speed(&*host, e.pos).clamp(-max_speed(), max_speed());
        let energy = (old + if super::ADDON.on() { made(rpm) } else { 0 }).min(cfg::CRAFTS_ALTERNATOR_CAPACITY.get());
        let left = share(host, level, e.pos, SIDES, cfg::CRAFTS_ALTERNATOR_OUT.get(), Some(energy)).unwrap_or(0);
        if left != old {
            e.entity.nbt.insert("energy".into(), Tag::Int(left));
            *e.reply = mod_api::BlockEntityTickReply::Changed;
        }
    }
}

struct Creative;

#[mod_api::horizon_part]
impl BlockPart for Creative {}

#[mod_api::horizon_part]
impl BlockEntityPart for Creative {
    fn block_entity_ticks(&self, _host: &dyn mod_api::Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = crate::level_of(&*host, &dim) else { return };
        if super::ADDON.on() {
            share(host, level, e.pos, SIDES, i32::MAX, None);
        }
    }
}

/// `CreativeEnergyStorage`: gives any amount, takes none.
struct Endless;

impl EnergyHandler for Endless {
    fn amount(&self, _host: &mut dyn ServerHost) -> u32 {
        i32::MAX as u32
    }
    fn capacity(&self, _host: &mut dyn ServerHost) -> u32 {
        i32::MAX as u32
    }
    fn insert(&self, _host: &mut dyn ServerHost, _tx: &Transaction, _amount: u32) -> u32 {
        0
    }
    fn extract(&self, _host: &mut dyn ServerHost, _tx: &Transaction, amount: u32) -> u32 {
        amount
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_like_the_original() {
        assert_eq!([0, 1, 32, -256].map(|r| consumption(r, 480, 8)), [0, 8, 60, 480]);
        assert_eq!([0.0, 32.0, -256.0].map(|r| production(r, 480, 0.75)), [0, 45, 360]);
    }

    #[test]
    fn a_motor_starts_with_two_ticks_of_energy_and_stops_without() {
        assert_eq!(motor_step(false, false, 120, 60), (false, 120));
        assert_eq!(motor_step(false, false, 121, 60), (true, 121));
        assert_eq!(motor_step(true, false, 60, 60), (true, 0));
        assert_eq!(motor_step(true, false, 59, 60), (false, 0));
        assert_eq!(motor_step(true, true, 500, 60), (false, 440));
    }
}
