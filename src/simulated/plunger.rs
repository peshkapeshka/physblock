//! `PlungerLauncherItem` and its renderers, `LaunchedPlungerEntity`, its renderer and handler: plungers
//! on a rope that pull what they stick to together.
//!
//! In Simulated a plunger is an entity without an owner after loading, and such a one goes at once. So
//! here it is no entity at all: the mod flies it, through contraptions too, and tells the clients.

use super::*;
use crate::potato;
use mod_api::{BlockEntityDrawContext, InteractionResult, ItemStack, LivingRef, PayloadCodec, PlayerRef, ToClient, ToServer};
use rapier3d_f64::glamx::DAffine3;

pub(crate) const ID: &str = "simulated:plunger_launcher";
const ITEM: &str = "simulated:item/plunger_launcher/item";
const BODY: &str = "simulated:item/plunger_launcher/plunger_tether";
const JOINT: &str = "simulated:item/plunger_launcher/spool_joint";
const SPOOL: &str = "simulated:item/plunger_launcher/tether_spool";
pub(crate) const MODELS: [&str; 12] = [
    ITEM, BODY, JOINT, SPOOL,
    "physblock:block/plunger_rope/0", "physblock:block/plunger_rope/1", "physblock:block/plunger_rope/2", "physblock:block/plunger_rope/3",
    "physblock:block/plunger_rope/4", "physblock:block/plunger_rope/5", "physblock:block/plunger_rope/6", "physblock:block/plunger_rope/7",
];

/// `SimEquipment.maxPlungerLauncherShots`, `maxPlungerLauncherRange`.
const SPEED: f64 = 1.35;
/// From the plunger's middle to where the rope is fastened.
const TETHER: f64 = 0.6;

// ───────────────────────── server ─────────────────────────

#[derive(Clone, Copy, PartialEq, Debug)]
struct Stuck {
    cell: IVec3,
    face: IVec3,
}

#[derive(Clone, Debug)]
struct Plunger {
    owner: u128,
    dim: String,
    first: bool,
    /// Was joined to another; if that one is gone, so is this.
    linked: bool,
    other: Option<u32>,
    /// In the world; when stuck, in the grid of the block.
    pos: DVec3,
    speed: DVec3,
    yaw: f32,
    pitch: f32,
    stuck: Option<Stuck>,
    /// Where the world last had it, and how its contraption was turned.
    seen: DVec3,
    turn: DQuat,
    /// Ticks to wait for blocks that were just moved.
    wait: u8,
}

#[derive(Default)]
struct Server {
    next: u32,
    all: HashMap<u32, Plunger>,
    shots: Vec<(u128, Hand)>,
    clear: Vec<u128>,
    hits: Vec<(u128, u32)>,
    sent: HashMap<String, Vec<Net>>,
    ticks: u32,
}

static SERVER: LazyLock<Mutex<Server>> = LazyLock::new(Default::default);

fn server<R>(f: impl FnOnce(&mut Server) -> R) -> R {
    f(&mut SERVER.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(super) fn clear_server() {
    server(|s| *s = Server { next: s.next, ..Server::default() });
}

/// One plunger, as the clients are told.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct Net {
    pub id: i32,
    /// The entity of the player who shot it.
    pub owner: i32,
    pub first: bool,
    pub linked: bool,
    pub other: i32,
    pub stuck: bool,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// The face it sticks to, in the grid of the block.
    pub fx: i32,
    pub fy: i32,
    pub fz: i32,
    /// The block it sticks to.
    pub cx: i32,
    pub cy: i32,
    pub cz: i32,
    pub yaw: f32,
    pub pitch: f32,
}

#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct Plungers {
    pub all: Vec<Net>,
}

/// `PlungerLauncherShootPacket`; `reload` once both are out.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct Shot {
    pub main: bool,
    pub reload: bool,
}

/// A player hit a plunger.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct Hit {
    pub id: i32,
}

pub(crate) static TO_CLIENT: OnceLock<ToClient<Plungers>> = OnceLock::new();
pub(crate) static SHOT: OnceLock<ToClient<Shot>> = OnceLock::new();
pub(crate) static HIT: OnceLock<ToServer<Hit>> = OnceLock::new();

pub(crate) fn queue_hit(player: u128, h: Hit) {
    server(|s| {
        if s.hits.len() < 256 {
            s.hits.push((player, h.id as u32));
        }
    });
}

fn is_launcher(host: &dyn Host, s: Option<&ItemStack>) -> bool {
    s.is_some_and(|s| s.item().id(host).as_str() == ID)
}

fn holding(host: &dyn Host, p: PlayerRef) -> bool {
    let l = LivingRef::new(p.entity());
    [Hand::Main, Hand::Off].into_iter().any(|h| is_launcher(host, l.hand_item(host, h).as_ref()))
}

fn sound(host: &mut dyn ServerHost, level: LevelRef, name: &str, at: DVec3, pitch: f32) {
    crate::sounds::play(host, level, name, at.to_array(), mod_api::SoundSource::Players, 1.0, pitch);
}

fn attach(p: &Plunger) -> DVec3 {
    p.pos + p.stuck.map_or(DVec3::ZERO, |s| s.face.as_dvec3() * TETHER)
}

/// `AbstractArrow.lerpRotation`.
fn lerp_rotation(from: f32, to: f32) -> f32 {
    from + ((to - from + 180.0).rem_euclid(360.0) - 180.0) * 0.2
}

/// Yaw and pitch of a projectile flying along `v`.
fn heading(v: DVec3) -> (f32, f32) {
    (v.x.atan2(v.z).to_degrees() as f32, v.y.atan2(v.x.hypot(v.z)).to_degrees() as f32)
}

