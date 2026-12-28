//! Rotor and stator, and the Motor and Generator Terminal that run on them.

use super::power::{SIDES, motor_step, num, rate, share};
use crate::api::goggles::{AQUA, GRAY, Target, Tooltip, WHITE};
use crate::api::kinetics::{KineticBlock, Part, attach, client_speed, set_generated_speed, set_stress_capacity, set_stress_impact, speed};
use crate::api::values::{Amount, Limit};
use crate::api::{Axis, State, opposite, vec_of};
use crate::cfg;
use crate::plotsrv::with_prop;
use glamx::{DVec3, IVec3};
use mod_api::{BlockEntityPart, BlockPart, BlockState, BlockUpdateFlags, ClientHost, Compound, Direction, ENERGY, EnergyHandler, InteractionResult, LevelRef, Registrar, ServerHost, SoundSource, Tag, Transaction};
use rapier3d_f64::glamx;
use std::collections::HashMap;
use std::sync::Mutex;

const ROTOR: &str = "createaddition:rotor";
pub(crate) const STATOR: &str = "createaddition:stator";
const MOTOR: &str = "createaddition:motor_terminal";
const GENERATOR: &str = "createaddition:generator_terminal";
const BODY: &str = "createaddition:block/rotor/block";
const VALUE: &str = "ScrollValue";
const ACTIVE: &str = "active";
const ROTORS: &str = "Rotors";
const STATORS: &str = "Stators";
const PLACED: &str = "Placed";
const FE: &str = "energy";
/// `RotorAssembly.SCAN_LIMIT`
const SCAN: i32 = 16;
/// `StatorBlock.RING_SIZE`
const RING: i32 = 8;
const AXES: [&str; 3] = ["x", "y", "z"];

/// `StatorBlock.toWorld`: from a rotor along z to one along `axis`.
fn to_world(axis: usize, v: IVec3) -> IVec3 {
    match axis {
        0 => IVec3::new(-v.z, v.y, v.x),
        1 => IVec3::new(v.x, v.z, -v.y),
        _ => v,
    }
}

/// `ringOffset`: where stator `index` of a ring stands, seen from the rotor. Odd ones are the corners.
fn ring(axis: usize, index: i32) -> IVec3 {
    let mut v = IVec3::new(index & 1, -1, 0);
    for _ in 0..(index >> 1) & 3 {
        v = IVec3::new(-v.y, v.x, 0);
    }
    to_world(axis, v)
}

fn stator(axis: usize, index: i32) -> String {
    format!("{STATOR}[axis={},roll={},type={}]", AXES[axis], (index >> 1) & 3, if index & 1 == 0 { "side" } else { "corner" })
}

fn axis_of(s: &State<'_>) -> Option<usize> {
    AXES.iter().position(|a| s.get("axis") == Some(*a))
}

/// The axis of a stator and its place in the ring.
fn place_of(s: &State<'_>) -> Option<(usize, i32)> {
    (s.id() == STATOR).then_some(())?;
    Some((axis_of(s)?, s.get("roll")?.parse::<i32>().ok()? * 2 + i32::from(s.get("type") == Some("corner"))))
}

fn is_rotor(text: Option<&str>, axis: usize) -> bool {
    text.is_some_and(|t| {
        let s = State::new(t);
        s.id() == ROTOR && axis_of(&s) == Some(axis)
    })
}

type Look<'a> = dyn Fn(IVec3) -> Option<String> + 'a;

/// `StatorPlacementHelper.getOffset`: the next free place of the ring, and the stator for it.
pub(crate) fn next_stator(at: &Look<'_>, pos: IVec3, face: IVec3, free: &dyn Fn(IVec3) -> bool) -> Option<(IVec3, String)> {
    let text = at(pos)?;
    let s = State::new(&text);
    let (axis, rotor, start) = if s.id() == ROTOR {
        let axis = axis_of(&s)?;
        (axis, pos, (0..RING).step_by(2).find(|i| ring(axis, *i) == face).unwrap_or(0))
    } else {
        let (axis, index) = place_of(&s)?;
        let rotor = pos - ring(axis, index);
        is_rotor(at(rotor).as_deref(), axis).then_some(())?;
        (axis, rotor, index + 1)
    };
    let index = (0..RING).map(|k| (start + k) % RING).find(|i| free(rotor + ring(axis, *i)))?;
    Some((rotor + ring(axis, index), stator(axis, index)))
}

