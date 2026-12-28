//! `HandleBlock`: held, it pulls the player to it, or the contraption to the player.

use super::*;
use crate::api::hold::{self, Hold};
use mod_api::PlayerRef;

pub(super) const HOLDERS: &str = "PbHolders";
/// `handleMaxForce`, `CONSTRAINT_STIFFNESS`, `CONSTRAINT_DAMPING` and the angular damping.
const STIFFNESS: f64 = 240.0;
const DAMPING: f64 = 30.0;
const TWIST: f64 = 4.5;

pub(super) fn is_handle(block: &str) -> bool {
    block.starts_with("simulated:") && block.ends_with("_handle")
}

pub(super) const COLORS: [&str; 16] =
    ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"];

fn facing(s: &State<'_>) -> Direction {
    s.facing().unwrap_or(Direction::Up)
}

/// `getGrabCenter`.
fn grip(pos: IVec3, facing: Direction) -> DVec3 {
    pos.as_dvec3() + 0.5 - vec(facing).as_dvec3() * 0.1875
}

// ───────────────────────── server ─────────────────────────

struct Holder {
    player: PlayerRef,
    entity: i32,
    /// How far ahead the contraption is held; none pulls the player instead.
    range: Option<f64>,
    /// Stands on that very contraption: it cannot be moved from there.
    aboard: bool,
    /// The player's own game says it stands, also on another contraption.
    firm: bool,
    left: u32,
}

type Held = HashMap<Cell, (Direction, HashMap<u128, Holder>)>;

static HELD: LazyLock<Mutex<Held>> = LazyLock::new(Default::default);

