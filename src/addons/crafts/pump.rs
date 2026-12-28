//! Electric Pump: Create's mechanical pump that runs on energy instead of rotation.

use super::power::{num, rate};
use crate::api::values::{Amount, Limit};
use crate::api::{State, vec_of};
use crate::cfg;
use crate::plotsrv::with_prop;
use glamx::{DVec3, IVec3};
use mod_api::{BlockEntityPart, BlockPart, BlockState, ClientHost, Compound, ModEnergyBuffer, Registrar, ServerHost, Tag};
use rapier3d_f64::glamx;
use std::collections::HashMap;
use std::sync::Mutex;

pub(crate) const PUMP: &str = "createaddition:electric_pump";
const RING: &str = "createaddition:block/electric_pump/block_pump_partial";
const SPEED: &str = "ScrollValue";
const ACTIVE: &str = "Active";
/// Height of each ring (`PARTIAL_OFFSETS`) and how far ahead it pulses (`PARTIAL_PHASE_OFFSETS`).
const RINGS: [(f32, f32); 2] = [(4.0 / 16.0, 6.0), (12.0 / 16.0, 0.0)];

type Running = HashMap<(String, IVec3), (IVec3, f64)>;
/// The pumps that ran in the last tick of their block: where they push to, and how fast.
static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

