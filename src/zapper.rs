//! Create (MIT): what a shot of the Handheld Worldshaper looks like. `ZapperRenderHandler`,
//! `ShootableGadgetRenderHandler`, `ZapperBeamPacket`, `WorldshaperItemRenderer`.
use super::*;
use crate::worldshaper::ID;
use mod_api::{BlockEntityDrawContext, Hand, ParticleKey, ParticleOptions, PlayerRef, SoundSource, WorldDepth, WorldQuad};

const ITEM: &str = "create:item/handheld_worldshaper/item";
const CORE: &str = "create:item/handheld_worldshaper/core";
const CORE_GLOW: &str = "create:item/handheld_worldshaper/core_glow";
const ACCELERATOR: &str = "create:item/handheld_worldshaper/accelerator";

#[derive(Clone, Debug, PartialEq, mod_api::PayloadCodec)]
pub struct BeamMsg {
    x: f64,
    y: f64,
    z: f64,
    ex: f64,
    ey: f64,
    ez: f64,
    main: bool,
    own: bool,
}

pub(crate) static TO_CLIENT: OnceLock<mod_api::ToClient<BeamMsg>> = OnceLock::new();
static END_ROD: OnceLock<ParticleKey> = OnceLock::new();
static FIREWORK: OnceLock<ParticleKey> = OnceLock::new();

pub(crate) fn register(r: &mut dyn mod_api::Registrar) {
    let _ = END_ROD.set(r.particle_key("minecraft:end_rod"));
    let _ = FIREWORK.set(r.particle_key("minecraft:firework"));
}

/// `sendPackets`: everyone near sees the beam from the barrel to `end`.
pub(crate) fn shot(host: &mut dyn ServerHost, level: LevelRef, player: PlayerRef, hand: Hand, end: DVec3) {
    let ent = player.entity();
    let (Some(tok), Some(eye), Some([yaw, pitch])) = (TO_CLIENT.get(), ent.eye_position(&*host), ent.rotation(&*host)) else { return };
    let Some(dim) = level.dimension().id(&*host).map(|d| d.to_string()) else { return };
    let main = hand == Hand::Main;
    let at = crate::potato::barrel_vec(DVec3::from_array(eye), yaw, pitch, if main { -1.0 } else { 1.0 }, DVec3::new(0.35, -0.1, 1.0));
    for p in crate::potato::near_players(host, &dim, at, 128.0) {
        let own = p.uuid() == player.uuid();
        let _ = tok.send(host, p, &BeamMsg { x: at.x, y: at.y, z: at.z, ex: end.x, ey: end.y, ez: end.z, main, own });
    }
}

/// `LaserBeam`, with its strength a tick ago.
struct Beam {
    start: DVec3,
    end: DVec3,
    was: f64,
    now: f64,
}

/// One hand: how far the gadget is kicked back, and whether it stays up (`dontReequip`).
#[derive(Clone, Copy, Default)]
struct Kick {
    was: f32,
    now: f32,
    hold: bool,
}

#[derive(Default)]
struct Client {
    /// The left hand, then the right one.
    hands: [Kick; 2],
    come: Vec<BeamMsg>,
    beams: Vec<Beam>,
}

static CLIENT: LazyLock<Mutex<Client>> = LazyLock::new(Default::default);

fn client() -> std::sync::MutexGuard<'static, Client> {
    CLIENT.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn clear() {
    *client() = Client::default();
}

pub(crate) fn on_beam(m: BeamMsg) {
    let mut c = client();
    if c.come.len() < 64 {
        c.come.push(m);
    }
}

/// `dontAnimateItem`.
pub(crate) fn hold(host: &dyn ClientHost, hand: Hand) {
    let right = crate::potato::right_hand(host, hand == Hand::Main);
    client().hands[usize::from(right)].hold = true;
}

pub(crate) fn client_tick(host: &mut dyn ClientHost) {
    let come = {
        let mut c = client();
        for k in &mut c.hands {
            k.was = k.now;
            k.now *= 0.8;
        }
        c.beams.retain(|b| b.now >= 0.1);
        for b in &mut c.beams {
            b.was = b.now;
            b.now *= 0.6;
        }
        std::mem::take(&mut c.come)
    };
    let camera = host.camera().map(|c| DVec3::from_array(c.position));
    for m in come {
        let (start, end) = (DVec3::new(m.x, m.y, m.z), DVec3::new(m.ex, m.ey, m.ez));
        if camera.is_none_or(|c| c.distance(start) > 100.0) {
            continue;
        }
        // `addBeam`.
        let near = || DVec3::from_array([0; 3].map(|_| (crate::fx::rand() - 0.5) * 0.2));
        for _ in 0..10 {
            if let Some(&k) = END_ROD.get() {
                host.add_particle(&ParticleOptions::simple(k), end.to_array(), near().to_array());
            }
            if let Some(&k) = FIREWORK.get() {
                host.add_particle(&ParticleOptions::simple(k), (end + near()).to_array(), [0.0; 3]);
            }
        }
        let right = crate::potato::right_hand(&*host, m.main);
        {
            let mut c = client();
            c.beams.push(Beam { start, end, was: 1.0, now: 1.0 });
            if m.own {
                c.hands[usize::from(right)] = Kick { was: c.hands[usize::from(right)].was, now: 0.2, hold: false };
            }
        }
        crate::sounds::play_local(&*host, "create:worldshaper_place", start.to_array(), SoundSource::Blocks, 0.1, if m.main { 0.1 } else { 0.9 });
    }
}