fn held<R>(f: impl FnOnce(&mut Held) -> R) -> R {
    f(&mut HELD.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(super) fn clear_server() {
    held(HashMap::clear);
}

pub(super) fn output(dim: &str, pos: IVec3) -> i32 {
    if held(|m| m.get(&(dim.to_owned(), pos)).is_some_and(|h| !h.1.is_empty())) { 15 } else { 0 }
}

/// `UpdatePlayerUsingHandlePacket`: `a` lets go, `b` tells the player stands on the contraption, the
/// range is in the text.
pub(super) fn update(host: &mut dyn ServerHost, level: LevelRef, player: PlayerRef, pos: IVec3, state: &str, m: &crate::createui::UiMsg) {
    let (Some(dim), uuid) = (level.dimension().id(&*host), player.uuid()) else { return };
    let key = (dim.as_str().to_owned(), pos);
    if m.a != 0 {
        held(|h| if let Some(h) = h.get_mut(&key) {
            h.1.remove(&uuid);
        });
        return;
    }
    let range = m.state.parse::<f64>().ok().filter(|r| r.is_finite() && *r > 0.0).map(|r| r.min(2.5));
    let entity = player.entity().id() as i32;
    let holder = Holder { player, entity, range, aboard: m.b & 1 != 0, firm: m.b & 2 != 0, left: 20 };
    let before = held(|h| h.entry(key).or_insert_with(|| (facing(&State::new(state)), HashMap::new())).1.insert(uuid, holder));
    if before.is_none() {
        awards::stat(host, player, "interact_with_handle");
    }
    awards::award(host, player, "get_a_grip");
    if player.entity().fall_distance(&*host).is_some_and(|d| d > 64.0) {
        awards::award(host, player, "got_a_grip");
    }
}

pub(super) fn tick(t: &mut Ticked<'_>) {
    let s = State::new(t.state);
    // `canSurvive`: anything it can be screwed to.
    let behind = t.pos - vec(facing(&s));
    if state_at(&*t.host, t.level, behind).is_some_and(|b| matches!(kinetics::block_of(&b), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air" | "minecraft:water" | "minecraft:lava")) {
        let _ = t.level.destroy_block(t.host, t.pos.to_array(), true, None, false);
        return;
    }
    let key = (t.dim.to_owned(), t.pos);
    let (ids, hanging) = held(|m| {
        let Some(h) = m.get_mut(&key) else { return (Vec::new(), Vec::new()) };
        h.1.retain(|_, p| {
            p.left = p.left.saturating_sub(1);
            p.left > 0
        });
        let mut ids: Vec<i32> = h.1.values().map(|p| p.entity).collect();
        ids.sort_unstable();
        let hanging: Vec<PlayerRef> = h.1.values().filter(|p| p.range.is_none()).map(|p| p.player).collect();
        if h.1.is_empty() {
            m.remove(&key);
        }
        (ids, hanging)
    });
    for p in hanging {
        let _ = p.entity().reset_fall_distance(t.host);
    }
    let was = !matches!(t.data.get(&HOLDERS.into()), None) && t.data.get(&HOLDERS.into()) != Some(&Tag::IntArray(Vec::new().into()));
    let now = !ids.is_empty();
    if now || was {
        t.put(HOLDERS, Tag::IntArray(ids.into()), true);
    }
    if now != was {
        t.update(t.state, &[t.pos]);
    }
}

/// `HandleConstraint.physicsTick`: a soft joint between the handle and a point before the player's eyes.
pub(super) fn bodies_tick(host: &mut dyn ServerHost, b: &mut Bodies<'_>) {
    let pulls: Vec<(IVec3, Direction, PlayerRef, f64, bool)> = held(|m| {
        m.iter()
            .filter(|((d, _), _)| d == b.dimension)
            .flat_map(|((_, p), (f, h))| h.values().filter(|h| !h.aboard).filter_map(|h| Some((*p, *f, h.player, h.range?, h.firm))))
            .collect()
    });
    for (pos, facing, player, range, h_firm) in pulls {
        let Some(body) = b.at(pos.to_array()) else { continue };
        let e = player.entity();
        let flying = player.abilities(&*host).is_some_and(|a| a.flying);
        let firm = flying
            || e.on_ground(&*host) == Some(true)
            || e.is_in_water(&*host) == Some(true)
            || mod_api::LivingRef::new(e).is_climbing(&*host) == Some(true)
            || h_firm;
        let (Some(eye), Some(look), Some(at)) = (e.eye_position(&*host), e.view_vector(&*host), b.to_world(body, grip(pos, facing).to_array())) else { continue };
        let goal = DVec3::from_array(eye) + DVec3::from_array(look) * range.max(2.0);
        let away = goal - DVec3::from_array(at);
        // Reach and two blocks more.
        if !firm || away.length() > 6.5 {
            continue;
        }
        let v = DVec3::from_array(b.velocity(body, at));
        let dt = bodies::TICK;
        let change = soft(away, v, dt);
        if change.length_squared() > 1e-12 {
            let weight = b.inverse_mass(body, at, change.to_array()).max(1e-9);
            let push = (change / weight).clamp_length_max(crate::cfg::SIM_HANDLE_MAX_FORCE.wide() * dt);
            b.push(body, push.to_array(), at);
        }
        let w = DVec3::from_array(b.angular_velocity(body));
        if w.length_squared() > 1e-12 {
            let weight = b.inverse_inertia(body, w.to_array()).max(1e-9);
            let slow = w * (1.0 / (1.0 + TWIST * dt) - 1.0);
            b.twist(body, (slow / weight).clamp_length_max(crate::cfg::SIM_HANDLE_MAX_FORCE.wide() * dt).to_array());
        }
    }
}

/// The change of speed a damped spring makes in a step, solved at its end.
fn soft(away: DVec3, v: DVec3, dt: f64) -> DVec3 {
    (v + away * (STIFFNESS * dt)) / (1.0 + DAMPING * dt + STIFFNESS * dt * dt) - v
}

// ───────────────────────── client ─────────────────────────

/// `ClientHandleHandler`.
#[derive(Clone, Copy)]
struct Mine {
    pos: IVec3,
    range: f64,
    moving: bool,
    /// Forward and back, from the last movement input.
    keys: (bool, bool),
}

static MINE: Mutex<Option<Mine>> = Mutex::new(None);

fn mine<R>(f: impl FnOnce(&mut Option<Mine>) -> R) -> R {
    f(&mut MINE.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(super) fn clear() {
    mine(|m| *m = None);
}

fn send(host: &dyn ClientHost, pos: IVec3, range: Option<f64>, stop: bool) {
    let mut m = crate::createui::UiMsg::at(crate::createui::UI_SIM, pos);
    m.a = i32::from(stop);
    m.b = i32::from(bodies::standing_on(pos.to_array())) | i32::from(host.local_is_on_ground()) << 1;
    m.state = range.map(|r| r.to_string()).unwrap_or_default();
    ui::send(m);
}

fn reach(host: &dyn ClientHost) -> f64 {
    host.local_player().and_then(|p| mod_api::LivingRef::new(p.entity()).attribute_value(host, "minecraft:block_interaction_range")).unwrap_or(4.5).min(5.0)
}

/// `canInteractWithHandle`.
fn free(item: &str) -> bool {
    item.is_empty() || item == "minecraft:air" || item == "create:extendo_grip"
}

fn grip_seen(host: &dyn ClientHost, pos: IVec3) -> Option<DVec3> {
    let level = host.local_player()?.entity().level(host)?;
    let s = state_at(host, level, pos).filter(|s| is_handle(kinetics::block_of(s)))?;
    Some(DVec3::from_array(bodies::shown(grip(pos, facing(&State::new(&s))).to_array())))
}

struct Grab;

impl Hold for Grab {
    fn start(&self, host: &dyn ClientHost, pos: [i32; 3], item: &str) -> bool {
        let Some(player) = host.local_player().filter(|_| free(item)) else { return false };
        let pos = IVec3::from_array(pos);
        let (Some(at), Some(eye)) = (grip_seen(host, pos), player.entity().eye_position(host)) else { return false };
        let range = at.distance(DVec3::from_array(eye)).min(reach(host));
        let moving = player.entity().is_shift_key_down(host) == Some(true);
        mine(|m| *m = Some(Mine { pos, range, moving, keys: (false, false) }));
        send(host, pos, Some(range), false);
        true
    }

    fn turn(&self, _host: &dyn ClientHost, _yaw: f64, _pitch: f64) -> bool {
        false
    }

    fn stop(&self, host: &dyn ClientHost, pos: [i32; 3], _released: bool) {
        send(host, IVec3::from_array(pos), None, true);
        clear();
    }

    fn scroll(&self, host: &dyn ClientHost, by: f64) -> bool {
        let far = reach(host);
        mine(|m| if let Some(m) = m {
            m.range = (m.range + by).clamp(1.0, far);
        });
        true
    }

    fn catches(&self) -> bool {
        true
    }
}

pub(crate) fn movement_input(e: &mod_api::MovementInputEvent) {
    mine(|m| if let Some(m) = m {
        m.keys = (e.forward_key, e.backward_key);
    });
}

/// The speed that brings the eyes to where the handle is held.
fn swing(eye: DVec3, look: DVec3, at: DVec3, range: f64, v: DVec3) -> DVec3 {
    let goal = at - look * (range * 0.4 + (-look.y).max(0.0));
    v * 0.25 + (goal - eye).clamp_length_max(2.0) * 0.3
}

/// `activeTick`.
pub(super) fn client_tick(host: &mut dyn ClientHost) {
    let Some(m) = mine(|m| *m) else { return };
    let Some(player) = host.local_player() else { return clear() };
    let Some(at) = grip_seen(&*host, m.pos) else { return };
    if m.moving || host.local_is_flying() {
        return send(&*host, m.pos, Some(m.range), false);
    }
    let far = reach(&*host);
    let range = (m.range + 0.5 * f64::from(i32::from(m.keys.1) - i32::from(m.keys.0))).clamp(1.0, far);
    mine(|m| if let Some(m) = m {
        m.range = range;
    });
    send(&*host, m.pos, None, false);
    let e = player.entity();
    if let (Some(eye), Some(look), Some(v)) = (e.eye_position(&*host), e.view_vector(&*host), e.velocity(&*host)) {
        let v = swing(DVec3::from_array(eye), DVec3::from_array(look), at, range, DVec3::from_array(v));
        host.set_local_player_velocity(v.to_array());
    }
}

/// Who holds a handle that is drawn.
pub(super) fn seen(data: &Compound) {
    if let Some(Tag::IntArray(ids)) = data.get(&HOLDERS.into()) {
        client(|c| {
            let seen = c.ticks;
            c.holders.extend(ids.iter().map(|id| (*id, seen)));
        });
    }
}

/// `PlayerHoldingHandleRenderer.setHangingPose`: both arms ahead, with the head. A hand that holds a
/// handle is empty, and the game asks for no arm pose of an empty hand.
pub(crate) fn pose(e: &mut mod_api::LivingModelPosedEvent<'_>) {
    if !client(|c| c.holders.get(&(e.entity.id as i32)).is_some_and(|t| c.ticks <= t + 2)) {
        return;
    }
    let Some(head) = e.model.pose_by_name("head") else { return };
    let up = head.x_rot - 80.0f32.to_radians();
    let side = 15.0f32.to_radians();
    if let Some(mut arm) = e.model.pose_by_name("right_arm") {
        (arm.x_rot, arm.y_rot) = (up, -side);
        let _ = e.model.set_pose_by_name("right_arm", arm);
    }
    if let Some(mut arm) = e.model.pose_by_name("left_arm") {
        (arm.x_rot, arm.y_rot, arm.z_rot) = (up, side, 0.0);
        let _ = e.model.set_pose_by_name("left_arm", arm);
    }
}

pub(super) fn register() {
    for b in blocks() {
        hold::register(&b, Grab);
        crate::api::contraptions::BlockRules::new().attached_to(|s, d| s.facing() == Some(crate::api::opposite(d))).takes_support().register(&b);
    }
}

pub(super) fn blocks() -> Vec<String> {
    COLORS.iter().chain(&["iron", "copper"]).map(|c| format!("simulated:{c}_handle")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_settles() {
        let (mut x, mut v) = (DVec3::new(0.0, 2.0, 0.0), DVec3::ZERO);
        for _ in 0..60 {
            v += soft(-x, v, 0.05);
            x += v * 0.05;
        }
        assert!(x.length() < 0.01 && v.length() < 0.01, "{x} {v}");
    }

    #[test]
    fn hanging_player_comes_to_the_handle() {
        let at = DVec3::new(0.0, 5.0, 0.0);
        let (mut eye, mut v) = (DVec3::new(3.0, 5.0, 0.0), DVec3::ZERO);
        for _ in 0..40 {
            v = swing(eye, DVec3::NEG_X, at, 2.0, v);
            eye += v;
        }
        assert!((eye - DVec3::new(0.8, 5.0, 0.0)).length() < 0.05, "{eye}");
        assert_eq!(blocks().len(), 18);
        assert!(is_handle("simulated:light_gray_handle") && !is_handle("create:red_valve_handle"));
    }
}
