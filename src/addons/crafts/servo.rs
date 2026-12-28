//! Servo Motor: a bearing that runs on energy and turns to an angle set by redstone.

use super::power::{motor_use, num, rate, su};
use crate::api::bearings::{self, Turning};
use crate::api::kinetics::{KineticBlock, attach, set_generated_speed, set_stress_capacity};
use crate::api::values::{self, Amount, Limit, Modes, Number};
use crate::api::{State, vec_of};
use crate::{cfg, kinetics};
use glamx::{DVec3, IVec3};
use mod_api::{BlockEntityPart, BlockPart, BlockState, ClientHost, Compound, Hand, InteractionResult, ModEnergyBuffer, Registrar, ServerHost, Tag};
use rapier3d_f64::glamx;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

pub(crate) const SERVO: &str = "createaddition:servo_motor";
const SPEED: &str = "ScrollValue";
const MAX: &str = "MaxAngle";
const MIN: &str = "MinAngle";
const ACTIVE: &str = "servo_active";
const ANGLE: &str = "Angle";
const TARGET: &str = "TargetAngle";

/// What the block and its bearing tell each other, in degrees from the front of the servo.
#[derive(Clone, Copy, Default)]
struct Link {
    /// The angle it holds; set by the block.
    angle: f64,
    /// Place the blocks where they are.
    release: bool,
    /// Ticks since the bearing last had a structure.
    since: i8,
    /// It has one.
    holds: bool,
}

static LINKS: Mutex<Option<HashMap<(String, IVec3), Link>>> = Mutex::new(None);