/// `PlungerLauncherItem.use`, the part that needs to see contraptions.
fn shoot(host: &mut dyn ServerHost, b: &Bodies<'_>, player: PlayerRef, hand: Hand) {
    let e = player.entity();
    let (Some(eye), Some([yaw, pitch])) = (e.eye_position(&*host), e.rotation(&*host)) else { return };
    let eye = DVec3::from_array(eye);
    let flip = if hand == Hand::Main { -1.0 } else { 1.0 };
    let mut barrel = potato::barrel_vec(eye, yaw, pitch, flip, DVec3::new(0.825, -0.3, 1.5));
    if let Some(h) = b.ray_solid(&*host, eye.to_array(), barrel.to_array()) {
        barrel = DVec3::from_array(h.point);
    }
    let end = eye + crate::package::look_angle(yaw, pitch) * 48.0;
    let goal = b.ray_solid(&*host, eye.to_array(), end.to_array()).map_or(end, |h| DVec3::from_array(h.point));
    let speed = (goal - barrel).normalize_or_zero() * SPEED;
    let (head, rise) = heading(speed);
    sound(host, b.level, "simulated:item.plunger_launcher.fwoomp", barrel, 1.0);
    let uuid = player.uuid();
    let reload = server(|s| {
        s.next += 1;
        let id = s.next;
        let waiting = s.all.iter().find(|(_, p)| p.owner == uuid && p.dim == b.dimension && !p.linked).map(|(k, _)| *k);
        if let Some(o) = waiting.and_then(|w| s.all.get_mut(&w)) {
            (o.other, o.linked) = (Some(id), true);
        }
        let new = Plunger {
            owner: uuid,
            dim: b.dimension.to_owned(),
            first: waiting.is_none(),
            linked: waiting.is_some(),
            other: waiting,
            pos: barrel,
            speed,
            yaw: head,
            pitch: rise,
            stuck: None,
            seen: barrel,
            turn: DQuat::IDENTITY,
            wait: 0,
        };
        s.all.insert(id, new);
        waiting.is_some()
    });
    let living = LivingRef::new(e);
    if let Some(held) = living.hand_item(&*host, hand).filter(|s| is_launcher(&*host, Some(s))) {
        let ticks = if reload { 16 } else { 4 };
        let both = is_launcher(&*host, living.hand_item(&*host, potato::other(hand)).as_ref());
        let group = host.item_cooldown_group(&held);
        let _ = player.set_item_cooldown(host, &group, if both { ticks * 2 / 3 } else { ticks });
        if !crate::backtank::can_absorb_damage(host, player, crate::cfg::SIM_MAX_PLUNGER_LAUNCHER_SHOTS.get()) {
            let _ = living.hurt_and_break(host, potato::slot_of(hand), 1);
        }
    }
    if let Some(t) = SHOT.get() {
        let _ = t.send(host, player, &Shot { main: hand == Hand::Main, reload });
    }
}

/// `remove`: both go, each with its sound.
fn remove(host: &mut dyn ServerHost, level: LevelRef, id: u32) {
    let mut next = Some(id);
    while let Some(p) = next.take().and_then(|id| server(|s| s.all.remove(&id))) {
        sound(host, level, "simulated:item.plunger_launcher.release", p.seen, 0.9 + 0.2 * fx::rand() as f32);
        next = p.other;
    }
}

/// One tick of a plunger; false if it is to go.
fn fly(host: &mut dyn ServerHost, b: &Bodies<'_>, p: &mut Plunger, other: Option<DVec3>) -> bool {
    let Some(owner) = host.player(p.owner).filter(|o| o.level(&*host) == Some(b.level)) else { return false };
    if p.stuck.is_none() {
        let to = p.pos + p.speed;
        if !b.level.is_loaded(&*host, p.pos.floor().as_ivec3().to_array()) {
            return false;
        }
        (p.yaw, p.pitch) = {
            let (yaw, pitch) = heading(p.speed);
            if p.speed.length_squared() < 1e-12 { (p.yaw, p.pitch) } else { (lerp_rotation(p.yaw, yaw), lerp_rotation(p.pitch, pitch)) }
        };
        match b.ray_solid(&*host, p.pos.to_array(), to.to_array()) {
            Some(h) => {
                let grid = |v: DVec3| h.body.and_then(|id| b.to_plot(id, v.to_array())).map_or(v, DVec3::from_array);
                let (from, at) = (grid(p.pos), grid(DVec3::from_array(h.point)));
                sound(host, b.level, "simulated:block.plunger.place", p.pos, 1.0);
                p.pos = at - (at - from).normalize_or_zero() * 0.05;
                p.stuck = Some(Stuck { cell: IVec3::from_array(h.block), face: IVec3::from_array(h.face) });
                p.speed = DVec3::ZERO;
                p.wait = 0;
            }
            None => {
                let wet = b.level.fluid_height(&*host, p.pos.floor().as_ivec3().to_array()).is_some_and(|h| h > 0.0);
                p.pos = to;
                p.speed = p.speed * if wet { 0.8 } else { 0.99 } - DVec3::Y * 0.03;
            }
        }
    }
    let body = p.stuck.and_then(|s| b.at(s.cell.to_array()));
    if let Some(s) = p.stuck {
        let c = s.cell.to_array();
        let plot = crate::plot::in_area(s.cell.x, s.cell.z);
        let gone = (plot && body.is_none()) || (b.level.is_loaded(&*host, c) && state_at(&*host, b.level, s.cell).is_some_and(|s| is_air(kinetics::block_of(&s))));
        if gone && p.wait > 0 {
            p.wait -= 1;
        } else if gone {
            p.pos = body.and_then(|id| b.to_world(id, p.pos.to_array())).map_or(if plot { p.seen } else { p.pos }, DVec3::from_array);
            p.stuck = None;
            sound(host, b.level, "simulated:item.plunger_launcher.release", p.pos, 1.0);
        } else if !plot && !b.level.is_loaded(&*host, c) {
            return false;
        }
    }
    match body {
        Some(id) if p.stuck.is_some() => {
            p.seen = b.to_world(id, p.pos.to_array()).map_or(p.seen, DVec3::from_array);
            p.turn = b.rotation(id).map_or(p.turn, DQuat::from_array);
        }
        _ if p.wait == 0 => (p.seen, p.turn) = (p.pos, DQuat::IDENTITY),
        _ => {}
    }
    match other {
        Some(o) => p.seen.distance(o) <= f64::from(crate::cfg::SIM_MAX_PLUNGER_LAUNCHER_RANGE.get()),
        None => !p.linked && holding(&*host, owner) && owner.entity().position(&*host).is_some_and(|o| p.seen.distance(DVec3::from_array(o)) <= f64::from(crate::cfg::SIM_MAX_PLUNGER_LAUNCHER_RANGE.get())),
    }
}

fn is_air(block: &str) -> bool {
    matches!(block, "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air")
}

/// What pulls the first of two plungers to the second, by the weight it moves.
fn pull(away: DVec3, inverse: f64) -> DVec3 {
    let force = away.clamp_length_max(12.0) * 40.0;
    if force.length_squared() < 1e-6 || inverse <= 0.0 { DVec3::ZERO } else { force * (0.07 * bodies::TICK / inverse) }
}