/// The model and turns of a stator, for the picture of where it would go.
pub(crate) fn ghost(state: &str) -> Option<(String, i32, i32)> {
    let s = State::new(state);
    let (axis, index) = place_of(&s)?;
    let roll = match index >> 1 {
        0 => String::new(),
        n => format!("_r{}", n * 90),
    };
    let (x, y) = [(0, 90), (90, 0), (0, 0)][axis];
    Some((format!("createaddition:block/stator/block_{}{roll}", if index & 1 == 0 { "side" } else { "corner" }), x, y))
}

/// `StatorBlock.getStateForPlacement`: around the rotor that was clicked, or else around any, a side before a corner.
fn beside_any(at: &Look<'_>, pos: IVec3, against: IVec3) -> Option<String> {
    let mut found: Option<(usize, i32)> = None;
    for axis in 0..3 {
        for i in 0..RING {
            let rotor = pos - ring(axis, i);
            if !is_rotor(at(rotor).as_deref(), axis) {
                continue;
            }
            if rotor == against {
                return Some(stator(axis, i));
            }
            if found.is_none_or(|(_, f)| f & 1 == 1 && i & 1 == 0) {
                found = Some((axis, i));
            }
        }
    }
    found.map(|(a, i)| stator(a, i))
}

fn ring_of(at: &Look<'_>, rotor: IVec3, axis: usize) -> Vec<IVec3> {
    (0..RING).filter(|i| at(rotor + ring(axis, *i)).is_some_and(|t| place_of(&State::new(&t)) == Some((axis, *i)))).map(|i| rotor + ring(axis, i)).collect()
}

/// Rotors and stators of a line, and the terminals at its two ends.
fn scan(at: &Look<'_>, pos: IVec3, axis: usize, most: i32) -> (i32, i32, Vec<IVec3>) {
    let (mut rotors, mut stators, mut ends) = (0, 0, Vec::new());
    for d in [-crate::kinetics::unit(axis), crate::kinetics::unit(axis)] {
        for i in 1..=SCAN {
            let p = pos + d * i;
            let Some(text) = at(p) else { break };
            if is_rotor(Some(&text), axis) {
                if rotors < most {
                    rotors += 1;
                    stators += ring_of(at, p, axis).len() as i32;
                }
                continue;
            }
            let s = State::new(&text);
            if matches!(s.id(), MOTOR | GENERATOR) && axis_of(&s) == Some(axis) {
                ends.push(p);
            }
            break;
        }
    }
    (rotors, stators, ends)
}

/// `getStressAt256`
fn stress(stators: i32, one: i32) -> f64 {
    f64::from(one) * f64::from(stators) / f64::from(RING)
}

/// `baseEnergyRate`
fn base_rate(stress: f64, rpm: f32) -> f64 {
    let most = cfg::CRAFTS_MAX_STRESS.get();
    if most <= 0 { 0.0 } else { f64::from(cfg::CRAFTS_FE_AT_MAX_RPM.get()) * (stress / f64::from(most)) * (f64::from(rpm.abs()) / 256.0) }
}

/// A setting as it was written: 0.9 and not 0.89999998.
fn exact(v: f32) -> f64 {
    (f64::from(v) * 1e6).round() / 1e6
}

/// `getEnergyConsumptionRate`
fn usage(stators: i32, rpm: i32) -> i32 {
    if stators == 0 || rpm == 0 {
        return 0;
    }
    ((base_rate(stress(stators, cfg::CRAFTS_ROTOR_STRESS.get()), rpm as f32) * exact(cfg::CRAFTS_MOTOR_TERMINAL_RATIO.get())).ceil() as i32).max(1)
}

