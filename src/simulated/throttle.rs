//! `ThrottleLeverBlock`: a lever that is held and moved with the mouse.

use super::*;
use crate::api::hold::{self, Hold};
use mod_api::{DrawContext, ParticleOptions};
use rapier3d_f64::glamx::DAffine3;
use std::time::Instant;

pub(super) const STATE: &str = "State";
const TIMER: &str = "ChangeTimer";
const HANDLE: &str = "simulated:block/throttle_lever/handle";
const BUTTON: &str = "simulated:block/throttle_lever/button";
const DIODE: &str = "simulated:block/throttle_lever/diode";

/// `getConnectedDirection`: away from what it stands on.
pub(super) fn connected(s: &State<'_>) -> Direction {
    match s.get("face") {
        Some("floor") => Direction::Up,
        Some("ceiling") => Direction::Down,
        _ => s.facing().unwrap_or(Direction::North),
    }
}

pub(super) fn tick(t: &mut Ticked<'_>) {
    let s = State::new(t.state);
    let on = connected(&s);
    let below = (t.pos - vec(on)).to_array();
    if t.level.block_face_sturdy(&*t.host, below, block_face(on), mod_api::SupportType::Full) == Some(false) {
        let _ = t.level.destroy_block(t.host, t.pos.to_array(), true, None, false);
        return;
    }
    give(t.dim, t.pos, [int(t.data, STATE, 0).clamp(0, 15); 6]);
    let left = int(t.data, TIMER, 0);
    if left > 0 {
        t.put(TIMER, Tag::Int(left - 1), false);
        if left == 1 {
            t.update(t.state, &[t.pos, t.pos - vec(on)]);
        }
    }
}

fn block_face(d: Direction) -> mod_api::BlockFace {
    use mod_api::BlockFace as F;
    match d {
        Direction::Down => F::Down,
        Direction::Up => F::Up,
        Direction::North => F::North,
        Direction::South => F::South,
        Direction::West => F::West,
        Direction::East => F::East,
    }
}

/// `setSignal`: where the handle stands, turned round when inverted.
pub(super) fn set(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, state: &str, signal: i32) {
    let signal = signal.clamp(0, 15);
    let Some(be) = host.block_entity(level, pos.to_array()) else { return };
    let power = if State::new(state).is("inverted") { 15 - signal } else { signal };
    let mut data = Compound::new();
    data.insert(STATE.into(), Tag::Int(power));
    data.insert(TIMER.into(), Tag::Int(2));
    let _ = be.merge_data(host, data);
    host.block_entity_sync(pos.to_array());
    if let Some(dim) = level.dimension().id(&*host).map(|d| d.as_str().to_owned()) {
        give(&dim, pos, [power; 6]);
        create::play_at_pub(host, &dim, "minecraft:block.lever.click", pos.as_dvec3() + 0.5, 0.2, 0.25 + (signal + 5) as f32 / 15.0 * 0.5);
    }
}

// ───────────────────────── client ─────────────────────────

/// The lever in the player's hand (`ThrottleLeverHandler`).
struct Held {
    pos: [i32; 3],
    inverted: bool,
    signal: i32,
    sent: i32,
    value: f32,
    shown: [f32; 2],
    at: Instant,
}

static HELD: Mutex<Option<Held>> = Mutex::new(None);