/// The part of a beam that is left: it runs into its end and gets thinner (`endChasingLine`).
fn left(b: &Beam, partial: f64) -> (DVec3, f64) {
    let strength = b.was + (b.now - b.was) * partial;
    (b.end + (b.start - b.end) * strength, strength / 8.0)
}

pub(crate) fn draw_world(draw: &mut dyn mod_api::WorldDrawContext, camera: [f64; 3], partial: f32) {
    let c = client();
    if c.beams.is_empty() {
        return;
    }
    let eye = DVec3::from_array(camera);
    let mut quads = vec![];
    for b in &c.beams {
        let (start, width) = left(b, f64::from(partial));
        // `bufferCuboidLine`: a square beam.
        let way = (b.end - start).normalize_or_zero();
        let side = way.cross(if way.y.abs() > 0.99 { DVec3::X } else { DVec3::Y }).normalize_or_zero();
        let up = side.cross(way);
        for (out, across) in [(side, up), (up, -side), (-side, -up), (-up, side)] {
            let (o, a) = (out * width / 2.0, across * width / 2.0);
            // Only the faces turned to the eye.
            if (eye - (b.end + o)).dot(out) <= 0.0 {
                continue;
            }
            let corners = [start + o - a, start + o + a, b.end + o + a, b.end + o - a];
            quads.push(WorldQuad::new(corners.map(|p| p.to_array()), 0xFFFF_FFFF, WorldDepth::Tested));
        }
    }
    if !quads.is_empty() {
        let _ = draw.quads(&quads);
    }
}

const X: [f32; 3] = [1.0, 0.0, 0.0];
const Y: [f32; 3] = [0.0, 1.0, 0.0];
const Z: [f32; 3] = [0.0, 0.0, 1.0];

pub(crate) fn render_hand(host: &dyn ClientHost, e: &mut mod_api::RenderHandEvent<'_, '_>) -> Flow {
    let render = &*e.render;
    if !render.stack.is_some_and(|s| s.item().id(host) == ID) {
        return Flow::Continue;
    }
    let right = crate::potato::right_hand(host, render.hand == Hand::Main);
    let k = client().hands[usize::from(right)];
    let recoil = k.was + (k.now - k.was) * render.partial;
    let equip = if k.now > 0.01 || k.hold { 0.0 } else { render.equip };
    let flip: f32 = if right { 1.0 } else { -1.0 };
    crate::potato::gadget_hand(e, right, recoil, equip, &|_| {}, &|draw| {
        // `transformTool`.
        draw.translate([flip * -0.1, 0.1, -0.4]);
        draw.rotate_about(Y, flip * 5.0, [0.0; 3]);
        // The model's `firstperson` display.
        draw.translate([flip / 16.0, 4.0 / 16.0, 1.0 / 16.0]);
        draw.rotate_about(X, 10.0, [0.0; 3]);
        draw.rotate_about(Z, flip * 10.0, [0.0; 3]);
        tool(draw, (recoil * 5.0).clamp(0.0, 1.0));
    });
    Flow::Cancel
}

/// `WorldshaperItemRenderer.render` in a hand: the core glows up and the ring spins on with a shot.
fn tool(draw: &mut dyn BlockEntityDrawContext, shot: f32) {
    let part = |draw: &mut dyn BlockEntityDrawContext, name| {
        draw.push();
        draw.translate([-0.5; 3]);
        if let Some(m) = crate::create::model_ref(name) {
            let _ = draw.model(m, 0xFFFF_FFFF);
        }
        draw.pop();
    };
    part(draw, ITEM);
    let light = draw.light();
    let glow = (15.0 * shot) as u32;
    draw.set_light(glow.max(4) << 4 | glow << 12);
    part(draw, CORE);
    part(draw, CORE_GLOW);
    draw.set_light(light);
    let angle = (draw.animation_time() as f32 / 20.0 * -25.0 + 360.0 * shot) % 360.0;
    draw.rotate_about(Z, angle, [0.0, -0.155, 0.0]);
    part(draw, ACCELERATOR);
}

/// `getArmPose`: held like a loaded crossbow.
pub(crate) fn arm_pose(host: &dyn ClientHost, e: &mod_api::GetArmPoseEvent<'_>) -> Option<mod_api::ArmPose> {
    (e.stack.item().id(host) == ID).then_some(mod_api::ArmPose::CrossbowHold)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_beam_runs_into_its_end() {
        let mut b = Beam { start: DVec3::ZERO, end: DVec3::X * 10.0, was: 1.0, now: 1.0 };
        assert_eq!(left(&b, 0.5), (DVec3::ZERO, 0.125));
        (b.was, b.now) = (1.0, 0.6);
        let (at, width) = left(&b, 1.0);
        assert!((at.x - 4.0).abs() < 1e-9 && (width - 0.075).abs() < 1e-9);
    }
}