fn running<R>(f: impl FnOnce(&mut Running) -> R) -> R {
    f(RUNNING.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

pub(super) fn clear() {
    running(HashMap::clear);
}

/// Takes the pumps that run in `dim`; each one enters itself again in its next tick.
pub(crate) fn take(dim: &str) -> Vec<(IVec3, IVec3, f64)> {
    running(|m| m.extract_if(|(d, _), _| d == dim).map(|((_, p), (f, s))| (p, f, s)).collect())
}

/// `getEnergyConsumptionRate`
fn needs(rpm: i32, at_most_speed: i32) -> i32 {
    if rpm == 0 { 0 } else { (f64::from(at_most_speed) * f64::from(rpm.abs().max(32)) / 256.0).round().max(1.0) as i32 }
}

fn wanted(c: &Compound) -> i32 {
    num(c, SPEED).unwrap_or(32).clamp(0, cfg::CRAFTS_PUMP_RANGE.get())
}

/// `getPulseScale`
fn pulse(active: bool, rpm: i32, time: f32, ahead: f32) -> f32 {
    if !active {
        return 1.0;
    }
    1.0 + ((time + ahead) * 0.1 * rpm.abs().max(32) as f32 / 32.0).sin() * 0.1
}

pub(super) fn register(r: &mut dyn Registrar) {
    let ty = r.block_entity_type(PUMP).blocks(&[PUMP]).build();
    if let Err(e) = r.block_entity_part(&ty, Pump) {
        eprintln!("physblock: electric pump not registered: {e:?}");
    }
    let key = r.block_key(PUMP);
    r.block_energy(&key, ModEnergyBuffer { capacity: cfg::CRAFTS_PUMP_CAPACITY.get(), max_insert: cfg::CRAFTS_PUMP_IN.get(), max_extract: 0, insert_faces: [true; 6], extract_faces: [false; 6] });
    Amount {
        key: SPEED,
        side_key: None,
        title: "create.generic.speed",
        row: "Value",
        above: None,
        format: "%s",
        min: 0,
        max: Limit::Set(cfg::CRAFTS_PUMP_RANGE),
        step: 1,
        default: 32,
        clipboard: "Settings",
        slot: |s, face, _| {
            let f = IVec3::from_array(face);
            s.facing().is_some_and(|d| vec_of(d).abs() != f.abs()).then(|| (face, (DVec3::splat(0.5) + f.as_dvec3() * (7.5 / 16.0)).to_array()))
        },
    }
    .register(PUMP);
    crate::api::draw::load_model(RING);
    crate::api::wrench::allow(PUMP);
    crate::api::goggles::info(PUMP, |host, t, tip| {
        rate(host, tip, "consumption", needs(t.data(host).map_or(32, |c| wanted(&c)), cfg::CRAFTS_PUMP_FE.get()));
    });
}

struct Pump;

#[mod_api::horizon_part]
impl BlockPart for Pump {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        crate::mech::pump_placement(level, e)
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Pump {
    fn block_entity_ticks(&self, _host: &dyn mod_api::Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some([SPEED, ACTIVE].into_iter().filter_map(|k| Some((k.into(), e.entity.nbt.get(&k.into())?.clone()))).collect())
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        let dim = host.dimension().to_owned();
        let Some(level) = crate::level_of(&*host, &dim) else { return };
        let Some(text) = level.block_state(&*host, e.pos).and_then(|b| host.block_state_string(b)) else { return };
        let state = State::new(&text);
        if state.id() != PUMP {
            return;
        }
        let off = level.has_neighbor_signal(&*host, e.pos);
        if off != state.is("powered")
            && let Some(s) = host.block_state_id(&with_prop(&text, "powered", if off { "true" } else { "false" }))
        {
            let _ = level.set_block(host, e.pos, s, mod_api::BlockUpdateFlags::CLIENTS);
        }
        let rpm = wanted(&e.entity.nbt);
        let cost = needs(rpm, cfg::CRAFTS_PUMP_FE.get());
        let energy = num(&e.entity.nbt, "energy").unwrap_or(0);
        let runs = super::ADDON.on() && !off && cost > 0 && energy >= cost;
        if runs {
            e.entity.nbt.insert("energy".into(), Tag::Int(energy - cost));
            *e.reply = mod_api::BlockEntityTickReply::Changed;
        }
        if runs != matches!(e.entity.nbt.get(&ACTIVE.into()), Some(Tag::Byte(1))) {
            e.entity.nbt.insert(ACTIVE.into(), Tag::Byte(runs.into()));
            *e.reply = mod_api::BlockEntityTickReply::Changed;
            host.block_entity_sync(e.pos);
        }
        let speed = if runs { f64::from(rpm) } else { 0.0 };
        if crate::advancements::pump_speed_changed(&*host, level, e.pos, &mut e.entity.nbt, speed) {
            *e.reply = mod_api::BlockEntityTickReply::Changed;
        }
        // Like the mechanical pump: none works on a structure.
        if runs
            && !crate::plot::in_area(e.pos[0], e.pos[2])
            && let Some(f) = state.facing()
        {
            running(|m| m.insert((dim, IVec3::from_array(e.pos)), (vec_of(f), speed)));
        }
    }

    /// `ElectricPumpRenderer`
    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let Some(s) = host.block_state_string(e.state) else { return };
        let Some(facing) = State::new(&s).facing().map(vec_of) else { return };
        let active = matches!(e.entity.nbt.get(&ACTIVE.into()), Some(Tag::Byte(1)));
        let rpm = wanted(&e.entity.nbt);
        let draw = &mut *e.draw;
        // Kept small, so that the sine stays exact in an old world.
        let time = crate::create::game_time(&*draw).rem_euclid(1_000_000) as f32 + draw.partial();
        for (height, ahead) in RINGS {
            let size = pulse(active, rpm, time, ahead);
            draw.push();
            let (axis, turn) = tilt(facing);
            draw.rotate_about(axis, turn.into(), [0.5; 3]);
            draw.translate([0.5, height, 0.5].map(Into::into));
            draw.scale([size; 3].map(Into::into));
            crate::api::draw::model(draw, RING);
            draw.pop();
        }
    }
}

/// `getFacingRotation`: turns up into `facing`.
fn tilt(facing: IVec3) -> ([f32; 3], f32) {
    match facing.to_array() {
        [0, y, 0] => ([1.0, 0.0, 0.0], if y < 0 { 180.0 } else { 0.0 }),
        [0, 0, z] => ([1.0, 0.0, 0.0], 90.0 * z as f32),
        [x, ..] => ([0.0, 0.0, 1.0], -90.0 * x as f32),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pump_takes_what_the_original_takes() {
        // Below 32 it costs as much as at 32.
        assert_eq!([0, 1, 32, 64, 256].map(|rpm| needs(rpm, 120)), [0, 15, 15, 30, 120]);
    }

    #[test]
    fn a_running_pump_is_taken_once() {
        running(|m| m.insert(("test:pump".into(), IVec3::ONE), (IVec3::X, 32.0)));
        assert_eq!(take("test:pump"), [(IVec3::ONE, IVec3::X, 32.0)]);
        assert!(take("test:pump").is_empty());
    }

    #[test]
    fn rings_stay_still_without_energy() {
        assert_eq!(pulse(false, 256, 12.0, 6.0), 1.0);
        assert!((pulse(true, 32, 0.0, 0.0) - 1.0).abs() < 1e-6 && pulse(true, 32, 10.0, 0.0) > 1.08);
    }
}