fn held<R>(f: impl FnOnce(&mut Option<Held>) -> R) -> R {
    f(&mut HELD.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(super) fn clear() {
    held(|h| *h = None);
}

/// A lever that was drawn: its state and how far it stands.
pub(in crate::simulated) struct Lever {
    pub state: String,
    pub angle: f32,
    pub seen: u64,
}

/// `transformHandleExternal`: from the upright handle to the lever's cell. Degrees.
fn handle_frame(s: &State<'_>, angle: f32) -> DAffine3 {
    let about = |c: DVec3, q: DQuat| DAffine3::from_translation(c) * DAffine3::from_quat(q) * DAffine3::from_translation(-c);
    let (rx, turned) = lean(s);
    let c = DVec3::splat(0.5);
    let yaw = f64::from(horizontal_angle(s.facing().unwrap_or(Direction::North))).to_radians();
    about(c, DQuat::from_rotation_y(yaw))
        * about(c, DQuat::from_rotation_x(f64::from(rx).to_radians()))
        * about(c, DQuat::from_rotation_y(f64::from(turned).to_radians()))
        * about(DVec3::new(0.5, 0.1875, 0.5), DQuat::from_rotation_x(f64::from(angle).to_radians()))
}

fn lean(s: &State<'_>) -> (f32, f32) {
    match s.get("face") {
        Some("floor") => (0.0, 0.0),
        Some("wall") => (90.0, 0.0),
        _ => (180.0, 180.0),
    }
}

/// The two boxes of the handle, `THROTTLE_LEVER_HANDLE`.
const BOXES: [([f64; 3], [f64; 3]); 2] = [([7.0, 3.0, 7.0], [9.0, 15.0, 9.0]), ([6.8, 15.0, 6.8], [9.2, 21.4, 9.2])];

/// Where a ray enters a box, as a share of `d`.
fn enters(o: DVec3, d: DVec3, (min, max): ([f64; 3], [f64; 3])) -> Option<f64> {
    let (mut near, mut far) = (0.0f64, 1.0f64);
    for i in 0..3 {
        let (a, b) = ((min[i] / 16.0 - o[i]) / d[i], (max[i] / 16.0 - o[i]) / d[i]);
        if a.is_nan() || b.is_nan() {
            return None;
        }
        near = near.max(a.min(b));
        far = far.min(a.max(b));
    }
    (near <= far).then_some(near)
}

struct Grip;

impl Hold for Grip {
    fn start(&self, host: &dyn ClientHost, pos: [i32; 3], item: &str) -> bool {
        let Some(player) = host.local_player() else { return false };
        // With something in the hand a sneaking player uses that instead.
        if item == "create:wrench" || !item.is_empty() && player.entity().is_shift_key_down(host) == Some(true) {
            return false;
        }
        let Some(level) = player.entity().level(host) else { return false };
        let Some(s) = state_at(host, level, IVec3::from_array(pos)) else { return false };
        let power = host.block_entity(level, pos).and_then(|b| b.data(host)).map_or(0, |d| int(&d, STATE, 0));
        let inverted = State::new(&s).is("inverted");
        let signal = if inverted { 15 - power } else { power };
        let value = signal as f32 / 15.0;
        client(|c| c.dust.push(dust_at(IVec3::from_array(pos), &State::new(&s), 1.0)));
        held(|h| *h = Some(Held { pos, inverted, signal, sent: signal, value, shown: [value; 2], at: Instant::now() }));
        true
    }

    fn turn(&self, _host: &dyn ClientHost, _yaw: f64, pitch: f64) -> bool {
        held(|h| {
            let Some(h) = h else { return };
            h.value = (h.value - (pitch / 180.0) as f32).clamp(0.0, 1.0);
            h.signal = (h.value * 15.0).round() as i32;
            if h.signal != h.sent {
                h.sent = h.signal;
                let mut m = crate::createui::UiMsg::at(crate::createui::UI_SIM, IVec3::from_array(h.pos));
                m.a = h.signal;
                ui::send(m);
            }
        });
        true
    }

    fn tick(&self, _host: &dyn ClientHost, _pos: [i32; 3]) -> bool {
        held(|h| if let Some(h) = h {
            h.shown = [h.shown[1], h.shown[1] * 0.15 + h.signal as f32 / 15.0 * 0.85];
            h.at = Instant::now();
        });
        true
    }

    fn stop(&self, _host: &dyn ClientHost, _pos: [i32; 3], _released: bool) {
        clear();
    }

    /// `renderOverlay`: the value bar stood on its end beside the crosshair.
    fn hud(&self, draw: &mut dyn DrawContext) {
        const IMAGE: &str = "create:gui/value_settings";
        let Some((value, number)) = held(|h| h.as_ref().map(|h| {
            let partial = (h.at.elapsed().as_secs_f32() * 20.0).min(1.0);
            (h.shown[0] + (h.shown[1] - h.shown[0]) * partial, if h.inverted { 15 - h.signal } else { h.signal })
        })) else { return };
        let [w, h] = draw.size();
        let (x, y) = ((w / 2.0).trunc() - 34.0, (h / 2.0).trunc() - 7.0);
        let (cx, cy) = (x + 50.0, y + 7.0);
        // Everything of the bar is drawn lying and turned a quarter.
        let mut lying = |src: [f32; 4], dst: [f32; 4]| {
            let p = |px: f32, py: f32| [cx - (py - cy), cy + (px - cx)];
            let t = |v: f32| v / 256.0;
            let [l, t0, dw, dh] = dst;
            let [u, v, sw, sh] = src;
            draw.sprite_quad(
                IMAGE,
                [p(l, t0), p(l, t0 + dh), p(l + dw, t0 + dh), p(l + dw, t0)],
                [[t(u), t(v)], [t(u), t(v + sh)], [t(u + sw), t(v + sh)], [t(u + sw), t(v)]],
                None,
            );
        };
        lying([65.0, 9.0, 4.0, 4.0], [x, y, 4.0, 4.0]);
        lying([70.0, 9.0, 4.0, 4.0], [x + 96.0, y, 4.0, 4.0]);
        lying([65.0, 19.0, 4.0, 4.0], [x, y + 10.0, 4.0, 4.0]);
        lying([70.0, 19.0, 4.0, 4.0], [x + 96.0, y + 10.0, 4.0, 4.0]);
        lying([65.0, 14.0, 3.0, 4.0], [x, y + 4.0, 3.0, 6.0]);
        lying([71.0, 14.0, 3.0, 4.0], [x + 97.0, y + 4.0, 3.0, 6.0]);
        lying([0.0, 24.0, 92.0, 3.0], [x + 4.0, y, 92.0, 3.0]);
        lying([0.0, 27.0, 92.0, 3.0], [x + 4.0, y + 11.0, 92.0, 3.0]);
        lying([7.0, 0.0, 94.0, 8.0], [x + 3.0, y + 3.0, 94.0, 8.0]);
        let left = x + 43.0;
        let top = y + (1.0 - 2.0 * value) * 42.0;
        draw.sprite(IMAGE, [0.0, 9.0, 3.0, 14.0], [left - 3.0, top, 3.0, 14.0], None);
        draw.sprite(IMAGE, [4.0, 9.0, 14.0, 14.0], [left, top, 14.0, 14.0], None);
        draw.sprite(IMAGE, [61.0, 9.0, 3.0, 14.0], [left + 14.0, top, 3.0, 14.0], None);
        draw.text(&number.to_string(), [left + 1.0, top + 3.0], 0xFF44_2000, false);
    }

    fn tip(&self, _state: &State<'_>) -> Option<&'static str> {
        Some("simulated.gui.hold_tip.hold_to_adjust")
    }

    /// `raycastLever`: the handle stands out of its cell.
    fn grab(&self, _host: &dyn ClientHost, eye: [f64; 3], look: [f64; 3], reach: f64) -> Option<([i32; 3], f64)> {
        let levers: Vec<(IVec3, DAffine3)> = client(|c| c.levers.iter().map(|(p, l)| (*p, handle_frame(&State::new(&l.state), l.angle))).collect());
        let (eye, look) = (DVec3::from_array(eye), DVec3::from_array(look) * reach);
        let mut best: Option<([i32; 3], f64)> = None;
        for (pos, frame) in levers {
            let (at, axes) = seen_pose(pos);
            if at.distance(eye) > reach + 2.0 {
                continue;
            }
            // World → the cell → the upright handle.
            let cell = |v: DVec3| axes.transpose() * v;
            let back = frame.inverse();
            let o = back.transform_point3(cell(eye - at) + 0.5);
            let d = back.transform_vector3(cell(look));
            let hit = BOXES.iter().filter_map(|b| enters(o, d, *b)).min_by(f64::total_cmp).map(|share| share * reach);
            if let Some(far) = hit.filter(|h| best.is_none_or(|b| *h < b.1)) {
                best = Some((pos.to_array(), far));
            }
        }
        best
    }

    fn outline(&self, pos: [i32; 3], partial: f32) -> Vec<([f64; 3], [f64; 3])> {
        let pos = IVec3::from_array(pos);
        let Some(frame) = client(|c| c.levers.get(&pos).map(|l| handle_frame(&State::new(&l.state), l.angle))) else { return Vec::new() };
        let mut out = Vec::new();
        for (min, max) in BOXES {
            let corner = |i: usize| {
                let p = DVec3::from_array(std::array::from_fn(|a| if i >> a & 1 == 0 { min[a] } else { max[a] })) / 16.0;
                bodies::shown_frame((pos.as_dvec3() + frame.transform_point3(p)).to_array(), partial)
            };
            for i in 0..8 {
                out.extend((0..3).filter(|a| i >> a & 1 == 0).map(|a| (corner(i), corner(i | 1 << a))));
            }
        }
        out
    }
}

/// `addParticles`.
pub(super) fn dust_at(pos: IVec3, s: &State<'_>, scale: f32) -> (DVec3, f32) {
    let back = vec(s.facing().unwrap_or(Direction::North)).as_dvec3();
    (pos.as_dvec3() + 0.5 - back * 0.1 - vec(connected(s)).as_dvec3() * 0.2, scale)
}

pub(super) fn draw(draw: &mut dyn mod_api::BlockEntityDrawContext, pos: IVec3, s: &State<'_>, data: &Compound) {
    let power = int(data, STATE, 0);
    let partial = draw.partial();
    let at = ease(pos, 0, (if s.is("inverted") { 15 - power } else { power }) as f32, 0.5, partial);
    let pressed = ease(pos, 1, f32::from(u8::from(hold::holds(pos.to_array()))), 0.45, partial);
    let wall = s.get("face") == Some("wall");
    let angle = (at / 15.0 * 80.0 - 40.0) * if wall { -1.0 } else { 1.0 };
    client(|c| {
        let seen = c.ticks;
        c.levers.insert(pos, Lever { state: s.as_str().to_owned(), angle, seen });
        if power != 0 {
            c.glows.insert(pos, (dust_at(pos, s, 0.5), seen));
        }
    });
    let (rx, turned) = lean(s);
    draw.push();
    turn(draw, DVec3::Y, horizontal_angle(s.facing().unwrap_or(Direction::North)));
    turn(draw, DVec3::X, rx);
    turn(draw, DVec3::Y, turned);
    crate::api::draw::tinted(draw, DIODE, redstone_color(power as f32 / 15.0));
    draw.rotate_about([1.0, 0.0, 0.0], angle, [0.5, 0.1875, 0.5]);
    turn(draw, DVec3::Y, if wall { 180.0 } else { 0.0 });
    create::draw_model(draw, HANDLE, &[], None);
    draw.rotate_about([1.0, 0.0, 0.0], pressed * -7.0, [0.0, 0.875, 0.5]);
    create::draw_model(draw, BUTTON, &[], None);
    draw.pop();
}

/// `animateTick` of the blocks that glow, and the puffs asked for by hand. A block near the player is
/// picked about once in 43 ticks, and lets out dust one time in four.
pub(super) fn dust(host: &mut dyn ClientHost) {
    let Some(&dust) = crate::redstone::DUST.get() else { return };
    let Some(eye) = host.local_player().and_then(|p| p.entity().eye_position(&*host)).map(DVec3::from_array) else { return };
    let points: Vec<(DVec3, f32)> = client(|c| {
        let now = c.ticks;
        c.glows.retain(|_, g| now <= g.1 + 3);
        c.levers.retain(|_, l| now <= l.seen + 3);
        let mut out = std::mem::take(&mut c.dust);
        out.extend(c.glows.iter().filter(|(p, _)| {
            let d = (p.as_dvec3() - eye).abs().max_element();
            crate::fx::rand() < if d < 16.0 { 0.0057 } else if d < 32.0 { 0.0006 } else { 0.0 }
        }).map(|(_, g)| g.0));
        out
    });
    for (at, scale) in points {
        let at = bodies::shown(at.to_array());
        let _ = host.add_particle(&ParticleOptions::dust(dust, [1.0, 0.0, 0.0], scale), at, [0.0; 3]);
    }
}

pub(super) fn register() {
    for m in [HANDLE, BUTTON, DIODE] {
        crate::api::draw::load_model(m);
    }
    hold::register(THROTTLE, Grip);
    crate::api::wrench::on_use(THROTTLE, |host, u| {
        let pos = IVec3::from_array(u.pos);
        let was = u.state.is("inverted");
        let Some(data) = host.block_entity(u.level, u.pos).and_then(|b| b.data(&*host)) else { return false };
        let signal = int(&data, STATE, 0);
        let new = u.state.with("inverted", if was { "false" } else { "true" });
        set_state(host, u.level, pos, &new, BlockUpdateFlags::CLIENTS);
        set(host, u.level, pos, &new, if was { 15 - signal } else { signal });
        true
    });
    crate::api::goggles::info(THROTTLE, |host, t, tip| {
        let power = t.data(host).map_or(0, |d| int(&d, STATE, 0));
        tip.line(host.translate("create.tooltip.analogStrength").unwrap_or_default().replace("%1$s", &power.to_string()).replace("%s", &power.to_string()));
    });
    crate::api::contraptions::BlockRules::new().brittle().attached_to(|s, d| vec(d) == -vec(connected(s))).register(THROTTLE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handle_leaves_its_wall() {
        let top = DVec3::new(0.5, 1.3, 0.5);
        let at = |s: &str, a| handle_frame(&State::new(s), a).transform_point3(top);
        assert!((at("simulated:throttle_lever[face=floor,facing=north]", 0.0) - top).length() < 1e-9);
        // On a wall facing east the block stands at the west side: the handle points east.
        let e = at("simulated:throttle_lever[face=wall,facing=east]", 0.0);
        assert!(e.x > 1.2 && (e.y - 0.5).abs() < 1e-9, "{e}");
        assert!(at("simulated:throttle_lever[face=ceiling,facing=north]", 0.0).y < -0.2);
    }

    #[test]
    fn ray_finds_the_handle() {
        let hit = enters(DVec3::new(0.5, 0.6, -2.0), DVec3::new(0.0, 0.0, 5.0), BOXES[0]);
        assert!((hit.unwrap() - (2.0 + 7.0 / 16.0) / 5.0).abs() < 1e-9);
        assert!(enters(DVec3::new(0.2, 0.6, -2.0), DVec3::new(0.0, 0.0, 5.0), BOXES[0]).is_none());
    }
}
