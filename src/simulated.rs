//! Create Simulated's redstone blocks (the code is MIT, see THIRD_PARTY_NOTICES.md; models, textures and
//! names are read from its jar): the accumulator, the inductor, the magnet, the velocity, altitude,
//! gimbal and optical sensors, the directional and the modulating linked receiver.
//!
//! What a block gives is worked out in its block entity's tick and kept in [`SIGNALS`], because the
//! game asks for it (`block_signal`) without the block entity. What needs a body's pose or a ray is
//! gathered once a tick, before the physics step ([`probe`]), and read a tick later.

use super::*;
use crate::api::bodies::{self, Bodies};
use crate::api::State;
use mod_api::{
    BlockEntityPart, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockEntityUpdateTagEvent, BlockPart,
    ClientHost, Compound, Direction, InteractionResult, NeighbourUpdate, Tag,
};
use rapier3d_f64::glamx::{DMat3, DQuat};
use std::sync::OnceLock;

pub(crate) mod awards;
mod block_states;
pub(crate) mod bouncy;
pub(crate) mod diagram;
pub(crate) mod diagram_draw;
mod diagram_ui;
mod diodes;
mod gimbal;
mod handles;
mod magnet;
mod nav;
pub(crate) mod nameplate;
pub(crate) mod names;
mod optical;
pub(crate) mod plunger;
pub(crate) mod staff;
pub(crate) mod endsea;
pub(crate) mod presets;
mod pointer;
mod receivers;
pub(crate) mod sensors;
mod throttle;
pub(crate) mod typewriter;
pub(crate) mod typewriter_ui;
pub(crate) mod ui;

pub(crate) const ACCUMULATOR: &str = "simulated:redstone_accumulator";
pub(crate) const INDUCTOR: &str = "simulated:redstone_inductor";
pub(crate) const MAGNET: &str = "simulated:redstone_magnet";
pub(crate) const VELOCITY: &str = "simulated:velocity_sensor";
pub(crate) const ALTITUDE: &str = "simulated:altitude_sensor";
pub(crate) const GIMBAL: &str = "simulated:gimbal_sensor";
pub(crate) const OPTICAL: &str = "simulated:optical_sensor";
pub(crate) const DIRECTIONAL: &str = "simulated:directional_linked_receiver";
pub(crate) const THROTTLE: &str = "simulated:throttle_lever";
pub(crate) const POINTER: &str = "simulated:laser_pointer";
pub(crate) const SENSOR: &str = "simulated:laser_sensor";
pub(crate) const TYPEWRITER: &str = typewriter::ID;
pub(crate) const TABLE: &str = "simulated:navigation_table";
pub(crate) const MODULATING: &str = "simulated:modulating_linked_receiver";

/// `DiodeBlock`s: they need a rigid top below them.
pub(crate) fn is_diode(block: &str) -> bool {
    matches!(block, ACCUMULATOR | INDUCTOR)
}

pub(super) const SIDES: [Direction; 6] = [Direction::Down, Direction::Up, Direction::North, Direction::South, Direction::West, Direction::East];

pub(super) fn vec(d: Direction) -> IVec3 {
    crate::api::vec_of(d)
}

pub(super) fn axis_of(d: Direction) -> usize {
    match d {
        Direction::West | Direction::East => 0,
        Direction::Down | Direction::Up => 1,
        _ => 2,
    }
}

/// `Direction.toYRot`.
pub(super) fn y_rot(d: Direction) -> f32 {
    match d {
        Direction::West => 90.0,
        Direction::North => 180.0,
        Direction::East => 270.0,
        _ => 0.0,
    }
}

/// Catnip's `AngleHelper.horizontalAngle`: `toYRot`, west and east turned the other way.
pub(super) fn horizontal_angle(d: Direction) -> f32 {
    match d {
        Direction::Up | Direction::Down => 0.0,
        Direction::West | Direction::East => y_rot(d) + 180.0,
        _ => y_rot(d),
    }
}

pub(super) fn state_at(host: &dyn Host, level: LevelRef, p: IVec3) -> Option<String> {
    level.block_state(host, p.to_array()).and_then(|b| host.block_state_string(b))
}

pub(super) fn set_state(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, s: &str, flags: BlockUpdateFlags) -> bool {
    let Some(id) = host.block_state_id(s) else { return false };
    level.set_block(host, pos.to_array(), id, flags).unwrap_or(false)
}

/// `Level.updateNeighborsAt` for each of `cells`.
pub(super) fn update(host: &mut dyn ServerHost, level: LevelRef, state: &str, cells: &[IVec3]) {
    let Some(id) = host.block_state_id(state) else { return };
    for p in cells {
        let _ = level.update_neighbors(host, p.to_array(), id, NeighbourUpdate::Neighbours);
    }
}

pub(super) fn int(data: &Compound, key: &str, default: i32) -> i32 {
    match data.get(&key.into()) {
        Some(Tag::Int(v)) => *v,
        _ => default,
    }
}