/// `getEnergyProductionRate`; `excitation` in percent.
fn made(stators: i32, excitation: i32, rpm: f32) -> i32 {
    let s = stress(stators, cfg::CRAFTS_ROTOR_STRESS.get()) * f64::from(excitation) / 100.0;
    (base_rate(s, rpm) * exact(cfg::CRAFTS_GENERATOR_TERMINAL_EFFICIENCY.get())) as i32
}

fn wanted(c: &Compound, motor: bool) -> i32 {
    if motor {
        let most = cfg::CRAFTS_MOTOR_TERMINAL_RANGE.get();
        num(c, VALUE).unwrap_or(32).clamp(-most, most)
    } else {
        num(c, VALUE).unwrap_or(100).clamp(0, 100)
    }
}

fn state_of(host: &dyn ServerHost, level: LevelRef, p: IVec3) -> Option<String> {
    level.block_state(host, p.to_array()).and_then(|b| host.block_state_string(b))
}

/// When each terminal was placed, to know which of two on one line stays.
static TERMINALS: Mutex<Option<HashMap<(String, IVec3), i64>>> = Mutex::new(None);
/// Where rotors have been, by dimension: whoever hears that one is removed is not told in which.
static DIMS: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Rotors that went away in this tick, with their axis.
static GONE: Mutex<Vec<(IVec3, usize)>> = Mutex::new(Vec::new());

