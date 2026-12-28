//! `PhysicsStaffItem`, `PhysicsStaffServerHandler`, `PhysicsStaffClientHandler`,
//! `PhysicsStaffItemRenderer`, `PhysicsStaffRenderHandler` (Create Simulated, MIT): right click takes a
//! contraption along, left click locks it where it is. Scrolling changes the distance, Tab with the
//! mouse turns it.
//!
//! A lock is kept as a cell of the contraption's plot, which outlives the number of the body.

use super::plunger::{Pen, axes, first_person_at};
use super::*;
use mod_api::{AttachmentCodec, AttachmentType, Holder, LivingRef, PayloadCodec, PlayerRef, SoundPlay, SoundSource, ToClient, ToServer};
use rapier3d_f64::glamx::DAffine3;

pub(crate) const ID: &str = "simulated:creative_physics_staff";
const RANGE: f64 = 128.0;
const ROTATE: &str = "key.simulated.rotate_mode";
const ITEM: &str = "simulated:item/creative_physics_staff/item";
const CORE: &str = "simulated:item/creative_physics_staff/core";
const GLOW: &str = "simulated:item/creative_physics_staff/core_glow";
const RING: &str = "simulated:item/creative_physics_staff/ring";
const SIGMA: &str = "simulated:item/creative_physics_staff/sigma";
const INNER: &str = "simulated:item/creative_physics_staff/inner_cube";
const OUTER: &str = "simulated:item/creative_physics_staff/outer_cube";
pub(crate) const MODELS: [&str; 7] = [ITEM, CORE, GLOW, RING, SIGMA, INNER, OUTER];

/// `SimPhysics`: stiffness and damping of the motors, along and around.
fn linear() -> (f64, f64) {
    (crate::cfg::SIM_PHYSICS_STAFF_LINEAR_STIFFNESS.wide(), crate::cfg::SIM_PHYSICS_STAFF_LINEAR_DAMPING.wide())
}
fn angular() -> (f64, f64) {
    (crate::cfg::SIM_PHYSICS_STAFF_ANGULAR_STIFFNESS.wide(), crate::cfg::SIM_PHYSICS_STAFF_ANGULAR_DAMPING.wide())
}
/// `SimItemConfigs`.

/// `PhysicsStaffDragPacket`: every tick while dragging; `on` false is `STOP_DRAG`.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct Drag {
    pub on: bool,
    pub body: i64,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// Where it shall be, from the player's eye.
    pub gx: f64,
    pub gy: f64,
    pub gz: f64,
    pub qx: f64,
    pub qy: f64,
    pub qz: f64,
    pub qw: f64,
}

/// `PhysicsStaffActionPacket` with `LOCK`.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct Toggle {
    pub body: i64,
}

#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct Session {
    pub owner: i32,
    pub body: i64,
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// `PhysicsStaffLocksPacket`, `PhysicsStaffDragSessionsPacket`.
#[derive(Clone, Debug, Default, PartialEq, PayloadCodec)]
pub struct Told {
    pub locks: Vec<i64>,
    pub sessions: Vec<Session>,
}

pub(crate) static DRAG: OnceLock<ToServer<Drag>> = OnceLock::new();
pub(crate) static TOGGLE: OnceLock<ToServer<Toggle>> = OnceLock::new();
pub(crate) static TO_CLIENT: OnceLock<ToClient<Told>> = OnceLock::new();

fn holding(host: &dyn Host, p: PlayerRef) -> Option<Hand> {
    let l = LivingRef::new(p.entity());
    [Hand::Main, Hand::Off].into_iter().find(|h| l.hand_item(host, *h).is_some_and(|s| s.item().id(host).as_str() == ID))
}

// ───────────────────────── server ─────────────────────────

static SAVED: AttachmentType<Compound> = AttachmentType {
    namespace: "physblock",
    name: "physics_staff_locks",
    default: Compound::new,
    codec: Some(AttachmentCodec { encode: |c| Ok(c.clone()), decode: |c| Ok(c.clone()) }),
    copy_on_death: false,
    sync: false,
};

#[derive(Default)]
struct Dim {
    loaded: bool,
    /// A cell of the plot, and the body it was last found to be.
    locks: Vec<(IVec3, Option<u64>)>,
    told: Told,
    ticks: u32,
}