fn links<R>(f: impl FnOnce(&mut HashMap<(String, IVec3), Link>) -> R) -> R {
    f(LINKS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

pub(super) fn clear() {
    links(HashMap::clear);
}

/// `ServoMotorBlock.getTop`: the side of the largest angle.
fn top(facing: IVec3, roll: i32) -> IVec3 {
    let axis = kinetics::axis_sign(facing).0;
    let first = if axis == 1 { IVec3::X } else { IVec3::Y };
    (0..roll).fold(first, |t, _| crate::mech::clockwise(t, axis))
}

fn top_of(s: &State<'_>) -> Option<(IVec3, IVec3)> {
    let f = vec_of(s.facing()?);
    Some((f, top(f, s.number("roll").unwrap_or(0))))
}

/// `withOrientation`
fn oriented(state: &str, facing: IVec3, up: IVec3) -> String {
    let roll = (0..4).find(|r| top(facing, *r) == up).unwrap_or(0);
    let state = crate::plotsrv::with_prop(state, "facing", crate::plotsrv::direction_name(facing));
    crate::plotsrv::with_prop(&state, "roll", &roll.to_string())
}

/// The state after its structure was turned by `r`.
pub(crate) fn turned(state: &str, r: impl Fn(IVec3) -> IVec3) -> Option<String> {
    let s = State::new(state);
    if s.id() != SERVO {
        return None;
    }
    let (f, up) = top_of(&s)?;
    Some(oriented(state, r(f), r(up)))
}

/// Where redstone wants it: `net` is the signal at the top minus the one below.
fn target(net: i32, max: i32, min: i32) -> f64 {
    f64::from(net.abs()) / 15.0 * f64::from(if net >= 0 { max } else { -min })
}

/// One tick towards the target.
fn step(angle: f64, target: f64, rpm: i32) -> f64 {
    let most = f64::from(rpm.abs()) * 360.0 / 1200.0;
    angle + (target - angle).clamp(-most, most)
}

/// Whether the blocks are placed now, by the mode of movement.
fn placed(mode: &str, angle: f64, max: i32, min: i32) -> bool {
    match mode {
        "place" => (angle - f64::from(max)).abs() < 0.1 || (angle + f64::from(min)).abs() < 0.1,
        "place_returned" => angle.abs() < 0.1,
        _ => false,
    }
}

fn wrap(a: f64) -> f64 {
    (a + 180.0).rem_euclid(360.0) - 180.0
}

fn wanted(c: &Compound) -> i32 {
    let most = cfg::CRAFTS_MOTOR_RANGE.get();
    num(c, SPEED).unwrap_or(32).clamp(-most, most)
}

fn limit(c: &Compound, key: &str) -> i32 {
    num(c, key).unwrap_or(90).clamp(0, 180)
}

fn float(c: &Compound, key: &str) -> f64 {
    match c.get(&key.into()) {
        Some(Tag::Float(v)) => f64::from(f32::from_bits(*v)),
        _ => 0.0,
    }
}

fn turning(t: &mut Turning<'_>) {
    let sign = t.state.facing().map_or(1, |f| vec_of(f).element_sum());
    let key = (t.dimension.to_owned(), IVec3::from_array(t.pos));
    let link = links(|m| {
        let l = m.entry(key).or_insert(Link { angle: t.angle * f64::from(sign), ..Link::default() });
        (l.holds, l.since) = (true, 0);
        *l
    });
    t.turn = wrap(link.angle * f64::from(sign) - t.angle).clamp(-90.0, 90.0);
    t.release = t.stop || link.release;
    t.at_once = true;
}

/// `ServoAngleLimit`: 0 to 180 degrees, on the top (largest) or below (smallest angle).
fn angle_box(key: &'static str, title: &'static str, format: &'static str) -> Number {
    Amount {
        key,
        side_key: None,
        title,
        row: "°",
        above: None,
        format,
        min: 0,
        max: Limit::Fixed(180),
        step: 1,
        default: 90,
        clipboard: "Settings",
        slot: |s, face, _| {
            let f = IVec3::from_array(face).as_dvec3();
            Some((face, (DVec3::splat(0.5) + f * (7.5 / 16.0) - vec_of(s.facing()?).as_dvec3() * (2.0 / 16.0)).to_array()))
        },
    }
    .into()
}

static MAX_BOX: LazyLock<Number> = LazyLock::new(|| angle_box(MAX, "Max Angle", "%s°"));
static MIN_BOX: LazyLock<Number> = LazyLock::new(|| angle_box(MIN, "Min Angle", "-%s°"));
static SPEED_BOX: LazyLock<Number> = LazyLock::new(|| {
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
        slot: |_, face, _| Some((face, (DVec3::splat(0.5) + IVec3::from_array(face).as_dvec3() * (7.5 / 16.0)).to_array())),
    }
    .into()
});

/// The number on a side; the two sides left have the mode of movement.
fn number_on(s: &State<'_>, face: [i32; 3]) -> Option<&'static Number> {
    let (facing, up) = top_of(s)?;
    let face = IVec3::from_array(face);
    if face == -facing {
        Some(&SPEED_BOX)
    } else if face == up {
        Some(&MAX_BOX)
    } else if face == -up {
        Some(&MIN_BOX)
    } else {
        None
    }
}

pub(super) fn register(r: &mut dyn Registrar) {
    KineticBlock::new(SERVO).no_shaft().stress_capacity(64.0).define();
    let ty = r.block_entity_type(SERVO).blocks(&[SERVO]).build();
    attach(r, &ty);
    if let Err(e) = r.block_entity_part(&ty, Servo) {
        eprintln!("physblock: servo motor not registered: {e:?}");
    }
    let key = r.block_key(SERVO);
    r.block_energy(&key, ModEnergyBuffer { capacity: cfg::CRAFTS_MOTOR_CAPACITY.get(), max_insert: cfg::CRAFTS_MOTOR_IN.get(), max_extract: 0, insert_faces: [true; 6], extract_faces: [false; 6] });
    bearings::register(SERVO, 0, turning);
    bearings::by_hand(SERVO);
    Modes::icons("mode", "contraptions.movement_mode")
        .mode("place", "contraptions.movement_mode.rotate_place", [6, 1])
        .mode("place_returned", "contraptions.movement_mode.rotate_place_returned", [7, 1])
        .mode("never_place", "contraptions.movement_mode.rotate_never_place", [8, 1])
        .register(SERVO);
    values::on_sides(SERVO, number_on);
    crate::api::goggles::after(SERVO, |host, t, tip| rate(host, tip, "consumption", motor_use(t.data(host).map_or(32, |c| wanted(&c)))));
    crate::api::wrench::on_use(SERVO, |host, u| {
        let Some((f, up)) = top_of(&u.state) else { return false };
        let axis = kinetics::axis_sign(vec_of(u.face)).0;
        let cw = |d| crate::mech::clockwise(d, axis);
        let new = oriented(u.state.as_str(), cw(f), cw(up));
        let pos = IVec3::from_array(u.pos);
        let Some(id) = host.block_state_id(&new) else { return false };
        let _ = u.level.set_block(host, u.pos, id, mod_api::BlockUpdateFlags::CLIENTS | mod_api::BlockUpdateFlags::NEIGHBORS);
        if let Some(dim) = u.level.dimension().id(&*host).map(|d| d.as_str().to_owned()) {
            crate::create::play_at_pub(host, &dim, "create:wrench_rotate", pos.as_dvec3() + 0.5, 1.0, 1.0);
        }
        true
    });
}

struct Servo;

#[mod_api::horizon_part]
impl BlockPart for Servo {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        crate::api::kinetics::directional_placement(level, e).map(Some)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let c = e.click;
        if c.hand != Hand::Main || c.stack.is_some_and(|s| s.count() > 0) {
            return None;
        }
        let level = crate::level_of(&*host, c.dimension.key().id())?;
        if kinetics::block_of(&crate::transport::state_at(&*host, level, IVec3::from_array(c.pos))) != SERVO {
            return None;
        }
        let player = host.player(c.player)?;
        if player.may_build(&*host) != Some(true) || player.entity().is_shift_key_down(&*host) == Some(true) {
            return None;
        }
        let who = player.uuid();
        bearings::toggle(&*host, c.pos, who);
        Some(InteractionResult::Success)
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Servo {
    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some([SPEED, MAX, MIN, ACTIVE].into_iter().filter_map(|k| Some((k.into(), e.entity.nbt.get(&k.into())?.clone()))).collect())
    }

    fn block_entity_ticks(&self, _host: &dyn mod_api::Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        let dim = host.dimension().to_owned();
        let Some(level) = crate::level_of(&*host, &dim) else { return };
        let Some(text) = level.block_state(&*host, e.pos).and_then(|b| host.block_state_string(b)) else { return };
        let state = State::new(&text);
        if state.id() != SERVO {
            return;
        }
        let Some((facing, up)) = top_of(&state) else { return };
        let on = level.has_neighbor_signal(&*host, e.pos);
        if on != state.is("powered")
            && let Some(s) = host.block_state_id(&crate::plotsrv::with_prop(&text, "powered", if on { "true" } else { "false" }))
        {
            let _ = level.set_block(host, e.pos, s, mod_api::BlockUpdateFlags::CLIENTS);
        }
        let pos = IVec3::from_array(e.pos);
        let nbt = &mut e.entity.nbt;
        let (rpm, max, min) = (wanted(nbt), limit(nbt, MAX), limit(nbt, MIN));
        let (mut angle, mut goal) = (float(nbt, ANGLE), float(nbt, TARGET));
        let mut last = num(nbt, "LastNet");
        let key = (dim, pos);
        let was_held = matches!(nbt.get(&"Running".into()), Some(Tag::Byte(1)));
        // The bearing enters itself each tick; one tick may pass between the two, and more in a world that was just opened.
        let holds = links(|m| {
            if was_held {
                m.entry(key.clone()).or_insert(Link { angle, holds: true, since: -60, release: false });
            }
            m.get_mut(&key).is_some_and(|l| {
                l.since = l.since.saturating_add(1);
                l.holds &= l.since < 3;
                l.holds
            })
        });
        if holds && !was_held {
            angle = 0.0;
            last = None;
        }
        // `tick`: what it needs, and whether it runs.
        let was = matches!(nbt.get(&ACTIVE.into()), Some(Tag::Byte(1)));
        let (needs, energy) = (motor_use(rpm), num(nbt, "energy").unwrap_or(0));
        let (mut active, left) = if !holds {
            (energy >= needs, energy)
        } else if !was {
            (energy >= needs, energy)
        } else {
            let moves = (goal - angle).abs() > 0.001 && rpm != 0;
            let cost = if moves { needs } else { needs / 10 };
            (energy >= cost, (energy - cost).max(0))
        };
        active &= super::ADDON.on();
        let mut release = false;
        if active {
            let signal = |v: IVec3| level.signal(&*host, (pos + v).to_array(), side_of(v)).unwrap_or(0);
            let net = signal(up) - signal(-up);
            if last != Some(net) {
                last = Some(net);
                goal = target(net, max, min);
                if net != 0 && !holds {
                    bearings::assemble(&*host, e.pos);
                }
            }
            if holds {
                angle = step(angle, goal, rpm);
                release = placed(state.get("mode").unwrap_or("place"), angle, max, min);
            }
        }
        links(|m| {
            if let Some(l) = m.get_mut(&key) {
                (l.angle, l.release) = (angle, release);
            }
            if !holds {
                m.remove(&key);
            }
        });
        let next: [(&str, Tag); 6] = [
            ("energy", Tag::Int(left)),
            (ANGLE, Tag::Float((angle as f32).to_bits())),
            (TARGET, Tag::Float((goal as f32).to_bits())),
            ("Running", Tag::Byte(holds.into())),
            (ACTIVE, Tag::Byte(active.into())),
            ("LastNet", Tag::Int(last.unwrap_or(i32::MIN))),
        ];
        for (k, v) in next {
            if nbt.get(&k.into()) != Some(&v) {
                nbt.insert(k.into(), v);
                *e.reply = mod_api::BlockEntityTickReply::Changed;
            }
        }
        if active != was {
            host.block_entity_sync(e.pos);
        }
        set_stress_capacity(&*host, e.pos, su());
        set_generated_speed(&*host, e.pos, if active { (rpm * facing.element_sum()) as f32 } else { 0.0 });
    }

    /// `ServoMotorRenderer`: the plate turns with the structure.
    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let Some(f) = host.block_state_string(e.state).and_then(|s| State::new(&s).facing()) else { return };
        let (axis, dir) = kinetics::axis_sign(vec_of(f));
        let mut around = [0.0; 3];
        around[axis] = 1.0;
        e.draw.push();
        e.draw.rotate_about(around, kinetics::bearing_angle(0, IVec3::from_array(e.pos), axis, dir), [0.5; 3]);
        crate::api::draw::model_up(&mut *e.draw, kinetics::BEARING_TOP, f);
        e.draw.pop();
    }
}

fn side_of(v: IVec3) -> mod_api::Direction {
    super::power::SIDES.into_iter().find(|d| vec_of(*d) == v).unwrap_or(mod_api::Direction::Up)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redstone_sets_the_angle() {
        assert_eq!([0, 15, -15].map(|n| target(n, 90, 45)), [0.0, 90.0, -45.0]);
        assert_eq!((step(0.0, 90.0, -32), step(85.0, 90.0, 32), step(10.0, -90.0, 0)), (9.6, 90.0, 10.0));
    }

    #[test]
    fn blocks_are_placed_as_the_mode_says() {
        assert!(placed("place", 90.0, 90, 45) && placed("place", -45.0, 90, 45) && !placed("place", 0.0, 90, 45));
        assert!(placed("place_returned", 0.05, 90, 90) && !placed("never_place", 90.0, 90, 90));
    }

    #[test]
    fn a_turn_keeps_the_sides() {
        for f in ["up", "down", "north", "south", "west", "east"] {
            for roll in 0..4 {
                let s = format!("{SERVO}[facing={f},mode=place,powered=false,roll={roll}]");
                assert_eq!(turned(&s, |v| v), Some(s.clone()));
                let (facing, up) = top_of(&State::new(&s)).unwrap();
                assert_eq!(facing.dot(up), 0);
                assert!(number_on(&State::new(&s), facing.to_array()).is_none());
            }
        }
        assert_eq!(turned(&format!("{SERVO}[facing=up,roll=0]"), |v| IVec3::new(v.z, v.y, -v.x)).as_deref(), Some("createaddition:servo_motor[facing=up,roll=3]"));
        assert_eq!(top(IVec3::Y, 1), IVec3::Z);
    }
}