pub(super) fn float(data: &Compound, key: &str, default: f32) -> f32 {
    match data.get(&key.into()) {
        Some(Tag::Float(v)) => f32::from_bits(*v),
        Some(Tag::Double(v)) => f64::from_bits(*v) as f32,
        _ => default,
    }
}

/// `VALUE` of the blocks with a scroll box (`ScrollValueBehaviour`).
pub(super) const VALUE: &str = "ScrollValue";

/// `SimColors.redstone`.
pub(super) fn redstone_color(share: f32) -> u32 {
    let mix = |a: f32, b: f32| (a + (b - a) * share.clamp(0.0, 1.0)) as u32 & 255;
    0xFF00_0000 | mix(86.0, 205.0) << 16 | mix(1.0, 0.0) << 8 | mix(1.0, 0.0)
}

// ───────────────────────── signals ─────────────────────────

type Cell = (String, IVec3);

/// The strength of each block, by the side asked where they differ (the gimbal sensor).
static SIGNALS: LazyLock<Mutex<HashMap<Cell, [i32; 6]>>> = LazyLock::new(Default::default);

fn signals<R>(f: impl FnOnce(&mut HashMap<Cell, [i32; 6]>) -> R) -> R {
    f(&mut SIGNALS.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Remember the strengths; true if they are not the ones known before.
pub(super) fn give(dim: &str, pos: IVec3, power: [i32; 6]) -> bool {
    signals(|m| m.insert((dim.to_owned(), pos), power)) != Some(power)
}

/// `getSignal` and `getDirectSignal`; `face` is the side of the block that is asked.
fn signal(s: &State<'_>, face: Direction, direct: bool, power: &[i32; 6]) -> i32 {
    let own = power[face as usize % 6];
    let facing = s.facing().unwrap_or(Direction::North);
    match s.id() {
        ACCUMULATOR | INDUCTOR if face == crate::api::opposite(facing) => if s.is("inverted") { 15 - own } else { own },
        VELOCITY => {
            let axis = sensors::sensor_axis(s);
            let out = match s.get("powered") {
                Some("1") => -kinetics::unit(axis),
                Some("2") => kinetics::unit(axis),
                _ => return 0,
            };
            if vec(face) != out || direct && !sensors::velocity_direct(s) { 0 } else { own }
        }
        ALTITUDE if !direct || face == Direction::Down => own,
        GIMBAL if !direct => own,
        THROTTLE if !direct || face == crate::api::opposite(throttle::connected(s)) => own,
        SENSOR if !direct => own,
        TABLE if axis_of(face) != axis_of(facing) && (!direct || face == Direction::Up) => own,
        OPTICAL if !direct && s.is("powered") && face != facing => own,
        _ => 0,
    }
}

// ───────────────────────── bodies ─────────────────────────

/// What a block wants to know about where it is.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Want {
    Pose,
    /// A ray from the middle of this side, so long, stopped by fluids or not.
    Ray(IVec3, f64, bool),
    /// The same for a beam that whatever lives stops too.
    Beam(IVec3, f64),
}

/// The answer, a tick old.
#[derive(Clone, Copy, Default)]
pub(super) struct Got {
    pub body: Option<u64>,
    /// The middle of the block in the world.
    pub at: DVec3,
    pub velocity: DVec3,
    /// The block's axes in the world.
    pub axes: DMat3,
    pub pressure: f64,
    pub hit: Option<crate::api::rays::Hit>,
    /// How far the middle of the first entity in the beam is.
    pub entity: Option<f64>,
}

/// `ProjectileUtil.getEntityHitResult` without the `laser_entity_blacklist`, to the middle of its box.
fn entity(host: &dyn Host, level: LevelRef, from: DVec3, to: DVec3) -> Option<f64> {
    let hits = level.ray_trace_entities(host, from.to_array(), to.to_array(), 0.1, None)?;
    hits.into_iter().find(|h| {
        let id = h.entity.kind(host).map(|k| k.id(host).to_string()).unwrap_or_default();
        !matches!(id.as_str(), "simulated:honey_glue" | "create:super_glue" | "create:contraption" | "create:stationary_contraption" | "create:gantry_contraption" | "create:carriage_contraption")
    }).map(|h| h.distance)
}

struct Probe {
    want: Want,
    /// Body ticks since it was last asked for.
    idle: u32,
    got: Option<Got>,
}

static PROBES: LazyLock<Mutex<HashMap<Cell, Probe>>> = LazyLock::new(Default::default);

fn probes<R>(f: impl FnOnce(&mut HashMap<Cell, Probe>) -> R) -> R {
    f(&mut PROBES.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(super) fn probe(dim: &str, pos: IVec3, want: Want) -> Option<Got> {
    probes(|m| {
        let p = m.entry((dim.to_owned(), pos)).or_insert(Probe { want, idle: 0, got: None });
        p.want = want;
        p.idle = 0;
        p.got
    })
}

/// The last answer, for a display link.
pub(super) fn known(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<Got> {
    let dim = level.dimension().id(host)?.as_str().to_owned();
    probes(|m| m.get(&(dim, IVec3::from_array(pos))).and_then(|p| p.got))
}

fn bodies_tick(host: &mut dyn ServerHost, b: &mut Bodies<'_>) {
    let asked: Vec<(IVec3, Want)> = probes(|m| {
        m.retain(|(d, _), p| d != b.dimension || {
            p.idle += 1;
            p.idle < 40
        });
        m.iter().filter(|((d, _), _)| d == b.dimension).map(|((_, p), q)| (*p, q.want)).collect()
    });
    for (pos, want) in asked {
        let got = look(&*host, b, pos, want);
        probes(|m| if let Some(p) = m.get_mut(&(b.dimension.to_owned(), pos)) {
            p.got = Some(got);
        });
    }
    magnet::bodies_tick(b);
    handles::bodies_tick(host, b);
}

fn look(host: &dyn Host, b: &Bodies<'_>, pos: IVec3, want: Want) -> Got {
    let center = pos.as_dvec3() + 0.5;
    let body = b.at(pos.to_array());
    let world = |p: DVec3| body.and_then(|id| b.to_world(id, p.to_array())).map_or(p, DVec3::from_array);
    let at = world(center);
    let axes = DMat3::from_cols(world(center + DVec3::X) - at, world(center + DVec3::Y) - at, world(center + DVec3::Z) - at);
    let mut entity = None;
    let hit = match want {
        Want::Ray(dir, length, fluids) => {
            let from = at + axes * (dir.as_dvec3() * 0.5001);
            b.ray(host, from.to_array(), (from + axes * (dir.as_dvec3() * length)).to_array(), fluids)
        }
        Want::Beam(dir, length) => {
            let from = at + axes * (dir.as_dvec3() * 0.5001);
            let to = from + axes * (dir.as_dvec3() * length);
            entity = self::entity(host, b.level, from, to);
            b.ray(host, from.to_array(), to.to_array(), false)
        }
        Want::Pose => None,
    };
    let velocity = body.map_or(DVec3::ZERO, |id| DVec3::from_array(b.velocity(id, at.to_array())));
    Got { body, at, velocity, axes, pressure: b.air_pressure(at.y), hit, entity }
}

// ───────────────────────── client ─────────────────────────

/// A value that eases towards its target (`LerpedFloat.chase(…, EXP)`).
#[derive(Clone, Copy)]
struct Ease {
    old: f32,
    now: f32,
    target: f32,
    speed: f32,
    seen: u64,
}

#[derive(Default)]
pub(super) struct Client {
    pub ticks: u64,
    eased: HashMap<(IVec3, u8), Ease>,
    pub fans: HashMap<IVec3, sensors::Fan>,
    pub altitudes: HashMap<IVec3, sensors::Dial>,
    pub gimbals: HashMap<IVec3, gimbal::Swing>,
    pub magnets: HashMap<IVec3, magnet::Seen>,
    pub lasers: HashMap<IVec3, optical::Laser>,
    pub emitters: Vec<magnet::Emitter>,
    pub levers: HashMap<IVec3, throttle::Lever>,
    /// Dust let out this tick, and blocks that let some out now and then.
    pub dust: Vec<(DVec3, f32)>,
    pub glows: HashMap<IVec3, ((DVec3, f32), u64)>,
    /// Entities holding a handle.
    pub holders: HashMap<i32, u64>,
}

static CLIENT: LazyLock<Mutex<Client>> = LazyLock::new(Default::default);

pub(super) fn client<R>(f: impl FnOnce(&mut Client) -> R) -> R {
    f(&mut CLIENT.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Ticks a drawn block is remembered after it was last drawn.
pub(super) const KEPT: u64 = 40;

/// The eased value `slot` of the block at `pos` for this frame.
pub(super) fn ease(pos: IVec3, slot: u8, target: f32, speed: f32, partial: f32) -> f32 {
    client(|c| {
        let seen = c.ticks;
        let e = c.eased.entry((pos, slot)).or_insert(Ease { old: target, now: target, target, speed, seen });
        (e.target, e.seen) = (target, seen);
        e.old + (e.now - e.old) * partial
    })
}

/// The same for an angle in degrees, the short way round.
pub(super) fn ease_angle(pos: IVec3, slot: u8, target: f32, speed: f32, partial: f32) -> f32 {
    let now = client(|c| c.eased.get(&(pos, slot)).map_or(target, |e| e.now));
    ease(pos, slot, now + (target - now + 180.0).rem_euclid(360.0) - 180.0, speed, partial)
}

/// Where the block's middle is seen, and how its body is turned.
pub(super) fn seen_pose(pos: IVec3) -> (DVec3, DMat3) {
    let c = pos.as_dvec3() + 0.5;
    let at = |p: DVec3| DVec3::from_array(bodies::shown(p.to_array()));
    let o = at(c);
    (o, DMat3::from_cols(at(c + DVec3::X) - o, at(c + DVec3::Y) - o, at(c + DVec3::Z) - o))
}

pub(crate) fn client_tick(host: &mut dyn ClientHost) {
    client(|c| {
        c.ticks += 1;
        let now = c.ticks;
        c.eased.retain(|_, e| now <= e.seen + KEPT);
        for e in c.eased.values_mut() {
            e.old = e.now;
            e.now += (e.target - e.now) * e.speed;
        }
    });
    sensors::client_tick();
    gimbal::client_tick(host);
    magnet::client_tick(host);
    optical::client_tick(host);
    throttle::dust(host);
    handles::client_tick(host);
    typewriter::client_tick(host);
    ui::tick(host);
    diagram::client_tick(host);
    plunger::client_tick(host);
    staff::client_tick(host);
    endsea::client_tick();
    crate::hotair::tick();
    crate::gusts::tick();
}

pub(crate) fn client_clear() {
    client(|c| *c = Client::default());
    ui::clear();
    throttle::clear();
    handles::clear();
    typewriter::clear();
    diagram::clear();
    plunger::clear();
    staff::clear();
}

pub(crate) fn clear_server() {
    signals(HashMap::clear);
    probes(HashMap::clear);
    magnet::clear_server();
    pointer::clear_server();
    nav::clear_server();
    receivers::clear_server();
    handles::clear_server();
    typewriter::clear_server();
    diagram::clear_server();
    plunger::clear_server();
    bouncy::clear();
    names::clear_server();
    staff::clear_server();
    presets::clear_server();
    endsea::clear_server();
}

/// `submit_custom_geometry`: the beams of the optical sensors.
pub(crate) fn draw_world(host: &dyn ClientHost, draw: &mut dyn mod_api::WorldDrawContext, partial: f32) {
    optical::draw_world(draw, partial);
    plunger::draw_world(host, draw, partial);
    staff::draw_world(host, draw, partial);
    endsea::draw_world(host, draw, partial);
}

/// `Quaternion` of `Direction.getRotation` as turns about the middle of the block: a model made facing
/// up, turned to `d`.
pub(super) fn face(draw: &mut dyn mod_api::BlockEntityDrawContext, d: Direction) {
    let z = match d {
        Direction::Up => return,
        Direction::Down => return turn(draw, DVec3::X, 180.0),
        Direction::North => 180.0,
        Direction::South => 0.0,
        Direction::West => 90.0,
        Direction::East => -90.0,
    };
    turn(draw, DVec3::X, 90.0);
    turn(draw, DVec3::Z, z);
}

/// Turn what is drawn next about the middle of the block.
pub(super) fn turn(draw: &mut dyn mod_api::BlockEntityDrawContext, axis: DVec3, degrees: f32) {
    draw.rotate_about(axis.as_vec3().to_array(), degrees, [0.5; 3]);
}

// ───────────────────────── placing ─────────────────────────

/// `Direction.orderedByNearest(player)[0]`.
fn nearest_look(yaw: f32, pitch: f32) -> Direction {
    let (sp, cp) = pitch.to_radians().sin_cos();
    let (sy, cy) = (-yaw).to_radians().sin_cos();
    let x = if sy > 0.0 { Direction::East } else { Direction::West };
    let y = if sp < 0.0 { Direction::Up } else { Direction::Down };
    let z = if cy > 0.0 { Direction::South } else { Direction::North };
    let (ax, ay, az) = (sy.abs(), sp.abs(), cy.abs());
    if ax > az {
        if ay > ax * cp { y } else { x }
    } else if ay > az * cp {
        y
    } else {
        z
    }
}

/// `Direction.fromYRot`.
fn horizontal_look(yaw: f32) -> Direction {
    let q = ((yaw as f64 / 90.0 + 0.5).floor() as i64).rem_euclid(4);
    [Direction::South, Direction::West, Direction::North, Direction::East][q as usize]
}

pub(super) fn name(d: Direction) -> &'static str {
    match d {
        Direction::Down => "down",
        Direction::Up => "up",
        Direction::North => "north",
        Direction::South => "south",
        Direction::West => "west",
        Direction::East => "east",
    }
}

/// `getStateForPlacement` of each block.
fn placed(block: &str, c: &mod_api::PlacementContext) -> String {
    let opposite = crate::api::opposite;
    let (flat, near) = (horizontal_look(c.yaw), nearest_look(c.yaw, c.pitch));
    match block {
        MAGNET => format!("{block}[facing={},powered=false]", name(if c.sneaking { near } else { opposite(near) })),
        VELOCITY => {
            // `AbstractDirectionalAxisBlock`.
            let along = axis_of(if axis_of(c.face) == 1 { flat } else { c.face }) == 2;
            format!("{block}[axis_along_first={},facing={},powered=0]", c.sneaking != along, name(c.face))
        }
        ALTITUDE => {
            let (face, facing) = match c.face {
                Direction::Up => ("floor", opposite(flat)),
                Direction::Down => ("ceiling", opposite(flat)),
                side => ("wall", side),
            };
            format!("{block}[dial=linear,face={face},facing={}]", name(facing))
        }
        GIMBAL => format!("{block}[axis={}]", if axis_of(flat) == 0 { "z" } else { "x" }),
        TYPEWRITER => format!("{block}[facing={},powered=false]", name(if c.sneaking { flat } else { opposite(flat) })),
        TABLE => format!("{block}[facing={}]", name(c.face)),
        POINTER => format!("{block}[facing={},inverted=false,powered=false]", name(if c.sneaking { near } else { opposite(near) })),
        SENSOR => {
            // Up and down it keeps the way the player looks, not the opposite.
            let look = if c.sneaking { near } else { opposite(near) };
            let (target, facing) = match look {
                Direction::Up => ("ceiling", flat),
                Direction::Down => ("floor", flat),
                side => ("wall", side),
            };
            format!("{block}[facing={},powered=false,target={target}]", name(facing))
        }
        OPTICAL => {
            let look = if c.sneaking { near } else { opposite(near) };
            let (target, facing) = match look {
                Direction::Up => ("ceiling", opposite(flat)),
                Direction::Down => ("floor", opposite(flat)),
                side => ("wall", side),
            };
            format!("{block}[facing={},powered=false,target={target}]", name(facing))
        }
        THROTTLE => {
            // `FaceAttachedHorizontalDirectionalBlock`: here by the clicked side alone.
            let (face, facing) = match c.face {
                Direction::Up => ("floor", flat),
                Direction::Down => ("ceiling", flat),
                side => ("wall", side),
            };
            format!("{block}[face={face},facing={},inverted=false]", name(facing))
        }
        b if handles::is_handle(b) => {
            let along = axis_of(if axis_of(c.face) == 1 { flat } else { c.face }) == 2;
            format!("{block}[axis_along_first={},facing={}]", c.sneaking != along, name(c.face))
        }
        b if nameplate::is_plate(b) => format!("{block}[facing={},position=single]", name(if axis_of(c.face) == 1 { opposite(flat) } else { c.face })),
        _ => format!("{block}[facing={},inverted=false]", name(opposite(flat))),
    }
}

// ───────────────────────── the blocks ─────────────────────────

/// One of the blocks here that is not a linked receiver.
#[derive(Clone, Copy)]
struct Part(&'static str);

impl Part {
    fn state(self, level: &dyn mod_api::LevelHost, state: mod_api::BlockState) -> Option<String> {
        level.state_string(state).filter(|s| kinetics::block_of(s) == self.0)
    }

    fn click(self, host: &mut dyn ServerHost, click: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
        let player = host.player(click.player)?;
        let level = player.entity().level(&*host)?;
        let pos = IVec3::from_array(click.pos);
        let s = state_at(&*host, level, pos)?;
        let held = click.stack.map(|i| i.item().id(&*host).as_str().to_owned()).unwrap_or_default();
        let sneaking = player.entity().is_shift_key_down(&*host).unwrap_or(false);
        let done = match self.0 {
            ACCUMULATOR | INDUCTOR => diodes::takes(self.0, &held, sneaking) && player.may_build(&*host).unwrap_or(true) && diodes::toggle(host, level, pos, &s),
            ALTITUDE => held != "create:wrench",
            OPTICAL => optical::dye(host, level, pos, &held),
            POINTER => pointer::click(host, level, pos, click.stack),
            TABLE => nav::click(host, level, pos, click),
            TYPEWRITER => typewriter::click(host, level, pos, &held, sneaking, click),
            b if nameplate::is_plate(b) => !sneaking && nameplate::click(host, level, pos, &s, &held, click),
            _ => false,
        };
        done.then_some(InteractionResult::Success)
    }
}

#[mod_api::horizon_part]
impl BlockPart for Part {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        self.state(level, e.state)?;
        level.block_state_id(&placed(self.0, e.context)).map(Some)
    }

    /// The accumulator and the inductor have a repeater's properties.
    fn piston_push_reaction(&self, _e: &mut mod_api::PistonPushReactionEvent) -> Option<mod_api::PushReaction> {
        (is_diode(self.0) || self.0 == THROTTLE).then_some(mod_api::PushReaction::Popped)
    }

    fn is_signal_source(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::IsSignalSourceEvent) {
        if let Some(s) = self.state(level, e.state) {
            e.source = match self.0 {
                b if silent(b) => return,
                OPTICAL => State::new(&s).is("powered"),
                _ => true,
            };
        }
    }

    fn block_signal(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::BlockSignalEvent) {
        let Some(s) = self.state(level, e.state).filter(|_| !silent(self.0)) else { return };
        let key = (e.dimension.key().id().to_owned(), IVec3::new(e.pos.x, e.pos.y, e.pos.z));
        let power = signals(|m| m.get(&key).copied()).unwrap_or_default();
        e.signal = signal(&State::new(&s), e.face, e.direct, &power);
    }

    fn should_redstone_wire_connect_to(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::ShouldRedstoneWireConnectToEvent) {
        let Some(s) = self.state(level, e.state) else { return };
        let s = State::new(&s);
        let facing = s.facing().unwrap_or(Direction::North);
        e.connected = match (self.0, e.direction) {
            // `commonConnectRedstone` of the optical sensor also takes "no side".
            (OPTICAL, d) => d != Some(crate::api::opposite(facing)),
            (SENSOR, Some(d)) => d != crate::api::opposite(facing),
            (TABLE, Some(d)) => axis_of(d) != axis_of(facing),
            (b, _) if silent(b) => return,
            (_, None) => false,
            (INDUCTOR, Some(d)) => axis_of(d) == axis_of(facing),
            (VELOCITY, Some(d)) => axis_of(d) == sensors::sensor_axis(&s),
            _ => true,
        };
    }

    fn has_analog_output(&self, _level: &dyn mod_api::LevelHost, e: &mut mod_api::HasAnalogOutputEvent) {
        if handles::is_handle(self.0) || self.0 == TYPEWRITER {
            e.output = true;
        }
    }

    fn analog_output(&self, _level: &dyn mod_api::LevelHost, e: &mut mod_api::AnalogOutputEvent) {
        if handles::is_handle(self.0) {
            e.output = handles::output(e.dimension.key().id(), IVec3::new(e.pos.x, e.pos.y, e.pos.z));
        } else if self.0 == TYPEWRITER {
            e.output = typewriter::output(e.dimension.key().id(), IVec3::new(e.pos.x, e.pos.y, e.pos.z));
        }
    }

    fn on_destroyed_by_player(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnDestroyedByPlayerEvent<'_>) -> Option<bool> {
        if matches!(self.0, OPTICAL | SENSOR) {
            let level = host.player(e.player)?.entity().level(&*host)?;
            let data = host.block_entity(level, e.pos)?.data(&*host)?;
            crate::api::filters::drop(host, level, e.pos, &data);
        }
        if self.0 == TYPEWRITER {
            let player = host.player(e.player)?;
            let level = player.entity().level(&*host)?;
            typewriter::broken(host, level, e.pos, player);
        }
        None
    }

    fn clone_item_stack(&self, host: &dyn Host, e: &mut mod_api::CloneItemStackEvent<'_>) -> Option<mod_api::ItemStack> {
        if self.0 != TYPEWRITER {
            return None;
        }
        let at = [e.pos.x, e.pos.y, e.pos.z];
        let level = level_of(host, e.dimension.key().id())?;
        typewriter::clone(host, &host.block_entity(level, at)?.data(host)?)
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        self.click(host, e.click)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        self.click(host, e.click)
    }
}

/// A block entity's tick on the server.
pub(super) struct Ticked<'a> {
    pub host: &'a mut dyn ServerHost,
    pub level: LevelRef,
    pub dim: &'a str,
    pub pos: IVec3,
    pub state: &'a str,
    pub data: &'a mut Compound,
    /// Something in `data` changed: save it.
    pub changed: bool,
    /// And the client needs it.
    pub sync: bool,
}

impl Ticked<'_> {
    pub fn put(&mut self, key: &str, value: Tag, sync: bool) {
        if self.data.get(&key.into()) != Some(&value) {
            self.data.insert(key.into(), value);
            self.changed = true;
            self.sync |= sync;
        }
    }

    /// `getSignal` of the block next to this one.
    pub fn signal(&self, side: Direction) -> i32 {
        self.level.signal(&*self.host, (self.pos + vec(side)).to_array(), side).unwrap_or(0)
    }

    pub fn update(&mut self, state: &str, cells: &[IVec3]) {
        update(self.host, self.level, state, cells);
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Part {
    fn block_entity_ticks(&self, _host: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = level_of(&*host, &dim) else { return };
        let pos = IVec3::from_array(e.pos);
        let Some(s) = state_at(&*host, level, pos).filter(|s| kinetics::block_of(s) == self.0) else { return };
        let mut t = Ticked { host, level, dim: &dim, pos, state: &s, data: &mut e.entity.nbt, changed: false, sync: false };
        match self.0 {
            ACCUMULATOR => diodes::accumulate(&mut t),
            INDUCTOR => diodes::induce(&mut t),
            MAGNET => magnet::tick(&mut t),
            VELOCITY => sensors::velocity(&mut t),
            ALTITUDE => sensors::altitude(&mut t),
            GIMBAL => gimbal::tick(&mut t),
            THROTTLE => throttle::tick(&mut t),
            POINTER => pointer::tick(&mut t),
            SENSOR => pointer::sense(&mut t),
            TABLE => nav::tick(&mut t),
            TYPEWRITER => typewriter::tick(&mut t),
            b if handles::is_handle(b) => handles::tick(&mut t),
            b if nameplate::is_plate(b) => nameplate::tick(&mut t),
            _ => optical::tick(&mut t),
        }
        let (changed, sync) = (t.changed, t.sync);
        if changed {
            *e.reply = BlockEntityTickReply::Changed;
        }
        if sync {
            host.block_entity_sync(e.pos);
        }
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let keys: &[&str] = match self.0 {
            ACCUMULATOR | INDUCTOR => &[VALUE, diodes::OUTPUT],
            MAGNET => &[magnet::STRENGTH],
            VELOCITY => &[VALUE, sensors::SPEED, sensors::STRENGTH],
            ALTITUDE => &[sensors::HIGH, sensors::LOW],
            GIMBAL => &[gimbal::FIRST, gimbal::SECOND, "x_angle", "zz_angle", gimbal::POWERS],
            THROTTLE => &[throttle::STATE],
            POINTER => &[VALUE, pointer::COLOR, pointer::RAINBOW, pointer::POWER],
            SENSOR => &[crate::api::filters::KEY],
            TABLE => &[nav::ANGLE, nav::POWERS],
            TYPEWRITER => &[typewriter::KEYS],
            b if handles::is_handle(b) => &[handles::HOLDERS],
            b if nameplate::is_plate(b) => nameplate::KEYS,
            _ => &[VALUE, optical::OPACITY, crate::api::filters::KEY],
        };
        let mut out = Compound::new();
        for k in keys {
            if let Some(v) = e.entity.nbt.get(&(*k).into()) {
                out.insert((*k).into(), v.clone());
            }
        }
        if self.0 == TABLE {
            nav::sent(&e.entity.nbt, &mut out);
        }
        if nameplate::is_plate(self.0) {
            nameplate::sent(&mut out);
        }
        Some(out)
    }

    fn pre_remove_side_effects(&self, _: &mut dyn mod_api::LevelRandomHost, e: &mut mod_api::PreRemoveSideEffectsEvent<'_>) {
        if self.0 == TABLE {
            e.drops.extend(nav::dropped(IVec3::new(e.pos.x, e.pos.y, e.pos.z), &e.entity.nbt));
        }
    }

    fn block_entity_render_bounding_box(&self, host: &dyn ClientHost, e: &mut mod_api::BlockEntityRenderBoundingBoxEvent<'_>) {
        if self.0 == OPTICAL && let Some(s) = host.block_state_string(e.state) {
            optical::bounds(&State::new(&s), &e.entity.nbt, e.bounds);
        } else if self.0 == POINTER && let Some(s) = host.block_state_string(e.state) {
            pointer::bounds(&State::new(&s), &e.entity.nbt, e.bounds);
        } else if nameplate::is_plate(self.0) && let Some(s) = host.block_state_string(e.state) {
            nameplate::bounds(&State::new(&s), &e.entity.nbt, e.bounds);
        }
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(s) = host.block_state_string(e.state).filter(|s| kinetics::block_of(s) == self.0) else { return };
        crate::api::values::render(&mut *e.draw, e.pos);
        let (pos, state, data) = (IVec3::from_array(e.pos), State::new(&s), &e.entity.nbt);
        match self.0 {
            ACCUMULATOR => diodes::draw_accumulator(&mut *e.draw, pos, &state, data),
            INDUCTOR => diodes::draw_inductor(&mut *e.draw, pos, &state, data),
            MAGNET => magnet::seen(pos, &state, data),
            VELOCITY => sensors::draw_velocity(&mut *e.draw, pos, &state, data),
            ALTITUDE => sensors::draw_altitude(host, &mut *e.draw, pos, &state, data),
            GIMBAL => gimbal::draw(&mut *e.draw, pos, &state, data),
            THROTTLE => throttle::draw(&mut *e.draw, pos, &state, data),
            POINTER => pointer::draw(host, &mut *e.draw, pos, &state, data),
            SENSOR => crate::api::filters::render(host, &mut *e.draw, e.pos, &state, data),
            TYPEWRITER => typewriter::draw(&mut *e.draw, pos, &state),
            TABLE => nav::draw(host, &mut *e.draw, pos, &state, data),
            b if handles::is_handle(b) => handles::seen(data),
            b if nameplate::is_plate(b) => nameplate::draw(host, &mut *e.draw, pos, &state, data),
            _ => {
                crate::api::filters::render(host, &mut *e.draw, e.pos, &state, data);
                optical::seen(host, &mut *e.draw, pos, &state, data);
            }
        }
    }
}

/// Server: a window of ours was closed or changed.
pub(crate) fn configure(host: &mut dyn ServerHost, level: LevelRef, player: mod_api::PlayerRef, pos: IVec3, m: &crate::createui::UiMsg) {
    if typewriter::bind(host, level, player, pos, m) {
        return;
    }
    let Some(s) = state_at(&*host, level, pos) else { return };
    match kinetics::block_of(&s) {
        TYPEWRITER => typewriter::message(host, level, player, pos, m),
        ALTITUDE if m.c == 1 => sensors::observed(host, level, player, pos),
        ALTITUDE => sensors::configure(host, level, pos, &m.state),
        MODULATING => receivers::configure(host, level, pos, m.a, m.b),
        THROTTLE => throttle::set(host, level, pos, &s, m.a),
        b if handles::is_handle(b) => handles::update(host, level, player, pos, &s, m),
        b if nameplate::is_plate(b) => nameplate::rename(host, level, player, pos, &m.state),
        _ => {}
    }
}

/// Client: a click that opens a window here.
pub(crate) fn client_click(host: &mut dyn ClientHost, state: &str, held: &str, sneaking: bool, pos: IVec3) -> bool {
    let block = kinetics::block_of(state);
    let opens = matches!(block, ALTITUDE | MODULATING) && (!sneaking || held.is_empty()) && held != "create:wrench" && held != "simulated:linked_typewriter";
    if opens {
        ui::open(pos);
    }
    if nameplate::is_plate(block) && !sneaking {
        nameplate::client_click(host, pos, state, held);
        return true;
    }
    if block == TYPEWRITER {
        return typewriter::client_click(host, pos, state, held, sneaking);
    }
    // `canSwitchStacks`: an empty hand takes out what is there.
    let swaps = block == TABLE && (nav::is_target(held) || held.is_empty());
    opens || swaps || block == POINTER && pointer::takes(held) || diodes::takes(block, held, sneaking) || block == OPTICAL && optical::opacity_of(held).is_some()
}

/// Blocks that give no signal at all.
fn silent(block: &str) -> bool {
    matches!(block, MAGNET | POINTER | TYPEWRITER) || handles::is_handle(block) || nameplate::is_plate(block)
}

pub(crate) use handles::pose;

pub(crate) fn movement_input(e: &mut mod_api::MovementInputEvent) {
    handles::movement_input(e);
    typewriter::movement_input(e);
}

pub(crate) fn register_particles(e: &mut mod_api::RegisterParticleProvidersEvent<'_>) {
    magnet::register_particles(e);
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let own = [ACCUMULATOR, INDUCTOR, MAGNET, VELOCITY, ALTITUDE, GIMBAL, OPTICAL, THROTTLE, POINTER, SENSOR, TABLE, TYPEWRITER].map(str::to_owned);
    for b in own.into_iter().chain(handles::blocks()).chain(nameplate::blocks()) {
        let b: &'static str = Box::leak(b.into_boxed_str());
        let kind = r.block_entity_type(b).blocks(&[b]).build();
        if let Err(e) = r.block_entity_part(&kind, Part(b)) {
            eprintln!("physblock: {b} not registered: {e:?}");
        }
        crate::api::wrench::allow(b);
    }
    bodies::on_tick(bodies_tick);
    diodes::register();
    magnet::register(r);
    awards::register(r);
    sensors::register();
    gimbal::register();
    optical::register();
    pointer::register();
    nav::register();
    receivers::register(r);
    throttle::register();
    handles::register();
    nameplate::register();
    typewriter::register(r);
    diagram::register(r);
    plunger::register(r);
    staff::register(r);
    endsea::register(r);
    presets::register(r);
    weights();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_like_the_game() {
        assert_eq!(nearest_look(0.0, 0.0), Direction::South);
        assert_eq!(nearest_look(90.0, 10.0), Direction::West);
        assert_eq!(nearest_look(-90.0, 0.0), Direction::East);
        assert_eq!(nearest_look(170.0, 80.0), Direction::Down);
        assert_eq!(nearest_look(170.0, -80.0), Direction::Up);
        assert_eq!(horizontal_look(-100.0), Direction::East);
    }

    #[test]
    fn signals_leave_by_the_right_sides() {
        let p = [9; 6];
        let at = |s: &str, d, direct| signal(&State::new(s), d, direct, &p);
        let acc = "simulated:redstone_accumulator[facing=north,inverted=false]";
        assert_eq!((at(acc, Direction::South, false), at(acc, Direction::North, false)), (9, 0));
        assert_eq!(at("simulated:redstone_accumulator[facing=north,inverted=true]", Direction::South, true), 6);
        // Along Z with the face up; 1 is a negative speed: the signal leaves against it.
        let v = "simulated:velocity_sensor[axis_along_first=false,facing=up,powered=1]";
        assert_eq!((at(v, Direction::North, false), at(v, Direction::South, false), at(v, Direction::North, true)), (9, 0, 0));
        let alt = "simulated:altitude_sensor[dial=linear,face=floor,facing=north]";
        assert_eq!((at(alt, Direction::East, false), at(alt, Direction::East, true), at(alt, Direction::Down, true)), (9, 0, 9));
        let o = "simulated:optical_sensor[facing=north,powered=true,target=wall]";
        assert_eq!((at(o, Direction::North, false), at(o, Direction::South, false)), (0, 9));
    }

    #[test]
    fn quarter_turns_use_the_index_of_the_side() {
        for (i, d) in SIDES.into_iter().enumerate() {
            assert_eq!(d as usize, i);
        }
    }
}

/// `sable/tags/block` and `physics_block_properties` of Simulated and Offroad, where the names of
/// the blocks do not tell the weight.
fn weights() {
    use crate::api::materials::{Material, set};
    set(crate::wheel::MOUNT, Material::weight(2.0));
    set("offroad:rockcutting_wheel", Material::weight(4.0));
    set("simulated:rope_connector", Material::weight(0.25));
    set("simulated:paired_docking_connector", Material::weight(0.5).volume(0.5));
    for id in ["simulated:directional_linked_receiver", "simulated:modulating_linked_receiver"] {
        set(id, Material::weight(0.25).volume(0.25));
    }
}