/// `physicsTick`: the pull, and the brake between the two contraptions.
fn physics(b: &mut Bodies<'_>, one: &Plunger, two: &Plunger) {
    let (Some(s1), Some(s2)) = (one.stuck, two.stuck) else { return };
    let (b1, b2) = (b.at(s1.cell.to_array()), b.at(s2.cell.to_array()));
    if b1 == b2 || one.wait > 0 || two.wait > 0 {
        return;
    }
    let world = |b: &Bodies<'_>, body: Option<u64>, p: DVec3| body.and_then(|id| b.to_world(id, p.to_array())).unwrap_or(p.to_array());
    let (p1, p2) = (world(b, b1, attach(one)), world(b, b2, attach(two)));
    let away = DVec3::from_array(p2) - DVec3::from_array(p1);
    let ends = [(b1, p1, 1.0), (b2, p2, -1.0)];
    let mass = |b: &Bodies<'_>, dir: DVec3| ends.map(|(id, p, _)| id.map_or(0.0, |id| b.inverse_mass(id, p, dir.to_array())));
    let heavy = mass(b, away);
    let mut push = pull(away, heavy[0].max(heavy[1]));
    let v: DVec3 = ends.iter().filter_map(|(id, p, k)| Some(DVec3::from_array(b.velocity((*id)?, *p)) * *k)).sum();
    if v.length_squared() > 1e-12 {
        push += v * ((1.0 / (1.0 + bodies::TICK) - 1.0) / mass(b, v).iter().sum::<f64>().max(1e-9));
    }
    let w: DVec3 = ends.iter().filter_map(|(id, _, k)| Some(DVec3::from_array(b.angular_velocity((*id)?)) * *k)).sum();
    let inertia: f64 = ends.iter().filter_map(|(id, _, _)| Some(b.inverse_inertia((*id)?, w.to_array()))).sum();
    let twist = if w.length_squared() > 1e-12 { w * ((1.0 / (1.0 + 0.25 * bodies::TICK) - 1.0) / inertia.max(1e-9)) } else { DVec3::ZERO };
    if !push.is_finite() || !twist.is_finite() {
        return;
    }
    for (id, p, k) in ends {
        if let Some(id) = id {
            b.push(id, (push * k).to_array(), p);
            b.twist(id, (twist * k).to_array());
        }
    }
}

fn bodies_tick(host: &mut dyn ServerHost, b: &mut Bodies<'_>) {
    let mut here = |u: u128| host.player(u).filter(|p| p.level(&*host) == Some(b.level));
    let (shots, clear, hits) = server(|s| {
        let mut shots = Vec::new();
        s.shots.retain(|(u, h)| here(*u).map(|p| shots.push((p, *h))).is_none());
        let mut clear = Vec::new();
        s.clear.retain(|u| here(*u).map(|_| clear.push(*u)).is_none());
        let mut hits = Vec::new();
        s.hits.retain(|(u, id)| here(*u).map(|p| hits.push((p, *id))).is_none());
        (shots, clear, hits)
    });
    for u in clear {
        // `removePlayerPlungers`.
        for id in server(|s| s.all.iter().filter(|(_, p)| p.owner == u && p.dim == b.dimension).map(|(k, _)| *k).collect::<Vec<_>>()) {
            remove(host, b.level, id);
        }
    }
    for (p, id) in hits {
        let at = server(|s| s.all.get(&id).filter(|q| q.dim == b.dimension).map(|q| q.seen));
        if let (Some(at), Some(eye)) = (at, p.entity().eye_position(&*host)) && DVec3::from_array(eye).distance(at) < 8.0 {
            remove(host, b.level, id);
        }
    }
    let mut ids: Vec<u32> = server(|s| s.all.iter().filter(|(_, p)| p.dim == b.dimension).map(|(k, _)| *k).collect());
    ids.sort_unstable();
    for id in ids {
        let Some((mut p, other)) = server(|s| {
            let p = s.all.get(&id)?.clone();
            let other = p.other.and_then(|o| s.all.get(&o)).map(|o| o.seen);
            Some((p, other))
        }) else {
            continue;
        };
        let stays = fly(host, b, &mut p, other);
        server(|s| s.all.insert(id, p));
        if !stays {
            remove(host, b.level, id);
        }
    }
    // A new one is seen at the barrel first and flies from the next tick on.
    for (p, hand) in shots {
        shoot(host, b, p, hand);
    }
    let pairs: Vec<(Plunger, Plunger)> = server(|s| {
        let mine = s.all.iter().filter(|(_, p)| p.dim == b.dimension);
        mine.filter_map(|(id, p)| Some((p.clone(), s.all.get(&p.other.filter(|o| o > id)?)?.clone()))).collect()
    });
    for (one, two) in &pairs {
        physics(b, one, two);
    }
    tell(host, b);
}

fn tell(host: &mut dyn ServerHost, b: &Bodies<'_>) {
    let mut all: Vec<Net> = server(|s| {
        s.ticks = s.ticks.wrapping_add(1);
        let net = |(id, p): (&u32, &Plunger)| {
            let f = p.stuck.map_or(IVec3::ZERO, |s| s.face);
            let c = p.stuck.map_or(IVec3::ZERO, |s| s.cell);
            let owner = host.player(p.owner)?.entity().id() as i32;
            Some(Net { id: *id as i32, owner, first: p.first, linked: p.linked, other: p.other.map_or(-1, |o| o as i32), stuck: p.stuck.is_some(), x: p.pos.x, y: p.pos.y, z: p.pos.z, fx: f.x, fy: f.y, fz: f.z, cx: c.x, cy: c.y, cz: c.z, yaw: p.yaw, pitch: p.pitch })
        };
        s.all.iter().filter(|(_, p)| p.dim == b.dimension).filter_map(net).collect()
    });
    all.sort_unstable_by_key(|n| n.id);
    let send = server(|s| {
        let last = s.sent.entry(b.dimension.to_owned()).or_default();
        let new = *last != all;
        last.clone_from(&all);
        new || (!all.is_empty() && s.ticks % 20 == 0)
    });
    if let Some(t) = TO_CLIENT.get().filter(|_| send) {
        let msg = Plungers { all };
        for p in host.players().server_players() {
            if p.level(&*host) == Some(b.level) {
                let _ = t.send(host, p, &msg);
            }
        }
    }
}