fn terminals<R>(f: impl FnOnce(&mut HashMap<(String, IVec3), i64>) -> R) -> R {
    f(TERMINALS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
}

pub(super) fn clear() {
    terminals(HashMap::clear);
    GONE.lock().unwrap_or_else(|e| e.into_inner()).clear();
    DIMS.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// `RotorBlock.onRemove`: a ring falls with its rotor.
pub(super) fn server_tick(host: &mut dyn ServerHost) {
    let gone = std::mem::take(&mut *GONE.lock().unwrap_or_else(|e| e.into_inner()));
    if gone.is_empty() {
        return;
    }
    let dims = DIMS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    for level in dims.iter().filter_map(|d| crate::level_of(&*host, d)).collect::<Vec<_>>() {
        for &(pos, axis) in &gone {
            if is_rotor(state_of(&*host, level, pos).as_deref(), axis) {
                continue;
            }
            let all = ring_of(&|p| state_of(&*host, level, p), pos, axis);
            for p in all {
                let _ = level.destroy_block(host, p.to_array(), true, None, false);
            }
        }
    }
}

pub(super) fn register(r: &mut dyn Registrar) {
    KineticBlock::new(ROTOR).hide_shafts().part(Part::along_axis("create:block/shaft")).define();
    crate::api::draw::load_model(BODY);
    let ty = r.block_entity_type(ROTOR).blocks(&[ROTOR]).build();
    attach(r, &ty);
    if let Err(e) = r.block_entity_part(&ty, Rotor) {
        eprintln!("physblock: rotor not registered: {e:?}");
    }
    let key = r.block_key(STATOR);
    r.block_part(key, Stator);
    for motor in [true, false] {
        let id = if motor { MOTOR } else { GENERATOR };
        let block = KineticBlock::new(id);
        // A number that is never used: each terminal sets its own.
        if motor { block.stress_capacity(1.0) } else { block.stress_impact(1.0) }.define();
        let ty = r.block_entity_type(id).blocks(&[id]).build();
        attach(r, &ty);
        if let Err(e) = r.block_entity_part(&ty, Terminal { motor }) {
            eprintln!("physblock: {id} not registered: {e:?}");
        }
        let key = r.block_key(id);
        r.block_capability(&ENERGY, &key, move |host, side, state, _| {
            let text = host.block_state_string(state)?;
            let axis = axis_of(&State::new(&text))?;
            // `isEnergySide`: not where the shaft is.
            if !super::ADDON.on() || side.side.is_some_and(|d| crate::kinetics::axis_sign(vec_of(d)).0 == axis) {
                return None;
            }
            Some(Box::new(Store { level: side.level, pos: side.pos, motor }) as Box<dyn EnergyHandler>)
        });
        Amount {
            key: VALUE,
            side_key: None,
            title: if motor { "create.generic.speed" } else { "createaddition.generic.excitation" },
            row: if motor { "⟲" } else { "Value" },
            above: motor.then_some("⟳"),
            format: if motor { "%s" } else { "%s%" },
            min: i32::from(motor),
            max: if motor { Limit::Set(cfg::CRAFTS_MOTOR_TERMINAL_RANGE) } else { Limit::Fixed(100) },
            step: 1,
            default: if motor { 32 } else { 100 },
            clipboard: "Settings",
            slot: |s, face, _| {
                let f = IVec3::from_array(face);
                (axis_of(s)? != crate::kinetics::axis_sign(f).0).then(|| (face, (DVec3::splat(0.5) + f.as_dvec3() * (7.5 / 16.0)).to_array()))
            },
        }
        .register(id);
        crate::api::goggles::stress(id, move |c| {
            let full = stress(num(c, STATORS).unwrap_or(0), cfg::CRAFTS_ROTOR_STRESS.get()) / 256.0;
            if motor { full } else { full * f64::from(wanted(c, false)) / 100.0 }
        });
        crate::api::goggles::after(id, move |host, t, tip| goggles(host, t, tip, motor));
    }
}

fn goggles(host: &dyn ClientHost, t: &Target<'_>, tip: &mut Tooltip<'_>, motor: bool) {
    let c = t.data(host).unwrap_or_default();
    let (rotors, stators) = (num(&c, ROTORS).unwrap_or(0), num(&c, STATORS).unwrap_or(0));
    let tr = |k: &str| host.translate(&format!("createaddition.tooltip.rotor_assembly.{k}")).unwrap_or_default();
    tip.spans(0, vec![(tr("info"), WHITE)]);
    tip.spans(0, vec![(tr("rotors"), GRAY), (format!(" {rotors}"), AQUA)]);
    tip.spans(0, vec![(tr("stators"), GRAY), (format!(" {stators} / {}", rotors * RING), AQUA)]);
    if motor {
        let on = matches!(c.get(&ACTIVE.into()), Some(Tag::Byte(1)));
        rate(host, tip, "consumption", if on { usage(stators, wanted(&c, true)) } else { 0 });
    } else {
        rate(host, tip, "production", made(stators, wanted(&c, false), t.pos.map_or(0.0, client_speed)));
    }
}

// ───────────────────────── rotor and stator ─────────────────────────

/// `RotorBlockEntity`, seen by the player: the body follows its shaft slowly.
#[derive(Clone, Copy, Debug, Default)]
struct Spin {
    was: f32,
    speed: f32,
    angle: f32,
    tick: i64,
}

impl Spin {
    fn step(&mut self, now: i64, target: f32) {
        let gap = now - self.tick;
        self.tick = now;
        if !(0..=100).contains(&gap) {
            // It was out of sight, and has caught up meanwhile.
            (self.was, self.speed) = (target, target);
            return;
        }
        for _ in 0..gap {
            self.was = self.speed;
            self.speed += (target - self.speed) / 64.0;
            self.angle = (self.angle + self.speed * 0.3) % 360.0;
        }
    }

    fn at(&self, partial: f32) -> f32 {
        self.angle + (self.was + (self.speed - self.was) * partial) * 0.3 * partial
    }
}

static SPINS: Mutex<Option<HashMap<[i32; 3], Spin>>> = Mutex::new(None);

fn place_stator(host: &mut dyn ServerHost, e: &mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
    let c = e.click;
    let stack = c.stack.filter(|s| s.count() > 0)?;
    let player = host.player(c.player)?;
    if stack.item().id(&*host).as_str() != STATOR || player.may_build(&*host) != Some(true) || player.entity().is_shift_key_down(&*host) == Some(true) {
        return None;
    }
    let level = player.entity().level(&*host)?;
    let at = |p: IVec3| state_of(&*host, level, p);
    let free = |p: IVec3| at(p).is_some_and(|s| crate::machines::replaceable(&s));
    let Some((p, state)) = next_stator(&at, IVec3::from_array(c.pos), IVec3::from_array(c.hit.face), &free) else { return None };
    let id = host.block_state_id(&state)?;
    let _ = level.set_block(host, p.to_array(), id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
    let _ = level.play_sound(host, "minecraft:block.metal.place", (p.as_dvec3() + 0.5).to_array(), SoundSource::Blocks, 1.0, 0.8);
    let _ = player.award_stat(host, mod_api::StatType::Used, STATOR, 1);
    if !player.is_creative(&*host).unwrap_or(false) {
        let _ = mod_api::LivingRef::new(player.entity()).set_hand_item(host, c.hand, stack.clone().shrink(1));
    }
    Some(InteractionResult::Success)
}

struct Rotor;

#[mod_api::horizon_part]
impl BlockPart for Rotor {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let c = &e.context;
        let wet = crate::fluids::placed_in_water(level, IVec3::new(c.pos.x, c.pos.y, c.pos.z));
        level.block_state_id(&with_prop(&crate::mech::pillar(level, e)?, "waterlogged", if wet { "true" } else { "false" })).map(Some)
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        place_stator(host, e)
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Rotor {
    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        let mut dims = DIMS.lock().unwrap_or_else(|e| e.into_inner());
        if !dims.iter().any(|d| d == host.dimension()) {
            dims.push(host.dimension().to_owned());
        }
    }

    fn pre_remove_side_effects(&self, host: &mut dyn mod_api::LevelRandomHost, e: &mut mod_api::PreRemoveSideEffectsEvent<'_>) {
        let Some(axis) = host.state_string(e.state).and_then(|s| axis_of(&State::new(&s))) else { return };
        GONE.lock().unwrap_or_else(|e| e.into_inner()).push((IVec3::new(e.pos.x, e.pos.y, e.pos.z), axis));
    }

    fn block_entity_render_bounding_box(&self, _host: &dyn ClientHost, e: &mut mod_api::BlockEntityRenderBoundingBoxEvent<'_>) {
        *e.bounds = [-1.0, -1.0, -1.0, 2.0, 2.0, 2.0];
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let Some(axis) = host.block_state_string(e.state).and_then(|s| axis_of(&State::new(&s))) else { return };
        let (now, target) = (crate::create::game_time(&*e.draw), client_speed(e.pos));
        let angle = {
            let mut all = SPINS.lock().unwrap_or_else(|e| e.into_inner());
            let all = all.get_or_insert_with(HashMap::new);
            if all.len() > 1024 {
                all.retain(|_, s| (0..200).contains(&(now - s.tick)));
            }
            let s = all.entry(e.pos).or_insert(Spin { tick: now, ..Spin::default() });
            s.step(now, target);
            s.at(e.draw.partial())
        };
        let mut around = [0.0; 3];
        around[axis] = 1.0;
        e.draw.push();
        e.draw.rotate_about(around, angle, [0.5; 3]);
        crate::api::draw::model_up(&mut *e.draw, BODY, [Direction::East, Direction::Up, Direction::South][axis]);
        e.draw.pop();
    }
}

struct Stator;

#[mod_api::horizon_part]
impl BlockPart for Stator {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let c = &e.context;
        let pos = IVec3::new(c.pos.x, c.pos.y, c.pos.z);
        let at = |p: IVec3| level.block_state(p.to_array()).and_then(|b| level.state_string(b));
        Some(beside_any(&at, pos, pos - vec_of(c.face)).and_then(|s| level.block_state_id(&s)))
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        place_stator(host, e)
    }
}

// ───────────────────────── terminals ─────────────────────────

struct Terminal {
    motor: bool,
}

#[mod_api::horizon_part]
impl BlockPart for Terminal {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        level.block_state_id(&crate::mech::pillar(level, e)?).map(Some)
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Terminal {
    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some([VALUE, ACTIVE, ROTORS, STATORS].into_iter().filter_map(|k| Some((k.into(), e.entity.nbt.get(&k.into())?.clone()))).collect())
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = crate::level_of(&*host, &dim) else { return };
        let pos = IVec3::from_array(e.pos);
        let Some(text) = state_of(&*host, level, pos) else { return };
        let state = State::new(&text);
        let Some(axis) = axis_of(&state).filter(|_| matches!(state.id(), MOTOR | GENERATOR)) else { return };
        let nbt = &mut e.entity.nbt;
        let now = level.game_time(&*host).unwrap_or(0);
        let mut next: Vec<(&str, Tag)> = Vec::new();
        let mut sync = false;

        let placed = match nbt.get(&PLACED.into()) {
            Some(Tag::Long(t)) => *t,
            _ => {
                next.push((PLACED, Tag::Long(now)));
                now
            }
        };
        let fresh = terminals(|t| t.insert((dim.clone(), pos), placed)).is_none();
        let (mut rotors, mut stators) = (num(nbt, ROTORS).unwrap_or(0), num(nbt, STATORS).unwrap_or(0));
        if fresh || (now + i64::from(pos.x + pos.y + pos.z)).rem_euclid(10) == 0 {
            let (r, s, ends) = scan(&|p| state_of(&*host, level, p), pos, axis, cfg::CRAFTS_ROTORS_MOST.get());
            // The older one stays, or the lower one of two placed at once.
            let order = |p: IVec3| (p.x, p.z, p.y);
            let loses = ends.iter().any(|q| terminals(|t| t.get(&(dim.clone(), *q)).copied()).is_some_and(|o| (o, order(*q)) < (placed, order(pos))));
            if loses {
                terminals(|t| t.remove(&(dim.clone(), pos)));
                let _ = level.destroy_block(host, e.pos, true, None, false);
                return;
            }
            if (r, s) != (rotors, stators) {
                (rotors, stators) = (r, s);
                next.extend([(ROTORS, Tag::Int(r)), (STATORS, Tag::Int(s))]);
                sync = true;
            }
        }

        let value = wanted(nbt, self.motor);
        let old = num(nbt, FE).unwrap_or(0);
        let on = super::ADDON.on();
        let full = stress(stators, cfg::CRAFTS_ROTOR_STRESS.get()) / 256.0;
        let energy = if self.motor {
            let was = matches!(nbt.get(&ACTIVE.into()), Some(Tag::Byte(1)));
            let needs = usage(stators, value);
            let (active, left) = motor_step(was, needs == 0 || !on, old, needs);
            if active != was {
                next.push((ACTIVE, Tag::Byte(active.into())));
                sync = true;
            }
            set_stress_capacity(&*host, e.pos, full);
            set_generated_speed(&*host, e.pos, if active && stators > 0 { value as f32 } else { 0.0 });
            left
        } else {
            set_stress_impact(&*host, e.pos, full * f64::from(value) / 100.0);
            let rpm = speed(&*host, e.pos);
            let all = (old + if on { made(stators, value, rpm) } else { 0 }).min(cfg::CRAFTS_GENERATOR_TERMINAL_CAPACITY.get());
            let sides = SIDES.into_iter().filter(|d| crate::kinetics::axis_sign(vec_of(*d)).0 != axis);
            share(host, level, e.pos, sides, cfg::CRAFTS_GENERATOR_TERMINAL_OUT.get(), Some(all)).unwrap_or(0)
        };
        if energy != old {
            next.push((FE, Tag::Int(energy)));
        }
        if !next.is_empty() {
            let nbt = &mut e.entity.nbt;
            for (k, v) in next {
                nbt.insert(k.into(), v);
            }
            *e.reply = mod_api::BlockEntityTickReply::Changed;
        }
        if sync {
            host.block_entity_sync(e.pos);
        }
    }
}

/// What a terminal holds, for the blocks around it.
struct Store {
    level: LevelRef,
    pos: [i32; 3],
    motor: bool,
}

impl Store {
    fn held(&self, host: &dyn ServerHost) -> i32 {
        host.block_entity(self.level, self.pos).and_then(|b| b.data(host)).and_then(|c| num(&c, FE)).unwrap_or(0)
    }

    fn room(&self) -> i32 {
        if self.motor { cfg::CRAFTS_MOTOR_TERMINAL_CAPACITY.get() } else { cfg::CRAFTS_GENERATOR_TERMINAL_CAPACITY.get() }
    }

    /// Inside a transaction, so that it can be called off.
    fn put(&self, host: &mut dyn ServerHost, n: i32) -> bool {
        let Some(be) = host.block_entity(self.level, self.pos) else { return false };
        let Some(mut nbt) = be.data(&*host) else { return false };
        nbt.insert(FE.into(), Tag::Int(n));
        be.replace_data(host, nbt) == Ok(true)
    }
}

impl EnergyHandler for Store {
    fn amount(&self, host: &mut dyn ServerHost) -> u32 {
        self.held(&*host).max(0) as u32
    }
    fn capacity(&self, _host: &mut dyn ServerHost) -> u32 {
        self.room().max(0) as u32
    }
    fn insert(&self, host: &mut dyn ServerHost, _tx: &Transaction, amount: u32) -> u32 {
        let held = self.held(&*host);
        let most = if self.motor { cfg::CRAFTS_MOTOR_TERMINAL_IN.get() } else { 0 };
        let n = (amount.min(i32::MAX as u32) as i32).min(most).min(self.room() - held).max(0);
        if n > 0 && self.put(host, held + n) { n as u32 } else { 0 }
    }
    fn extract(&self, host: &mut dyn ServerHost, _tx: &Transaction, amount: u32) -> u32 {
        let held = self.held(&*host);
        let most = if self.motor { 0 } else { cfg::CRAFTS_GENERATOR_TERMINAL_OUT.get() };
        let n = (amount.min(i32::MAX as u32) as i32).min(most).min(held).max(0);
        if n > 0 && self.put(host, held - n) { n as u32 } else { 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type World = HashMap<IVec3, String>;

    fn line(axis: usize, rotors: i32) -> World {
        let u = crate::kinetics::unit(axis);
        let mut w = World::from([(IVec3::ZERO, format!("{MOTOR}[axis={}]", AXES[axis]))]);
        for i in 1..=rotors {
            w.insert(u * i, format!("{ROTOR}[axis={},waterlogged=false]", AXES[axis]));
        }
        w
    }

    #[test]
    fn a_click_after_the_other_closes_the_ring_on_every_axis() {
        for axis in 0..3 {
            let mut w = line(axis, 1);
            let rotor = crate::kinetics::unit(axis);
            let mut seen = std::collections::HashSet::new();
            let mut from = rotor;
            for _ in 0..8 {
                let at = |p: IVec3| w.get(&p).cloned();
                let (p, s) = next_stator(&at, from, IVec3::Y, &|p| !w.contains_key(&p)).unwrap();
                assert_eq!(p[axis], rotor[axis]);
                assert!(seen.insert(p));
                assert_eq!(beside_any(&at, p, rotor).as_ref(), Some(&s));
                w.insert(p, s);
                from = p;
            }
            let at = |p: IVec3| w.get(&p).cloned();
            assert!(next_stator(&at, rotor, IVec3::Y, &|p| !w.contains_key(&p)).is_none());
            assert_eq!(scan(&at, IVec3::ZERO, axis, 16), (1, 8, vec![]));
        }
    }

    #[test]
    fn a_line_ends_at_the_next_terminal_and_at_most_sixteen_rotors_away() {
        let mut w = line(0, 3);
        w.insert(IVec3::X * 4, format!("{GENERATOR}[axis=x]"));
        assert_eq!(scan(&|p| w.get(&p).cloned(), IVec3::ZERO, 0, 16), (3, 0, vec![IVec3::X * 4]));
        assert_eq!(scan(&|p| line(0, 30).get(&p).cloned(), IVec3::ZERO, 0, 256).0, 16);
    }

    #[test]
    fn a_full_rotor_is_worth_an_electric_motor() {
        // 16384 SU and 480 FE at 256 rpm, times 0.9.
        assert_eq!([usage(8, 256), usage(8, -32), usage(1, 1), usage(0, 256), usage(8, 0)], [432, 54, 1, 0, 0]);
        assert_eq!([made(8, 100, 256.0), made(8, 50, -256.0), made(0, 100, 256.0)], [432, 216, 0]);
    }

    #[test]
    fn the_body_follows_slowly() {
        let mut s = Spin { tick: 10, ..Spin::default() };
        s.step(11, 64.0);
        assert_eq!((s.speed, s.angle), (1.0, 0.3));
        s.step(1000, 64.0);
        assert_eq!(s.speed, 64.0);
    }
}