#[derive(Default)]
struct Server {
    dims: HashMap<String, Dim>,
    drags: HashMap<u128, Drag>,
    toggles: Vec<(u128, u64)>,
    /// Bodies floating in a drag, by player.
    afloat: HashMap<u128, (String, u64)>,
}

static SERVER: LazyLock<Mutex<Server>> = LazyLock::new(Default::default);

fn server<R>(f: impl FnOnce(&mut Server) -> R) -> R {
    f(&mut SERVER.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(super) fn clear_server() {
    server(|s| *s = Server::default());
}

pub(crate) fn queue_drag(player: u128, d: Drag) {
    let all = [d.x, d.y, d.z, d.gx, d.gy, d.gz, d.qx, d.qy, d.qz, d.qw];
    let turn = DQuat::from_xyzw(d.qx, d.qy, d.qz, d.qw);
    server(|s| {
        if !d.on {
            s.drags.remove(&player);
        } else if all.iter().all(|v| v.is_finite()) && (turn.length() - 1.0).abs() < 0.01 && DVec3::new(d.gx, d.gy, d.gz).length() <= RANGE + 1.0 {
            s.drags.insert(player, d);
        }
    });
}

pub(crate) fn queue_toggle(player: u128, t: Toggle) {
    server(|s| {
        if s.toggles.len() < 256 {
            s.toggles.push((player, t.body as u64));
        }
    });
}

/// One step of a motor that pulls by acceleration, solved at the end of the step.
fn motor(v: DVec3, away: DVec3, (stiffness, damping): (f64, f64), dt: f64) -> DVec3 {
    (v + away * (stiffness * dt)) / (1.0 + damping * dt + stiffness * dt * dt)
}

fn save(host: &mut dyn ServerHost, locks: &[(IVec3, Option<u64>)]) {
    let mut c = Compound::new();
    let list = locks.iter().flat_map(|(c, _)| c.to_array()).collect::<Vec<i32>>();
    c.insert("Locks".into(), Tag::IntArray(list.into()));
    let _ = SAVED.set(host, Holder::Level, c);
}

fn load(host: &mut dyn ServerHost) -> Vec<(IVec3, Option<u64>)> {
    match SAVED.get(host, Holder::Level).ok().as_ref().and_then(|c| c.get(&"Locks".into())) {
        Some(Tag::IntArray(v)) => v.chunks_exact(3).map(|c| (IVec3::new(c[0], c[1], c[2]), None)).collect(),
        _ => Vec::new(),
    }
}

fn bodies_tick(host: &mut dyn ServerHost, b: &mut Bodies<'_>) {
    let name = b.dimension.to_owned();
    if !server(|s| s.dims.get(&name).is_some_and(|d| d.loaded)) {
        let locks = load(host);
        server(|s| {
            let d = s.dims.entry(name.clone()).or_default();
            (d.locks, d.loaded) = (locks, true);
        });
    }
    let before = server(|s| s.dims.get(&name).map(|d| d.locks.clone())).unwrap_or_default();
    let mut locks = before.clone();
    // A body not loaded yet keeps its lock; one that is gone loses it.
    locks.retain_mut(|(cell, body)| {
        let now = b.at_plot(cell.to_array());
        let gone = body.is_some() && now.is_none();
        *body = now;
        !gone
    });
    let mut here = |u: u128| host.player(u).filter(|p| p.level(&*host) == Some(b.level) && holding(&*host, *p).is_some());
    let (toggles, drags) = server(|s| {
        let toggles: Vec<u64> = std::mem::take(&mut s.toggles).into_iter().filter(|(u, _)| here(*u).is_some()).map(|(_, id)| id).collect();
        let drags: Vec<(u128, PlayerRef, Drag)> = s.drags.iter().filter_map(|(u, d)| Some((*u, here(*u)?, d.clone()))).collect();
        (toggles, drags)
    });
    // One who left or put the staff away lets go.
    let there: Vec<u128> = host.players().server_players().into_iter().filter(|p| holding(&*host, *p).is_some()).map(|p| p.uuid()).collect();
    server(|s| s.drags.retain(|u, _| there.contains(u)));
    for id in toggles {
        if let Some(i) = locks.iter().position(|(_, b)| *b == Some(id)) {
            locks.remove(i);
            b.hold_still(id, false);
        } else if let Some(cell) = b.center_of_mass(id).and_then(|c| b.to_plot(id, c)).map(|c| DVec3::from_array(c).floor().as_ivec3()) {
            if b.at_plot(cell.to_array()) == Some(id) {
                locks.push((cell, Some(id)));
            }
        }
    }
    let mut sessions = Vec::new();
    let mut afloat = HashMap::new();
    for (player, p, d) in drags {
        let grabbed = d.body as u64;
        let id = b.root_carrier(grabbed);
        let (Some(rotation), Some(eye)) = (b.rotation(id), p.entity().eye_position(&*host)) else {
            server(|s| s.drags.remove(&player));
            continue;
        };
        if let Some(i) = locks.iter().position(|(_, b)| *b == Some(id)) {
            locks.remove(i);
            b.hold_still(id, false);
        }
        let Some(anchor) = b.local_to_world(grabbed, [d.x, d.y, d.z]) else { continue };
        let goal = DVec3::from_array(eye) + DVec3::new(d.gx, d.gy, d.gz);
        let dt = bodies::TICK;
        let mut off = DQuat::from_xyzw(d.qx, d.qy, d.qz, d.qw).normalize() * DQuat::from_array(rotation).inverse();
        if off.w < 0.0 {
            off = -off;
        }
        let mut spin = motor(DVec3::from_array(b.angular_velocity(id)), off.to_scaled_axis(), angular(), dt);
        let spin_len = spin.length();
        if spin_len > 8.0 {
            spin *= 8.0 / spin_len;
        }
        let at = DVec3::from_array(anchor);
        let mut speed = motor(DVec3::from_array(b.velocity(id, anchor)), goal - at, linear(), dt);
        let speed_len = speed.length();
        if speed_len > 25.0 {
            speed *= 25.0 / speed_len;
        }
        let center = b.center_of_mass(id).map_or(at, DVec3::from_array);
        b.weightless(id, true);
        b.set_velocity(id, (speed + spin.cross(center - at)).to_array(), spin.to_array());
        afloat.insert(player, (name.clone(), id));
        sessions.push(Session { owner: p.entity().id() as i32, body: grabbed as i64, x: d.x, y: d.y, z: d.z });
    }
    let dropped: Vec<u64> = server(|s| {
        let kept: Vec<u64> = afloat.values().map(|(_, id)| *id).collect();
        let old: Vec<u64> = s.afloat.values().filter(|(d, id)| *d == name && !kept.contains(id)).map(|(_, id)| *id).collect();
        s.afloat.retain(|_, (d, _)| *d != name);
        s.afloat.extend(afloat);
        old
    });
    for id in dropped {
        b.weightless(id, false);
    }
    for id in locks.iter().filter_map(|(_, id)| *id) {
        b.hold_still(id, true);
    }
    if locks.iter().map(|l| l.0).ne(before.iter().map(|l| l.0)) {
        save(host, &locks);
    }
    sessions.sort_unstable_by_key(|s| s.owner);
    let told = Told { locks: locks.iter().filter_map(|(_, id)| id.map(|id| id as i64)).collect(), sessions };
    let send = server(|s| {
        let d = s.dims.entry(name).or_default();
        d.locks = locks;
        d.ticks = d.ticks.wrapping_add(1);
        let new = d.told != told;
        d.told = told.clone();
        // Now and then for those who have just come.
        new || (d.ticks % 20 == 0 && told != Told::default())
    });
    if let Some(t) = TO_CLIENT.get().filter(|_| send) {
        for p in host.players().server_players() {
            if p.level(&*host) == Some(b.level) {
                let _ = t.send(host, p, &told);
            }
        }
    }
}

struct Staff;

#[mod_api::horizon_part]
impl mod_api::ItemPart for Staff {
    fn on_entity_swing(&self, _host: HostSide, _e: &mut mod_api::OnEntitySwingEvent<'_>) -> Flow {
        Flow::Cancel
    }

    fn should_cause_reequip_animation(&self, host: &dyn ClientHost, e: &mut mod_api::ShouldCauseReequipAnimationEvent<'_>) {
        e.reequip = e.slot_changed || e.old.is_none_or(|s| s.item().id(host).as_str() != ID);
    }
}

// ───────────────────────── client ─────────────────────────

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum State {
    #[default]
    Passive,
    Locking,
    Dragging,
    Opening,
}

#[derive(Clone, Copy)]
struct Held {
    body: u64,
    /// The middle of the block it hangs on, in the body.
    at: DVec3,
    turn: DQuat,
    away: f64,
}

#[derive(Clone, Copy, Default)]
struct Eased {
    old: f32,
    now: f32,
}

impl Eased {
    /// `Mth.lerp(0.65f, …)` per tick.
    fn step(&mut self, goal: f32) {
        self.old = self.now;
        self.now += (goal - self.now) * 0.65;
    }
    fn at(self, partial: f32) -> f32 {
        self.old + (self.now - self.old) * partial
    }
}

/// `PhysicsBeam`: a line that trembles.
struct Beam {
    owner: i32,
    body: u64,
    end: DVec3,
    strength: f32,
    length: f64,
    radius: f64,
    nodes: Vec<(DVec3, DVec3)>,
}

impl Beam {
    fn update(&mut self) {
        let scaled = self.length / 1.5;
        let count = 64.0 / (scaled + 8.0) + scaled;
        self.radius = 0.2 * (scaled / count).sqrt();
        while (self.nodes.len() as f64) < count - 0.7 {
            self.nodes.push((DVec3::ZERO, DVec3::ZERO));
        }
        while self.nodes.len() as f64 > count + 0.7 {
            self.nodes.remove(0);
        }
        let last = self.nodes.len().saturating_sub(1);
        for n in self.nodes.iter_mut().take(last).skip(1) {
            let r = || (crate::fx::rand() - 0.5) * 3.0;
            *n = (n.1, (n.1 + DVec3::new(r(), r(), r())) * 0.5);
        }
    }
}

#[derive(Default)]
struct Client {
    state: State,
    drag: Option<Held>,
    tilt: Eased,
    open: Eased,
    cube: Eased,
    cube_turn: DQuat,
    beams: Vec<Beam>,
    told: Told,
    /// The cube's middle in the hand's view.
    focus: DVec3,
}

static CLIENT: LazyLock<Mutex<Client>> = LazyLock::new(Default::default);

fn client<R>(f: impl FnOnce(&mut Client) -> R) -> R {
    f(&mut CLIENT.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(super) fn clear() {
    client(|c| *c = Client::default());
}

pub(crate) fn heard(t: Told) {
    client(|c| c.told = t);
}

fn say(host: &dyn ClientHost, name: &'static str) {
    if let Some(at) = host.local_player().and_then(|p| p.entity().position(host)) {
        let _ = host.play_local_sound(&SoundPlay::at(name, SoundSource::Players, at), 0);
    }
}

/// What the player looks at within the staff's reach: the body behind nothing else.
fn target(host: &mut dyn ClientHost) -> Option<crate::client::AimHit> {
    let hit = crate::update_aim_at(host, RANGE)?;
    let p = host.local_player()?;
    let eye = DVec3::from_array(p.entity().eye_position(&*host)?);
    let to = eye + (hit.point - eye) * (1.0 - 0.01 / hit.distance.max(0.02));
    let wall = p.level(&*host)?.clip(&*host, eye.to_array(), to.to_array(), mod_api::ClipBlock::Outline, mod_api::ClipFluid::None);
    wall.is_none_or(|w| w.miss).then_some(hit)
}

fn beam(c: &mut Client, owner: i32, body: u64, end: DVec3) {
    match c.beams.iter_mut().find(|b| b.owner == owner) {
        Some(b) => (b.body, b.end, b.strength) = (body, end, 1.0),
        None => {
            let mut b = Beam { owner, body, end, strength: 1.0, length: 4.0, radius: 0.0, nodes: Vec::new() };
            b.update();
            c.beams.push(b);
        }
    }
}

fn let_go(host: &mut dyn ClientHost, me: i32) {
    client(|c| {
        c.drag = None;
        c.state = State::Passive;
        c.beams.retain(|b| b.owner != me);
    });
    if let Some(t) = DRAG.get() {
        let _ = t.send(host, &Drag { on: false, body: 0, x: 0.0, y: 0.0, z: 0.0, gx: 0.0, gy: 0.0, gz: 0.0, qx: 0.0, qy: 0.0, qz: 0.0, qw: 1.0 });
    }
}

/// `PhysicsStaffMouseHandler.onAttack`, `onUse`.
pub(crate) fn client_input(host: &mut dyn ClientHost, e: &mod_api::InteractionKeyMappingTriggeredEvent) -> bool {
    let Some(p) = host.local_player() else { return false };
    if !matches!(e.key, mod_api::InteractionKey::Attack | mod_api::InteractionKey::Use) || holding(&*host, p).is_none() {
        return false;
    }
    if e.attempt != mod_api::InteractionAttempt::Press || (e.key == mod_api::InteractionKey::Use && e.hand == Hand::Off) {
        return true;
    }
    let me = p.entity().id() as i32;
    let lock = e.key == mod_api::InteractionKey::Attack;
    let held = client(|c| c.drag);
    if held.is_some() && !lock {
        say(host, "simulated:item.physics_staff.extinguish");
        let_go(host, me);
        return true;
    }
    let (body, at, cell) = match held {
        Some(h) => (h.body, h.at, h.at.floor().as_ivec3()),
        None => match target(host) {
            Some(hit) => (hit.body, hit.local, hit.cell),
            None => {
                client(|c| c.state = State::Opening);
                return true;
            }
        },
    };
    let locked = client(|c| c.told.locks.contains(&(body as i64)));
    let pose = crate::client::frame_pose(body, 1.0);
    if lock {
        if let Some(t) = TOGGLE.get() {
            let _ = t.send(host, &Toggle { body: body as i64 });
        }
        say(host, if locked { "simulated:item.physics_staff.unlock" } else { "simulated:item.physics_staff.lock" });
        if held.is_some() {
            let_go(host, me);
        }
        client(|c| {
            beam(c, me, body, at);
            c.state = State::Locking;
        });
    } else if let Some(pose) = pose {
        let at = cell.as_dvec3() + 0.5;
        let eye = p.entity().eye_position(&*host).map_or(DVec3::ZERO, DVec3::from_array);
        let away = eye.distance(pose.to_world(at)).clamp(2.0, RANGE);
        client(|c| {
            c.drag = Some(Held { body, at, turn: pose.rotation, away });
            c.state = State::Dragging;
        });
        say(host, if locked { "simulated:item.physics_staff.unlock" } else { "simulated:item.physics_staff.ignite" });
    }
    // `spawnParticles`
    if let (Some(pose), Some(key)) = (pose, END_ROD.get()) {
        let r = || (crate::fx::rand() - 0.5) * 0.2;
        for _ in 0..10 {
            let _ = host.add_particle(&mod_api::ParticleOptions::simple(*key), pose.to_world(at).to_array(), [r(), r(), r()]);
        }
    }
    true
}

static END_ROD: OnceLock<mod_api::ParticleKey> = OnceLock::new();

/// `onMouseMove`: Tab turns what is held instead of the view.
pub(crate) fn turn(host: &dyn ClientHost, yaw: f64, pitch: f64) -> bool {
    if client(|c| c.drag.is_none()) || !host.is_down(crate::createui::MOD_ID, ROTATE) {
        return false;
    }
    let Some([head, _]) = host.local_player().and_then(|p| p.entity().rotation(host)) else { return false };
    let axis = crate::package::look_angle(head - 90.0, 0.0);
    client(|c| {
        if let Some(h) = &mut c.drag {
            let by = DQuat::from_axis_angle(axis.normalize(), (-pitch * crate::cfg::SIM_PHYSICS_STAFF_ROTATE_SENSITIVITY.wide()).to_radians()) * DQuat::from_rotation_y((yaw * crate::cfg::SIM_PHYSICS_STAFF_ROTATE_SENSITIVITY.wide()).to_radians());
            h.turn = (by * h.turn).normalize();
        }
    });
    true
}

/// `SimKeys.SCROLL_UP`, `SCROLL_DOWN`: keys that act as the wheel, bound to nothing at first.
const SCROLL: [(&str, &str, f64); 2] = [
    ("key.simulated.scroll_up", "simulated.keyinfo.scroll_up", 1.0),
    ("key.simulated.scroll_down", "simulated.keyinfo.scroll_down", -1.0),
];

/// `preClientTick`.
pub(crate) fn scroll_keys(host: &dyn ClientHost) {
    let by: f64 = SCROLL.iter().filter(|k| host.is_down(crate::createui::MOD_ID, k.0)).map(|k| k.2).sum();
    if by != 0.0 && !scroll(host, by) {
        crate::api::hold::scroll(host, by);
    }
}

/// `onScroll`.
pub(crate) fn scroll(host: &dyn ClientHost, by: f64) -> bool {
    let sprint = host.mapping("key.sprint").ok().flatten().is_some_and(|m| m.down);
    client(|c| {
        let Some(h) = &mut c.drag else { return false };
        let k = (h.away / 10.0).sqrt().clamp(1.0, 5.0) * if sprint { 4.0 } else { 1.0 };
        h.away = (h.away + by * crate::cfg::SIM_PHYSICS_STAFF_SCROLL_SENSITIVITY.wide() * k).clamp(2.0, RANGE);
        true
    })
}

pub(super) fn client_tick(host: &mut dyn ClientHost) {
    let Some(p) = host.local_player() else { return clear() };
    let me = p.entity().id() as i32;
    if holding(&*host, p).is_none() {
        if client(|c| c.drag.is_some()) {
            let_go(host, me);
        }
        client(|c| c.state = State::Passive);
    }
    let held = client(|c| {
        if matches!(c.state, State::Locking | State::Opening) && c.open.now > 0.97 {
            c.state = State::Passive;
        }
        c.drag
    });
    if let Some(h) = held {
        if crate::client::frame_pose(h.body, 1.0).is_none() {
            let_go(host, me);
        } else if let (Some(look), Some(t)) = (p.entity().view_vector(&*host), DRAG.get()) {
            let g = DVec3::from_array(look) * h.away;
            let q = h.turn;
            let _ = t.send(host, &Drag { on: true, body: h.body as i64, x: h.at.x, y: h.at.y, z: h.at.z, gx: g.x, gy: g.y, gz: g.z, qx: q.x, qy: q.y, qz: q.z, qw: q.w });
            if let Some(at) = p.entity().position(&*host) {
                crate::aerosound::keep(&*host, ("simulated:item.physics_staff.idle", [0; 3]), DVec3::from_array(at), 1.0, 1.0);
            }
        }
    }
    client(|c| {
        if let Some(h) = c.drag {
            beam(c, me, h.body, h.at);
        }
        for s in c.told.sessions.clone() {
            if s.owner != me {
                beam(c, s.owner, s.body as u64, DVec3::new(s.x, s.y, s.z));
            }
        }
        let used = c.state != State::Passive;
        c.open.step(f32::from(u8::from(used)));
        c.cube.step(f32::from(u8::from(used && c.state != State::Opening)));
        c.tilt.step(f32::from(u8::from(c.state == State::Dragging)));
        c.beams.retain(|b| b.strength >= 0.4);
        for b in &mut c.beams {
            b.strength *= 0.6;
            b.update();
        }
    });
}

/// A thin line that faces the eye.
fn line(quads: &mut Vec<mod_api::WorldQuad>, eye: DVec3, a: DVec3, b: DVec3, width: f64, color: u32) {
    let side = (b - a).cross(eye - (a + b) / 2.0).normalize_or_zero() * (width / 2.0);
    quads.push(mod_api::WorldQuad::new([a - side, a + side, b + side, b - side].map(|p| p.to_array()), color, mod_api::WorldDepth::Tested));
}

/// `onRender`, and the box around the block under the staff.
pub(super) fn draw_world(host: &dyn ClientHost, draw: &mut dyn mod_api::WorldDrawContext, partial: f32) {
    let (Some(cam), Some(p)) = (host.camera(), host.local_player()) else { return };
    let eye = DVec3::from_array(cam.position);
    let first = host.camera_type().is_first_person();
    let me = p.entity().id() as i32;
    let mut quads = Vec::new();
    client(|c| {
        for b in &mut c.beams {
            let (Some(pose), Some(e)) = (crate::client::frame_pose(b.body, f64::from(partial)), host.entity(b.owner as u32)) else { continue };
            let start = if b.owner == me && first {
                first_person_at(host, c.focus)
            } else {
                let right = LivingRef::new(e).hand_item(host, Hand::Main).is_some_and(|s| s.item().id(host).as_str() == ID);
                e.position(host).map(|at| {
                    let yaw = e.body_yaw(host).unwrap_or(0.0);
                    DVec3::from_array(at) + DVec3::Y * 1.28 + crate::package::look_angle(yaw, 0.0) * 1.275 + crate::package::look_angle(yaw + 90.0, 0.0) * if right { 0.325 } else { -0.325 }
                })
            };
            let Some(start) = start else { continue };
            let way = pose.to_world(b.end) - start;
            b.length = way.length();
            let n = b.nodes.len() as f64;
            let mut last = start;
            for (i, node) in b.nodes.iter().enumerate().skip(1) {
                let next = start + way * (i as f64 / n) + node.0.lerp(node.1, f64::from(partial)) * b.radius;
                line(&mut quads, eye, last, next, 0.6 / 16.0, 0xFFFF_FFFF);
                last = next;
            }
        }
    });
    if holding(host, p).is_some() {
        let over = client(|c| c.drag).map(|h| (h.body, h.at.floor().as_ivec3())).or_else(|| crate::client::aimed().map(|a| (a.body, a.cell)));
        if let Some((body, cell)) = over && let Some(pose) = crate::client::frame_pose(body, f64::from(partial)) {
            let corner = |i: usize| pose.to_world(cell.as_dvec3() + DVec3::new((i & 1) as f64, (i >> 1 & 1) as f64, (i >> 2 & 1) as f64));
            for i in 0..8usize {
                for bit in [1, 2, 4] {
                    if i & bit == 0 {
                        line(&mut quads, eye, corner(i), corner(i | bit), 1.0 / 32.0, 0xFFBF_BFBF);
                    }
                }
            }
            let lo = cell.as_dvec3();
            crate::chassisrange::box_faces(draw, eye, crate::chassisrange::PLAIN_CHECKER, 0xBF_BFBF, [lo, lo + 1.0], IVec3::ZERO, Some(&pose));
        }
        let locks = client(|c| c.told.locks.clone());
        let at: Vec<DVec3> = locks.iter().filter_map(|id| Some(crate::client::frame_pose(*id as u64, f64::from(partial))?.com_world())).collect();
        let view = axes(cam.yaw, cam.pitch);
        crate::chassisrange::locks(draw, &at, view.col(0), view.col(1));
    }
    if !quads.is_empty() {
        let _ = draw.quads(&quads);
    }
}

/// Everywhere but in the player's own view: closed.
struct Model;

impl mod_api::SpecialModelRenderer for Model {
    fn extract(&self, _host: &dyn ClientHost, _stack: &mod_api::ItemStack, _config: &Tag) -> Result<Vec<mod_api::SpecialModelPart>, String> {
        let part = |name: &str, y: f32| mod_api::SpecialModelPart::new(name).with_transform([1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, y, 0.0, 0.0, 1.0, 0.0]);
        let half = |k: f32| mod_api::SpecialModelPart::new(SIGMA).with_transform([k, 0.0, 0.0, 0.5 - k * (0.5 + 3.0 / 16.0), 0.0, 1.0, 0.0, 9.0 / 16.0, 0.0, 0.0, k, 0.5 - k * 0.5]);
        Ok(vec![part(ITEM, 0.0), part(CORE, 0.0), part(GLOW, 0.0), part(RING, 6.5 / 16.0), half(1.0), half(-1.0)])
    }
}

pub(crate) fn register_renderer(e: &mut mod_api::RegisterSpecialModelRendererEvent<'_>) {
    e.renderers.register(ID.to_string(), std::sync::Arc::new(Model));
}

fn quat(pen: &mut Pen<'_>, q: DQuat) {
    let (axis, angle) = q.normalize().to_axis_angle();
    if angle.abs() > 1e-6 {
        pen.turn(axis, angle.to_degrees() as f32);
    }
}

/// `PhysicsStaffItemRenderer` in the player's own hand.
pub(crate) fn render_hand(host: &dyn ClientHost, e: &mut mod_api::RenderHandEvent<'_, '_>) -> Flow {
    let render = &*e.render;
    if render.stack.is_none_or(|s| s.item().id(host).as_str() != ID) {
        return Flow::Continue;
    }
    let Some(cam) = host.camera() else { return Flow::Continue };
    let right = crate::potato::right_hand(host, render.hand == Hand::Main);
    let flip = if right { 1.0 } else { -1.0 };
    let (partial, view) = (render.partial, axes(cam.yaw, cam.pitch));
    let (open, cube, tilt, held, last) = client(|c| (c.open.at(partial), c.cube.at(partial), c.tilt.at(partial), c.drag, c.cube_turn));
    let back = |d: DVec3| view.transpose() * d;
    let mut pen = Pen::new(&mut *e.draw);
    pen.draw.push();
    pen.go(DVec3::new(flip * 0.56, -0.52 - 0.6 * f64::from(render.equip), -0.72));
    // The model's `firstperson` display.
    pen.go(DVec3::new(flip * 4.0, 0.0, -1.0) / 16.0);
    pen.turn(DVec3::X, 30.0);
    pen.turn(DVec3::Y, 104.0 * flip as f32);
    pen.turn(DVec3::Z, -40.0 * flip as f32);
    if let Some(h) = held && let Some(pose) = crate::client::frame_pose(h.body, f64::from(partial)) {
        let to = back((pose.to_world(h.at) - DVec3::from_array(cam.position)).normalize_or_zero());
        let half = DQuat::from_rotation_y(std::f64::consts::FRAC_PI_2);
        quat(&mut pen, half.inverse() * DQuat::from_rotation_arc(DVec3::NEG_Z, to).slerp(DQuat::IDENTITY, 0.6) * half);
    }
    pen.turn(DVec3::Z, (tilt * 0.5 + 0.5) * -61.0 * flip as f32);
    let corner = DVec3::splat(-0.5);
    let light = pen.draw.light();
    pen.model(ITEM, corner);
    pen.draw.set_light(0xF000F0);
    pen.model(CORE, corner);
    pen.model(GLOW, corner);
    pen.draw.set_light(light);
    pen.model(RING, corner + DVec3::Y * (6.5 / 16.0));
    pen.go(DVec3::Y * (9.0 / 16.0));
    for i in 0..2 {
        let kept = pen.at;
        pen.draw.push();
        pen.turn(DVec3::Y, 180.0 * i as f32);
        pen.go(DVec3::X * (-3.0 / 16.0));
        pen.turn(DVec3::Z, open * 20.0);
        pen.model(SIGMA, corner);
        pen.draw.pop();
        pen.at = kept;
    }
    pen.go(DVec3::Y * (6.0 / 16.0));
    let focus = pen.at.translation;
    // The cube stands as the held body does in the world.
    let wanted = held.map_or(last, |h| h.turn);
    let now = DQuat::from_mat3(&pen.at.matrix3);
    quat(&mut pen, now.inverse() * DQuat::from_mat3(&view.transpose()) * wanted);
    let size = f64::from((-0.05 + cube * 1.05).clamp(0.0, 1.0) * 0.8);
    if size > 0.0 {
        pen.draw.set_light(0xF000F0);
        pen.scale(size);
        pen.model(INNER, corner);
        pen.scale(1.2);
        pen.model(OUTER, corner);
        pen.draw.set_light(light);
    }
    pen.draw.pop();
    client(|c| (c.focus, c.cube_turn) = (focus, wanted));
    Flow::Cancel
}

pub(super) fn register(r: &mut dyn Registrar) {
    let _ = END_ROD.set(r.particle_key("minecraft:end_rod"));
    r.register_key_mapping(mod_api::KeyRegistration::new(ROTATE, "key.keyboard.tab").label("simulated.keyinfo.rotate_mode").context(mod_api::KeyConflictContext::InGame));
    for (id, label, _) in SCROLL {
        r.register_key_mapping(mod_api::KeyRegistration::new(id, "key.keyboard.unknown").label(label).context(mod_api::KeyConflictContext::InGame));
    }
    let k = r.item_key(ID);
    r.item_part(k, Staff);
    // `canAttackBlock`: the held left button breaks nothing, in either hand (`isHolding`).
    crate::api::clicks::no_mining(ID, true);
    // The same for the glues and the worldshaper (`SuperGlueItem`, `HoneyGlueItem`, `ZapperItem`).
    for id in ["create:super_glue", "simulated:honey_glue", "create:handheld_worldshaper"] {
        crate::api::clicks::no_mining(id, false);
    }
    bodies::on_tick(bodies_tick);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_motor_reaches_its_goal_and_stops() {
        let (mut x, mut v) = (DVec3::ZERO, DVec3::ZERO);
        for _ in 0..40 {
            v = motor(v, DVec3::X * 10.0 - x, linear(), 0.05);
            assert!(v.x >= -1e-9 && x.x <= 10.0 + 1e-6, "no overshoot");
            x += v * 0.05;
        }
        assert!((x.x - 10.0).abs() < 0.01 && v.length() < 0.1);
    }

    #[test]
    fn a_long_beam_has_more_nodes() {
        let nodes = |length| {
            let mut b = Beam { owner: 0, body: 0, end: DVec3::ZERO, strength: 1.0, length, radius: 0.0, nodes: Vec::new() };
            b.update();
            b.nodes.len()
        };
        assert!(nodes(2.0) >= 7 && nodes(60.0) > 40);
    }
}