/// The blocks were put together or set down: stay on the same block.
fn moved(dim: &str, map: &HashMap<[i32; 3], [i32; 3]>) {
    server(|s| {
        for p in s.all.values_mut().filter(|p| p.dim == dim) {
            let Some(st) = p.stuck.as_mut() else { continue };
            let from_plot = crate::plot::in_area(st.cell.x, st.cell.z);
            let to_plot = map.values().next().is_some_and(|c| crate::plot::in_area(c[0], c[2]));
            let turn = if from_plot && !to_plot { p.turn } else { DQuat::IDENTITY };
            let Some((to, m)) = diagram::carried(st.cell, turn, map) else { continue };
            let off = p.pos - st.cell.as_dvec3() - 0.5;
            p.pos = to.as_dvec3() + 0.5 + m[0].as_dvec3() * off.x + m[1].as_dvec3() * off.y + m[2].as_dvec3() * off.z;
            *st = Stuck { cell: to, face: diagram::turned(&m, st.face) };
            p.wait = 20;
        }
    });
}

// ───────────────────────── item ─────────────────────────

struct Launcher;

#[mod_api::horizon_part]
impl mod_api::ItemPart for Launcher {
    fn use_item(&self, host: HostSide, e: &mut mod_api::UseItemEvent<'_>) -> Option<InteractionResult> {
        match host {
            HostSide::Client(h) => {
                let living = LivingRef::new(h.local_player()?.entity());
                let swap = crate::package::own(e.stack, potato::SHAPER_SWAP).is_some();
                if e.hand == Hand::Main && swap && is_launcher(&*h, living.hand_item(&*h, Hand::Off).as_ref()) {
                    return Some(InteractionResult::Fail);
                }
                let right = potato::right_hand(&*h, e.hand == Hand::Main);
                client(|c| c.hands[usize::from(right)].still = true);
                Some(InteractionResult::Success)
            }
            HostSide::Server(h) => {
                let p = h.player(e.player)?;
                if potato::should_swap(h, p, e.hand, e.stack, ID) {
                    return Some(InteractionResult::Fail);
                }
                if p.entity().is_shift_key_down(&*h) == Some(true) {
                    server(|s| s.clear.push(p.uuid()));
                    let mut style = mod_api::text::TextStyle::default();
                    style.color = Some("#AAAAAA".into());
                    let _ = p.action_bar(h, mod_api::Text::translate("simulated.plunger_launcher.clear_plungers", Vec::new()).with_style(style));
                } else {
                    server(|s| s.shots.push((p.uuid(), e.hand)));
                }
                Some(InteractionResult::Success)
            }
        }
    }

    fn on_entity_swing(&self, _host: HostSide, _e: &mut mod_api::OnEntitySwingEvent<'_>) -> Flow {
        Flow::Cancel
    }

    fn should_cause_reequip_animation(&self, host: &dyn ClientHost, e: &mut mod_api::ShouldCauseReequipAnimationEvent<'_>) {
        e.reequip = e.slot_changed || !is_launcher(host, e.old);
    }

    fn item_bar(&self, host: &dyn ClientHost, e: &mut mod_api::ItemBarEvent<'_>) {
        let vanilla = *e.bar;
        *e.bar = crate::backtank::tool_bar(host, e.stack, crate::cfg::SIM_MAX_PLUNGER_LAUNCHER_SHOTS.get(), vanilla);
    }
}

// ───────────────────────── client ─────────────────────────

/// `ShootableGadgetRenderHandler`, one hand.
#[derive(Clone, Copy, Default)]
struct Recoil {
    old: f32,
    now: f32,
    still: bool,
}

/// How a player stands: feet, head yaw and pitch, body yaw.
type Pose = (DVec3, f32, f32, f32);

struct Seen {
    old: Net,
    now: Net,
    ticks: u32,
    /// `plungedTime`.
    stuck: u32,
    offset: f32,
    owner: Option<(Pose, Pose)>,
}

/// What the server told, shown one state a tick: the two clocks drift, and a flight must not halt
/// and jump for it (the original's entity flies on by itself on the client).
#[derive(Default)]
struct Inbox {
    all: std::collections::VecDeque<Vec<Net>>,
    running: bool,
}

impl Inbox {
    fn push(&mut self, all: Vec<Net>) {
        self.all.push_back(all);
    }

    fn next(&mut self, flying: bool) -> Option<Vec<Net>> {
        self.running &= flying || !self.all.is_empty();
        if !self.running {
            // One in store is enough for a late one.
            self.running = !self.all.is_empty();
            if self.all.len() < 2 {
                return None;
            }
        }
        while self.all.len() > 4 {
            self.all.pop_front();
        }
        self.all.pop_front()
    }
}

#[derive(Default)]
struct Client {
    /// Left, right.
    hands: [Recoil; 2],
    reload: bool,
    shots: Vec<Shot>,
    heard: Inbox,
    seen: HashMap<i32, Seen>,
    me: i32,
    /// Where the rope leaves the launcher, as the hand's view has it.
    focus: DVec3,
}

static CLIENT: LazyLock<Mutex<Client>> = LazyLock::new(Default::default);

fn client<R>(f: impl FnOnce(&mut Client) -> R) -> R {
    f(&mut CLIENT.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(super) fn clear() {
    client(|c| *c = Client::default());
}

pub(crate) fn heard(m: Plungers) {
    client(|c| c.heard.push(m.all));
}

pub(crate) fn shot(s: Shot) {
    client(|c| c.shots.push(s));
}

fn pose_of(host: &dyn ClientHost, id: i32) -> Option<Pose> {
    let e = host.entity(id as u32)?;
    let [yaw, pitch] = e.rotation(host)?;
    Some((DVec3::from_array(e.position(host)?), yaw, pitch, e.body_yaw(host).unwrap_or(yaw)))
}

pub(super) fn client_tick(host: &mut dyn ClientHost) {
    let me = host.local_player().map_or(-1, |p| p.entity().id() as i32);
    let shots = client(|c| {
        c.me = me;
        for h in &mut c.hands {
            h.old = h.now;
            h.now *= 0.8;
        }
        let flying = c.seen.values().any(|s| !s.now.stuck);
        let heard = c.heard.next(flying);
        if let Some(all) = &heard {
            c.seen.retain(|id, _| all.iter().any(|n| n.id == *id));
        }
        for s in c.seen.values_mut() {
            s.old = s.now.clone();
            s.ticks += 1;
        }
        for n in heard.into_iter().flatten() {
            let fresh = || Seen { old: n.clone(), ticks: 0, stuck: if n.stuck { 20 } else { 0 }, offset: fx::rand() as f32 * 50.0, owner: None, now: n.clone() };
            c.seen.entry(n.id).or_insert_with(fresh).now = n.clone();
        }
        for s in c.seen.values_mut() {
            s.stuck = if s.now.stuck { (s.stuck + 1).min(20) } else { s.stuck };
        }
        std::mem::take(&mut c.shots)
    });
    let owners: Vec<(i32, Option<Pose>)> = client(|c| c.seen.iter().map(|(id, s)| (*id, s.now.owner)).collect::<Vec<_>>()).into_iter().map(|(id, o)| (id, pose_of(&*host, o))).collect();
    client(|c| {
        for (id, now) in owners {
            if let Some(s) = c.seen.get_mut(&id) {
                s.owner = now.map(|n| (s.owner.map_or(n, |o| o.1), n));
            }
        }
    });
    for s in shots {
        // `basicShoot`.
        let right = potato::right_hand(&*host, s.main);
        client(|c| {
            c.reload = s.reload;
            c.hands[usize::from(right)] = Recoil { now: 0.2, still: false, ..c.hands[usize::from(right)] };
        });
        let Some(at) = first_person(&*host) else { continue };
        let Some(look) = host.local_player().and_then(|p| p.entity().view_vector(&*host)) else { continue };
        let mut i = 0;
        while f64::from(i) < fx::rand() * 4.0 {
            let m = potato::offset_randomly(DVec3::from_array(look), 0.5);
            if let Some(k) = potato::air() {
                host.add_particle(&mod_api::ParticleOptions::simple(k), at.to_array(), m.to_array());
            }
            i += 1;
        }
    }
}

/// The camera's right, up and back.
pub(super) fn axes(yaw: f32, pitch: f32) -> DMat3 {
    let back = -crate::package::look_angle(yaw, pitch);
    let (s, c) = f64::from(yaw).to_radians().sin_cos();
    let right = DVec3::new(-c, 0.0, -s);
    DMat3::from_cols(right, back.cross(right), back)
}

/// `getFirstPersonFocusPos`: a point of the hand's view, with its own field of view, in the world.
fn first_person(host: &dyn ClientHost) -> Option<DVec3> {
    first_person_at(host, client(|c| c.focus))
}

pub(super) fn first_person_at(host: &dyn ClientHost, p: DVec3) -> Option<DVec3> {
    let cam = host.camera()?;
    let fov = f64::from(cam.fov_degrees);
    let wider = (fov / 2.0).to_radians().tan() / 35f64.to_radians().tan();
    let p = DVec3::new(p.x * wider, p.y * wider, p.z) * (100.0 / fov);
    Some(DVec3::from_array(cam.position) + axes(cam.yaw, cam.pitch) * p)
}

/// Where the rope of a lone plunger ends in the hand of a player seen from outside.
fn in_hand((a, b): &(Pose, Pose), t: f64) -> DVec3 {
    let angle = |x: f32, y: f32| x + ((y - x + 180.0).rem_euclid(360.0) - 180.0) * t as f32;
    let (head, pitch, body) = (angle(a.1, b.1), a.2 + (b.2 - a.2) * t as f32, angle(a.3, b.3));
    let steep = (pitch / 90.0).abs();
    let yaw = head + (body - head) * steep;
    a.0.lerp(b.0, t) + DVec3::Y * 1.28 + crate::package::look_angle(yaw, pitch) * 0.875 + crate::package::look_angle(yaw + 90.0, 0.0) * (f64::from(steep) * 0.325)
}


/// A plunger in this frame: its middle, where it points away from, a direction across, its turn.
struct Shown {
    at: DVec3,
    normal: DVec3,
    across: DVec3,
    turn: DQuat,
}

/// `Direction.getRotation`.
fn rotation(face: IVec3) -> DQuat {
    let x = DQuat::from_rotation_x(std::f64::consts::FRAC_PI_2);
    let z = |deg: f64| x * DQuat::from_rotation_z(deg.to_radians());
    match face.to_array() {
        [0, 1, 0] => DQuat::IDENTITY,
        [0, -1, 0] => DQuat::from_rotation_x(std::f64::consts::PI),
        [0, 0, -1] => z(180.0),
        [-1, 0, 0] => z(90.0),
        [1, 0, 0] => z(-90.0),
        _ => x,
    }
}

fn shown(s: &Seen, partial: f32) -> Shown {
    // Pieces of a broken structure share one plot, so the block says whose the plunger is; it sits
    // a little outside of it itself.
    let on = |n: &Net, p: DVec3| {
        let cell = if n.stuck { IVec3::new(n.cx, n.cy, n.cz) } else { p.floor().as_ivec3() };
        DVec3::from_array(bodies::shown_on(cell, p.to_array(), partial))
    };
    let world = |n: &Net| on(n, DVec3::new(n.x, n.y, n.z));
    let at = world(&s.old).lerp(world(&s.now), f64::from(partial));
    if s.now.stuck {
        let face = IVec3::new(s.now.fx, s.now.fy, s.now.fz);
        let here = DVec3::new(s.now.x, s.now.y, s.now.z);
        let o = world(&s.now);
        let dir = |v: DVec3| on(&s.now, here + v) - o;
        let body = DQuat::from_mat3(&DMat3::from_cols(dir(DVec3::X), dir(DVec3::Y), dir(DVec3::Z))).normalize();
        let across = if face.y == 0 { DVec3::Y } else { DVec3::NEG_Z };
        Shown { at, normal: body * face.as_dvec3(), across: body * across, turn: body * rotation(face) }
    } else {
        let mix = |a: f32, b: f32| f64::from(a + ((b - a + 180.0).rem_euclid(360.0) - 180.0) * partial).to_radians();
        let (yaw, pitch) = (mix(s.old.yaw, s.now.yaw), mix(s.old.pitch, s.now.pitch));
        let (sy, cy) = yaw.sin_cos();
        let (sp, cp) = pitch.sin_cos();
        let quarter = std::f64::consts::FRAC_PI_2;
        Shown {
            at,
            normal: -DVec3::new(sy * cp, sp, cy * cp),
            across: -DVec3::new(cy * cp, sp, -sy * cp),
            turn: DQuat::from_rotation_y(yaw - quarter) * DQuat::from_rotation_z(pitch) * DQuat::from_rotation_z(quarter),
        }
    }
}

/// The rope's waves after a shot, `j` blocks along.
fn wave(time: f64, j: f64, way: DVec3, calm: f64, share: f64) -> DVec3 {
    let free = DVec3::ONE - way.abs();
    let one = DVec3::new((time / 10.0 + j).cos(), (time / 10.0 + j).cos(), (time / 10.0 + j / 2.0).cos()) * free;
    let two = DVec3::new(2.0, 1.0, 1.0) * (time / 10.0 + j / 4.0).sin() * free;
    (one + two) * calm * (1.0 - (2.0 * share - 1.0).powi(2))
}

/// `CatmulRomSpline.generateSpline`.
fn spline(p: &[DVec3], steps: usize) -> Vec<DVec3> {
    let mut out = Vec::with_capacity(p.len() * steps);
    for w in p.windows(4) {
        for j in 0..steps {
            let t = j as f64 / steps as f64;
            let (t2, t3) = (t * t, t * t * t);
            out.push(w[0] * (-0.5 * t3 + t2 - 0.5 * t) + w[1] * (1.5 * t3 - 2.5 * t2 + 1.0) + w[2] * (-1.5 * t3 + 2.0 * t2 + 0.5 * t) + w[3] * (0.5 * t3 - 0.5 * t2));
        }
    }
    out
}

/// Length of rope one of the eight slices of its texture covers.
const SLICE: f64 = 1.0 / 8.0 / 1.0625;

/// A line in pieces of one slice each: which slice, from, to.
fn slices(line: &[DVec3]) -> Vec<(usize, DVec3, DVec3)> {
    let (mut out, mut done, mut k) = (Vec::new(), 0.0, 0);
    for w in line.windows(2) {
        let len = w[0].distance(w[1]);
        let mut at = 0.0;
        while len - at > 1e-5 && out.len() < 16_000 {
            let step = (SLICE - done).min(len - at);
            out.push((k % 8, w[0].lerp(w[1], at / len), w[0].lerp(w[1], (at + step) / len)));
            at += step;
            done += step;
            if done >= SLICE - 1e-9 {
                (done, k) = (0.0, k + 1);
            }
        }
    }
    out
}

fn instance(host: &dyn ClientHost, m: DAffine3, light: mod_api::LightCoords) -> mod_api::ModelInstance {
    let _ = host;
    let mut t = [0.0f32; 12];
    for i in 0..3 {
        for k in 0..3 {
            t[i * 4 + k] = m.matrix3.col(k)[i] as f32;
        }
    }
    mod_api::ModelInstance::new(m.translation.to_array(), t, 0xFFFF_FFFF, light, mod_api::Overlay::NONE)
}

/// `calculateOrientation`: a piece of rope along +Y of its model.
fn along(a: DVec3, b: DVec3) -> DAffine3 {
    let d = b - a;
    let len = d.length();
    let yaw = DQuat::from_rotation_y(d.x.atan2(d.z)) * DQuat::from_rotation_x((d.y / len).clamp(-1.0, 1.0).acos());
    DAffine3::from_translation(a) * DAffine3::from_quat(yaw) * DAffine3::from_scale(DVec3::new(1.0, len, 1.0)) * DAffine3::from_translation(DVec3::new(-0.5, 0.0, -0.5))
}

/// `LaunchedPlungerEntityRenderer`.
pub(super) fn draw_world(host: &dyn ClientHost, draw: &mut dyn mod_api::WorldDrawContext, partial: f32) {
    if client(|c| c.seen.is_empty()) {
        return;
    }
    let me_first = host.camera_type().is_first_person();
    let hand = first_person(host);
    let mut lots: Vec<Vec<(DAffine3, DVec3)>> = vec![Vec::new(); MODELS.len()];
    client(|c| {
        for s in c.seen.values() {
            let own = shown(s, partial);
            let pos = own.at + own.normal * TETHER;
            let other = c.seen.get(&s.now.other);
            let target = match other {
                Some(o) => {
                    let o = shown(o, partial);
                    Some(o.at + o.normal * TETHER)
                }
                None if s.now.linked => None,
                None if s.now.owner == c.me && me_first => hand,
                None => s.owner.as_ref().map(|o| in_hand(o, f64::from(partial))),
            };
            if let Some(end) = target.filter(|_| s.now.first || other.is_none()) {
                let time = f64::from(s.ticks) + f64::from(partial);
                let plunged = if s.stuck > 0 { f64::from(s.stuck) + f64::from(partial) } else { 0.0 };
                let calm = (1.0 - time / 40.0 - plunged / 8.0).max(0.0);
                let (way, length) = (end - pos, own.at.distance(end));
                let mut points = vec![pos];
                let mut j = 0.01;
                while length < 1000.0 && j < length {
                    let share = j / length;
                    points.push(pos + way * share - wave(time + f64::from(s.offset), j, way.normalize_or_zero(), calm, share));
                    j += 0.5;
                }
                points.extend([end, end]);
                for (k, a, b) in slices(&spline(&points, 4)) {
                    lots[4 + k].push((along(a, b), a));
                }
            }
            let target = target.unwrap_or(DVec3::ZERO);
            let to = (target - pos).normalize_or_zero();
            let angle = if s.now.stuck { own.normal.dot(own.across.cross(to)).atan2(own.across.dot(to)) + std::f64::consts::FRAC_PI_2 } else { 0.0 };
            let m = DAffine3::from_translation(own.at)
                * DAffine3::from_quat(own.turn * DQuat::from_rotation_x(-std::f64::consts::FRAC_PI_2))
                * DAffine3::from_scale(DVec3::splat(1.75))
                * DAffine3::from_translation(DVec3::Z * 0.15625)
                * DAffine3::from_quat(DQuat::from_rotation_z(std::f64::consts::FRAC_PI_2));
            let joint = m * DAffine3::from_quat(DQuat::from_rotation_z(angle));
            let spool = joint * DAffine3::from_translation(DVec3::Z * 0.1875) * DAffine3::from_quat(DQuat::from_rotation_x((pos.distance(target) * 90.0 * 2.6).to_radians()));
            for (k, m) in [(1, m), (2, joint), (3, spool)] {
                lots[k].push((m, pos));
            }
        }
    });
    for (name, lot) in MODELS.iter().zip(lots) {
        let Some(model) = crate::create::model_ref(name).filter(|_| !lot.is_empty()) else { continue };
        let list: Vec<_> = lot.iter().take(16_000).map(|(m, at)| instance(host, *m, crate::rope::light_at(host, *at))).collect();
        let _ = draw.draw_model_instances(model, &list);
    }
}

/// `canAttackBlock` of the launcher and the potato cannon: no block is hit with them.
pub(crate) fn spares_blocks(host: &dyn ClientHost) -> bool {
    let Some(p) = host.local_player() else { return false };
    let held = LivingRef::new(p.entity()).hand_item(host, Hand::Main);
    held.is_some_and(|s| is_launcher(host, Some(&s)) || s.item().id(host) == potato::CANNON)
        && (crate::client::aimed().is_some() || matches!(host.crosshair_target(), Some(mod_api::CrosshairTarget::Block { .. })))
}

/// A plunger hit by the player: it goes.
pub(crate) fn client_input(host: &mut dyn ClientHost, e: &mod_api::InteractionKeyMappingTriggeredEvent) -> bool {
    if e.key != mod_api::InteractionKey::Attack || client(|c| c.seen.is_empty()) {
        return false;
    }
    let Some(p) = host.local_player() else { return false };
    let (Some(eye), Some(look), Some(level)) = (p.entity().eye_position(&*host), p.entity().view_vector(&*host), p.level(&*host)) else { return false };
    let (eye, look) = (DVec3::from_array(eye), DVec3::from_array(look));
    let reach = if p.is_creative(&*host) == Some(true) { 5.0 } else { 3.0 };
    let hit = client(|c| {
        let near = |s: &Seen| {
            let at = shown(s, 1.0).at;
            let size = DVec3::splat(0.25);
            let d = (at - eye).dot(look).clamp(0.0, reach);
            // The box has the world's axes, or its contraption's; half a pixel apart at most.
            let q = (eye + look * d - at).abs();
            q.cmple(size).all().then_some(d)
        };
        c.seen.values().filter_map(|s| Some((near(s)?, s.now.id))).min_by(|a, b| a.0.total_cmp(&b.0))
    });
    let Some((d, id)) = hit else { return false };
    let to = eye + look * (d - 0.3).max(0.0);
    let wall = level.clip(&*host, eye.to_array(), to.to_array(), mod_api::ClipBlock::Outline, mod_api::ClipFluid::None).is_some_and(|c| !c.miss);
    if wall || crate::client::aimed().is_some_and(|a| a.distance < d - 0.3) {
        return false;
    }
    if e.attempt == mod_api::InteractionAttempt::Press && let Some(t) = HIT.get() {
        let _ = t.send(host, &Hit { id });
    }
    true
}

/// `PlungerLauncherItemRenderer`: a plunger on the launcher, `at` 1 or -1 to the side, drawn back by `back`.
fn loaded(at: f64, back: f64) -> [(&'static str, DVec3); 3] {
    let p = DVec3::new(0.125 * at, -0.0625, -0.3125 - back / 12.0);
    [(BODY, p), (JOINT, p), (SPOOL, p + DVec3::Z * 0.1875)]
}

/// Everywhere but in the player's own view: with both plungers.
struct Model;

impl mod_api::SpecialModelRenderer for Model {
    fn extract(&self, _host: &dyn ClientHost, _stack: &ItemStack, _config: &Tag) -> Result<Vec<mod_api::SpecialModelPart>, String> {
        let part = |name: &str, by: DVec3| {
            let t = (DVec3::splat(0.5) + (by + DVec3::Z * 0.15) * 0.8).as_vec3();
            mod_api::SpecialModelPart::new(name).with_transform([0.8, 0.0, 0.0, t.x, 0.0, 0.8, 0.0, t.y, 0.0, 0.0, 0.8, t.z])
        };
        Ok(std::iter::once((ITEM, DVec3::splat(-0.5))).chain(loaded(1.0, 0.0)).chain(loaded(-1.0, 0.0)).map(|(n, p)| part(n, p)).collect())
    }
}

pub(crate) fn register_renderer(e: &mut mod_api::RegisterSpecialModelRendererEvent<'_>) {
    e.renderers.register(ID.to_string(), std::sync::Arc::new(Model));
}

/// Draws and keeps where it is.
pub(super) struct Pen<'a> {
    pub(super) draw: &'a mut dyn BlockEntityDrawContext,
    pub(super) at: DAffine3,
}

impl<'a> Pen<'a> {
    pub(super) fn new(draw: &'a mut dyn BlockEntityDrawContext) -> Self {
        Pen { draw, at: DAffine3::IDENTITY }
    }
    pub(super) fn go(&mut self, v: DVec3) {
        self.draw.translate(v.as_vec3().to_array());
        self.at *= DAffine3::from_translation(v);
    }
    pub(super) fn turn(&mut self, axis: DVec3, degrees: f32) {
        self.draw.rotate_about(axis.as_vec3().to_array(), degrees, [0.0; 3]);
        self.at *= DAffine3::from_quat(DQuat::from_axis_angle(axis, f64::from(degrees).to_radians()));
    }
    pub(super) fn scale(&mut self, k: f64) {
        self.draw.scale([k as f32; 3]);
        self.at *= DAffine3::from_scale(DVec3::splat(k));
    }
    pub(super) fn model(&mut self, name: &str, at: DVec3) {
        self.draw.push();
        self.draw.translate(at.as_vec3().to_array());
        if let Some(m) = crate::create::model_ref(name) {
            let _ = self.draw.model(m, 0xFFFF_FFFF);
        }
        self.draw.pop();
    }
}

/// `ShootableGadgetRenderHandler.onRenderPlayerHand`; the hand itself has no size here.
pub(crate) fn render_hand(host: &dyn ClientHost, e: &mut mod_api::RenderHandEvent<'_, '_>) -> Flow {
    let render = &*e.render;
    if !is_launcher(host, render.stack) {
        return Flow::Continue;
    }
    let right = potato::right_hand(host, render.hand == Hand::Main);
    let (hand, waiting, reload) = client(|c| (c.hands[usize::from(right)], c.seen.values().any(|s| s.now.owner == c.me && !s.now.linked), c.reload));
    let recoil = hand.old + (hand.now - hand.old) * render.partial;
    let equip = if hand.now > 0.01 || hand.still { 0.0 } else { render.equip };
    let flip = if right { 1.0 } else { -1.0 };
    let swing = render.swing;
    let pi = std::f32::consts::PI;
    let root = swing.sqrt();
    let wait = host.local_held_cooldown_percent(render.hand).unwrap_or(0.0);
    let mut pen = Pen { draw: &mut *e.draw, at: DAffine3::IDENTITY };
    pen.draw.push();
    let x = -0.3 * (root * pi).sin() + 0.64 - 0.1;
    let y = 0.4 * (root * pi * 2.0).sin() - 0.4 + equip * -0.6;
    let z = -0.4 * (swing * pi).sin() - 0.72 - 0.1 + recoil;
    pen.go(DVec3::new(flip * f64::from(x), f64::from(y), f64::from(z)));
    pen.turn(DVec3::Y, flip as f32 * (root * pi).sin() * 70.0);
    pen.turn(DVec3::Z, flip as f32 * (swing * swing * pi).sin() * -20.0);
    // `transformTool`, then the model's own `firstperson` display.
    pen.go(DVec3::new(flip * -0.1, 0.05, 0.14));
    pen.turn(DVec3::X, recoil * 80.0);
    pen.go(DVec3::new(flip * 1.13, 3.2, 1.13) / 16.0);
    pen.scale(0.8);
    pen.go(DVec3::Z * 0.15);
    pen.model(ITEM, DVec3::splat(-0.5));
    let slide = |from: f32, to: f32| if wait > 0.0 && reload { f64::from(((wait - from) / (to - from)).clamp(0.0, 1.0)).powi(3) } else { 0.0 };
    let mut list = Vec::new();
    if !waiting && wait <= 0.4 {
        list.extend(loaded(-1.0, slide(0.1, 0.4)));
    }
    if waiting || wait <= 0.6 {
        list.extend(loaded(1.0, slide(0.3, 0.6)));
    }
    for (name, at) in list {
        pen.model(name, at);
    }
    let focus = pen.at.transform_point3(DVec3::new(0.125, -0.0625, -0.25));
    pen.draw.pop();
    client(|c| c.focus = focus);
    Flow::Cancel
}

/// `getArmPose`.
pub(crate) fn arm_pose(host: &dyn ClientHost, e: &mod_api::GetArmPoseEvent<'_>) -> Option<mod_api::ArmPose> {
    is_launcher(host, Some(e.stack)).then_some(mod_api::ArmPose::CrossbowHold)
}

pub(super) fn register(r: &mut dyn Registrar) {
    let k = r.item_key(ID);
    r.item_part(k, Launcher);
    // `canAttackBlock`: neither breaks blocks of a structure while the button is held.
    for gun in [ID, potato::CANNON] {
        crate::api::clicks::no_mining(gun, false);
    }
    bodies::on_tick(bodies_tick);
    bodies::on_moved(moved);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_late_state_does_not_halt_the_flight() {
        let mut inbox = Inbox::default();
        // How many states arrive before each tick.
        let shown: Vec<bool> = [1, 1, 1, 0, 2, 1, 0, 2, 1].into_iter().map(|n| {
            (0..n).for_each(|_| inbox.push(Vec::new()));
            inbox.next(true).is_some()
        }).collect();
        assert_eq!(shown, [false, true, true, true, true, true, true, true, true]);
    }

    #[test]
    fn the_pull_ends_twelve_blocks_away() {
        let near = pull(DVec3::X * 3.0, 0.5);
        assert!((near.x - 3.0 * 40.0 * 0.07 * bodies::TICK * 2.0).abs() < 1e-9);
        assert_eq!(pull(DVec3::X * 12.0, 0.5), pull(DVec3::X * 50.0, 0.5));
        assert_eq!(pull(DVec3::ZERO, 0.5), DVec3::ZERO);
        assert_eq!(pull(DVec3::X, 0.0), DVec3::ZERO);
    }

    #[test]
    fn the_plunger_points_away_from_its_block() {
        let out = DQuat::from_rotation_x(-std::f64::consts::FRAC_PI_2) * DVec3::Z;
        for f in [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
            assert!((rotation(f) * out - f.as_dvec3()).length() < 1e-9, "{f}");
        }
    }

    #[test]
    fn a_flying_one_trails_its_rope() {
        for v in [DVec3::X, DVec3::Z, DVec3::new(1.0, 2.0, -3.0), DVec3::new(-2.0, -1.0, 0.5)] {
            let (yaw, pitch) = heading(v);
            let n = Net { id: 1, owner: 0, first: true, linked: false, other: -1, stuck: false, x: 0.0, y: 0.0, z: 0.0, fx: 0, fy: 0, fz: 0, cx: 0, cy: 0, cz: 0, yaw, pitch };
            let s = shown(&Seen { old: n.clone(), now: n, ticks: 0, stuck: 0, offset: 0.0, owner: None }, 0.0);
            assert!((s.normal + v.normalize()).length() < 1e-5);
            let out = s.turn * DQuat::from_rotation_x(-std::f64::consts::FRAC_PI_2) * DVec3::Z;
            assert!((out - s.normal).length() < 1e-5, "{out} {}", s.normal);
        }
    }

    #[test]
    fn rope_is_cut_along_its_texture() {
        let line = [DVec3::ZERO, DVec3::X * 0.3, DVec3::X * 2.0];
        let cut = slices(&line);
        let whole: f64 = cut.iter().map(|(_, a, b)| a.distance(*b)).sum();
        assert!((whole - 2.0).abs() < 1e-6);
        assert!(cut.iter().all(|(k, a, b)| *k < 8 && a.distance(*b) <= SLICE + 1e-9));
        let m = along(DVec3::ONE, DVec3::new(2.0, 3.0, 0.0));
        assert!((m.transform_point3(DVec3::new(0.5, 1.0, 0.5)) - DVec3::new(2.0, 3.0, 0.0)).length() < 1e-9);
    }

    #[test]
    fn view_axes_look_ahead() {
        let m = axes(0.0, 0.0);
        assert!((m * DVec3::NEG_Z - DVec3::Z).length() < 1e-6 && (m * DVec3::X - DVec3::NEG_X).length() < 1e-6 && (m * DVec3::Y - DVec3::Y).length() < 1e-6);
    }
}
